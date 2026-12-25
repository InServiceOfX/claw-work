//------------------------------------------------------------------------------
/// Expansion of ggml storage blocks to FP32 or BF16.
///
/// A block of a K-quantization holds 256 values. For value e in sub-block s,
///   y_e = (d * scale_s) * q_e - (dmin * minimum_s),
/// with d, dmin in FP16, small integers scale_s, minimum_s, and q_e of 4 or 5
/// bits; Q6_K has no minimum and 16 sub-blocks. The operations and their order
/// are those of dequantize_row_* in ggml/src/ggml-quants.c (llama.cpp c060ca974),
/// written with explicit round-to-nearest intrinsics so that the compiler does
/// not contract a product and a difference into one rounding.
///
/// One thread computes one value; the threads of a block read the same storage
/// block, which stays in the first-level cache.
//------------------------------------------------------------------------------
#include "Runtime/Element.cuh"

#include <cuda_fp16.h>

using namespace Claw::Runtime;

namespace
{

__device__ float half_at(const uint8_t* p)
{
  return __half2float(
    __ushort_as_half(static_cast<unsigned short>(p[0] | (p[1] << 8))));
}

/// 6-bit scale and minimum of sub-block j < 8 (ggml get_scale_min_k4).
__device__ void scale_and_minimum(
  const int j, const uint8_t* q, float& scale, float& minimum)
{
  if (j < 4)
  {
    scale = static_cast<float>(q[j] & 63);
    minimum = static_cast<float>(q[j + 4] & 63);
  }
  else
  {
    scale = static_cast<float>((q[j + 4] & 0xF) | ((q[j - 4] >> 6) << 4));
    minimum = static_cast<float>((q[j + 4] >> 4) | ((q[j] >> 6) << 4));
  }
}

__device__ int nibble(const uint8_t packed, const int high)
{
  return high ? packed >> 4 : packed & 0xF;
}

struct F32
{
  static constexpr size_t values {1};
  static constexpr size_t bytes {4};
  __device__ static float value(const uint8_t* block, int)
  {
    return *reinterpret_cast<const float*>(block);
  }
};

struct F16
{
  static constexpr size_t values {1};
  static constexpr size_t bytes {2};
  __device__ static float value(const uint8_t* block, int)
  {
    return half_at(block);
  }
};

struct BF16
{
  static constexpr size_t values {1};
  static constexpr size_t bytes {2};
  __device__ static float value(const uint8_t* block, int)
  {
    return __bfloat162float(*reinterpret_cast<const Bfloat16*>(block));
  }
};

/// d (FP16), q[32] (int8)
struct Q8_0
{
  static constexpr size_t values {32};
  static constexpr size_t bytes {34};
  __device__ static float value(const uint8_t* block, const int e)
  {
    const int q {static_cast<int8_t>(block[2 + e])};
    return __fmul_rn(static_cast<float>(q), half_at(block));
  }
};

/// d (FP16), q[16]: value j in the low, value j + 16 in the high four bits
struct Q4_0
{
  static constexpr size_t values {32};
  static constexpr size_t bytes {18};
  __device__ static float value(const uint8_t* block, const int e)
  {
    const int q {nibble(block[2 + e % 16], e / 16) - 8};
    return __fmul_rn(static_cast<float>(q), half_at(block));
  }
};

/// d, dmin (FP16), scales[12], q[128]
struct Q4_K
{
  static constexpr size_t values {256};
  static constexpr size_t bytes {144};
  __device__ static float value(const uint8_t* block, const int e)
  {
    const int s {e / 32};
    float scale {};
    float minimum {};
    scale_and_minimum(s, block + 4, scale, minimum);
    const int q {nibble(block[16 + 32 * (s / 2) + e % 32], s & 1)};
    return __fsub_rn(
      __fmul_rn(__fmul_rn(half_at(block), scale), static_cast<float>(q)),
      __fmul_rn(half_at(block + 2), minimum));
  }
};

/// d, dmin (FP16), scales[12], high bits[32], low bits[128]
struct Q5_K
{
  static constexpr size_t values {256};
  static constexpr size_t bytes {176};
  __device__ static float value(const uint8_t* block, const int e)
  {
    const int s {e / 32};
    const int l {e % 32};
    float scale {};
    float minimum {};
    scale_and_minimum(s, block + 4, scale, minimum);
    const int q {
      nibble(block[48 + 32 * (s / 2) + l], s & 1) +
      16 * ((block[16 + l] >> s) & 1)};
    return __fsub_rn(
      __fmul_rn(__fmul_rn(half_at(block), scale), static_cast<float>(q)),
      __fmul_rn(half_at(block + 2), minimum));
  }
};

/// low bits[128], high bits[64], scales[16] (int8), d (FP16)
struct Q6_K
{
  static constexpr size_t values {256};
  static constexpr size_t bytes {210};
  __device__ static float value(const uint8_t* block, const int e)
  {
    const int half {e / 128};
    const int quarter {(e % 128) / 32};
    const int l {e % 32};
    const int low {
      nibble(block[64 * half + 32 * (quarter & 1) + l], quarter >> 1)};
    const int high {(block[128 + 32 * half + l] >> (2 * quarter)) & 3};
    const int scale {
      static_cast<int8_t>(block[192 + 8 * half + 2 * quarter + l / 16])};
    return __fmul_rn(
      __fmul_rn(half_at(block + 208), static_cast<float>(scale)),
      static_cast<float>((low | (high << 4)) - 32));
  }
};

template <typename Storage, typename Element>
__global__ void dequantize(
  const uint8_t* __restrict__ source,
  Element* __restrict__ destination,
  const size_t elements)
{
  const size_t index {thread_index()};
  if (index < elements)
  {
    const uint8_t* block {source + index / Storage::values * Storage::bytes};
    store(
      destination + index,
      Storage::value(block, static_cast<int>(index % Storage::values)));
  }
}

template <typename Storage, typename Element>
void launch(
  claw_context* context,
  const void* source,
  Element* destination,
  const size_t elements)
{
  require(
    elements % Storage::values == 0, "values do not fill whole storage blocks");
  constexpr unsigned int threads {256};
  dequantize<Storage, Element>
    <<<blocks_for(elements, threads), threads, 0, context->compute>>>(
      static_cast<const uint8_t*>(source), destination, elements);
  check_launch("dequantize");
}

} // namespace

extern "C" int claw_dequantize(
  claw_context* context,
  const int storage,
  const void* source,
  const int element,
  void* destination,
  const size_t elements)
{
  return guarded(
    context,
    [&]
    {
      with_element(
        element,
        [&](auto* type)
        {
          auto* output = static_cast<decltype(type)>(destination);
          switch (storage)
          {
            case CLAW_STORAGE_F32:
              return launch<F32>(context, source, output, elements);
            case CLAW_STORAGE_F16:
              return launch<F16>(context, source, output, elements);
            case CLAW_STORAGE_BF16:
              return launch<BF16>(context, source, output, elements);
            case CLAW_STORAGE_Q8_0:
              return launch<Q8_0>(context, source, output, elements);
            case CLAW_STORAGE_Q4_0:
              return launch<Q4_0>(context, source, output, elements);
            case CLAW_STORAGE_Q4_K:
              return launch<Q4_K>(context, source, output, elements);
            case CLAW_STORAGE_Q5_K:
              return launch<Q5_K>(context, source, output, elements);
            case CLAW_STORAGE_Q6_K:
              return launch<Q6_K>(context, source, output, elements);
            default:
              throw std::invalid_argument{"unsupported storage type"};
          }
        });
    });
}

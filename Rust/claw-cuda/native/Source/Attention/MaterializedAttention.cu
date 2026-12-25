//------------------------------------------------------------------------------
/// Attention with the score matrix written to memory.
///
/// For a strip of queries Q (s rows) and all keys K, values V (n rows), one head
/// at a time but all heads in one batched call:
///   S = Q K^T,   P = softmax(S / sqrt(d)) by rows,   O = P V.
/// S and P are FP32; with BF16 inputs P is rounded to BF16 before the second
/// product so that it also runs on the tensor cores.
///
/// Heads are interleaved in memory: row r of head h starts at r * H * d + h * d.
/// In the column convention of cuBLAS this is a d x rows matrix with leading
/// dimension H * d, and consecutive heads are d elements apart.
//------------------------------------------------------------------------------
#include "Runtime/Element.cuh"

#include <algorithm>
#include <climits>

using namespace Claw::Runtime;

namespace
{

constexpr int lanes {32};

/// One warp per row of the array [rows, keys]. Row index = head * strip + q.
/// The row sees its first `visible` keys; the others get weight zero.
template <typename Element>
__global__ void softmax_rows(
  const size_t rows,
  const int strip,
  const int keys,
  const long first_visible,
  const float factor,
  const float* scores,
  Element* weights)
{
  const size_t row {thread_index() / lanes};
  const int lane {static_cast<int>(threadIdx.x) % lanes};
  if (row >= rows)
  {
    return;
  }
  scores += row * keys;
  weights += row * keys;
  const long query {static_cast<long>(row % strip)};
  const int visible {
    first_visible < 0 ? keys :
      static_cast<int>(min(static_cast<long>(keys), first_visible + query))};
  float maximum {-INFINITY};
  for (int k {lane}; k < visible; k += lanes)
  {
    maximum = fmaxf(maximum, scores[k]);
  }
  maximum = warp_maximum(maximum);
  float sum {0.0f};
  for (int k {lane}; k < visible; k += lanes)
  {
    sum += expf((scores[k] - maximum) * factor);
  }
  const float inverse {1.0f / warp_sum(sum)};
  for (int k {lane}; k < keys; k += lanes)
  {
    store(
      weights + k,
      k < visible ? expf((scores[k] - maximum) * factor) * inverse : 0.0f);
  }
}

size_t aligned(const size_t bytes) { return (bytes + 255) / 256 * 256; }

size_t element_size(const int element) { return element == CLAW_FLOAT32 ? 4 : 2; }

} // namespace

extern "C"
{

int claw_attention_workspace(
  const int element,
  const size_t heads,
  const size_t query_strip,
  const size_t keys,
  size_t* bytes)
{
  return guarded(
    [&]
    {
      const size_t scores {heads * query_strip * keys};
      *bytes = aligned(scores * sizeof(float)) +
        aligned(scores * element_size(element));
    });
}

int claw_attention_materialized(
  claw_context* context,
  const int element,
  const size_t queries,
  const size_t keys,
  const size_t heads,
  const size_t key_heads,
  const size_t head_width,
  const long causal_offset,
  const void* query,
  const void* key,
  const void* value,
  float* output,
  const size_t query_strip,
  void* workspace,
  const size_t workspace_bytes)
{
  return guarded(
    context,
    [&]
    {
      require(
        queries > 0 && keys > 0 && heads > 0 && key_heads > 0 &&
          head_width > 0 && query_strip > 0,
        "empty attention problem");
      require(heads % key_heads == 0, "heads must be a multiple of key heads");
      require(
        keys <= INT_MAX && query_strip <= INT_MAX &&
          heads * head_width <= INT_MAX,
        "attention problem is too large");
      size_t needed {};
      require(
        claw_attention_workspace(element, heads, query_strip, keys, &needed) ==
          0 && workspace_bytes >= needed,
        "attention workspace is too small");
      with_element(
        element,
        [&](auto* type)
        {
          using Element = std::remove_pointer_t<decltype(type)>;
          const cudaDataType factor_type {
            element == CLAW_FLOAT32 ? CUDA_R_32F : CUDA_R_16BF};
          const auto* q = static_cast<const Element*>(query);
          const auto* k = static_cast<const Element*>(key);
          const auto* v = static_cast<const Element*>(value);
          auto* scores = static_cast<float*>(workspace);
          auto* weights = reinterpret_cast<Element*>(
            static_cast<char*>(workspace) +
            aligned(heads * query_strip * keys * sizeof(float)));
          const int d {static_cast<int>(head_width)};
          const int n {static_cast<int>(keys)};
          const int query_stride {static_cast<int>(heads * head_width)};
          const int key_stride {static_cast<int>(key_heads * head_width)};
          const size_t sharing {heads / key_heads};
          const float one {1.0f};
          const float zero {0.0f};
          for (size_t start {0}; start < queries; start += query_strip)
          {
            const int strip {
              static_cast<int>(std::min(query_strip, queries - start))};
            const size_t head_scores {static_cast<size_t>(strip) * keys};
            // Key heads are shared by `sharing` consecutive query heads. One
            // batched call per member of a sharing group keeps the strides
            // uniform.
            const auto product =
              [&](const auto& call)
              {
                for (size_t member {0}; member < sharing; ++member)
                {
                  call(member);
                }
              };
            product(
              [&](const size_t member)
              {
                check(
                  cublasGemmStridedBatchedEx(
                    context->blas, CUBLAS_OP_T, CUBLAS_OP_N, n, strip, d, &one,
                    k, factor_type, key_stride, d,
                    q + start * query_stride + member * d, factor_type,
                    query_stride, static_cast<long long>(sharing) * d, &zero,
                    scores + member * head_scores, CUDA_R_32F, n,
                    static_cast<long long>(sharing * head_scores),
                    static_cast<int>(key_heads), CUDA_R_32F,
                    CUBLAS_GEMM_DEFAULT),
                  "cublasGemmStridedBatchedEx scores");
              });
            constexpr unsigned int rows_per_block {4};
            const size_t rows {heads * strip};
            softmax_rows
              <<<blocks_for(rows, rows_per_block), rows_per_block * lanes, 0,
                 context->compute>>>(
                rows, strip, n,
                causal_offset < 0 ? -1L :
                  causal_offset + static_cast<long>(start) + 1L,
                1.0f / sqrtf(static_cast<float>(head_width)), scores, weights);
            check_launch("softmax_rows");
            product(
              [&](const size_t member)
              {
                check(
                  cublasGemmStridedBatchedEx(
                    context->blas, CUBLAS_OP_N, CUBLAS_OP_N, d, strip, n, &one,
                    v, factor_type, key_stride, d, weights + member * head_scores,
                    factor_type, n, static_cast<long long>(sharing * head_scores),
                    &zero, output + start * query_stride + member * d,
                    CUDA_R_32F, query_stride, static_cast<long long>(sharing) * d,
                    static_cast<int>(key_heads), CUDA_R_32F,
                    CUBLAS_GEMM_DEFAULT),
                  "cublasGemmStridedBatchedEx values");
              });
          }
        });
    });
}

} // extern "C"

//------------------------------------------------------------------------------
/// Normalization of the rows of an array [rows, width].
///
/// One warp handles one row. Lane l owns the columns c = l mod 32; partial sums
/// are combined by a balanced tree over the lanes. Input and arithmetic are FP32,
/// the output is FP32 or BF16.
//------------------------------------------------------------------------------
#include "Runtime/Element.cuh"

using namespace Claw::Runtime;

namespace
{

constexpr int lanes {32};

/// y_c = x_c / sqrt(mean(x^2) + epsilon) * (scale_c + offset)
template <typename Element>
__global__ void rms_normalize(
  const size_t rows,
  const int width,
  const float* x,
  const float* scale,
  const float offset,
  const float epsilon,
  Element* y)
{
  const size_t row {thread_index() / lanes};
  const int lane {static_cast<int>(threadIdx.x) % lanes};
  if (row >= rows)
  {
    return;
  }
  x += row * width;
  y += row * width;
  float squares {0.0f};
  for (int c {lane}; c < width; c += lanes)
  {
    squares += x[c] * x[c];
  }
  const float inverse {
    1.0f / sqrtf(warp_sum(squares) / static_cast<float>(width) + epsilon)};
  for (int c {lane}; c < width; c += lanes)
  {
    store(y + c, x[c] * inverse * (scale[c] + offset));
  }
}

/// y_c = (x_c - mean) / sqrt(variance + epsilon) * (1 + scale_c)
template <typename Element>
__global__ void layer_normalize(
  const size_t rows,
  const int width,
  const float* x,
  const float* scale,
  const float epsilon,
  Element* y)
{
  const size_t row {thread_index() / lanes};
  const int lane {static_cast<int>(threadIdx.x) % lanes};
  if (row >= rows)
  {
    return;
  }
  x += row * width;
  y += row * width;
  float sum {0.0f};
  for (int c {lane}; c < width; c += lanes)
  {
    sum += x[c];
  }
  const float mean {warp_sum(sum) / static_cast<float>(width)};
  float squares {0.0f};
  for (int c {lane}; c < width; c += lanes)
  {
    const float centered {x[c] - mean};
    squares += centered * centered;
  }
  const float inverse {
    1.0f / sqrtf(warp_sum(squares) / static_cast<float>(width) + epsilon)};
  for (int c {lane}; c < width; c += lanes)
  {
    const float factor {scale == nullptr ? 1.0f : 1.0f + scale[c]};
    store(y + c, (x[c] - mean) * inverse * factor);
  }
}

constexpr unsigned int rows_per_block {4};

} // namespace

extern "C"
{

int claw_rms_normalize(
  claw_context* context,
  const size_t rows,
  const size_t width,
  const float* x,
  const float* scale,
  const float scale_offset,
  const float epsilon,
  const int element,
  void* y)
{
  return guarded(
    context,
    [&]
    {
      require(width > 0 && width <= 0x7fffffff, "invalid width");
      require(scale != nullptr, "missing scale");
      with_element(
        element,
        [&](auto* type)
        {
          rms_normalize
            <<<blocks_for(rows, rows_per_block), rows_per_block * lanes, 0,
               context->compute>>>(
              rows, static_cast<int>(width), x, scale, scale_offset, epsilon,
              static_cast<decltype(type)>(y));
        });
      check_launch("rms_normalize");
    });
}

int claw_layer_normalize(
  claw_context* context,
  const size_t rows,
  const size_t width,
  const float* x,
  const float* scale,
  const float epsilon,
  const int element,
  void* y)
{
  return guarded(
    context,
    [&]
    {
      require(width > 0 && width <= 0x7fffffff, "invalid width");
      with_element(
        element,
        [&](auto* type)
        {
          layer_normalize
            <<<blocks_for(rows, rows_per_block), rows_per_block * lanes, 0,
               context->compute>>>(
              rows, static_cast<int>(width), x, scale, epsilon,
              static_cast<decltype(type)>(y));
        });
      check_launch("layer_normalize");
    });
}

} // extern "C"

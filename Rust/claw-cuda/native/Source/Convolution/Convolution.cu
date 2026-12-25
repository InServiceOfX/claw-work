//------------------------------------------------------------------------------
/// Convolution as a matrix product, evaluated in strips of pixels.
///
/// For output pixel p the neighborhood vector N(p) in R^(k k C) lists the input
/// values under the kernel, row by row, zero outside the image. Then
///   y[p, o] = bias[o] + sum_j weight[o, j] N(p)_j,
/// a matrix product over any set of pixels p. A strip is a range of consecutive
/// pixels whose neighborhood vectors fit in the workspace; the result does not
/// depend on how the image is cut into strips. All arithmetic is FP32.
//------------------------------------------------------------------------------
#include "Runtime/Element.cuh"

#include <algorithm>
#include <climits>

using namespace Claw::Runtime;

namespace
{

constexpr unsigned int threads {256};

/// neighborhoods[p - first, (i, j, c)] = x at pixel p + (i, j) - k/2, channel c.
__global__ void gather_neighborhoods(
  const long height,
  const long width,
  const size_t channels,
  const int kernel,
  const int upsample,
  const size_t first,
  const size_t pixels,
  const float* x,
  float* neighborhoods)
{
  const size_t index {thread_index()};
  const size_t row_length {channels * kernel * kernel};
  if (index >= pixels * row_length)
  {
    return;
  }
  const size_t pixel {first + index / row_length};
  const size_t entry {index % row_length};
  const long output_width {width * upsample};
  const long i {static_cast<long>(entry / (channels * kernel))};
  const long j {static_cast<long>(entry / channels % kernel)};
  const long row {static_cast<long>(pixel) / output_width + i - kernel / 2};
  const long column {static_cast<long>(pixel) % output_width + j - kernel / 2};
  const bool inside {
    row >= 0 && row < height * upsample && column >= 0 && column < output_width};
  neighborhoods[index] = inside ?
    x[(row / upsample * width + column / upsample) * channels + entry % channels] :
    0.0f;
}

__global__ void add_bias(
  const size_t elements, const size_t channels, const float* bias, float* y)
{
  const size_t index {thread_index()};
  if (index < elements)
  {
    y[index] += bias[index % channels];
  }
}

__global__ void duplicate_upsample_add(
  const size_t height,
  const size_t width,
  const size_t input_channels,
  const size_t output_channels,
  const size_t time_factor,
  const float* x,
  float* y)
{
  const size_t index {thread_index()};
  if (index >= 4 * height * width * output_channels)
  {
    return;
  }
  const size_t c {index % output_channels};
  const size_t pixel {index / output_channels};
  const size_t row {pixel / (2 * width)};
  const size_t column {pixel % (2 * width)};
  const size_t repeats {4 * time_factor * output_channels / input_channels};
  const size_t source {
    (4 * time_factor * c + 4 * (time_factor - 1) + 2 * (row % 2) + column % 2) /
    repeats};
  y[index] += x[(row / 2 * width + column / 2) * input_channels + source];
}

} // namespace

extern "C"
{

int claw_convolve(
  claw_context* context,
  const size_t height,
  const size_t width,
  const size_t input_channels,
  const size_t output_channels,
  const size_t kernel,
  const size_t upsample,
  const float* weight,
  const float* bias,
  const float* x,
  float* y,
  float* workspace,
  const size_t workspace_elements)
{
  return guarded(
    context,
    [&]
    {
      require(kernel % 2 == 1 && kernel <= 15, "kernel size must be odd");
      require(upsample == 1 || upsample == 2, "upsample must be 1 or 2");
      const size_t row_length {input_channels * kernel * kernel};
      const size_t pixels {height * width * upsample * upsample};
      require(pixels > 0 && row_length > 0, "empty convolution");
      const bool direct {kernel == 1 && upsample == 1};
      const size_t strip {
        direct ? pixels : std::min(pixels, workspace_elements / row_length)};
      require(strip > 0, "convolution workspace holds no pixel");
      require(
        strip <= INT_MAX && row_length <= INT_MAX && output_channels <= INT_MAX,
        "convolution is too large");
      const float one {1.0f};
      const float zero {0.0f};
      const int k {static_cast<int>(row_length)};
      const int m {static_cast<int>(output_channels)};
      for (size_t first {0}; first < pixels; first += strip)
      {
        const size_t count {std::min(strip, pixels - first)};
        if (!direct)
        {
          gather_neighborhoods
            <<<blocks_for(count * row_length, threads), threads, 0,
               context->compute>>>(
              static_cast<long>(height), static_cast<long>(width),
              input_channels, static_cast<int>(kernel),
              static_cast<int>(upsample), first, count, x, workspace);
          check_launch("gather_neighborhoods");
        }
        check(
          cublasSgemm(
            context->blas, CUBLAS_OP_T, CUBLAS_OP_N, m, static_cast<int>(count),
            k, &one, weight, k, direct ? x : workspace, k, &zero,
            y + first * output_channels, m),
          "cublasSgemm");
      }
      if (bias != nullptr)
      {
        add_bias
          <<<blocks_for(pixels * output_channels, threads), threads, 0,
             context->compute>>>(
            pixels * output_channels, output_channels, bias, y);
        check_launch("add_bias");
      }
    });
}

int claw_duplicate_upsample_add(
  claw_context* context,
  const size_t height,
  const size_t width,
  const size_t input_channels,
  const size_t output_channels,
  const size_t time_factor,
  const float* x,
  float* y)
{
  return guarded(
    context,
    [&]
    {
      require(
        time_factor > 0 && input_channels > 0 &&
          4 * time_factor * output_channels >= input_channels &&
          4 * time_factor * output_channels % input_channels == 0,
        "channel counts do not allow duplication");
      duplicate_upsample_add
        <<<blocks_for(4 * height * width * output_channels, threads), threads, 0,
           context->compute>>>(
          height, width, input_channels, output_channels, time_factor, x, y);
      check_launch("duplicate_upsample_add");
    });
}

} // extern "C"

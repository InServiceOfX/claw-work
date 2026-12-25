//------------------------------------------------------------------------------
/// Pointwise maps and scaled sums. One thread computes one element.
//------------------------------------------------------------------------------
#include "Runtime/Element.cuh"

using namespace Claw::Runtime;

namespace
{

constexpr unsigned int threads {256};

struct Identity
{
  __device__ static float apply(const float x) { return x; }
};

/// x / (1 + exp(-x))
struct Silu
{
  __device__ static float apply(const float x) { return x / (1.0f + expf(-x)); }
};

/// x/2 (1 + tanh(sqrt(2/pi) (x + 0.044715 x^3)))
struct GeluTanh
{
  __device__ static float apply(const float x)
  {
    return 0.5f * x *
      (1.0f + tanhf(0.7978845608028654f * (x + 0.044715f * x * x * x)));
  }
};

struct Tanh
{
  __device__ static float apply(const float x) { return tanhf(x); }
};

template <typename Function, typename Element>
__global__ void apply(const size_t elements, const float* x, Element* y)
{
  const size_t i {thread_index()};
  if (i < elements)
  {
    store(y + i, Function::apply(x[i]));
  }
}

template <typename Element>
__global__ void gated_silu(
  const size_t elements, const float* gate, const float* x, Element* y)
{
  const size_t i {thread_index()};
  if (i < elements)
  {
    store(y + i, Silu::apply(gate[i]) * x[i]);
  }
}

__global__ void scaled_add(
  const size_t elements,
  const size_t width,
  const float* scale,
  const float* x,
  float* y)
{
  const size_t i {thread_index()};
  if (i < elements)
  {
    y[i] += scale == nullptr ? x[i] : scale[i % width] * x[i];
  }
}

__global__ void affine(
  const size_t elements,
  const size_t width,
  const float* scale,
  const float* shift,
  const float* x,
  float* y)
{
  const size_t i {thread_index()};
  if (i < elements)
  {
    y[i] = x[i] * scale[i % width] + shift[i % width];
  }
}

} // namespace

extern "C"
{

int claw_apply(
  claw_context* context,
  const int function,
  const size_t elements,
  const float* x,
  const int element,
  void* y)
{
  return guarded(
    context,
    [&]
    {
      with_element(
        element,
        [&](auto* type)
        {
          using Element = std::remove_pointer_t<decltype(type)>;
          auto* output = static_cast<Element*>(y);
          const unsigned int grid {blocks_for(elements, threads)};
          const cudaStream_t stream {context->compute};
          switch (function)
          {
            case CLAW_IDENTITY:
              apply<Identity, Element><<<grid, threads, 0, stream>>>(
                elements, x, output);
              break;
            case CLAW_SILU:
              apply<Silu, Element><<<grid, threads, 0, stream>>>(
                elements, x, output);
              break;
            case CLAW_GELU_TANH:
              apply<GeluTanh, Element><<<grid, threads, 0, stream>>>(
                elements, x, output);
              break;
            case CLAW_TANH:
              apply<Tanh, Element><<<grid, threads, 0, stream>>>(
                elements, x, output);
              break;
            default:
              throw std::invalid_argument{"unknown function"};
          }
        });
      check_launch("apply");
    });
}

int claw_gated_silu(
  claw_context* context,
  const size_t elements,
  const float* gate,
  const float* x,
  const int element,
  void* y)
{
  return guarded(
    context,
    [&]
    {
      with_element(
        element,
        [&](auto* type)
        {
          gated_silu<<<blocks_for(elements, threads), threads, 0, context->compute>>>(
            elements, gate, x, static_cast<decltype(type)>(y));
        });
      check_launch("gated_silu");
    });
}

int claw_scaled_add(
  claw_context* context,
  const size_t rows,
  const size_t width,
  const float* scale,
  const float* x,
  float* y)
{
  return guarded(
    context,
    [&]
    {
      scaled_add<<<blocks_for(rows * width, threads), threads, 0, context->compute>>>(
        rows * width, width, scale, x, y);
      check_launch("scaled_add");
    });
}

int claw_affine(
  claw_context* context,
  const size_t rows,
  const size_t width,
  const float* scale,
  const float* shift,
  const float* x,
  float* y)
{
  return guarded(
    context,
    [&]
    {
      affine<<<blocks_for(rows * width, threads), threads, 0, context->compute>>>(
        rows * width, width, scale, shift, x, y);
      check_launch("affine");
    });
}

} // extern "C"

//------------------------------------------------------------------------------
/// Rotary position embedding: the direct sum of head_width / 2 plane rotations.
///
/// For row r, head h and pair k with coordinates (a, b),
///   (a, b) -> (a cos - b sin, a sin + b cos),
/// the angle depending on (r, k) only. The angles are supplied as tables, so the
/// kernel does not know how positions (text index, image row and column) are
/// turned into angles.
//------------------------------------------------------------------------------
#include "Runtime/Element.cuh"

using namespace Claw::Runtime;

namespace
{

/// One thread rotates one pair.
template <typename Element>
__global__ void rotate(
  const size_t rows,
  const size_t heads,
  const size_t pairs,
  const bool halves,
  const float* x,
  const float* cosine,
  const float* sine,
  Element* y)
{
  const size_t index {thread_index()};
  if (index >= rows * heads * pairs)
  {
    return;
  }
  const size_t k {index % pairs};
  const size_t vector {index / pairs};
  const size_t row {vector / heads};
  const size_t start {vector * 2 * pairs};
  const size_t first {start + (halves ? k : 2 * k)};
  const size_t second {first + (halves ? pairs : 1)};
  const float c {cosine[row * pairs + k]};
  const float s {sine[row * pairs + k]};
  const float a {x[first]};
  const float b {x[second]};
  store(y + first, a * c - b * s);
  store(y + second, a * s + b * c);
}

} // namespace

extern "C" int claw_rotate(
  claw_context* context,
  const size_t rows,
  const size_t heads,
  const size_t head_width,
  const int layout,
  const float* x,
  const float* cosine,
  const float* sine,
  const int element,
  void* y)
{
  return guarded(
    context,
    [&]
    {
      require(head_width > 0 && head_width % 2 == 0, "head width must be even");
      require(
        layout == CLAW_ROTARY_ADJACENT || layout == CLAW_ROTARY_HALVES,
        "unknown rotary layout");
      constexpr unsigned int threads {256};
      const size_t pairs {head_width / 2};
      with_element(
        element,
        [&](auto* type)
        {
          rotate
            <<<blocks_for(rows * heads * pairs, threads), threads, 0,
               context->compute>>>(
              rows, heads, pairs, layout == CLAW_ROTARY_HALVES, x, cosine, sine,
              static_cast<decltype(type)>(y));
        });
      check_launch("rotate");
    });
}

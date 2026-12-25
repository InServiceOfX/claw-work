//------------------------------------------------------------------------------
/// Explicit Euler step for dx/dsigma = v(x, sigma), with the velocity
/// extrapolated from the unconditional to the conditional prediction.
//------------------------------------------------------------------------------
#include "Runtime/Element.cuh"

using namespace Claw::Runtime;

namespace
{

__global__ void euler_step(
  const size_t elements,
  const float step,
  const float guidance,
  const float* with_prompt,
  const float* without_prompt,
  float* x)
{
  const size_t i {thread_index()};
  if (i < elements)
  {
    const float velocity {
      without_prompt == nullptr ? with_prompt[i] :
        without_prompt[i] + guidance * (with_prompt[i] - without_prompt[i])};
    x[i] += step * velocity;
  }
}

} // namespace

extern "C" int claw_euler_step(
  claw_context* context,
  const size_t elements,
  const float step,
  const float guidance,
  const float* with_prompt,
  const float* without_prompt,
  float* x)
{
  return guarded(
    context,
    [&]
    {
      constexpr unsigned int threads {256};
      euler_step<<<blocks_for(elements, threads), threads, 0, context->compute>>>(
        elements, step, guidance, with_prompt, without_prompt, x);
      check_launch("euler_step");
    });
}

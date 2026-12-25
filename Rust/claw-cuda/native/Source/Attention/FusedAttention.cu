#include "Runtime/Element.cuh"

using namespace Claw::Runtime;

extern "C" int claw_attention_fused(
  claw_context* context,
  size_t, size_t, size_t, size_t, size_t, long,
  const uint16_t*, const uint16_t*, const uint16_t*, float*)
{
  return guarded(
    context, [&] { throw std::runtime_error{"fused attention: not written yet"}; });
}

#ifndef CLAW_RUNTIME_ELEMENT_CUH
#define CLAW_RUNTIME_ELEMENT_CUH

#include "Runtime/Resources.h"
#include "claw_cuda.h"

#include <cuda_bf16.h>

namespace Claw::Runtime
{

using Bfloat16 = __nv_bfloat16;

__device__ inline float widen(const float value) { return value; }
__device__ inline float widen(const Bfloat16 value)
{
  return __bfloat162float(value);
}

__device__ inline void store(float* destination, const float value)
{
  *destination = value;
}
__device__ inline void store(Bfloat16* destination, const float value)
{
  *destination = __float2bfloat16_rn(value);
}

/// Call body with a typed null pointer that names the element type.
template <typename Body>
void with_element(const int element, Body&& body)
{
  if (element == CLAW_FLOAT32)
  {
    body(static_cast<float*>(nullptr));
  }
  else if (element == CLAW_BFLOAT16)
  {
    body(static_cast<Bfloat16*>(nullptr));
  }
  else
  {
    throw std::invalid_argument{"unknown element type"};
  }
}

inline unsigned int blocks_for(const size_t items, const size_t per_block)
{
  const size_t blocks {(items + per_block - 1) / per_block};
  require(blocks > 0 && blocks <= 0x7fffffff, "invalid grid size");
  return static_cast<unsigned int>(blocks);
}

/// Global index of the calling thread in a one-dimensional grid.
__device__ inline size_t thread_index()
{
  return static_cast<size_t>(blockIdx.x) * blockDim.x + threadIdx.x;
}

/// Sum over the 32 lanes of a warp, by a balanced tree.
__device__ inline float warp_sum(float value)
{
  for (int offset {16}; offset > 0; offset >>= 1)
  {
    value += __shfl_xor_sync(0xffffffffu, value, offset);
  }
  return value;
}

__device__ inline float warp_maximum(float value)
{
  for (int offset {16}; offset > 0; offset >>= 1)
  {
    value = fmaxf(value, __shfl_xor_sync(0xffffffffu, value, offset));
  }
  return value;
}

} // namespace Claw::Runtime

#endif // CLAW_RUNTIME_ELEMENT_CUH

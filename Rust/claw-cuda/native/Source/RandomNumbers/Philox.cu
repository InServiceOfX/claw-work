//------------------------------------------------------------------------------
/// Counter-based random numbers: Philox4x32-10 of Salmon, Moraes, Dror and Shaw,
/// "Parallel random numbers: as easy as 1, 2, 3" (SC 2011).
///
/// The generator is a bijection of 128-bit counters for each 64-bit key, so
/// value i is computed without its predecessors and does not depend on the grid.
//------------------------------------------------------------------------------
#include "Runtime/Element.cuh"

using namespace Claw::Runtime;

namespace
{

struct Counter
{
  uint32_t word[4];
};

__device__ Counter philox(Counter c, uint32_t key0, uint32_t key1)
{
  for (int round {0}; round < 10; ++round)
  {
    const uint64_t product0 {static_cast<uint64_t>(0xD2511F53u) * c.word[0]};
    const uint64_t product1 {static_cast<uint64_t>(0xCD9E8D57u) * c.word[2]};
    c = Counter {{
      static_cast<uint32_t>(product1 >> 32) ^ c.word[1] ^ key0,
      static_cast<uint32_t>(product1),
      static_cast<uint32_t>(product0 >> 32) ^ c.word[3] ^ key1,
      static_cast<uint32_t>(product0)}};
    key0 += 0x9E3779B9u;
    key1 += 0xBB67AE85u;
  }
  return c;
}

__device__ Counter block_at(
  const uint64_t seed, const uint64_t sequence, const uint64_t block)
{
  return philox(
    Counter {{
      static_cast<uint32_t>(block), static_cast<uint32_t>(block >> 32),
      static_cast<uint32_t>(sequence), static_cast<uint32_t>(sequence >> 32)}},
    static_cast<uint32_t>(seed), static_cast<uint32_t>(seed >> 32));
}

__global__ void philox_bits(
  const uint64_t seed,
  const uint64_t sequence,
  const size_t blocks,
  uint32_t* output)
{
  const size_t block {thread_index()};
  if (block < blocks)
  {
    const Counter c {block_at(seed, sequence, block)};
    for (int i {0}; i < 4; ++i)
    {
      output[4 * block + i] = c.word[i];
    }
  }
}

/// Words (2i, 2i+1) of a block give the uniform pair
///   u = (w + 1/2) / 2^32 in (0, 1),  a = 2 pi (w' + 1/2) / 2^32
/// and the normal pair sqrt(-2 ln u) (cos a, sin a).
__global__ void philox_normal(
  const uint64_t seed,
  const uint64_t sequence,
  const size_t elements,
  float* output)
{
  const size_t block {thread_index()};
  if (4 * block >= elements)
  {
    return;
  }
  const Counter c {block_at(seed, sequence, block)};
  for (int pair {0}; pair < 2; ++pair)
  {
    constexpr double unit {1.0 / 4294967296.0};
    const double radius {
      sqrt(-2.0 * log((c.word[2 * pair] + 0.5) * unit))};
    double sine {};
    double cosine {};
    sincospi(2.0 * (c.word[2 * pair + 1] + 0.5) * unit, &sine, &cosine);
    const size_t at {4 * block + 2 * pair};
    if (at < elements)
    {
      output[at] = static_cast<float>(radius * cosine);
    }
    if (at + 1 < elements)
    {
      output[at + 1] = static_cast<float>(radius * sine);
    }
  }
}

constexpr unsigned int threads {128};

} // namespace

extern "C"
{

int claw_philox_bits(
  claw_context* context,
  const uint64_t seed,
  const uint64_t sequence,
  const size_t blocks,
  uint32_t* output)
{
  return guarded(
    context,
    [&]
    {
      philox_bits<<<blocks_for(blocks, threads), threads, 0, context->compute>>>(
        seed, sequence, blocks, output);
      check_launch("philox_bits");
    });
}

int claw_philox_normal(
  claw_context* context,
  const uint64_t seed,
  const uint64_t sequence,
  const size_t elements,
  float* output)
{
  return guarded(
    context,
    [&]
    {
      philox_normal
        <<<blocks_for((elements + 3) / 4, threads), threads, 0, context->compute>>>(
          seed, sequence, elements, output);
      check_launch("philox_normal");
    });
}

} // extern "C"

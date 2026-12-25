//------------------------------------------------------------------------------
/// Attention whose score matrix never leaves a thread block, after FlashAttention
/// (Dao et al. 2022) and FlashAttention-2 (Dao 2023).
///
/// One thread block computes one head for a tile of 64 queries and runs through
/// the keys in tiles of 64. With f = 1 / sqrt(d) it keeps for each query the
/// running maximum m, the running sum l and the running row O of the output. For
/// the next tile of keys, with scores S and values V,
///
///   m' = max(m, f max_k S_k),   a = exp(m - m'),   P_k = round(exp(f S_k - m')),
///   l' = a l + sum_k P_k,       O' = a O + sum_k P_k V_k.
///
/// After the last tile O / l is the attention output. Here round is rounding to
/// BF16, in which the tensor cores take P. Because l sums the rounded weights, the
/// output is a convex combination of the values up to FP32 rounding.
///
/// Within the block, each of the four warps owns 16 queries. The matrix products
/// are sums of 16 x 8 products over an inner dimension of 16, the instruction
/// mma.m16n8k16. Lane 4 g + t (g < 8, t < 4) holds of the three matrices
///
///   A (16 x 16): (g, 2t), (g, 2t+1); (g+8, 2t), (g+8, 2t+1); the same + 8 columns
///   B (16 x 8):  (2t, g), (2t+1, g); (2t+8, g), (2t+9, g)
///   C (16 x 8):  (g, 2t), (g, 2t+1); (g+8, 2t), (g+8, 2t+1)
///
/// (PTX ISA, "Matrix Fragments for mma.m16n8k16 with floating point type"). Two
/// elements of A or B that are adjacent in the inner dimension share a register.
///  - S = Q K^T: the inner dimension is the head width, so pairs are adjacent in the
///    rows of Q and K.
///  - O = P V: the inner dimension is the key index. The registers of S, once
///    exponentiated and rounded in pairs, are already the A fragment of P. Pairs of
///    V come from two consecutive rows, which are interleaved when V is loaded.
//------------------------------------------------------------------------------
#include "Runtime/Element.cuh"

using namespace Claw::Runtime;

namespace
{

constexpr int head_width {128};
constexpr int query_tile {64};
constexpr int key_tile {64};
constexpr int warps {query_tile / 16};
constexpr int threads {warps * 32};
/// Steps of the products: head width and keys by 16 (inner) or by 8 (columns).
constexpr int width_by_16 {head_width / 16};
constexpr int width_by_8 {head_width / 8};
constexpr int keys_by_16 {key_tile / 16};
constexpr int keys_by_8 {key_tile / 8};
/// Row lengths of the tiles in 32-bit words. The padding of one 16-byte group for
/// keys and two for values sends the 32 lanes of a warp to 32 different banks of
/// shared memory: lane 4 g + t reads word g * 68 + t of K and t * 136 + g of V.
constexpr int key_stride {head_width / 2 + 4};
constexpr int value_stride {head_width + 8};

struct Problem
{
  size_t queries;
  size_t keys;
  size_t heads;
  size_t key_heads;
  /// Query q sees the keys k < first_visible + q; negative: all keys.
  long first_visible;
};

/// c += a b
__device__ __forceinline__ void multiply_add(
  float (&c)[4], const uint32_t (&a)[4], const uint32_t (&b)[2])
{
  asm volatile(
    "mma.sync.aligned.m16n8k16.row.col.f32.bf16.bf16.f32 "
    "{%0,%1,%2,%3}, {%4,%5,%6,%7}, {%8,%9}, {%0,%1,%2,%3};\n"
    : "+f"(c[0]), "+f"(c[1]), "+f"(c[2]), "+f"(c[3])
    : "r"(a[0]), "r"(a[1]), "r"(a[2]), "r"(a[3]), "r"(b[0]), "r"(b[1]));
}

/// Round to BF16 and pack; returns the pair and adds its values to the sum.
__device__ __forceinline__ uint32_t round_pair(
  const float low, const float high, float& sum)
{
  const Bfloat16 a {__float2bfloat16_rn(low)};
  const Bfloat16 b {__float2bfloat16_rn(high)};
  sum += __bfloat162float(a) + __bfloat162float(b);
  return static_cast<uint32_t>(__bfloat16_as_ushort(a)) |
    static_cast<uint32_t>(__bfloat16_as_ushort(b)) << 16;
}

/// Reduction over the four lanes that share a row of a C fragment.
template <typename Combine>
__device__ __forceinline__ float over_row(float value, const Combine& combine)
{
  value = combine(value, __shfl_xor_sync(0xffffffffu, value, 1));
  return combine(value, __shfl_xor_sync(0xffffffffu, value, 2));
}

/// Copy K, and V with pairs of rows interleaved, for the keys
/// first <= k < first + 64 to shared memory; zero beyond the last key.
__device__ __forceinline__ void load_tiles(
  const uint16_t* __restrict__ key,
  const uint16_t* __restrict__ value,
  const size_t first,
  const size_t keys,
  const size_t row_elements,
  uint32_t (&key_tile_words)[key_tile][key_stride],
  uint32_t (&value_tile_words)[key_tile / 2][value_stride])
{
  constexpr int groups {head_width / 8};
  const int group {static_cast<int>(threadIdx.x) % groups};
  const int start {static_cast<int>(threadIdx.x) / groups};
  const auto read = [&](const uint16_t* array, const int row) -> uint4
    {
      const size_t k {first + row};
      return k < keys ?
        reinterpret_cast<const uint4*>(array + k * row_elements)[group] :
        make_uint4(0, 0, 0, 0);
    };
  for (int row {start}; row < key_tile; row += threads / groups)
  {
    *reinterpret_cast<uint4*>(&key_tile_words[row][4 * group]) = read(key, row);
  }
  for (int pair {start}; pair < key_tile / 2; pair += threads / groups)
  {
    const uint4 even {read(value, 2 * pair)};
    const uint4 odd {read(value, 2 * pair + 1)};
    const auto low = [](const uint32_t a, const uint32_t b)
      { return (a & 0xffffu) | (b << 16); };
    const auto high = [](const uint32_t a, const uint32_t b)
      { return (a >> 16) | (b & 0xffff0000u); };
    auto* destination =
      reinterpret_cast<uint4*>(&value_tile_words[pair][8 * group]);
    destination[0] = make_uint4(
      low(even.x, odd.x), high(even.x, odd.x),
      low(even.y, odd.y), high(even.y, odd.y));
    destination[1] = make_uint4(
      low(even.z, odd.z), high(even.z, odd.z),
      low(even.w, odd.w), high(even.w, odd.w));
  }
}

/// Block index = head * (tiles of queries) + tile, so that blocks which run at the
/// same time mostly read the keys and values of the same head.
__global__ void __launch_bounds__(threads) fused_attention(
  const Problem problem,
  const uint16_t* __restrict__ query,
  const uint16_t* __restrict__ key,
  const uint16_t* __restrict__ value,
  float* __restrict__ output)
{
  __shared__ __align__(16) uint32_t key_words[key_tile][key_stride];
  __shared__ __align__(16) uint32_t value_words[key_tile / 2][value_stride];

  const size_t tiles {(problem.queries + query_tile - 1) / query_tile};
  const size_t head {blockIdx.x / tiles};
  const size_t first_query {blockIdx.x % tiles * query_tile};
  const int lane {static_cast<int>(threadIdx.x) % 32};
  const int warp {static_cast<int>(threadIdx.x) / 32};
  const int g {lane / 4};
  const int t {lane % 4};
  const size_t query_row {problem.heads * head_width};
  const size_t key_row {problem.key_heads * head_width};
  query += head * head_width;
  output += head * head_width;
  key += head / (problem.heads / problem.key_heads) * head_width;
  value += head / (problem.heads / problem.key_heads) * head_width;

  // The two queries of which this lane holds a part.
  const size_t rows[2] {
    first_query + 16 * warp + g, first_query + 16 * warp + g + 8};
  uint32_t q[width_by_16][4];
  for (int i {0}; i < 2; ++i)
  {
    const bool present {rows[i] < problem.queries};
    const auto* words =
      reinterpret_cast<const uint32_t*>(query + rows[i] * query_row);
    for (int c {0}; c < width_by_16; ++c)
    {
      q[c][i] = present ? words[8 * c + t] : 0u;
      q[c][i + 2] = present ? words[8 * c + t + 4] : 0u;
    }
  }

  // Keys seen by the last query of the tile, and by the two queries of this lane.
  const auto visible = [&](const size_t row) -> size_t
    {
      return problem.first_visible < 0 ? problem.keys :
        min(problem.keys, static_cast<size_t>(problem.first_visible) + row);
    };
  const size_t last_key {visible(first_query + query_tile - 1)};
  const size_t limits[2] {visible(rows[0]), visible(rows[1])};

  constexpr float factor {0.08838834764831845f}; // 1 / sqrt(128)
  float maximum[2] {-INFINITY, -INFINITY};
  float sum[2] {0.0f, 0.0f};
  float o[width_by_8][4] {};

  for (size_t first {0}; first < last_key; first += key_tile)
  {
    load_tiles(
      key, value, first, problem.keys, key_row, key_words, value_words);
    __syncthreads();

    float s[keys_by_8][4] {};
#pragma unroll
    for (int n {0}; n < keys_by_8; ++n)
    {
#pragma unroll
      for (int c {0}; c < width_by_16; ++c)
      {
        const uint32_t* words {&key_words[8 * n + g][8 * c + t]};
        const uint32_t k[2] {words[0], words[4]};
        multiply_add(s[n], q[c], k);
      }
    }

    float tile_maximum[2] {-INFINITY, -INFINITY};
#pragma unroll
    for (int n {0}; n < keys_by_8; ++n)
    {
#pragma unroll
      for (int i {0}; i < 4; ++i)
      {
        const bool seen {first + 8 * n + 2 * t + i % 2 < limits[i / 2]};
        s[n][i] = seen ? s[n][i] * factor : -INFINITY;
        tile_maximum[i / 2] = fmaxf(tile_maximum[i / 2], s[n][i]);
      }
    }
    float decay[2];
#pragma unroll
    for (int i {0}; i < 2; ++i)
    {
      const float updated {
        fmaxf(
          maximum[i],
          over_row(
            tile_maximum[i],
            [](const float a, const float b) { return fmaxf(a, b); }))};
      decay[i] = expf(maximum[i] - updated);
      maximum[i] = updated;
    }

    uint32_t p[keys_by_16][4];
    float tile_sum[2] {0.0f, 0.0f};
#pragma unroll
    for (int n {0}; n < keys_by_8; ++n)
    {
#pragma unroll
      for (int i {0}; i < 2; ++i)
      {
        p[n / 2][2 * (n % 2) + i] = round_pair(
          expf(s[n][2 * i] - maximum[i]),
          expf(s[n][2 * i + 1] - maximum[i]),
          tile_sum[i]);
      }
    }
#pragma unroll
    for (int i {0}; i < 2; ++i)
    {
      sum[i] = sum[i] * decay[i] +
        over_row(
          tile_sum[i], [](const float a, const float b) { return a + b; });
    }

#pragma unroll
    for (int n {0}; n < width_by_8; ++n)
    {
#pragma unroll
      for (int i {0}; i < 4; ++i)
      {
        o[n][i] *= decay[i / 2];
      }
#pragma unroll
      for (int k {0}; k < keys_by_16; ++k)
      {
        const uint32_t v[2] {
          value_words[8 * k + t][8 * n + g],
          value_words[8 * k + t + 4][8 * n + g]};
        multiply_add(o[n], p[k], v);
      }
    }
    __syncthreads();
  }

  for (int i {0}; i < 2; ++i)
  {
    if (rows[i] >= problem.queries)
    {
      continue;
    }
    const float inverse {1.0f / sum[i]};
    auto* row = reinterpret_cast<float2*>(output + rows[i] * query_row);
    for (int n {0}; n < width_by_8; ++n)
    {
      row[4 * n + t] =
        make_float2(o[n][2 * i] * inverse, o[n][2 * i + 1] * inverse);
    }
  }
}

} // namespace

extern "C" int claw_attention_fused(
  claw_context* context,
  const size_t queries,
  const size_t keys,
  const size_t heads,
  const size_t key_heads,
  const size_t width,
  const long causal_offset,
  const uint16_t* query,
  const uint16_t* key,
  const uint16_t* value,
  float* output)
{
  return guarded(
    context,
    [&]
    {
      require(
        queries > 0 && keys > 0 && heads > 0 && key_heads > 0,
        "empty attention problem");
      require(heads % key_heads == 0, "heads must be a multiple of key heads");
      require(width == head_width, "fused attention needs head width 128");
      for (const void* array :
           {static_cast<const void*>(query), static_cast<const void*>(key),
            static_cast<const void*>(value),
            static_cast<const void*>(output)})
      {
        require(
          reinterpret_cast<uintptr_t>(array) % sizeof(uint4) == 0,
          "fused attention needs arrays aligned to 16 bytes");
      }
      const Problem problem {
        queries, keys, heads, key_heads,
        causal_offset < 0 ? -1L : causal_offset + 1L};
      fused_attention
        <<<blocks_for(heads * blocks_for(queries, query_tile), 1), threads, 0,
           context->compute>>>(problem, query, key, value, output);
      check_launch("fused_attention");
    });
}

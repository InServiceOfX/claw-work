#ifndef CLAW_CUDA_H
#define CLAW_CUDA_H

// C interface of the common CUDA C++ modules.
//
// Conventions
//  - Every function returns 0 on success. On failure it returns 1 and
//    claw_last_error() describes the cause (per calling thread).
//  - Arrays are dense and row-major, slowest axis first. "[n, d]" means n rows
//    of d consecutive values. A linear map R^in -> R^out is stored as [out, in].
//  - bf16 arrays are passed as uint16_t bit patterns.
//  - All pointers named without "host" are device pointers.
//  - Kernels are enqueued on the compute stream of the context and return before
//    they finish. claw_synchronize or a copy to the host waits for them.

#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

typedef struct claw_context claw_context;
typedef struct claw_event claw_event;

enum claw_stream { CLAW_STREAM_COMPUTE = 0, CLAW_STREAM_TRANSFER = 1 };
enum claw_element { CLAW_FLOAT32 = 0, CLAW_BFLOAT16 = 1 };
// Storage types carry the identifiers used by ggml.
enum claw_storage
{
  CLAW_STORAGE_F32 = 0, CLAW_STORAGE_F16 = 1, CLAW_STORAGE_Q4_0 = 2, CLAW_STORAGE_Q8_0 = 8,
  CLAW_STORAGE_Q4_K = 12, CLAW_STORAGE_Q5_K = 13, CLAW_STORAGE_Q6_K = 14, CLAW_STORAGE_BF16 = 30
};
enum claw_function { CLAW_IDENTITY = 0, CLAW_SILU = 1, CLAW_GELU_TANH = 2, CLAW_TANH = 3 };
enum claw_rotary_layout { CLAW_ROTARY_ADJACENT = 0, CLAW_ROTARY_HALVES = 1 };

// ---- Runtime -----------------------------------------------------------------
const char* claw_last_error(void);
int claw_device_count(int* count);
int claw_device_describe(int device, char* name, size_t name_capacity, size_t* total_bytes,
                         int* compute_capability);
int claw_context_create(int device, claw_context** context);
void claw_context_destroy(claw_context* context);
int claw_memory_information(claw_context* context, size_t* free_bytes, size_t* total_bytes);
// Temperature of the GPU in degrees Celsius.
int claw_temperature(claw_context* context, int* celsius);
int claw_device_allocate(claw_context* context, size_t bytes, void** pointer);
int claw_device_free(claw_context* context, void* pointer);
// Page-locked host memory, which the GPU can read without a staging copy.
int claw_host_allocate(claw_context* context, size_t bytes, void** host_pointer);
int claw_host_free(claw_context* context, void* host_pointer);
int claw_copy_to_device(claw_context* context, int stream, void* destination,
                        const void* host_source, size_t bytes);
int claw_copy_to_host(claw_context* context, void* host_destination, const void* source,
                      size_t bytes);
int claw_copy_on_device(claw_context* context, void* destination, const void* source,
                        size_t bytes);
int claw_synchronize(claw_context* context, int stream);
int claw_event_create(claw_context* context, claw_event** event);
void claw_event_destroy(claw_event* event);
int claw_event_record(claw_context* context, int stream, claw_event* event);
int claw_event_wait(claw_context* context, int stream, claw_event* event);
int claw_event_synchronize(claw_context* context, claw_event* event);

// ---- Quantization ------------------------------------------------------------
// Expand ggml storage blocks. Every multiplication and subtraction is rounded to
// nearest in FP32 as in ggml; a BF16 output is that value rounded once more.
int claw_dequantize(claw_context* context, int storage, const void* source, int element,
                    void* destination, size_t elements);

// ---- LinearAlgebra -----------------------------------------------------------
// y[r, i] = beta * y[r, i] + alpha * sum_j weight[i, j] x[r, j]
// x: [rows, input_width], weight: [output_width, input_width], y: [rows, output_width].
// BF16 factors with FP32 accumulation and output, or FP32 throughout.
int claw_linear(claw_context* context, int element, size_t rows, size_t input_width,
                size_t output_width, const void* weight, const void* x, float alpha, float beta,
                float* y);

// ---- Normalization -----------------------------------------------------------
// y[r, c] = x[r, c] / sqrt(mean_c x[r, c]^2 + epsilon) * (scale[c] + scale_offset)
int claw_rms_normalize(claw_context* context, size_t rows, size_t width, const float* x,
                       const float* scale, float scale_offset, float epsilon, int element,
                       void* y);
// y[r, c] = (x[r, c] - mean) / sqrt(variance + epsilon) * (1 + scale[c])
int claw_layer_normalize(claw_context* context, size_t rows, size_t width, const float* x,
                         const float* scale, float epsilon, int element, void* y);

// ---- Rotary ------------------------------------------------------------------
// Rotate the pair k of every head of row r by the angle whose cosine and sine are
// cosine[r, k], sine[r, k], for k < head_width / 2. Pair k is (2k, 2k+1) in the
// adjacent layout and (k, k + head_width/2) in the halves layout.
int claw_rotate(claw_context* context, size_t rows, size_t heads, size_t head_width, int layout,
                const float* x, const float* cosine, const float* sine, int element, void* y);

// ---- Attention ---------------------------------------------------------------
// output[q, h, :] = sum_k softmax_k(<query[q,h], key[k,g]> / sqrt(head_width)) value[k, g, :]
// with g = h / (heads / key_heads). Queries are [queries, heads * head_width], keys and
// values [keys, key_heads * head_width]. If causal_offset >= 0, query q sees only
// the keys k <= q + causal_offset; -1 means that it sees all of them.
//
// Materialized form: scores for a strip of queries are written to the workspace.
int claw_attention_workspace(int element, size_t heads, size_t query_strip, size_t keys,
                             size_t* bytes);
int claw_attention_materialized(claw_context* context, int element, size_t queries, size_t keys,
                                size_t heads, size_t key_heads, size_t head_width,
                                long causal_offset, const void* query, const void* key,
                                const void* value, float* output, size_t query_strip,
                                void* workspace, size_t workspace_bytes);
// Fused form: BF16 inputs, head_width 128, no workspace; the scores never leave the
// shared memory of a thread block.
int claw_attention_fused(claw_context* context, size_t queries, size_t keys, size_t heads,
                         size_t key_heads, size_t head_width, long causal_offset,
                         const uint16_t* query, const uint16_t* key, const uint16_t* value,
                         float* output);

// ---- Activation --------------------------------------------------------------
// y[i] = function(x[i]); x and y may be the same FP32 array.
int claw_apply(claw_context* context, int function, size_t elements, const float* x, int element,
               void* y);
// y[i] = silu(gate[i]) * x[i]
int claw_gated_silu(claw_context* context, size_t elements, const float* gate, const float* x,
                    int element, void* y);
// y[r, c] += scale[c] * x[r, c]; a null scale means 1.
int claw_scaled_add(claw_context* context, size_t rows, size_t width, const float* scale,
                    const float* x, float* y);
// y[r, c] = x[r, c] * scale[c] + shift[c]
int claw_affine(claw_context* context, size_t rows, size_t width, const float* scale,
                const float* shift, const float* x, float* y);

// ---- Convolution -------------------------------------------------------------
// Two-dimensional convolution with odd square kernel, stride 1 and zero padding
// that keeps the size. x: [height, width, input_channels] or, when upsample = 2,
// the array whose nearest-neighbor enlargement by 2 is convolved. weight:
// [output_channels, kernel, kernel, input_channels]. y: [height * upsample,
// width * upsample, output_channels]. Computed exactly in strips of pixels whose
// neighborhoods fit in the workspace.
int claw_convolve(claw_context* context, size_t height, size_t width, size_t input_channels,
                  size_t output_channels, size_t kernel, size_t upsample, const float* weight,
                  const float* bias, const float* x, float* y, float* workspace,
                  size_t workspace_elements);
// y[2h + r, 2w + s, c] += x[h, w, floor((4 F c + 4 (F - 1) + 2r + s) / repeats)],
// F = time_factor, repeats = 4 F output_channels / input_channels.
int claw_duplicate_upsample_add(claw_context* context, size_t height, size_t width,
                                size_t input_channels, size_t output_channels, size_t time_factor,
                                const float* x, float* y);

// ---- RandomNumbers -----------------------------------------------------------
// Philox4x32-10 (Salmon, Moraes, Dror, Shaw 2011). Block b uses the counter
// (b mod 2^32, b / 2^32, sequence mod 2^32, sequence / 2^32) and the key (seed mod
// 2^32, seed / 2^32).
int claw_philox_bits(claw_context* context, uint64_t seed, uint64_t sequence, size_t blocks,
                     uint32_t* output);
// Standard normal values from those blocks by the Box-Muller map in FP64.
int claw_philox_normal(claw_context* context, uint64_t seed, uint64_t sequence, size_t elements,
                       float* output);

// ---- Sampling ----------------------------------------------------------------
// x += step * (without + guidance * (with - without)); a null "without" means x += step * with.
int claw_euler_step(claw_context* context, size_t elements, float step, float guidance,
                    const float* with_prompt, const float* without_prompt, float* x);

#ifdef __cplusplus
}
#endif
#endif

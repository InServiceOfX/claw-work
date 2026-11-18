// CUDA C++ kernels for weight-space experiments: dequantization of GGUF
// storage blocks, column inner products, column projections and masked token
// sums of activations. C ABI, called from Rust (feature "cuda") and from the
// C++ activation-capture tool.
//
// Every routine returns 0 on success and a nonzero code on failure; the
// message for the last failure on the calling thread is wsp_cuda_last_error().
//
// Arithmetic uses explicit round-to-nearest intrinsics (no fused
// multiply-add contraction), so each result is bitwise reproducible by the
// sequential CPU reference implementations in src/quant.rs and
// src/projection.rs.
#pragma once

#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

// GGML storage type identifiers accepted by wsp_dequantize.
enum wsp_ggml_type {
    WSP_GGML_F32 = 0,
    WSP_GGML_F16 = 1,
    WSP_GGML_Q8_0 = 8,
    WSP_GGML_Q5_K = 13,
    WSP_GGML_Q6_K = 14,
    WSP_GGML_BF16 = 30,
};

const char * wsp_cuda_last_error(void);

// Number of visible CUDA devices, or a negative value on failure.
int wsp_cuda_device_count(void);

// Dequantize `elements` values stored as GGML type `type` in `source`
// (`source_bytes` long, host memory) into `destination` (host, FP32).
int wsp_dequantize(int type, const uint8_t * source, size_t source_bytes,
                   float * destination, size_t elements);

// W is output-major: element (r, c) at w[r * columns + c] (GGUF ne0 = columns
// = input features). unit[r] is a unit output-space direction in FP64.
// dots[c] = sum_r unit[r] * w[r, c], accumulated sequentially in r in FP64.
int wsp_column_dots(const float * w, size_t rows, size_t columns,
                    const double * unit, double * dots);

// For each selected column c: w[r, c] <- fp32(w[r, c] - alpha * unit[r] * dot_c),
// dot_c as in wsp_column_dots. Unselected columns are not written. In place,
// host memory. Selected indices must be distinct and < columns.
int wsp_project_columns(float * w, size_t rows, size_t columns,
                        const double * unit, const uint32_t * selected,
                        size_t selected_count, double alpha);

// Activation statistics for the capture tool. device_x is a device pointer to
// FP32 values laid out token-major: element (t, j) at device_x[t * token_stride + j],
// 0 <= j < width. Adds sum_{t in [first, first + count)} x[t, j] (FP64,
// sequential in t) to host_sums[j].
int wsp_masked_token_sum(const float * device_x, size_t width, size_t token_stride,
                         size_t first, size_t count, double * host_sums);

#ifdef __cplusplus
}
#endif

// Dequantization of GGUF storage blocks, following ggml's reference
// dequantize_row_* routines (ggml/src/ggml-quants.c at llama.cpp c060ca974)
// operation by operation, with round-to-nearest intrinsics so that no
// multiply-add is contracted.

#include "Common.cuh"
#include "wsp_cuda.h"

#include <cuda_fp16.h>

#include <mutex>
#include <string>

namespace wsp {

namespace {
thread_local std::string last_error;
}

void set_error(const std::string & message) { last_error = message; }

namespace {

constexpr size_t super_block = 256;
constexpr size_t q5_k_bytes = 176;  // d, dmin (2 x fp16), scales[12], qh[32], qs[128]
constexpr size_t q6_k_bytes = 210;  // ql[128], qh[64], scales[16] (int8), d (fp16)
constexpr size_t q8_0_bytes = 34;   // d (fp16), qs[32] (int8)

__device__ float half_at(const uint8_t * p) {
    const unsigned short bits = static_cast<unsigned short>(p[0] | (p[1] << 8));
    return __half2float(__ushort_as_half(bits));
}

// ggml get_scale_min_k4.
__device__ void scale_min_k4(int j, const uint8_t * q, int * scale, int * minimum) {
    if (j < 4) {
        *scale = q[j] & 63;
        *minimum = q[j + 4] & 63;
    } else {
        *scale = (q[j + 4] & 0xF) | ((q[j - 4] >> 6) << 4);
        *minimum = (q[j + 4] >> 4) | ((q[j - 0] >> 6) << 4);
    }
}

// One thread per output element; element e of block b.
__global__ void dequantize_q5_k(const uint8_t * source, float * destination, size_t blocks) {
    const size_t index = static_cast<size_t>(blockIdx.x) * blockDim.x + threadIdx.x;
    if (index >= blocks * super_block) {
        return;
    }
    const uint8_t * block = source + (index / super_block) * q5_k_bytes;
    const int e = static_cast<int>(index % super_block);
    const float d = half_at(block);
    const float dmin = half_at(block + 2);
    const uint8_t * scales = block + 4;
    const uint8_t * qh = block + 16;
    const uint8_t * qs = block + 48;
    const int j = e / 64;           // 64-element group
    const int high = (e % 64) / 32;  // low or high nibble
    const int l = e % 32;
    int scale = 0;
    int minimum = 0;
    scale_min_k4(2 * j + high, scales, &scale, &minimum);
    const float d1 = __fmul_rn(d, static_cast<float>(scale));
    const float m1 = __fmul_rn(dmin, static_cast<float>(minimum));
    const uint8_t packed = qs[32 * j + l];
    const int low_bits = high == 0 ? (packed & 0xF) : (packed >> 4);
    const int high_bit = (qh[l] & (1 << (2 * j + high))) ? 16 : 0;
    destination[index] = __fsub_rn(__fmul_rn(d1, static_cast<float>(low_bits + high_bit)), m1);
}

__global__ void dequantize_q6_k(const uint8_t * source, float * destination, size_t blocks) {
    const size_t index = static_cast<size_t>(blockIdx.x) * blockDim.x + threadIdx.x;
    if (index >= blocks * super_block) {
        return;
    }
    const uint8_t * block = source + (index / super_block) * q6_k_bytes;
    const int e = static_cast<int>(index % super_block);
    const int n = e / 128;
    const int quarter = (e % 128) / 32;
    const int l = e % 32;
    const uint8_t * ql = block + 64 * n;
    const uint8_t * qh = block + 128 + 32 * n;
    const int8_t * scales = reinterpret_cast<const int8_t *>(block + 192) + 8 * n;
    const float d = half_at(block + 208);
    const int is = l / 16;
    int value = 0;
    int scale = 0;
    switch (quarter) {
        case 0:
            value = (ql[l] & 0xF) | (((qh[l] >> 0) & 3) << 4);
            scale = scales[is + 0];
            break;
        case 1:
            value = (ql[l + 32] & 0xF) | (((qh[l] >> 2) & 3) << 4);
            scale = scales[is + 2];
            break;
        case 2:
            value = (ql[l] >> 4) | (((qh[l] >> 4) & 3) << 4);
            scale = scales[is + 4];
            break;
        default:
            value = (ql[l + 32] >> 4) | (((qh[l] >> 6) & 3) << 4);
            scale = scales[is + 6];
            break;
    }
    const int8_t q = static_cast<int8_t>(value - 32);
    destination[index] = __fmul_rn(__fmul_rn(d, static_cast<float>(scale)), static_cast<float>(q));
}

__global__ void dequantize_q8_0(const uint8_t * source, float * destination, size_t blocks) {
    const size_t index = static_cast<size_t>(blockIdx.x) * blockDim.x + threadIdx.x;
    if (index >= blocks * 32) {
        return;
    }
    const uint8_t * block = source + (index / 32) * q8_0_bytes;
    const float d = half_at(block);
    const int8_t q = static_cast<int8_t>(block[2 + index % 32]);
    destination[index] = __fmul_rn(static_cast<float>(q), d);
}

__global__ void widen_f16(const uint8_t * source, float * destination, size_t elements) {
    const size_t index = static_cast<size_t>(blockIdx.x) * blockDim.x + threadIdx.x;
    if (index < elements) {
        destination[index] = half_at(source + 2 * index);
    }
}

__global__ void widen_bf16(const uint8_t * source, float * destination, size_t elements) {
    const size_t index = static_cast<size_t>(blockIdx.x) * blockDim.x + threadIdx.x;
    if (index < elements) {
        const unsigned int bits = static_cast<unsigned int>(source[2 * index] | (source[2 * index + 1] << 8)) << 16;
        destination[index] = __uint_as_float(bits);
    }
}

__global__ void copy_f32(const uint8_t * source, float * destination, size_t elements) {
    const size_t index = static_cast<size_t>(blockIdx.x) * blockDim.x + threadIdx.x;
    if (index < elements) {
        destination[index] = __uint_as_float(static_cast<unsigned int>(source[4 * index]) |
                                             (static_cast<unsigned int>(source[4 * index + 1]) << 8) |
                                             (static_cast<unsigned int>(source[4 * index + 2]) << 16) |
                                             (static_cast<unsigned int>(source[4 * index + 3]) << 24));
    }
}

}  // namespace
}  // namespace wsp

extern "C" const char * wsp_cuda_last_error(void) { return wsp::last_error.c_str(); }

extern "C" int wsp_cuda_device_count(void) {
    int count = 0;
    if (wsp::check(cudaGetDeviceCount(&count), "cudaGetDeviceCount") != 0) {
        return -1;
    }
    return count;
}

extern "C" int wsp_dequantize(int type, const uint8_t * source, size_t source_bytes, float * destination,
                              size_t elements) {
    using namespace wsp;
    if (source == nullptr || destination == nullptr || elements == 0) {
        set_error("wsp_dequantize: null pointer or zero elements");
        return 1;
    }
    size_t required = 0;
    switch (type) {
        case WSP_GGML_F32: required = 4 * elements; break;
        case WSP_GGML_F16:
        case WSP_GGML_BF16: required = 2 * elements; break;
        case WSP_GGML_Q8_0:
            if (elements % 32 != 0) { set_error("Q8_0: elements not a multiple of 32"); return 1; }
            required = elements / 32 * q8_0_bytes;
            break;
        case WSP_GGML_Q5_K:
        case WSP_GGML_Q6_K:
            if (elements % super_block != 0) { set_error("K-quant: elements not a multiple of 256"); return 1; }
            required = elements / super_block * (type == WSP_GGML_Q5_K ? q5_k_bytes : q6_k_bytes);
            break;
        default: set_error("wsp_dequantize: unsupported GGML type " + std::to_string(type)); return 1;
    }
    if (source_bytes != required) {
        set_error("wsp_dequantize: source holds " + std::to_string(source_bytes) + " bytes, type requires " +
                  std::to_string(required));
        return 1;
    }
    DeviceBuffer<uint8_t> device_source;
    DeviceBuffer<float> device_destination;
    int status = device_source.allocate(source_bytes, "cudaMalloc source");
    if (status == 0) status = device_destination.allocate(elements, "cudaMalloc destination");
    if (status == 0) status = check(cudaMemcpy(device_source.get(), source, source_bytes, cudaMemcpyHostToDevice), "copy source");
    if (status != 0) return status;
    constexpr unsigned int threads = 256;
    const unsigned int grid = blocks_for(elements, threads);
    switch (type) {
        case WSP_GGML_F32: copy_f32<<<grid, threads>>>(device_source.get(), device_destination.get(), elements); break;
        case WSP_GGML_F16: widen_f16<<<grid, threads>>>(device_source.get(), device_destination.get(), elements); break;
        case WSP_GGML_BF16: widen_bf16<<<grid, threads>>>(device_source.get(), device_destination.get(), elements); break;
        case WSP_GGML_Q8_0: dequantize_q8_0<<<grid, threads>>>(device_source.get(), device_destination.get(), elements / 32); break;
        case WSP_GGML_Q5_K: dequantize_q5_k<<<grid, threads>>>(device_source.get(), device_destination.get(), elements / super_block); break;
        default: dequantize_q6_k<<<grid, threads>>>(device_source.get(), device_destination.get(), elements / super_block); break;
    }
    status = check(cudaGetLastError(), "dequantize launch");
    if (status == 0) status = check(cudaMemcpy(destination, device_destination.get(), elements * sizeof(float), cudaMemcpyDeviceToHost), "copy destination");
    return status;
}

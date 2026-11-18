// Column inner products and column projections of an output-major matrix,
// and masked token sums for activation capture. One thread per column (or
// feature); each thread accumulates sequentially in FP64 with round-to-nearest
// intrinsics, matching the CPU reference loop exactly.

#include "Common.cuh"
#include "wsp_cuda.h"

#include <string>
#include <vector>

namespace wsp {
namespace {

__global__ void column_dots_kernel(const float * w, size_t rows, size_t columns, const double * unit, double * dots) {
    const size_t c = static_cast<size_t>(blockIdx.x) * blockDim.x + threadIdx.x;
    if (c >= columns) {
        return;
    }
    double dot = 0.0;
    for (size_t r = 0; r < rows; ++r) {
        dot = __dadd_rn(dot, __dmul_rn(unit[r], static_cast<double>(w[r * columns + c])));
    }
    dots[c] = dot;
}

__global__ void project_kernel(float * w, size_t rows, size_t columns, const double * unit, const uint32_t * selected,
                               size_t selected_count, double alpha) {
    const size_t k = static_cast<size_t>(blockIdx.x) * blockDim.x + threadIdx.x;
    if (k >= selected_count) {
        return;
    }
    const size_t c = selected[k];
    double dot = 0.0;
    for (size_t r = 0; r < rows; ++r) {
        dot = __dadd_rn(dot, __dmul_rn(unit[r], static_cast<double>(w[r * columns + c])));
    }
    for (size_t r = 0; r < rows; ++r) {
        const double original = static_cast<double>(w[r * columns + c]);
        w[r * columns + c] = __double2float_rn(__dsub_rn(original, __dmul_rn(__dmul_rn(alpha, unit[r]), dot)));
    }
}

__global__ void token_sum_kernel(const float * x, size_t width, size_t stride, size_t first, size_t count, double * sums) {
    const size_t j = static_cast<size_t>(blockIdx.x) * blockDim.x + threadIdx.x;
    if (j >= width) {
        return;
    }
    double sum = 0.0;
    for (size_t t = first; t < first + count; ++t) {
        sum = __dadd_rn(sum, static_cast<double>(x[t * stride + j]));
    }
    sums[j] = sum;
}

int validate_matrix(const float * w, size_t rows, size_t columns, const double * unit) {
    if (w == nullptr || unit == nullptr || rows == 0 || columns == 0 || rows > SIZE_MAX / columns) {
        set_error("invalid matrix or direction");
        return 1;
    }
    return 0;
}

}  // namespace
}  // namespace wsp

extern "C" int wsp_column_dots(const float * w, size_t rows, size_t columns, const double * unit, double * dots) {
    using namespace wsp;
    if (validate_matrix(w, rows, columns, unit) != 0 || dots == nullptr) {
        set_error("wsp_column_dots: invalid arguments");
        return 1;
    }
    DeviceBuffer<float> device_w;
    DeviceBuffer<double> device_unit;
    DeviceBuffer<double> device_dots;
    int status = device_w.allocate(rows * columns, "cudaMalloc w");
    if (status == 0) status = device_unit.allocate(rows, "cudaMalloc unit");
    if (status == 0) status = device_dots.allocate(columns, "cudaMalloc dots");
    if (status == 0) status = check(cudaMemcpy(device_w.get(), w, rows * columns * sizeof(float), cudaMemcpyHostToDevice), "copy w");
    if (status == 0) status = check(cudaMemcpy(device_unit.get(), unit, rows * sizeof(double), cudaMemcpyHostToDevice), "copy unit");
    if (status != 0) return status;
    constexpr unsigned int threads = 128;
    column_dots_kernel<<<blocks_for(columns, threads), threads>>>(device_w.get(), rows, columns, device_unit.get(), device_dots.get());
    status = check(cudaGetLastError(), "column dots launch");
    if (status == 0) status = check(cudaMemcpy(dots, device_dots.get(), columns * sizeof(double), cudaMemcpyDeviceToHost), "copy dots");
    return status;
}

extern "C" int wsp_project_columns(float * w, size_t rows, size_t columns, const double * unit, const uint32_t * selected,
                                   size_t selected_count, double alpha) {
    using namespace wsp;
    if (validate_matrix(w, rows, columns, unit) != 0 || selected == nullptr || selected_count == 0) {
        set_error("wsp_project_columns: invalid arguments");
        return 1;
    }
    std::vector<bool> seen(columns, false);
    for (size_t k = 0; k < selected_count; ++k) {
        if (selected[k] >= columns || seen[selected[k]]) {
            set_error("wsp_project_columns: duplicate or out-of-range column");
            return 1;
        }
        seen[selected[k]] = true;
    }
    DeviceBuffer<float> device_w;
    DeviceBuffer<double> device_unit;
    DeviceBuffer<uint32_t> device_selected;
    int status = device_w.allocate(rows * columns, "cudaMalloc w");
    if (status == 0) status = device_unit.allocate(rows, "cudaMalloc unit");
    if (status == 0) status = device_selected.allocate(selected_count, "cudaMalloc selected");
    if (status == 0) status = check(cudaMemcpy(device_w.get(), w, rows * columns * sizeof(float), cudaMemcpyHostToDevice), "copy w");
    if (status == 0) status = check(cudaMemcpy(device_unit.get(), unit, rows * sizeof(double), cudaMemcpyHostToDevice), "copy unit");
    if (status == 0) status = check(cudaMemcpy(device_selected.get(), selected, selected_count * sizeof(uint32_t), cudaMemcpyHostToDevice), "copy selected");
    if (status != 0) return status;
    constexpr unsigned int threads = 128;
    project_kernel<<<blocks_for(selected_count, threads), threads>>>(device_w.get(), rows, columns, device_unit.get(),
                                                                     device_selected.get(), selected_count, alpha);
    status = check(cudaGetLastError(), "projection launch");
    if (status == 0) status = check(cudaMemcpy(w, device_w.get(), rows * columns * sizeof(float), cudaMemcpyDeviceToHost), "copy w back");
    return status;
}

extern "C" int wsp_masked_token_sum(const float * device_x, size_t width, size_t token_stride, size_t first, size_t count,
                                    double * host_sums) {
    using namespace wsp;
    if (device_x == nullptr || host_sums == nullptr || width == 0 || token_stride < width) {
        set_error("wsp_masked_token_sum: invalid arguments");
        return 1;
    }
    if (count == 0) {
        return 0;
    }
    DeviceBuffer<double> device_sums;
    int status = device_sums.allocate(width, "cudaMalloc sums");
    if (status == 0) status = check(cudaDeviceSynchronize(), "synchronize before token sum");
    if (status != 0) return status;
    constexpr unsigned int threads = 256;
    token_sum_kernel<<<blocks_for(width, threads), threads>>>(device_x, width, token_stride, first, count, device_sums.get());
    status = check(cudaGetLastError(), "token sum launch");
    std::vector<double> sums(width);
    if (status == 0) status = check(cudaMemcpy(sums.data(), device_sums.get(), width * sizeof(double), cudaMemcpyDeviceToHost), "copy sums");
    if (status != 0) return status;
    for (size_t j = 0; j < width; ++j) {
        host_sums[j] += sums[j];
    }
    return 0;
}

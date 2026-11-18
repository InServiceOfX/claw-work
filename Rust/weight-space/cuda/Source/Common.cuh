#pragma once

#include <cuda_runtime.h>

#include <cstdio>
#include <string>

namespace wsp {

void set_error(const std::string & message);

// Returns 0 on success, otherwise records `what` with the CUDA message.
inline int check(cudaError_t status, const char * what) {
    if (status == cudaSuccess) {
        return 0;
    }
    set_error(std::string(what) + ": " + cudaGetErrorString(status));
    return static_cast<int>(status) == 0 ? 1 : static_cast<int>(status);
}

// Owns one device allocation; frees it on scope exit.
template <typename T>
class DeviceBuffer {
  public:
    DeviceBuffer() = default;
    DeviceBuffer(const DeviceBuffer &) = delete;
    DeviceBuffer & operator=(const DeviceBuffer &) = delete;
    ~DeviceBuffer() {
        if (pointer_ != nullptr) {
            cudaFree(pointer_);
        }
    }
    int allocate(size_t count, const char * what) {
        return check(cudaMalloc(reinterpret_cast<void **>(&pointer_), count * sizeof(T) + (count == 0 ? 1 : 0)), what);
    }
    T * get() const { return pointer_; }

  private:
    T * pointer_ = nullptr;
};

inline unsigned int blocks_for(size_t threads, unsigned int per_block) {
    return static_cast<unsigned int>((threads + per_block - 1) / per_block);
}

}  // namespace wsp

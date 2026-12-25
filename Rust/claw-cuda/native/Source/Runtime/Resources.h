#ifndef CLAW_RUNTIME_RESOURCES_H
#define CLAW_RUNTIME_RESOURCES_H

#include <cublas_v2.h>
#include <cuda_runtime.h>

#include <cstddef>
#include <stdexcept>
#include <string>

namespace Claw::Runtime
{

//------------------------------------------------------------------------------
/// Status checks. CUDA reports most kernel failures at a later call, so every
/// call is checked and every launch is followed by check_launch().
//------------------------------------------------------------------------------
inline void check(const cudaError_t status, const char* operation)
{
  if (status != cudaSuccess)
  {
    throw std::runtime_error{
      std::string{operation} + ": " + cudaGetErrorString(status)};
  }
}

inline void check(const cublasStatus_t status, const char* operation)
{
  if (status != CUBLAS_STATUS_SUCCESS)
  {
    throw std::runtime_error{
      std::string{operation} + ": " + cublasGetStatusString(status)};
  }
}

inline void check_launch(const char* kernel)
{
  check(cudaGetLastError(), kernel);
}

inline void require(const bool condition, const char* message)
{
  if (!condition)
  {
    throw std::invalid_argument{message};
  }
}

class Stream
{
  public:
    Stream() { check(cudaStreamCreate(&stream_), "cudaStreamCreate"); }
    ~Stream() { cudaStreamDestroy(stream_); }
    Stream(const Stream&) = delete;
    Stream& operator=(const Stream&) = delete;
    operator cudaStream_t() const { return stream_; }

  private:
    cudaStream_t stream_ {};
};

class Blas
{
  public:
    explicit Blas(const cudaStream_t stream)
    {
      check(cublasCreate(&handle_), "cublasCreate");
      check(cublasSetStream(handle_, stream), "cublasSetStream");
      // Keep the accumulation in FP32 when the output is FP32.
      check(
        cublasSetMathMode(
          handle_, CUBLAS_MATH_DISALLOW_REDUCED_PRECISION_REDUCTION),
        "cublasSetMathMode");
      check(
        cublasSetAtomicsMode(handle_, CUBLAS_ATOMICS_NOT_ALLOWED),
        "cublasSetAtomicsMode");
    }
    ~Blas() { cublasDestroy(handle_); }
    Blas(const Blas&) = delete;
    Blas& operator=(const Blas&) = delete;
    operator cublasHandle_t() const { return handle_; }

  private:
    cublasHandle_t handle_ {};
};

} // namespace Claw::Runtime

//------------------------------------------------------------------------------
/// One device with a stream for kernels and a stream for host-to-device copies.
//------------------------------------------------------------------------------
struct claw_context
{
  explicit claw_context(const int device_index):
    device {device_index}, compute {}, transfer {}, blas {compute}
  {}

  cudaStream_t stream(const int which) const
  {
    Claw::Runtime::require(which == 0 || which == 1, "unknown stream");
    return which == 0 ? static_cast<cudaStream_t>(compute) :
      static_cast<cudaStream_t>(transfer);
  }

  int device;
  Claw::Runtime::Stream compute;
  Claw::Runtime::Stream transfer;
  Claw::Runtime::Blas blas;
};

struct claw_event
{
  claw_event()
  {
    Claw::Runtime::check(
      cudaEventCreateWithFlags(&event, cudaEventDisableTiming),
      "cudaEventCreateWithFlags");
  }
  ~claw_event() { cudaEventDestroy(event); }
  claw_event(const claw_event&) = delete;
  claw_event& operator=(const claw_event&) = delete;

  cudaEvent_t event {};
};

namespace Claw::Runtime
{

void set_last_error(const std::string& message);

/// Run body and translate exceptions to the status of the C interface.
template <typename Body>
int guarded(Body&& body)
{
  try
  {
    body();
    return 0;
  }
  catch (const std::exception& error)
  {
    set_last_error(error.what());
  }
  catch (...)
  {
    set_last_error("unknown error");
  }
  return 1;
}

/// As guarded, with the device of the context made current.
template <typename Body>
int guarded(claw_context* context, Body&& body)
{
  return guarded(
    [&]
    {
      require(context != nullptr, "null context");
      check(cudaSetDevice(context->device), "cudaSetDevice");
      body();
    });
}

} // namespace Claw::Runtime

#endif // CLAW_RUNTIME_RESOURCES_H

//------------------------------------------------------------------------------
/// Temperature of the GPU from the driver's management library (NVML). CUDA has no
/// call for it. The library belongs to the driver and is opened at run time, so
/// that nothing else needs it.
//------------------------------------------------------------------------------
#include "Runtime/Resources.h"
#include "claw_cuda.h"

#include <dlfcn.h>
#include <nvml.h>

using namespace Claw::Runtime;

namespace
{

/// Address of an NVML function with the type that nvml.h declares for it.
template <typename Function>
Function* function(void* library, const char* name)
{
  auto* address = reinterpret_cast<Function*>(dlsym(library, name));
  require(address != nullptr, "NVML lacks a function for the temperature");
  return address;
}

class Management
{
  public:
    Management():
      library_ {dlopen("libnvidia-ml.so.1", RTLD_NOW | RTLD_LOCAL)}
    {
      require(library_ != nullptr, "libnvidia-ml.so.1 cannot be opened");
      by_bus_ = function<decltype(nvmlDeviceGetHandleByPciBusId_v2)>(
        library_, "nvmlDeviceGetHandleByPciBusId_v2");
      temperature_ = function<decltype(nvmlDeviceGetTemperature)>(
        library_, "nvmlDeviceGetTemperature");
      require(
        function<decltype(nvmlInit_v2)>(library_, "nvmlInit_v2")() ==
          NVML_SUCCESS,
        "nvmlInit failed");
    }

    int celsius(const char* bus) const
    {
      nvmlDevice_t device {};
      unsigned int value {};
      require(
        by_bus_(bus, &device) == NVML_SUCCESS &&
          temperature_(device, NVML_TEMPERATURE_GPU, &value) == NVML_SUCCESS,
        "NVML reports no temperature for this GPU");
      return static_cast<int>(value);
    }

  private:
    // Open until the process ends.
    void* library_;
    decltype(nvmlDeviceGetHandleByPciBusId_v2)* by_bus_ {};
    decltype(nvmlDeviceGetTemperature)* temperature_ {};
};

} // namespace

extern "C" int claw_temperature(claw_context* context, int* celsius)
{
  return guarded(
    context,
    [&]
    {
      static const Management management {};
      int device {};
      char bus[32] {};
      check(cudaGetDevice(&device), "cudaGetDevice");
      check(cudaDeviceGetPCIBusId(bus, sizeof(bus), device), "cudaDeviceGetPCIBusId");
      *celsius = management.celsius(bus);
    });
}

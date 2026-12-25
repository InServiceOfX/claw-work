#include "Runtime/Resources.h"
#include "claw_cuda.h"

#include <cstring>

using namespace Claw::Runtime;

namespace
{
thread_local std::string last_error;
}

void Claw::Runtime::set_last_error(const std::string& message)
{
  last_error = message;
}

extern "C"
{

const char* claw_last_error(void) { return last_error.c_str(); }

int claw_device_count(int* count)
{
  return guarded([&] { check(cudaGetDeviceCount(count), "cudaGetDeviceCount"); });
}

int claw_device_describe(
  const int device,
  char* name,
  const size_t name_capacity,
  size_t* total_bytes,
  int* compute_capability)
{
  return guarded(
    [&]
    {
      cudaDeviceProp properties {};
      check(
        cudaGetDeviceProperties(&properties, device),
        "cudaGetDeviceProperties");
      require(name != nullptr && name_capacity > 0, "no space for the name");
      std::strncpy(name, properties.name, name_capacity - 1);
      name[name_capacity - 1] = '\0';
      *total_bytes = properties.totalGlobalMem;
      *compute_capability = 10 * properties.major + properties.minor;
    });
}

int claw_context_create(const int device, claw_context** context)
{
  return guarded(
    [&]
    {
      check(cudaSetDevice(device), "cudaSetDevice");
      // Sleep instead of spinning while the host waits for the GPU.
      check(
        cudaSetDeviceFlags(cudaDeviceScheduleBlockingSync),
        "cudaSetDeviceFlags");
      cudaDeviceProp properties {};
      check(
        cudaGetDeviceProperties(&properties, device),
        "cudaGetDeviceProperties");
      require(
        properties.major == 8 && properties.minor == 6,
        "this library is compiled for compute capability 8.6");
      *context = new claw_context {device};
    });
}

void claw_context_destroy(claw_context* context)
{
  if (context != nullptr)
  {
    cudaSetDevice(context->device);
    delete context;
  }
}

int claw_memory_information(
  claw_context* context,
  size_t* free_bytes,
  size_t* total_bytes)
{
  return guarded(
    context,
    [&] { check(cudaMemGetInfo(free_bytes, total_bytes), "cudaMemGetInfo"); });
}

int claw_device_allocate(claw_context* context, const size_t bytes, void** pointer)
{
  return guarded(
    context,
    [&]
    {
      require(bytes > 0, "empty device allocation");
      const cudaError_t status {cudaMalloc(pointer, bytes)};
      if (status == cudaErrorMemoryAllocation)
      {
        size_t free_bytes {};
        size_t total_bytes {};
        check(cudaMemGetInfo(&free_bytes, &total_bytes), "cudaMemGetInfo");
        throw std::runtime_error{
          "cannot allocate " + std::to_string(bytes >> 20) +
          " MiB of GPU memory; " + std::to_string(free_bytes >> 20) + " of " +
          std::to_string(total_bytes >> 20) + " MiB are free"};
      }
      check(status, "cudaMalloc");
    });
}

int claw_device_free(claw_context* context, void* pointer)
{
  return guarded(context, [&] { check(cudaFree(pointer), "cudaFree"); });
}

int claw_host_allocate(claw_context* context, const size_t bytes, void** host_pointer)
{
  return guarded(
    context,
    [&]
    {
      require(bytes > 0, "empty host allocation");
      check(cudaMallocHost(host_pointer, bytes), "cudaMallocHost");
    });
}

int claw_host_free(claw_context* context, void* host_pointer)
{
  return guarded(
    context,
    [&]
    {
      // A copy from this memory may still be in flight.
      check(cudaStreamSynchronize(context->transfer), "cudaStreamSynchronize");
      check(cudaStreamSynchronize(context->compute), "cudaStreamSynchronize");
      check(cudaFreeHost(host_pointer), "cudaFreeHost");
    });
}

int claw_copy_to_device(
  claw_context* context,
  const int stream,
  void* destination,
  const void* host_source,
  const size_t bytes)
{
  return guarded(
    context,
    [&]
    {
      check(
        cudaMemcpyAsync(
          destination, host_source, bytes, cudaMemcpyHostToDevice,
          context->stream(stream)),
        "cudaMemcpyAsync");
    });
}

int claw_copy_to_host(
  claw_context* context,
  void* host_destination,
  const void* source,
  const size_t bytes)
{
  return guarded(
    context,
    [&]
    {
      check(
        cudaMemcpyAsync(
          host_destination, source, bytes, cudaMemcpyDeviceToHost,
          context->compute),
        "cudaMemcpyAsync");
      check(cudaStreamSynchronize(context->compute), "cudaStreamSynchronize");
    });
}

int claw_copy_on_device(
  claw_context* context,
  void* destination,
  const void* source,
  const size_t bytes)
{
  return guarded(
    context,
    [&]
    {
      check(
        cudaMemcpyAsync(
          destination, source, bytes, cudaMemcpyDeviceToDevice, context->compute),
        "cudaMemcpyAsync");
    });
}

int claw_synchronize(claw_context* context, const int stream)
{
  return guarded(
    context,
    [&]
    {
      check(
        cudaStreamSynchronize(context->stream(stream)), "cudaStreamSynchronize");
    });
}

int claw_event_create(claw_context* context, claw_event** event)
{
  return guarded(context, [&] { *event = new claw_event {}; });
}

void claw_event_destroy(claw_event* event) { delete event; }

int claw_event_record(claw_context* context, const int stream, claw_event* event)
{
  return guarded(
    context,
    [&]
    {
      check(
        cudaEventRecord(event->event, context->stream(stream)), "cudaEventRecord");
    });
}

int claw_event_wait(claw_context* context, const int stream, claw_event* event)
{
  return guarded(
    context,
    [&]
    {
      check(
        cudaStreamWaitEvent(context->stream(stream), event->event, 0),
        "cudaStreamWaitEvent");
    });
}

int claw_event_synchronize(claw_context* context, claw_event* event)
{
  return guarded(
    context,
    [&] { check(cudaEventSynchronize(event->event), "cudaEventSynchronize"); });
}

} // extern "C"

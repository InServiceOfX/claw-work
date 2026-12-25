cmake_minimum_required(VERSION 3.24)
project(claw_cuda LANGUAGES CXX CUDA)
find_package(CUDAToolkit 12 REQUIRED)
set(CLAW_CUDA_ARCHITECTURES "86-real" CACHE STRING "CUDA architectures to compile for")
add_library(claw_cuda STATIC
  Source/Runtime/Context.cu
  Source/Runtime/Temperature.cu
  Source/Quantization/Dequantize.cu
  Source/LinearAlgebra/Products.cu
  Source/Normalization/Normalize.cu
  Source/Rotary/Rotary.cu
  Source/Attention/MaterializedAttention.cu
  Source/Attention/FusedAttention.cu
  Source/Activation/Elementwise.cu
  Source/Convolution/Convolution.cu
  Source/RandomNumbers/Philox.cu
  Source/Sampling/Euler.cu)
target_include_directories(claw_cuda PUBLIC Include PRIVATE Source)
set_target_properties(claw_cuda PROPERTIES
  CXX_STANDARD 20 CUDA_STANDARD 20 POSITION_INDEPENDENT_CODE ON
  CUDA_ARCHITECTURES "${CLAW_CUDA_ARCHITECTURES}")
target_compile_options(claw_cuda PRIVATE $<$<COMPILE_LANGUAGE:CUDA>:-Xcompiler=-Wall,-Wextra>)
target_link_libraries(claw_cuda PUBLIC CUDA::cudart CUDA::cublas ${CMAKE_DL_LIBS})

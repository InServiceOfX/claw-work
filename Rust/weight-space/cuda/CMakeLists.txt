cmake_minimum_required(VERSION 3.24)
project(claw_wsp_cuda LANGUAGES CXX CUDA)

set(CMAKE_CXX_STANDARD 17)
set(CMAKE_CUDA_STANDARD 17)
set(CMAKE_POSITION_INDEPENDENT_CODE ON)
# RTX 3060 (sm_86) by default; override with -DCMAKE_CUDA_ARCHITECTURES=...
if(NOT DEFINED CMAKE_CUDA_ARCHITECTURES)
  set(CMAKE_CUDA_ARCHITECTURES 86)
endif()

add_library(claw_wsp_cuda STATIC
  Source/Dequantize.cu
  Source/Projection.cu)
target_include_directories(claw_wsp_cuda PUBLIC Include)
# No contraction of separate multiplies and adds: results must match the
# sequential CPU reference implementations bit for bit.
target_compile_options(claw_wsp_cuda PRIVATE $<$<COMPILE_LANGUAGE:CUDA>:--fmad=false>)

# C++ tools linked against a pinned llama.cpp build:
#   wsp-capture       activation means over reasoning spans (sums on the GPU via ../cuda)
#   wsp-ggml-dequant  ggml's own dequantizer, as an independent oracle
#
# cmake -S capture -B <build> -DLLAMA_CPP_DIR=<llama.cpp source> \
#       -DLLAMA_CPP_BUILD=<its CMake build with -DGGML_CUDA=ON -DBUILD_SHARED_LIBS=ON>
# The recorded build is llama.cpp commit c060ca974 (the same commit as the
# Docker server image used for evaluation).
cmake_minimum_required(VERSION 3.24)
project(claw_wsp_capture LANGUAGES CXX CUDA)

set(CMAKE_CXX_STANDARD 17)
set(LLAMA_CPP_DIR "" CACHE PATH "llama.cpp source tree")
set(LLAMA_CPP_BUILD "" CACHE PATH "llama.cpp build tree with shared libraries in bin/")
if(NOT EXISTS "${LLAMA_CPP_DIR}/include/llama.h" OR NOT EXISTS "${LLAMA_CPP_BUILD}/bin")
  message(FATAL_ERROR "Set LLAMA_CPP_DIR and LLAMA_CPP_BUILD (see the comment at the top of this file)")
endif()

find_package(CUDAToolkit REQUIRED)
add_subdirectory(${CMAKE_CURRENT_SOURCE_DIR}/../cuda ${CMAKE_CURRENT_BINARY_DIR}/claw_wsp_cuda)

foreach(lib llama ggml ggml-base)
  string(MAKE_C_IDENTIFIER ${lib} var)
  find_library(LIB_${var} NAMES ${lib} PATHS "${LLAMA_CPP_BUILD}/bin" NO_DEFAULT_PATH REQUIRED)
endforeach()

set(LLAMA_INCLUDES "${LLAMA_CPP_DIR}/include" "${LLAMA_CPP_DIR}/ggml/include")
set(CMAKE_BUILD_RPATH "${LLAMA_CPP_BUILD}/bin")

add_executable(wsp-capture Source/Capture.cpp)
target_include_directories(wsp-capture PRIVATE ${LLAMA_INCLUDES})
target_link_libraries(wsp-capture PRIVATE claw_wsp_cuda ${LIB_llama} ${LIB_ggml} ${LIB_ggml_base} CUDA::cudart)

add_executable(wsp-ggml-dequant Source/GgmlDequant.cpp)
target_include_directories(wsp-ggml-dequant PRIVATE ${LLAMA_INCLUDES})
target_link_libraries(wsp-ggml-dequant PRIVATE ${LIB_ggml_base})

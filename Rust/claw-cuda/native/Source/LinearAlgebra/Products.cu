//------------------------------------------------------------------------------
/// Matrix products through cuBLAS.
///
/// cuBLAS stores columns contiguously. A row-major array [rows, width] is
/// therefore the transpose, a width x rows matrix, and
///   y[r, i] = sum_j weight[i, j] x[r, j]
/// becomes Y^T = W X^T with W^T = the array weight read by columns, that is
///   C = op(A) B,  A = weight (input_width x output_width, transposed),
///                 B = x (input_width x rows).
/// BF16 factors run on the tensor cores; products are accumulated in FP32.
//------------------------------------------------------------------------------
#include "Runtime/Element.cuh"

#include <climits>

using namespace Claw::Runtime;

extern "C" int claw_linear(
  claw_context* context,
  const int element,
  const size_t rows,
  const size_t input_width,
  const size_t output_width,
  const void* weight,
  const void* x,
  const float alpha,
  const float beta,
  float* y)
{
  return guarded(
    context,
    [&]
    {
      require(
        rows > 0 && input_width > 0 && output_width > 0 && rows <= INT_MAX &&
          input_width <= INT_MAX && output_width <= INT_MAX,
        "invalid matrix shape");
      require(
        element == CLAW_FLOAT32 || element == CLAW_BFLOAT16,
        "unknown element type");
      const cudaDataType factor {
        element == CLAW_FLOAT32 ? CUDA_R_32F : CUDA_R_16BF};
      const int m {static_cast<int>(output_width)};
      const int n {static_cast<int>(rows)};
      const int k {static_cast<int>(input_width)};
      check(
        cublasGemmEx(
          context->blas, CUBLAS_OP_T, CUBLAS_OP_N, m, n, k, &alpha, weight,
          factor, k, x, factor, k, &beta, y, CUDA_R_32F, m, CUDA_R_32F,
          CUBLAS_GEMM_DEFAULT),
        "cublasGemmEx");
    });
}

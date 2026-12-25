# claw-cuda

Common CUDA C++ modules for neural-network inference, with a C interface and safe Rust
wrappers. The modules know nothing about a particular model.

| Module in `native/Source` | Content |
| --- | --- |
| Runtime | device context, two streams, events, page-locked memory |
| Quantization | expansion of ggml blocks to FP32 or BF16 |
| LinearAlgebra | matrix products through cuBLAS |
| Normalization | layer and root-mean-square normalization |
| Rotary | rotary position embedding, two layouts |
| Attention | fused (tiles in shared memory, BF16 `mma`) and materialized |
| Activation | pointwise functions, gated product, scaled sums |
| Convolution | two-dimensional convolution in exact strips |
| RandomNumbers | Philox4x32-10, normal variables |
| Sampling | Euler step with guidance |

`native/Include/claw_cuda.h` states the formula of every function. On the Rust side there
are also `BlockStore`, which keeps some blocks of weights in host memory and copies them
while others are used, and `reference`, sequential versions of all kernels for tests.

```rust
use claw_cuda::{Context, Linear};

let gpu = Context::new(0)?;
let weight = gpu.upload(&[1f32, 2., 3., 4., 5., 6.])?; // [2, 3]: R^3 -> R^2
let x = gpu.upload(&[1f32, 0., 1.])?;                   // one row
let mut y = gpu.allocate::<f32>(2)?;
let shape = Linear { rows: 1, input_width: 3, output_width: 2 };
gpu.linear(shape, weight.view(), x.view(), 1., 0., y.view_mut())?;
assert_eq!(gpu.download(y.view())?, [4., 10.]);
```

Every buffer knows its length, and each method compares the lengths with the extents that
its kernel reads and writes.

## Build and test

CMake and a CUDA toolkit from version 12 on. `CUDA_HOME` selects the toolkit (default
`/usr/local/cuda`), `CLAW_CUDA_ARCHITECTURES` the target (default `86-real`).

```bash
cargo test --release                                  # CLAW_TEST_DEVICE selects the GPU
cargo run --release --example kernel_times -- 0       # times at typical sizes
```

C++ programs can use the static library alone:
`cmake -S native -B build && cmake --build build`.

The mathematics is in
[`QwenImageCUDA.tex`](../claw-image/docs/tex/QwenImageCUDA.tex).

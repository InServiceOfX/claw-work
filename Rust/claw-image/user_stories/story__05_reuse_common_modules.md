# 05 — Reuse the common modules

As a developer of other CUDA programs, I want the file readers and kernels in
libraries, so that the next model does not start from nothing.

## Acceptance

- `claw-tensors` and `claw-cuda` build and pass their tests without the image program.
- Neither library contains a model name or a tensor name of this model.
- Each kernel is usable from CUDA C++ through a header and from Rust through a safe
  wrapper that checks lengths.

<!-- pdd-story-prompts: ["prompts/tensors_rust.prompt", "prompts/cuda_cpp.prompt"] -->

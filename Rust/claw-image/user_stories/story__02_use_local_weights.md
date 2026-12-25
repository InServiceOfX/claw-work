# 02 — Use the weights I already have

As a user with a cloned model repository, I want the program to read the published
files as they are, so that I do not need converted copies.

## Acceptance

- GGUF files of types F32, F16, BF16, Q8_0, Q6_K, Q5_K, Q4_K and Q4_0 load directly.
- Single and sharded safetensors files of types F32, F16 and BF16 load directly.
- A Git LFS pointer is reported as an unfetched pointer, with the file name and the
  expected size, and not as a corrupt model.
- A truncated file, an overlapping tensor or an unknown storage type is rejected
  before any GPU allocation.
- Files are opened read-only.

<!-- pdd-story-prompts: ["prompts/tensors_rust.prompt"] -->

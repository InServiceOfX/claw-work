# Qwen-Image 2.1 in CUDA C++ with a Rust host

Status: requirements drafted from the user's request of 2026-12-24. The read-only
PDD plan is `qwen-image-2-1-inference-in-cuda-c-with-a-rust-h-c9e281d0`;
`pdd intent apply` has not been run and waits for the user's approval of this text.

## Terms

- *Transformer*: the network of 32 blocks that predicts the velocity of the
  denoising flow. Its weights are the files being compared in the trade study.
- *Text encoder*: Qwen3-VL-8B, used here only as a language model. It turns the
  prompt into one 4096-dimensional vector per token.
- *VAE decoder*: the convolutional network that turns the final latent array into
  pixels, 16 pixels per latent cell on each side.
- *Resident block*: a transformer block whose weights stay in GPU memory for the
  whole run. *Streamed block*: a block whose weights stay in page-locked host
  memory and are copied to the GPU just before the block is evaluated.
- *Reference implementation*: a sequential CPU routine in Rust, written from the
  formula and not from the kernel, used as the expected value in kernel tests.

## Durable requirements

- R-001 MUST generate images from a text prompt and YAML files on the command line.
- R-002 MUST NOT use Diffusers, Transformers, PyTorch, LibTorch or Python at run
  time, directly or through a subprocess.
- R-003 MUST write all GPU computation in CUDA C++, compiled ahead of time by nvcc.
  Direct cuBLAS calls are allowed. The host program is Rust.
- R-004 MUST read GGUF and safetensors files directly, without conversion.
- R-005 MUST choose format and quantization per card by a recorded trade study with
  measurements on the actual weights ([TRADE_STUDY.md](TRADE_STUDY.md)).
- R-006 MUST keep common modules in libraries (`claw-cuda`, `claw-tensors`) that do
  not depend on this program.
- R-007 MUST test every kernel against a reference implementation before the model
  uses it.
- R-008 MUST respect an explicit GPU memory budget and an explicit host memory
  budget, and MUST fail before allocation, with the numbers, when a plan does not fit.
- R-009 MUST NOT fall back silently to another device, precision or weight file.
- R-010 MUST be reproducible: the same profile, job, seed and binary give the same
  latent array on the same card.
- R-011 MUST write a record next to each image: prompt, seed, size, steps, weight
  files and timings.
- R-012 MUST NOT download anything, and MUST report an unfetched Git LFS pointer as
  such.
- R-013 MUST NOT place weights, generated images or personal paths in Git.
- R-014 MUST document the mathematics and its map to the kernels in LaTeX.

## Not in this milestone

Image editing (it needs the vision tower and the VAE encoder), stochastic samplers
such as `er_sde`, a server, and training. Tiled VAE decoding is excluded because the
model card reports visible streaks; memory is limited by computing each convolution
in exact horizontal strips instead.

## Prompt units

| Unit | Responsibility | Stories |
| --- | --- | --- |
| tensors | GGUF and safetensors headers, storage types, bounded reads | 02, 03 |
| cuda | runtime ownership, kernels, C ABI, reference implementations | 04, 05 |
| model | tokenizer template, text encoder, transformer, VAE, scheduler | 01, 04 |
| application | YAML profiles and jobs, memory plan, batch, PNG and records | 01, 03, 06 |
| document | LaTeX mathematics and kernel map | 07 |

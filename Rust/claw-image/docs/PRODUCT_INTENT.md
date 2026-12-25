# Qwen-Image 2.1 in CUDA C++ with a Rust host

Status: requirements drafted from the user's request of 2026-12-24 and approved by the
user on 2026-12-25. PDD intent: `qwen-image-2-1-inference-in-cuda-c-with-a-rust-h-c9e281d0`.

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

<!-- pdd-intent-entry:qwen-image-2-1-inference-in-cuda-c-with-a-rust-h-c9e281d0:start -->
## Qwen-Image 2.1 inference in CUDA C++ with a Rust host

- Intent event: [`docs/intents/intent__qwen-image-2-1-inference-in-cuda-c-with-a-rust-h-c9e281d0.md`](intents/intent__qwen-image-2-1-inference-in-cuda-c-with-a-rust-h-c9e281d0.md)
- Change kind: `add`
- Supersedes: none
- Scope: `existing_pdd_subproject_change`
- Technology: `Rust host program; CUDA C++ kernels with cuBLAS`

> # Qwen-Image 2.1 inference in CUDA C++ with a Rust host
>
> As a user I have local copies (or Git LFS pointers) of the open weights
> chatrlabs/Qwen-Image-2.1-Uncensored-Omni-Quantized and want to generate an image
> or a batch of images from the command line, given a text prompt and YAML
> configuration files, the way my earlier CLIImage application does.
>
> The runtime MUST NOT use Hugging Face Diffusers, Transformers, PyTorch or
> LibTorch. The runtime MUST NOT use Python. All GPU computation MUST be written in
> CUDA C++; direct calls to NVIDIA cuBLAS from CUDA C++ are allowed. The host
> program is Rust or C++, whichever fits better. The upstream Python source may be
> read as the behavioral reference and translated.
>
> A trade study MUST decide between GGUF and safetensors, and between the published
> quantization levels, separately for a desktop GeForce RTX 3060 with 12 GB and a
> laptop GeForce RTX 3070 with 8 GB. The chosen weights MUST be the ones with the
> highest image quality that each card can run. Prefer measurements on the actual
> weights over published scores.
>
> Common modules MUST live in a reusable library that the image program depends on:
> model-file reading, dequantization, memory and stream ownership, normalization,
> rotary embedding, attention, convolution, random numbers. The library MUST NOT
> depend on the image program.
>
> Configuration MUST be YAML, with one profile per machine and model, in the manner
> of the existing llama.cpp server deployment profiles. For example, a profile for
> the RTX 3060 names the transformer file, the few-step LoRA, the number of steps
> and the GPU memory budget, and a job file names the prompts, sizes and seeds.
>
> Development MUST be test-driven: every CUDA kernel is compared with an independent
> sequential CPU reference before it is used by the model.
>
> A LaTeX document MUST state the mathematics of the model for a mathematician and
> map each formula to the CUDA C++ kernel that computes it.
>
> Weights, generated images and personal paths MUST NOT enter the public repository.
<!-- pdd-intent-entry:qwen-image-2-1-inference-in-cuda-c-with-a-rust-h-c9e281d0:end -->

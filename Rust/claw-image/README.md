# claw-image

Text-to-image generation with Qwen-Image 2.1 from the command line. All GPU work is
CUDA C++ compiled ahead of time; the host program is Rust. There is no Python,
PyTorch or Diffusers at run time.

```bash
claw-image generate --profile profiles/rtx-3060-12gb.yml --job jobs/example.yml
claw-image generate --profile ... --job ... --prompt "A red fox in fresh snow" --seed 7
claw-image check    --profile ... --job ...   # memory plan, nothing is loaded
claw-image devices                            # GPU numbers for the profiles
```

A *profile* describes the machine and the model files, a *job* what to draw. Commented
examples are in [`Deployments/claw-image`](../../Deployments/claw-image). Copy them to
`.yml` files there, which Git ignores. Unknown keys are errors.

[SETUP.md](docs/SETUP.md) gives the steps for a new machine, from a fresh clone to the first
image, for people and for AI agents.

Each image `name.png` comes with a record `name.yml`: prompt, seed, size, weight files,
seconds per step and peak GPU memory. Existing images are not replaced unless
`--overwrite` is given.

## Weights

| File | Source on Hugging Face |
| --- | --- |
| transformer, GGUF | `chatrlabs/Qwen-Image-2.1-Uncensored-Omni-Quantized` |
| 8-step adapter | `chatrlabs/Qwen-Image-2.1-Uncensored-Omni-LoRA-v0.1` |
| `text_encoder/`, `vae/`, `processor/tokenizer.json` | `Qwen/Qwen-Image-2.1` |

In a clone made without the large files, fetch one of them with
`git lfs pull --include=qwen-image-2.1-step90000-BF16.gguf`. The program itself never
uses the network, and it says so if a file is still a Git LFS pointer.

[TRADE_STUDY.md](docs/TRADE_STUDY.md) compares the weight formats on both cards.

## Build

Rust 1.89, CMake, a C++20 compiler and a CUDA toolkit from version 12 on; a GPU of
compute capability 8.6 (GeForce RTX 30 series).

```bash
cd Rust/claw-image
export CUDA_HOME=/usr/local/cuda          # the default
cargo build --release                     # target/release/claw-image
```

For another capability set `CLAW_CUDA_ARCHITECTURES`, for example `89-real`. The fused
attention kernel needs at least 8.0.

## Memory

- *GPU.* The program computes a plan before it allocates anything. Blocks that do not fit
  stay in page-locked host memory and are copied while other blocks are computed.
  `memory.gpu_mib` and `memory.host_mib` set limits; without them the program uses the
  free GPU memory and the available host memory minus 2 GiB. At least 1 GiB of host
  memory must remain. A job that does not fit is refused with the numbers.
- *Temperature.* With `temperature_limit: 84` in the profile, the program waits between two
  steps whenever the GPU has reached 84 degrees Celsius, until it is 4 degrees cooler. A
  laptop needs this for long batches.
- *Encoder.* The 16 GB of the text encoder are read from disk layer by layer for each new
  set of prompts. That takes about 90 s from a hard disk. With `prompt_cache` set, a
  repeated prompt takes no time.

## Layout

| Directory | Content |
| --- | --- |
| `../claw-tensors` | GGUF and safetensors files, storage formats |
| `../claw-cuda` | common CUDA C++ kernels, streams, memory, block streaming |
| `crates/qwen-image` | tokenizer template, text encoder, transformer, decoder, sampler |
| `crates/claw-image` | YAML files, batches, PNG output, command line |

The two libraries do not depend on the image model.

## Documents

- [QwenImageCUDA.tex](docs/tex/QwenImageCUDA.tex): the mathematics and its map to the
  kernels
- [TRADE_STUDY.md](docs/TRADE_STUDY.md): weight formats on the RTX 3060 and RTX 3070
- [VERIFICATION.md](docs/VERIFICATION.md): what was tested and measured
- [MODEL_PORT.md](docs/MODEL_PORT.md): upstream source and deliberate differences
- [PRODUCT_INTENT.md](docs/PRODUCT_INTENT.md) and [user stories](user_stories/README.md)

Limits: text to image only (no image editing), sizes in multiples of 32, one GPU.

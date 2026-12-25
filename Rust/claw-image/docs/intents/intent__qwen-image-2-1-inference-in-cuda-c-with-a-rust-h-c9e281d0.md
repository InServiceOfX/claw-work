# Intent: Qwen-Image 2.1 inference in CUDA C++ with a Rust host

<!-- pdd-intent-id: qwen-image-2-1-inference-in-cuda-c-with-a-rust-h-c9e281d0 -->
<!-- pdd-intent-sha256: c9e281d015ffd609df05f273fb8eb1311b8afd61b2f74bd99e2ced175368d54a -->

## Record

- Intent ID: `qwen-image-2-1-inference-in-cuda-c-with-a-rust-h-c9e281d0`
- Kind: `add`
- Supersedes: none
- Approval ID: `qwen-image-2-1-inference-in-cuda-c-with-a-rust-h-c9e281d0`
- Source kind: `file`
- Source reference: `docs/IMPLEMENTATION_REQUEST.md`
- Request SHA-256: `c9e281d015ffd609df05f273fb8eb1311b8afd61b2f74bd99e2ced175368d54a`
- Project scope: `subproject`
- Adoption scenario: `existing_pdd_subproject_change`

- Technology: `Rust host program; CUDA C++ kernels with cuBLAS`

## Original Request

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

## Must Stay Unchanged

- The runtime MUST NOT use Hugging Face Diffusers, Transformers, PyTorch or
- The runtime MUST NOT use Python.
- All GPU computation MUST be written in
- A trade study MUST decide between GGUF and safetensors, and between the published
- The chosen weights MUST be the ones with the

## Examples

- For example, a profile for

## Candidate Product Areas

- Qwen-Image 2.1 text to image
- CUDA C++ common modules
- GGUF and safetensors readers
- command line program

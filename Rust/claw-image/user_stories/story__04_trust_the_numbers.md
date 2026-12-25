# 04 — Trust the numbers

As a user, I want each GPU kernel checked against an independent calculation, so
that an image that looks plausible does not hide a wrong formula.

## Acceptance

- Every kernel has a test against a sequential CPU routine, on inputs that include
  the boundary cases of its shape.
- Integer and table-driven kernels (dequantization, random numbers) agree bit for
  bit with published vectors or the reference.
- Floating-point kernels agree within a stated tolerance.
- The text encoder, given its own output layer, continues a plain English sentence
  sensibly.
- Two runs with the same inputs give the same latent array.

<!-- pdd-story-prompts: ["prompts/cuda_cpp.prompt", "prompts/model_rust.prompt"] -->

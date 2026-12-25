# 03 — Get the best weights each card can run

As a user with an RTX 3060 (12 GB) and a laptop RTX 3070 (8 GB), I want the weight
file with the highest image quality that each card can run, chosen by measurement.

## Acceptance

- The trade study compares containers separately from number formats.
- It reports, for each candidate, the relative error of the weights, the relative
  error of the final latent array against BF16 weights with the same noise, the
  GPU memory, the host memory and the seconds per step.
- It states one choice per card and what would change that choice.
- A plan that exceeds the GPU or host budget is refused before allocation, and the
  message states how many blocks fit.

<!-- pdd-story-prompts: ["prompts/tensors_rust.prompt", "prompts/application_rust.prompt"] -->

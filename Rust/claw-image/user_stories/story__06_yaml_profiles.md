# 06 — Configure with YAML profiles

As a user of the llama.cpp server profiles, I want the same arrangement here: one
YAML profile per machine and model, and a separate job file for what to draw.

## Acceptance

- Example profiles for the RTX 3060 and the laptop RTX 3070 are in Git as
  `*.yml.example`; the local `*.yml` files are ignored by Git.
- An unknown key is an error that names the key.
- `claw-image check --profile P --job J` prints the memory plan without using the GPU for
  computation.
- Command-line options override the job file and the record shows the values used.

<!-- pdd-story-prompts: ["prompts/application_rust.prompt"] -->

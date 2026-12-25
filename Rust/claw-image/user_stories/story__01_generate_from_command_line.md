# 01 — Generate images from the command line

As a user, I want to run one command with a profile and a job file and get PNG
images, so that I can produce a single image or a batch without a Python
environment.

## Acceptance

- `claw-image generate --profile P --job J` writes one PNG per requested image.
- `--prompt "..."` replaces the prompts of the job file for a quick trial.
- A batch with several prompts and several seeds loads each network once, not once
  per image.
- The image shows what the prompt asks for. For example, "a blue ceramic mug on a
  wooden table by a window" shows a blue mug, a wooden table and a window.
- The process and its children load no Python interpreter and no PyTorch library.
- An error leaves a nonzero exit status and a message that names the file or the
  setting to change.

<!-- pdd-story-prompts: ["prompts/model_rust.prompt", "prompts/application_rust.prompt"] -->

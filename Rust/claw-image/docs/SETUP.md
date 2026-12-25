# Set up claw-image on a machine

For people and for AI agents (Claude Code, Codex and others). Start in the root of a clone
of this repository. The steps need no Python. Only step 2 uses the network, apart from
Rust packages that Cargo fetches for the first build.

## 1. Check the machine

```bash
nvidia-smi --query-gpu=name,memory.total,driver_version --format=csv
/usr/local/cuda/bin/nvcc --version    # CUDA 12 or later; else set CUDA_HOME
cmake --version && cargo --version    # Rust 1.89 or later
free -m                               # column "available"
df -h /path/to/local/models           # 34 GB are needed with BF16, 27 GB with Q8_0
```

| GPU | Example profile | Available host memory needed |
| --- | --- | --- |
| RTX 3060, 12 GB | `rtx-3060-12gb.yml.example` | 4824 MiB |
| RTX 3070 Laptop, 8 GB | `rtx-3070-laptop-8gb.yml.example` | 8724 MiB |

With less host memory use the Q8_0 file, as the comments in the profiles explain. For
another GPU of the RTX 30 series start from the profile with the nearest memory size and
let `claw-image check` print the plan.

## 2. Fetch the model files

Look first whether the files are already on the machine; ask the user before a download of
this size. Plain downloads are used here because `git lfs pull` keeps a second copy of
each file inside `.git`.

```bash
MODELS=/path/to/local/models

fetch() {   # repository, file: download, or resume, and compare the SHA-256 checksum
  local url="https://huggingface.co/$1" target="$MODELS/$1/$2" expected
  expected=$(curl -fsSL "$url/raw/main/$2" | tr -d '\0' | sed -n 's/^oid sha256://p')
  if [ -n "$expected" ] && echo "$expected  $target" | sha256sum -c --status 2>/dev/null
  then echo "$target: already complete"; return; fi
  if head -c 60 "$target" 2>/dev/null | grep -q git-lfs; then rm "$target"; fi   # a pointer
  if [ -z "$expected" ]; then curl -fsSL --create-dirs -o "$target" "$url/resolve/main/$2"
  else curl -fL --create-dirs -C - -o "$target" "$url/resolve/main/$2" &&
       echo "$expected  $target" | sha256sum -c; fi
}

fetch chatrlabs/Qwen-Image-2.1-Uncensored-Omni-Quantized qwen-image-2.1-step90000-BF16.gguf
fetch chatrlabs/Qwen-Image-2.1-Uncensored-Omni-LoRA-v0.1 chatrlabs-omni-turbo-8step-fp32.safetensors
for file in processor/tokenizer.json vae/config.json vae/diffusion_pytorch_model.safetensors \
    text_encoder/config.json text_encoder/model.safetensors.index.json \
    text_encoder/model-0000{1,2,3,4}-of-00004.safetensors; do
  fetch Qwen/Qwen-Image-2.1 "$file"
done
```

The directories agree with the paths in the example profiles.

## 3. Build and test

```bash
(cd Rust/claw-image && cargo build --release)
(cd Rust/claw-cuda && cargo test --release)      # compares each kernel with its reference
```

## 4. Write the two local files

```bash
cd Deployments/claw-image
cp profiles/rtx-3070-laptop-8gb.yml.example profiles/rtx-3070-laptop-8gb.yml
cp jobs/example.yml.example jobs/example.yml
```

Replace every `/path/to/...` in both. Git ignores `*.yml` in these directories; never
commit them, because this repository is public.

## 5. Check, then generate

```bash
PROGRAM=../../Rust/claw-image/target/release/claw-image
$PROGRAM check    --profile profiles/rtx-3070-laptop-8gb.yml --job jobs/example.yml
$PROGRAM generate --profile profiles/rtx-3070-laptop-8gb.yml --job jobs/example.yml
```

`check` reads no weights and names whatever is missing. Everything that can be given on the
command line can be written in the job file instead. This job gives the same image, byte for
byte, as `--prompt "A red fox in fresh snow" --seed 7 --number-of-images 1`:

```yaml
output_directory: /path/to/images
base_filename: fox
seed: 7
number_of_images: 1
prompts:
  - A red fox in fresh snow
```

## If something fails

| Message | Remedy |
| --- | --- |
| `... is a Git LFS pointer` | the weights were not fetched; step 2 |
| `memory.host_mib is ...` or `... blocks do not fit` | close programs, or use Q8_0 |
| `... exists; choose another base_filename` | another `base_filename`, or `--overwrite` |
| the GPU gets hot | lower `temperature_limit` in the profile |

A GPU can serve one job at a time. Look at `nvidia-smi` before starting one.

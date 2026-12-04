#!/usr/bin/env bash
# Shared path + env resolution for ocr-compare scripts. Source this; don't run it.
#
# Override any of these by exporting them, or in a machine-local config file:
#   ${XDG_CONFIG_HOME:-~/.config}/ocr-compare/env.sh   (preferred: works from any checkout)
#   scripts/env.sh                                      (gitignored, this checkout only)
# Copy scripts/env.sh.example to either place. The venvs are ~5 GB each and the
# weights ~4 GB total, so point OCR_STORAGE at a large disk.

# Resolve project root (parent of this scripts/ dir), following symlinks.
_SELF="${BASH_SOURCE[0]}"
while [ -h "$_SELF" ]; do _SELF="$(readlink "$_SELF")"; done
OCR_SCRIPTS_DIR="$(cd "$(dirname "$_SELF")" && pwd)"
OCR_PROJECT_DIR="$(cd "$OCR_SCRIPTS_DIR/.." && pwd)"
export OCR_SCRIPTS_DIR OCR_PROJECT_DIR

# Machine-local overrides: the user config first, then a checkout-local file.
_OCR_USER_ENV="${OCR_CONFIG:-${XDG_CONFIG_HOME:-$HOME/.config}/ocr-compare/env.sh}"
[ -f "$_OCR_USER_ENV" ] && . "$_OCR_USER_ENV"
[ -f "$OCR_SCRIPTS_DIR/env.sh" ] && . "$OCR_SCRIPTS_DIR/env.sh"

# Where the heavy artifacts live. Set OCR_STORAGE in the config to use a large disk.
: "${OCR_STORAGE:=${XDG_DATA_HOME:-$HOME/.local/share}/ocr-compare}"
: "${OCR_VENV_DIR:=$OCR_STORAGE/venvs}"        # holds venv-nougat / venv-marker / venv-resolve
: "${OCR_WEIGHTS_DIR:=$OCR_STORAGE/weights}"   # holds downloaded open weights
: "${OCR_PYTHON:=3.10}"                         # nougat + marker pin Python 3.10
export OCR_STORAGE OCR_VENV_DIR OCR_WEIGHTS_DIR OCR_PYTHON

# CUDA torch. HARD assumption: an NVIDIA GPU + CUDA is present. We always install
# the CUDA wheel build, never the CPU build. cu130 matches the captured 8 GB laptop
# environment (torch 2.12.0+cu130); change CUDA_INDEX if you move to another CUDA.
: "${TORCH_SPEC:=torch==2.12.0 torchvision==0.27.0}"
: "${CUDA_INDEX:=https://download.pytorch.org/whl/cu130}"
export TORCH_SPEC CUDA_INDEX

# Weight-cache wiring, read by nougat and marker at RUNTIME (see run_ocr.sh).
# Nougat: torch.hub dir -> checkpoint lands in $TORCH_HOME/hub/nougat-0.1.0-small.
#         NOUGAT_CHECKPOINT can point straight at a checkpoint dir to bypass it.
# Marker: surya reads MODEL_CACHE_DIR; HF_HOME catches any huggingface downloads.
export TORCH_HOME="${TORCH_HOME:-$OCR_WEIGHTS_DIR/torch}"
export NOUGAT_CHECKPOINT="${NOUGAT_CHECKPOINT:-$TORCH_HOME/hub/nougat-0.1.0-small}"
export MODEL_CACHE_DIR="${MODEL_CACHE_DIR:-$OCR_WEIGHTS_DIR/datalab/models}"
export HF_HOME="${HF_HOME:-$OCR_WEIGHTS_DIR/huggingface}"

ocr_print_config() {
  cat <<EOF
ocr-compare config
  OCR_PROJECT_DIR  = $OCR_PROJECT_DIR
  config file      = $_OCR_USER_ENV $([ -f "$_OCR_USER_ENV" ] && echo "(loaded)" || echo "(absent)")
  CUDA_VISIBLE_DEVICES = ${CUDA_VISIBLE_DEVICES:-<unset: all GPUs>}
  OCR_STORAGE      = $OCR_STORAGE
  OCR_VENV_DIR     = $OCR_VENV_DIR
  OCR_WEIGHTS_DIR  = $OCR_WEIGHTS_DIR
  OCR_PYTHON       = $OCR_PYTHON
  TORCH_SPEC       = $TORCH_SPEC
  CUDA_INDEX       = $CUDA_INDEX
  TORCH_HOME       = $TORCH_HOME
  NOUGAT_CHECKPOINT= $NOUGAT_CHECKPOINT
  MODEL_CACHE_DIR  = $MODEL_CACHE_DIR
  HF_HOME          = $HF_HOME
EOF
}

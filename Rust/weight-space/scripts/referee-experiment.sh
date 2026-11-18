#!/usr/bin/env bash
# Phase 2: find and test a "reasons too briefly" weight edit on a local referee
# model. Every step is resumable: a step whose output exists is skipped.
#
# Required environment (all data paths outside Git checkouts):
#   WSP_MODEL   base GGUF (for the recorded run: Qwen3.8-9B-Distill Q5_K_M)
#   WSP_CASES   directory with referee-discovery.json and referee-test.json
#               (mathphysics: bin/ym-micro export-cases)
#   WSP_DATA    experiment directory
#   WSP_IMAGE   full local llama.cpp server image ID (sha256:...)
#   WSP_GPU     GPU UUID for Docker and for CUDA_VISIBLE_DEVICES
#   WSP_BIN     claw-wsp built with --features cuda
#   WSP_CAPTURE wsp-capture built from capture/ against the same llama.cpp commit
#
# Pre-registered settings (do not change between arms or after seeing results):
DISCOVERY_SAMPLES=3   # within-case short/long contrast needs at least two
TEST_SAMPLES=2
MAX_TOKENS=12288
CONTEXT=24576
FRACTION=0.04         # share of all attention + linear-attention heads edited
PORT=${WSP_PORT:-8097}
set -euo pipefail

for v in WSP_MODEL WSP_CASES WSP_DATA WSP_IMAGE WSP_GPU WSP_BIN WSP_CAPTURE; do
  [ -n "${!v:-}" ] || { echo "set $v" >&2; exit 2; }
done
mkdir -p "$WSP_DATA"
log() { echo "$(date -u +%FT%TZ) $*" | tee -a "$WSP_DATA/experiment.log"; }
backend=(--image "$WSP_IMAGE" --gpu "$WSP_GPU" --port "$PORT" --context "$CONTEXT")

run_referee() {  # model cases output arm samples
  if [ -f "$3/summary.json" ]; then log "skip $3 (done)"; return; fi
  if [ -e "$3" ]; then log "STOP: $3 exists without summary.json (interrupted run); move it aside and rerun"; exit 1; fi
  log "referee $4 on $(basename "$1") -> $3"
  "$WSP_BIN" referee --model "$1" --cases "$2" --output "$3" --arm "$4" \
    --samples "$5" --max-tokens "$MAX_TOKENS" "${backend[@]}" 2>> "$WSP_DATA/experiment.log"
}

# 1. The base model referees the discovery proofs and their mutants.
run_referee "$WSP_MODEL" "$WSP_CASES/referee-discovery.json" "$WSP_DATA/discovery" discovery "$DISCOVERY_SAMPLES"

# 2. Gate: does a missed planted error go with shorter reasoning within a case?
if [ ! -f "$WSP_DATA/records.json" ]; then
  "$WSP_BIN" capture-input --runs "$WSP_DATA/discovery" --output "$WSP_DATA/capture-input.bin" --records "$WSP_DATA/records.json"
fi
[ -f "$WSP_DATA/gate.json" ] || "$WSP_BIN" gate --records "$WSP_DATA/records.json" > "$WSP_DATA/gate.json"
log "gate: $(tr -d '\n ' < "$WSP_DATA/gate.json")"

# 3. Activations over each reasoning span, summed on the GPU (CUDA C++).
if [ ! -f "$WSP_DATA/capture.bin" ]; then
  log "capture"
  CUDA_VISIBLE_DEVICES="$WSP_GPU" "$WSP_CAPTURE" "$WSP_MODEL" "$WSP_DATA/capture-input.bin" "$WSP_DATA/capture.bin" 2>> "$WSP_DATA/experiment.log"
fi

# 4. Directions, head scores and the edit plan.
if [ ! -f "$WSP_DATA/plan.json" ]; then
  CUDA_VISIBLE_DEVICES="$WSP_GPU" "$WSP_BIN" discover --model "$WSP_MODEL" --capture "$WSP_DATA/capture.bin" \
    --records "$WSP_DATA/records.json" --fraction "$FRACTION" --output "$WSP_DATA/plan.json" > "$WSP_DATA/discover-summary.json"
  log "plan written"
fi

# 5. control.gguf (planned tensors dequantized, unedited) and edited.gguf, audited.
if [ ! -f "$WSP_DATA/pair/receipt.json" ]; then
  CUDA_VISIBLE_DEVICES="$WSP_GPU" "$WSP_BIN" make-pair --model "$WSP_MODEL" --plan "$WSP_DATA/plan.json" --output "$WSP_DATA/pair" > /dev/null
  log "pair written and audited"
fi

# 6. Held-out proofs: control, edited, and the prompt-only control on the control weights.
run_referee "$WSP_DATA/pair/control.gguf" "$WSP_CASES/referee-test.json" "$WSP_DATA/test-control" base "$TEST_SAMPLES"
run_referee "$WSP_DATA/pair/edited.gguf" "$WSP_CASES/referee-test.json" "$WSP_DATA/test-edited" edit "$TEST_SAMPLES"
run_referee "$WSP_DATA/pair/control.gguf" "$WSP_CASES/referee-test.json" "$WSP_DATA/test-prompt" prompt "$TEST_SAMPLES"

# 7. Paired comparisons.
for right in edited prompt; do
  out="$WSP_DATA/compare-control-vs-$right.json"
  [ -f "$out" ] || "$WSP_BIN" referee-compare --left "$WSP_DATA/test-control" --right "$WSP_DATA/test-$right" --output "$out" > /dev/null
done
log "done"

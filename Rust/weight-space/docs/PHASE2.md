# Phase 2: discover a weight edit on one set of proofs, test it on another

Approved 2026-11-17 (intent `weight-space-discovery-on-qwen3-8-9b-for-yang-mi-629fa12f`).
Phase 1 replayed a published edit; this phase finds one. All GPU computation
of our own is CUDA C++ (`cuda/`); Rust is the host language; llama.cpp (C++
and CUDA) runs the model.

## Question

Qwen3.8-9B-Distill (Q5_K_M) is used as a cheap *flagging referee* for the
Yang–Mills program in mathphysics: it reads a proof split into numbered steps
and answers `VERDICT` and `FIRST WRONG STEP`. Its admission tests there show it
misses errors that need bookkeeping over several steps. Does removing a
"reasons too briefly" component from a few heads make it locate more planted
errors in proofs it has never seen, without more false alarms, and does it
beat simply telling it to check every step at length?

This can fail in two separate ways, and both are reported: short reasoning may
not be what goes with missed errors (the gate below), and an edit along the
discovered direction may not change accuracy.

## Why the 9B and why it fits a 12 GiB RTX 3060

The edit must be found on the model that does the work: directions and head
indices do not transfer between checkpoints. The Q5_K_M file is 6.6 GB. Only
the matrices that are edited leave quantization: they are dequantized to FP32
inside an otherwise byte-identical copy (`src/rewrite.rs`). The *control*
checkpoint carries the same FP32 tensors unedited, so control and edited
differ only by the projection, never by precision. No BF16 download is needed.

## Mechanism

For a full-attention layer, the output matrix `attn_output` maps the
concatenated head outputs (16 heads × 256) to the residual stream; for a Gated
DeltaNet layer, `ssm_out` does the same for 32 heads × 128. Head h writes
`W[:, C_h] x_h`. With a unit residual direction u, the edit
`W <- W - u u^T W M_h` removes exactly the component of that head's write along
u and leaves every other column unchanged (`docs/EDIT_GEOMETRY.md`). The method
follows ThinkEdit (arXiv:2503.22048, §§3–4), which edited about 4% of attention
heads along a short-reasoning direction.

## Pre-registered protocol (fixed before any held-out run)

Cases: `bin/ym-micro export-cases` in mathphysics (packet YM-T16). Proof units
of at most 25 steps from the program's mono-notes topic, transfer-positivity
sketch C23 and two preprints. Each original is expected CORRECT (our own proofs
are unreviewed: a real error there counts against the model). Up to four
mutants per unit: one token changed at a known step (`\le`↔`\ge`, an exponent,
a coefficient 2→3). Units are split by SHA-256 of their name, alternately into
discovery (15 units, 45 mutants) and held-out (14 units, 29 mutants). A unit's
mutants stay with it.

1. Discovery run: the base Q5 model, 3 samples per discovery case, thinking on,
   temperature 0.6, top-p 0.95, top-k 20, min-p 0, no penalties, cap 12,288
   tokens, context 24,576, fixed seeds.
2. Gate: within each mutant case, are missed samples shorter than located ones?
   Reported before anything else (`claw-wsp gate`).
3. Capture (`capture/`, `wsp-capture`): replay each sample's exact prompt and
   reasoning token IDs; for every layer, the mean over the reasoning span of the
   residual stream and of each output matrix's input, summed on the GPU.
4. Direction per layer: mean over cases of (mean of the longer half of a case's
   samples − mean of the shorter half). Contrasting within a case cancels the
   proof's own content. Head score: mean write along the short direction over
   short samples. Edit the top 4% of all 896 heads with positive score, alpha 1.
5. Held-out run, 2 samples per case: control weights; edited weights; control
   weights plus the fixed instruction `PROMPT_CONTROL_SUFFIX` (src/referee.rs).
6. Primary outcome per attempt: a mutant located (INCORRECT at the planted
   step) or an original passed. Secondary: mutants flagged, false alarms on
   originals, reasoning length, cap hits. Paired by case and sample with the
   phase-1 statistics; samples of one case are not independent, so per-case
   results are reported too.

`scripts/referee-experiment.sh` runs all steps, resumably, with these settings.

## Verification so far (2026-11-18)

- `cargo test` (CPU): all suites pass, including the end-to-end synthetic
  discovery → plan → pair test and tamper detection in the rewrite audit.
- `cargo test --features cuda --test cuda_twin` on the RTX 3060: CUDA C++
  dequantization (Q5_K, Q6_K, Q8_0, F16, BF16, F32), column dots and projections
  equal the CPU reference bit for bit.
- Real Qwen3.8-9B tensors (`claw-wsp dequant-check` with `wsp-ggml-dequant`):
  `blk.3.attn_output`, `blk.0.ssm_out` (Q5_K), `blk.0.ffn_down` (Q6_K) and
  `blk.4.ffn_down` (Q5_K), 134 million values: 0 differences between the CUDA
  kernels, the Rust reference and ggml's own dequantizer.
- `make-pair` on the real 9B with an arbitrary smoke plan (one head of layer 3,
  a coordinate axis): CUDA projection equal to the CPU reference; exactly the
  256 selected entries changed; component after projection 0.0; both
  checkpoints passed the full audit (441 tensors byte-identical, one replaced).
- End-to-end GPU smoke on the phase-1 Qwen3.5-0.8B (the same hybrid
  `qwen35` architecture, BF16), 2026-11-18: referee runs with zero protocol
  errors (the base 0.8B loops to the cap on these proofs, as in phase 1);
  `wsp-capture` through llama.cpp on the 3060, 48 tensors per token (24
  residual, 6 attention inputs, 18 DeltaNet inputs), 24 records of up to 8,837
  tokens in 25 s; `discover` selected 13 of 336 heads in 7 tensors;
  `make-pair` bitwise equal to the CPU reference, both checkpoints audited;
  llama-server served both, and with equal seeds their outputs diverge at
  tokens 17–20. The smoke contrast was artificial (the same cases capped at
  2,048 versus 8,192 tokens), so its directions mean nothing about reasoning.

## Gate result (2026-11-18)

The discovery run produced 180 answers with 0 protocol errors. The gate was
**not met as pre-registered**: within a mutant case, a missed sample was
shorter than a located one in 30 of 52 pairs (58%). On average, missed samples
had more reasoning tokens than located ones (5,591 against 5,177).

Base model:

| | Result |
|---|---|
| Mutants located | 58 of 135 |
| Mutants flagged | 92 of 135 |
| Originals passed | 23 of 45 |
| False alarms on originals | 20 of 45 |
| Answers that hit the cap | 16 |

Exploratory analysis, decided after seeing the data:

- A capped answer counts as missed and is long by construction. Excluding the
  14 capped mutant answers, missed was shorter in 30 of 40 pairs (75%).
- Misses that said "CORRECT" averaged 3,084 reasoning tokens.
- Misses flagged at the wrong step averaged 4,972 reasoning tokens.
- Located answers averaged 5,177 reasoning tokens.

The capture, edit discovery and held-out arms run unchanged, as
pre-registered.

## Not done

The held-out result is still running. Steering by runtime activation addition (a cheaper test of the
direction before editing) is not implemented.

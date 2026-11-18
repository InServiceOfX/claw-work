# Intent: Weight-space discovery on Qwen3.8 9B for Yang-Mills accuracy (Rust + CUDA C++)

<!-- pdd-intent-id: weight-space-discovery-on-qwen3-8-9b-for-yang-mi-629fa12f -->
<!-- pdd-intent-sha256: 629fa12f55dfa9d8a3cf889223e98eabca7e4bf920b9cb9219e88f0180d2f65e -->

## Record

- Intent ID: `weight-space-discovery-on-qwen3-8-9b-for-yang-mi-629fa12f`
- Kind: `add`
- Supersedes: none
- Approval ID: `weight-space-discovery-on-qwen3-8-9b-for-yang-mi-629fa12f`
- Source kind: `inline`
- Source reference: `not applicable`
- Request SHA-256: `629fa12f55dfa9d8a3cf889223e98eabca7e4bf920b9cb9219e88f0180d2f65e`
- Project scope: `subproject`
- Adoption scenario: `existing_pdd_subproject_change`

- Technology: `Rust host library and CLI; CUDA C++ for all GPU code (Q5_K/Q6_K dequantization, activation statistics, projections); C++ activation capture linked to pinned llama.cpp; existing llama.cpp CUDA server for evaluation; no Python`

## Original Request

> we had an effort with claw-work to feat/weight-space-rust do weight space programming with Rust. Let's again affirm doing Rust and CUDA C++, and if it's on or for an NVIDIA GPU, let's use CUDA C++ exclusively, preferably, for weight space programming. Please complete that effort. Also you think we should start with, given our 3060 on here, with a parameter 4B (billion) parameter model or 9B (billion) parameter model? My idea is we could try to, using a given model such as Qwen3.8 Q5, then do weight space programming and manipulate directly the weights themselves so to improve accuracy on doing our yang mills work.

## Must Stay Unchanged

- None stated.

## Examples

- My idea is we could try to, using a given model such as Qwen3.8 Q5, then do weight space programming and manipulate directly the weights themselves so to improve accuracy on doing our yang mills work.

## Candidate Product Areas

- Bounded read-only GGUF inspection
- Deterministic synthetic cases, local inference and paired statistics
- Explicit local-path command-line experiment tools
- Sparse NPZ import, copy-only BF16 reconstruction and full-file audit
- Validated rank-one residual projection

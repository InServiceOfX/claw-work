# Discover an edit on one set of proofs, test it on another

As a researcher using a local 9B model as a flagging referee for Yang–Mills
proofs, I want to find heads whose output pushes the model toward short
reasoning, remove that component from their weights, and test the edited model
on proofs it never saw, so I learn whether a direct weight edit makes it catch
more planted errors than the unedited model or a plain instruction to reason
longer.

Source: Ernest, 2026-11-17 (claw-work intent
weight-space-discovery-on-qwen3-8-9b-for-yang-mi-629fa12f).

Acceptance: discovery and held-out proofs are disjoint by construction; the
control and edited checkpoints differ only in the projected columns (audited);
GPU and CPU computations agree bit for bit; the gate statistics, every attempt,
every error and negative results are retained; no capability claim beyond the
measured cases.

<!-- pdd-story-prompts: prompts/referee_rust.prompt, prompts/discovery_rust.prompt, prompts/rewrite_rust.prompt, prompts/quant_rust.prompt, prompts/cuda_kernels.prompt -->

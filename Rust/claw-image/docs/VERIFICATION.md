# What was tested and measured

Dates are of December 2026. "Desktop" is a GeForce RTX 3060 (12 GB) with CUDA 13.0,
"laptop" a GeForce RTX 3070 Laptop (8 GB) with CUDA 12.

## Kernels against sequential references

`cargo test --release` in `Rust/claw-cuda` (19 tests, both cards). The references in
`src/reference.rs` are written from the formulas, in FP64 where that matters.

| Kernel | Test | Agreement |
| --- | --- | --- |
| dequantization, 8 formats, to FP32 and BF16 | `dequantization_is_bitwise_equal_to_the_reference` | bit for bit |
| Philox4x32-10 | `philox_reproduces_the_published_vectors` | bit for bit |
| linear maps, BF16 and FP32 | `linear_maps_with_both_factor_types` | stated tolerance |
| normalizations | `normalizations_for_narrow_and_wide_rows` | stated tolerance |
| rotary rotation, both layouts | `rotations_in_both_layouts` | stated tolerance |
| attention, materialized | `materialized_attention_in_both_precisions_and_any_strip` | FP32: 2e-5; BF16: bound for rounded weights |
| attention, fused | `fused_attention_is_a_convex_combination_with_rounded_weights` | bound of Proposition 4.3 of the LaTeX document, entry by entry |
| activations, gated product, scaled sums | `pointwise_maps_and_sums` | 1e-6 |
| convolution, any strip | `convolution_does_not_depend_on_the_strips` | stated tolerance |
| duplicating enlargement | `duplicating_shortcut_matches_the_literal_construction` | stated tolerance |
| Euler step | `euler_step_with_and_without_guidance` | stated tolerance |
| block streaming | `streamed_and_resident_blocks_give_identical_results` | bit for bit |

The attention tests include shapes that are not multiples of the tile sizes, a causal
relation, shared key heads, and scores whose maximum moves from tile to tile.

## Networks against their definitions

`cargo test --release` in `Rust/claw-image`. Small random networks are written to files,
loaded by the program and compared with a literal evaluation of the definition.

| Network | Relative error |
| --- | --- |
| decoder (FP32) | about 1e-6 |
| text encoder (BF16 factors) | 2e-3 to 3e-3 |
| transformer with the prompt prefix against the joint sequence of prompt and image tokens | 8e-4 to 2e-3 |
| transformer with streamed blocks | identical |

These tests compare with a definition that the same author read out of the upstream
source. A shared misreading would pass them. The next section is the check against that.

## Real weights

- *Text encoder.* With its own output layer the encoder predicts the next token of
  ordinary English prose: 46 of 60 tokens are the most probable one, 1.30 nats per token
  against 11.93 for a uniform guess (`examples/next_token.rs`).
- *Whole model.* Images were generated with five weight formats, with 4, 8 and 35 steps and
  on both cards. They show what the prompts ask for, including the lettering of a sign
  given in quotation marks and hands that hold small tools.
- *Repeatability.* Two runs with the same profile, job and seed on one card gave identical
  latent arrays (three images on the desktop, four on the laptop, separate processes). The
  two cards do not agree bit for bit: the median relative difference of the latent arrays
  is 0.06 to 0.07.
- *Attention kernels.* Replacing the materialized by the fused kernel changes the latent
  arrays by 0.02 to 0.12, the size of the difference between the two cards.
- *Speed and memory.* See [TRADE_STUDY.md](TRADE_STUDY.md). The linear products run close to
  the peak rate that NVIDIA states for BF16 with FP32 accumulation.
- *Not done.* The latent arrays were not compared with those of the upstream Python
  program, because that program is excluded by requirement. The seeds of the two differ.

## Program behavior

Checked with the release program:

- An unfetched Git LFS pointer, a missing decoder, an unknown YAML key, a size that is not
  a multiple of 32, an existing output file and a memory plan that exceeds its budget each
  end with exit status 1 and a message that names the file, key or limit. All of them are
  found before any weights are read.
- The program is linked with cuBLAS, the CUDA runtime and the C and C++ libraries. It
  loads no Python and no PyTorch library and starts no other process.
- On the laptop, a batch without a temperature limit reached 88 degrees Celsius and was
  stopped. With `temperature_limit` the program pauses between steps, and batches of eight
  images complete.

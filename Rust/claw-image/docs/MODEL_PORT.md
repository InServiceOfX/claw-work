# Source of the model definition and deliberate differences

The maps were translated from the Python source of Hugging Face Diffusers at commit
`0fe91f0368fa636e43701120873fd4270a2e0915` (`pipeline_qwenimage21.py`,
`transformer_qwenimage21.py`, `autoencoder_kl_qwenimage21.py`, the flow-matching Euler
scheduler) and, for the storage formats, from `ggml/src/ggml-quants.c` in llama.cpp at
commit `c060ca974`. The source was read; none of it is linked or executed.

## Differences that change the numbers

| Point | Upstream | Here | Reason |
| --- | --- | --- | --- |
| Initial noise | PyTorch generator | Philox4x32-10 and Box-Muller | reproducible without PyTorch; the same seed gives a different image |
| Precision of sums | BF16 residual stream and normalizations | FP32; only the factors of large products are BF16 | smaller rounding error at little cost |
| Modulation, input and output layers, text projection | BF16 | FP32 | they are small |
| Time step | rounded to BF16 before the embedding | FP32 | avoids a needless rounding |
| Decoder | BF16 or FP32, optional tiles that are blended | FP32, exact strips | tiles change the image |
| Adapter | merged or added per layer | added per layer, never merged | merging would quantize the sum again |
| Sampler | Euler; the card also uses `er_sde` in ComfyUI | Euler | deterministic |

## Differences that do not change the numbers

- The prompt tokens are evaluated once per prompt; the transformer's visibility relation
  makes them independent of the image (theorem and test).
- The modulation vectors of all time steps are computed before the blocks are loaded.
- The text encoder processes one layer at a time for all prompts of a batch.

## Not ported

Image editing (vision tower, encoder half of the autoencoder), ControlNet inputs, and the
temporal layers of the autoencoder, which do not act on single images.

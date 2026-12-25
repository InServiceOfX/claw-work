# Which weights for which card

Question: which published file of Qwen-Image 2.1 gives the best images on a desktop
GeForce RTX 3060 (12 GB) and on a laptop GeForce RTX 3070 (8 GB)? Measured on
24 December 2026 with this program, 1024 x 1024 pixels, 8 steps with the 8-step adapter.

## Result

| Card | Weights | Placement | GPU memory | Host memory | Time per step |
| --- | --- | --- | --- | --- | --- |
| RTX 3060, 12 GB | BF16 (GGUF) | 23 blocks resident, 9 streamed | 11426 MiB | 3745 MiB page-locked | 3.06 s |
| RTX 3070 Laptop, 8 GB | BF16 (GGUF) | 14 blocks resident, 18 streamed | 7338 MiB | 7489 MiB page-locked | 3.1 to 3.4 s |
| the same, with less host memory | Q8_0 (GGUF) | 26 blocks resident, 6 streamed | 7310 MiB | 1327 MiB page-locked | 3.0 to 3.2 s |

Both cards run BF16, the unquantized file, so no quality is given up. It costs no time: the
transfers overlap with the arithmetic, and no expansion is needed.

The price is host memory that cannot be swapped out. On the laptop this is half of the
16 GB: runs left 1.5 to 1.8 GB available and moved about 350 MiB of other programs to swap. The
program refuses to start if less than 1 GiB would remain.

Q8_0 is the choice whenever host memory is short. Its images differ from those of BF16 by
1.3 to 1.9 times as much as the images of one file differ between the two GPUs.

On the laptop, cooling adds time to long batches: with `temperature_limit: 84` a batch of
eight images paused 47 times for 160 s in all, 20 s per image, and stayed at or below 87
degrees Celsius. A single image from a new prompt took 62 s from the command to the PNG file.

What would change the choice:

- *Less host memory.* Use Q8_0 if less than 4824 MiB are available on the desktop,
  or less than 8724 MiB on the laptop.
- *Larger images.* The working memory grows with the number of pixels, so that more blocks
  are streamed. `claw-image check` prints the plan.
- *Other programs on the GPU.* The plan uses the memory that is free at the start.

## Container and number format are separate questions

GGUF and safetensors are containers: a header with names, shapes and offsets, followed by
the numbers. The same BF16 numbers in either container give the same image. The quality
depends only on the number format, and the containers differ in the formats that are
published in them.

| Container | Formats published for this model |
| --- | --- |
| GGUF | BF16, Q8_0, Q6_K, Q5_K_M, Q4_K_M, Q4_0 |
| safetensors | BF16; FP8, INT8 ConvRot and NVFP4 in ComfyUI layouts; FP8 (torchao); NF4 and INT8 (bitsandbytes) |

At 8 bits, Q8_0 has a scale for every 32 numbers. An FP8 E4M3 number has 4 significant
bits whatever the scale, which bounds its error from below. The table shows a factor of
five between them at nearly the same size, so FP8 was excluded without a run. INT8 ConvRot
was not measured: it could at best equal Q8_0, whose error is already near the noise
floor. NVFP4 has clearly lower scores on the publisher's own benchmark.

All candidates that remain are in GGUF, one file each. The program reads both containers,
since the text encoder, the decoder and the adapters are safetensors files.

## Measurements

| File | Size | Weight error | Latent error, median (range) | PSNR | GPU memory | Time per step |
| --- | --- | --- | --- | --- | --- | --- |
| BF16 | 14.2 GB | reference | reference | reference | 11426 MiB, 9 streamed | 3.06 s |
| Q8_0 | 7.7 GB | 0.57 % | 0.090 (0.041 to 0.141) | 30.1 dB | 8194 MiB | 3.15 s |
| Q6_K | 6.0 GB | 2.0 % | 0.168 (0.096 to 0.184) | 24.2 dB | 6582 MiB | 3.18 s |
| Q5_K_M | 5.2 GB | 3.7 % | 0.195 (0.131 to 0.265) | 23.3 dB | 5834 MiB | 3.18 s |
| Q4_K_M | 4.5 GB | 7.4 % | 0.261 (0.192 to 0.366) | 19.8 dB | 5130 MiB | 3.18 s |
| FP8 E4M3, lower bound | 7.1 GB | 2.7 % | not run | | | |
| *noise floor: Q8_0 on both cards* | | 0 | 0.069 (0.026 to 0.092) | 32.5 dB | | |
| *noise floor: BF16 on both cards* | | 0 | 0.059 (0.018 to 0.122) | 33.7 dB | | |

GPU memory is what the program allocated on the RTX 3060; the driver needs about 300 MiB
more. BF16 also needs 3745 MiB of page-locked host memory there. The other files fit on
the GPU and need none.

- *Weight error*: relative Frobenius distance to the BF16 matrices of blocks 0, 10, 21, 31.
- *Latent error*: relative distance of the final latent arrays from the same noise, for
  four prompts with two seeds each.
- *PSNR*: signal-to-noise ratio of the 8-bit images, median. Higher is closer.
- *Noise floor*: the same file on the two GPUs, whose cuBLAS versions round differently. The
  sampler amplifies rounding differences, so that an error of this size says nothing about
  the weights.

Seen by eye, every format gives a coherent image of the prompt, with correct lettering. With
Q8_0 the picture is that of BF16 with small changes of detail. From Q6_K on, objects
change: the color of a lamp with Q6_K, a missing vest with Q5_K_M, other hands and tools
with Q4_K_M.

The errors measure the distance from the unquantized model, not beauty: an image can
differ and be as good. The publisher's benchmark finds the GGUF files down to Q4_K_M within
about one point of BF16.

## Steps

The three sampler settings of the model card, with BF16 on the RTX 3060:

| Setting | Transformer evaluations | Time per image |
| --- | --- | --- |
| 4-step adapter, guidance 1 | 4 | 12 s |
| 8-step adapter, guidance 1 | 8 | 25 s |
| no adapter, 35 steps, guidance 5 | 70 | 202 s |

All three give correct images here. The publisher measured the 8-step adapter level with
35 steps in prompt adherence and better in anatomy, so the example profiles use it.

Add about 5 s per image for the decoder. Each batch also reads the weights once. From a
hard disk this took about 90 s for the encoder, unless the prompts are cached, and one to
two minutes for the transformer.

## Limits of this study

Eight images per file rank the formats by their distance from BF16. They do not measure
small differences in how well prompts are followed. One resolution was used.

## Repeat it

```bash
claw-image generate --profile P --job J --base-filename BF16   # one run per file,
claw-image generate --profile Q --job J --base-filename Q8_0   # with save_latents: true
cargo run --release --example compare -- latents DIR/BF16 DIR/Q8_0
cargo run --release --example compare -- weights BF16.gguf Q8_0.gguf
```

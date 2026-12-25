//! The decoder on a small random network against a sequential evaluation.

mod common;

use anyhow::Result;
use claw_cuda::{AttentionShape, Convolution, Function, reference};
use common::{Tensors, context, relative_error};
use qwen_image::decoder::Decoder;
use tempfile::TempDir;

const LATENT: usize = 5;
/// Channels before each stage and after the last, in the ratios of the model.
const CHANNELS: [usize; 6] = [16, 16, 16, 8, 4, 2];

fn network() -> Tensors {
    let mut t = Tensors::default();
    let mut convolution = |name: &str, out: usize, input: usize, k: usize| {
        let scale = ((input * k * k) as f32).powf(-0.5);
        t.random(&format!("{name}.weight"), &[out, input, k, k], scale, false);
        t.random(&format!("{name}.bias"), &[out], 0.1, false);
    };
    convolution("post_quant_conv", LATENT, LATENT, 1);
    convolution("decoder.conv_in", CHANNELS[0], LATENT, 3);
    convolution("decoder.conv_out", 4, CHANNELS[5], 3);
    convolution("decoder.mid_block.attentions.0.to_qkv", 48, 16, 1);
    convolution("decoder.mid_block.attentions.0.proj", 16, 16, 1);
    let mut scales = vec![
        ("decoder.norm_out".to_owned(), CHANNELS[5]),
        ("decoder.mid_block.attentions.0.norm".to_owned(), 16),
    ];
    let mut resnet = |name: String, input: usize, out: usize| {
        convolution(&format!("{name}.conv1"), out, input, 3);
        convolution(&format!("{name}.conv2"), out, out, 3);
        if input != out {
            convolution(&format!("{name}.conv_shortcut"), out, input, 1);
        }
        scales.push((format!("{name}.norm1"), input));
        scales.push((format!("{name}.norm2"), out));
    };
    resnet("decoder.mid_block.resnets.0".into(), 16, 16);
    resnet("decoder.mid_block.resnets.1".into(), 16, 16);
    for stage in 0..5 {
        let (input, out) = (CHANNELS[stage], CHANNELS[stage + 1]);
        for i in 0..3 {
            let first = if i == 0 { input } else { out };
            resnet(format!("decoder.up_blocks.{stage}.resnets.{i}"), first, out);
        }
    }
    for stage in 0..4 {
        let c = CHANNELS[stage + 1];
        convolution(
            &format!("decoder.up_blocks.{stage}.upsampler.resample.1"),
            c,
            c,
            3,
        );
    }
    for (name, width) in scales {
        t.random(&format!("{name}.gamma"), &[width, 1, 1], 1., false);
    }
    // Present in the file but not used for one frame.
    t.random(
        "decoder.up_blocks.0.upsampler.time_conv.weight",
        &[32, 16, 1, 1],
        1.,
        false,
    );
    t.random("encoder.conv_in.weight", &[3, 4, 3, 3], 1., false);
    t
}

struct Reference<'a>(&'a Tensors);

type Image = (Vec<f32>, usize, usize, usize);

impl Reference<'_> {
    fn convolve(&self, name: &str, x: &Image, upsample: usize) -> Image {
        let (shape, w, _) = &self.0.0[&format!("{name}.weight")];
        let [out, input, k, _] = shape[..] else {
            panic!()
        };
        assert_eq!(input, x.3);
        let mut weight = vec![0.; w.len()];
        for o in 0..out {
            for i in 0..input {
                for p in 0..k * k {
                    weight[(o * k * k + p) * input + i] = w[(o * input + i) * k * k + p];
                }
            }
        }
        let shape = Convolution {
            height: x.1,
            width: x.2,
            input_channels: input,
            output_channels: out,
            kernel: k,
            upsample,
        };
        let y = reference::convolve(shape, &weight, self.0.get(&format!("{name}.bias")), &x.0);
        (y, x.1 * upsample, x.2 * upsample, out)
    }

    /// gamma * sqrt(C) * x / |x|, written with the norm as upstream.
    fn normalize(&self, name: &str, x: &Image) -> Image {
        let gamma = self.0.get(&format!("{name}.gamma"));
        let c = x.3;
        let y =
            x.0.chunks_exact(c)
                .flat_map(|p| {
                    let norm = p
                        .iter()
                        .map(|v| f64::from(*v).powi(2))
                        .sum::<f64>()
                        .sqrt()
                        .max(1e-12);
                    let factor = (c as f64).sqrt() / norm;
                    p.iter()
                        .zip(gamma)
                        .map(move |(v, g)| (f64::from(v * g) * factor) as f32)
                })
                .collect();
        (y, x.1, x.2, c)
    }

    fn activate(x: Image) -> Image {
        (
            x.0.iter()
                .map(|v| reference::function(Function::Silu, *v))
                .collect(),
            x.1,
            x.2,
            x.3,
        )
    }

    fn add(mut x: Image, y: &[f32]) -> Image {
        assert_eq!(x.0.len(), y.len());
        x.0.iter_mut().zip(y).for_each(|(a, b)| *a += b);
        x
    }

    fn resnet(&self, name: &str, x: &Image) -> Image {
        let y = Self::activate(self.normalize(&format!("{name}.norm1"), x));
        let y = self.convolve(&format!("{name}.conv1"), &y, 1);
        let y = Self::activate(self.normalize(&format!("{name}.norm2"), &y));
        let y = self.convolve(&format!("{name}.conv2"), &y, 1);
        if x.3 == y.3 {
            Self::add(y, &x.0)
        } else {
            Self::add(y, &self.convolve(&format!("{name}.conv_shortcut"), x, 1).0)
        }
    }

    fn attention(&self, name: &str, x: &Image) -> Image {
        let y = self.convolve(
            &format!("{name}.to_qkv"),
            &self.normalize(&format!("{name}.norm"), x),
            1,
        );
        let part = |i: usize| -> Vec<f32> {
            y.0.chunks_exact(3 * x.3)
                .flat_map(|p| p[i * x.3..(i + 1) * x.3].to_vec())
                .collect()
        };
        let shape = AttentionShape {
            queries: x.1 * x.2,
            keys: x.1 * x.2,
            heads: 1,
            key_heads: 1,
            head_width: x.3,
            causal_offset: None,
        };
        let o = reference::attention(shape, &part(0), &part(1), &part(2));
        Self::add(
            self.convolve(&format!("{name}.proj"), &(o, x.1, x.2, x.3), 1),
            &x.0,
        )
    }

    fn decode(
        &self,
        latent: &[f32],
        (h, w): (usize, usize),
        mean: &[f32],
        std: &[f32],
    ) -> Vec<f32> {
        let x = latent
            .iter()
            .enumerate()
            .map(|(i, v)| v * std[i % LATENT] + mean[i % LATENT])
            .collect();
        let x = self.convolve("post_quant_conv", &(x, h, w, LATENT), 1);
        let x = self.convolve("decoder.conv_in", &x, 1);
        let x = self.resnet("decoder.mid_block.resnets.0", &x);
        let x = self.attention("decoder.mid_block.attentions.0", &x);
        let mut x = self.resnet("decoder.mid_block.resnets.1", &x);
        for stage in 0..5 {
            let name = format!("decoder.up_blocks.{stage}");
            let input = (x.0.clone(), x.1, x.2, x.3);
            for i in 0..3 {
                x = self.resnet(&format!("{name}.resnets.{i}"), &x);
            }
            if stage < 4 {
                x = self.convolve(&format!("{name}.upsampler.resample.1"), &x, 2);
                let frames = if stage < 3 { 2 } else { 1 };
                let size = (input.1, input.2);
                let copy = reference::duplicate_upsample(size, input.3, x.3, frames, &input.0);
                x = Self::add(x, &copy);
            }
        }
        let x = Self::activate(self.normalize("decoder.norm_out", &x));
        let x = self.convolve("decoder.conv_out", &x, 1);
        x.0.iter().map(|v| v.clamp(-1., 1.)).collect()
    }
}

#[test]
fn decoder_matches_the_definition() -> Result<()> {
    let gpu = context();
    let dir = TempDir::new()?;
    let network = network();
    network.write(&dir.path().join("decoder.safetensors"));
    let (mean, std) = ([0.1, -0.2, 0.3, 0., 0.5], [1.5, 0.5, 1., 2., 0.7]);
    let config = format!(r#"{{"latents_mean":{mean:?},"latents_std":{std:?}}}"#);
    std::fs::write(dir.path().join("config.json"), config)?;
    let size = (2, 3);
    let latent = reference::normal(41, 0, size.0 * size.1 * LATENT);
    let want = Reference(&network).decode(&latent, size, &mean, &std);
    assert_eq!(want.len(), 32 * 48 * 4);
    // A workspace of 1 MiB and one of a few pixels give the same image.
    for workspace in [1 << 20, 4 * 16 * 9 * 5] {
        let decoder = Decoder::load(&gpu, dir.path(), workspace, true)?;
        let error = relative_error(&decoder.decode(&latent, size)?, &want);
        println!("workspace {workspace}: relative error {error:.2e}");
        assert!(error < 2e-5, "{error}");
    }
    Ok(())
}

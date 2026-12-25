//! The convolutional decoder from latent arrays to pixels.
//!
//! Upstream this is a video autoencoder. For a single image its causal
//! convolutions in time reduce to two-dimensional convolutions, and its temporal
//! upsampling layers (`time_conv`) are not used for the first frame. Everything is
//! computed in FP32. Memory is limited by evaluating each convolution in exact
//! strips, never by blending separately decoded tiles.

use anyhow::{Context as _, Result, ensure};
use claw_cuda::{
    Attention, AttentionShape, Context, Convolution, DeviceBuffer, Function, Rows, ViewMut,
};
use claw_tensors::ModelFiles;
use serde::Deserialize;
use std::{cell::RefCell, collections::BTreeMap, path::Path};

/// Added to the mean square in the pixel normalization; upstream bounds the norm
/// from below by 1e-12 instead. Both only matter for a zero pixel.
const EPSILON: f32 = 1e-30;
/// Number of frames that an upsampling stage makes from one, for stages 0 to 3.
const TIME_FACTORS: [usize; 4] = [2, 2, 2, 1];
const RESNETS: usize = 3;

/// Channel statistics of the latent space, from config.json.
#[derive(Debug, Clone, Deserialize)]
pub struct LatentStatistics {
    #[serde(rename = "latents_mean")]
    pub mean: Vec<f32>,
    #[serde(rename = "latents_std")]
    pub deviation: Vec<f32>,
}

/// An array `[height, width, channels]` on the GPU.
struct Feature {
    height: usize,
    width: usize,
    channels: usize,
    data: DeviceBuffer<f32>,
}

impl Feature {
    fn rows(&self) -> Rows {
        Rows {
            rows: self.height * self.width,
            width: self.channels,
        }
    }
}

struct Layer {
    output_channels: usize,
    input_channels: usize,
    kernel: usize,
    weight: DeviceBuffer<f32>,
    bias: DeviceBuffer<f32>,
}

pub struct Decoder {
    gpu: Context,
    layers: BTreeMap<String, Layer>,
    scales: BTreeMap<String, DeviceBuffer<f32>>,
    statistics: LatentStatistics,
    workspace: RefCell<DeviceBuffer<f32>>,
}

/// `[output, input, k, k]` to `[output, k, k, input]`.
fn channels_last(weight: &[f32], output: usize, input: usize, kernel: usize) -> Vec<f32> {
    let area = kernel * kernel;
    let mut out = Vec::with_capacity(weight.len());
    for o in 0..output {
        for place in 0..area {
            out.extend((0..input).map(|i| weight[(o * input + i) * area + place]));
        }
    }
    out
}

impl Decoder {
    /// `directory` holds config.json and one safetensors file. `workspace_bytes`
    /// bounds the neighborhoods held at once by a convolution.
    pub fn load(
        gpu: &Context,
        directory: &Path,
        workspace_bytes: usize,
        keep_cached: bool,
    ) -> Result<Self> {
        let config = directory.join("config.json");
        let text = std::fs::read_to_string(&config)
            .with_context(|| format!("read {}", config.display()))?;
        let statistics: LatentStatistics =
            serde_json::from_str(&text).with_context(|| format!("parse {}", config.display()))?;
        let files = ModelFiles::open(directory)?;
        let (mut layers, mut scales) = (BTreeMap::new(), BTreeMap::new());
        for tensor in files.tensors() {
            let name = tensor.name.as_str();
            let used = name.starts_with("decoder.") || name.starts_with("post_quant_conv.");
            if !used || name.contains(".time_conv.") {
                continue;
            }
            if let Some(layer) = name.strip_suffix(".gamma") {
                scales.insert(layer.to_owned(), gpu.upload(&files.read_f32(name)?)?);
            } else if let Some(layer) = name.strip_suffix(".weight") {
                let [output_channels, input_channels, kernel, columns] = tensor.shape[..] else {
                    anyhow::bail!("{name} is not a two-dimensional convolution");
                };
                ensure!(kernel == columns, "{name} is not square");
                let weight = channels_last(
                    &files.read_f32(name)?,
                    output_channels,
                    input_channels,
                    kernel,
                );
                let bias = format!("{layer}.bias");
                files.tensor_with_shape(&bias, &[output_channels])?;
                layers.insert(
                    layer.to_owned(),
                    Layer {
                        output_channels,
                        input_channels,
                        kernel,
                        weight: gpu.upload(&weight)?,
                        bias: gpu.upload(&files.read_f32(&bias)?)?,
                    },
                );
            }
            if !keep_cached {
                files.release_pages(tensor);
            }
        }
        let latent = layers
            .get("post_quant_conv")
            .context("post_quant_conv is missing")?
            .input_channels;
        ensure!(
            statistics.mean.len() == latent && statistics.deviation.len() == latent,
            "latent statistics do not match the decoder"
        );
        Ok(Self {
            gpu: gpu.clone(),
            layers,
            scales,
            statistics,
            workspace: RefCell::new(gpu.allocate(workspace_bytes / 4)?),
        })
    }

    /// Pixels `[16 height, 16 width, 4]` in [-1, 1] (red, green, blue, opacity) of
    /// the normalized latent array `[height, width, channels]`.
    pub fn decode(&self, latent: &[f32], (height, width): (usize, usize)) -> Result<Vec<f32>> {
        let channels = self.statistics.mean.len();
        ensure!(
            latent.len() == height * width * channels && !latent.is_empty(),
            "latent array has the wrong size"
        );
        let gpu = &self.gpu;
        let mut x = Feature {
            height,
            width,
            channels,
            data: gpu.upload(latent)?,
        };
        let rows = x.rows();
        let scaled = gpu.upload(latent)?;
        gpu.affine(
            rows,
            gpu.upload(&self.statistics.deviation)?.view(),
            gpu.upload(&self.statistics.mean)?.view(),
            scaled.view(),
            x.data.view_mut(),
        )?;
        drop(scaled);
        x = self.convolve("post_quant_conv", &x, 1)?;
        x = self.convolve("decoder.conv_in", &x, 1)?;
        x = self.resnet("decoder.mid_block.resnets.0", x)?;
        x = self.pixel_attention("decoder.mid_block.attentions.0", x)?;
        x = self.resnet("decoder.mid_block.resnets.1", x)?;
        for (stage, time_factor) in TIME_FACTORS.into_iter().enumerate() {
            x = self.enlarging_stage(stage, time_factor, x)?;
        }
        for i in 0..RESNETS {
            x = self.resnet(&format!("decoder.up_blocks.4.resnets.{i}"), x)?;
        }
        self.normalize("decoder.norm_out", &mut x)?;
        gpu.apply_in_place(Function::Silu, x.data.view_mut())?;
        x = self.convolve("decoder.conv_out", &x, 1)?;
        let mut pixels = gpu.download(x.data.view())?;
        ensure!(
            pixels.iter().all(|p| p.is_finite()),
            "the decoder produced values that are not finite"
        );
        pixels.iter_mut().for_each(|p| *p = p.clamp(-1., 1.));
        Ok(pixels)
    }

    fn layer(&self, name: &str) -> Result<&Layer> {
        self.layers
            .get(name)
            .with_context(|| format!("decoder layer {name} is missing"))
    }

    fn convolve(&self, name: &str, x: &Feature, upsample: usize) -> Result<Feature> {
        let layer = self.layer(name)?;
        ensure!(
            layer.input_channels == x.channels,
            "{name} expects {} channels, got {}",
            layer.input_channels,
            x.channels
        );
        let shape = Convolution {
            height: x.height,
            width: x.width,
            input_channels: x.channels,
            output_channels: layer.output_channels,
            kernel: layer.kernel,
            upsample,
        };
        let (height, width) = (x.height * upsample, x.width * upsample);
        let mut data = self.gpu.allocate(height * width * layer.output_channels)?;
        self.gpu.convolve(
            shape,
            layer.weight.view(),
            Some(layer.bias.view()),
            x.data.view(),
            self.workspace.borrow_mut().view_mut(),
            data.view_mut(),
        )?;
        Ok(Feature {
            height,
            width,
            channels: layer.output_channels,
            data,
        })
    }

    fn scale(&self, name: &str) -> Result<&DeviceBuffer<f32>> {
        self.scales
            .get(name)
            .with_context(|| format!("decoder scale {name} is missing"))
    }

    /// x(p) <- gamma * sqrt(C) x(p) / |x(p)|
    fn normalize(&self, name: &str, x: &mut Feature) -> Result<()> {
        let rows = x.rows();
        let scale = self.scale(name)?.view();
        self.gpu
            .rms_normalize_in_place(rows, x.data.view_mut(), scale, 0., EPSILON)
    }

    fn add(&self, x: &Feature, y: ViewMut<'_, f32>) -> Result<()> {
        self.gpu.scaled_add(x.rows(), None, x.data.view(), y)
    }

    fn duplicate(&self, x: &Feature) -> Result<Feature> {
        let mut data = self.gpu.allocate(x.data.len())?;
        self.gpu.copy(x.data.view(), data.view_mut())?;
        Ok(Feature { data, ..*x })
    }

    /// S x + C2 silu(N2 C1 silu(N1 x)); S is a 1 x 1 convolution where the number
    /// of channels changes and the identity otherwise.
    fn resnet(&self, name: &str, mut x: Feature) -> Result<Feature> {
        let shortcut = format!("{name}.conv_shortcut");
        let shortcut = if self.layers.contains_key(&shortcut) {
            self.convolve(&shortcut, &x, 1)?
        } else {
            self.duplicate(&x)?
        };
        self.normalize(&format!("{name}.norm1"), &mut x)?;
        self.gpu.apply_in_place(Function::Silu, x.data.view_mut())?;
        x = self.convolve(&format!("{name}.conv1"), &x, 1)?;
        self.normalize(&format!("{name}.norm2"), &mut x)?;
        self.gpu.apply_in_place(Function::Silu, x.data.view_mut())?;
        x = self.convolve(&format!("{name}.conv2"), &x, 1)?;
        self.add(&shortcut, x.data.view_mut())?;
        Ok(x)
    }

    /// x + P(attention over all pixels, one head).
    fn pixel_attention(&self, name: &str, x: Feature) -> Result<Feature> {
        let mut y = self.duplicate(&x)?;
        self.normalize(&format!("{name}.norm"), &mut y)?;
        let layer = self.layer(&format!("{name}.to_qkv"))?;
        let (c, pixels) = (x.channels, x.height * x.width);
        ensure!(
            layer.kernel == 1 && layer.output_channels == 3 * c && layer.input_channels == c,
            "unexpected attention projection"
        );
        let shape = Convolution {
            height: x.height,
            width: x.width,
            input_channels: c,
            output_channels: c,
            kernel: 1,
            upsample: 1,
        };
        let mut parts = Vec::with_capacity(3);
        for i in 0..3 {
            let mut part = self.gpu.allocate::<f32>(pixels * c)?;
            self.gpu.convolve(
                shape,
                layer.weight.slice(i * c * c..(i + 1) * c * c),
                Some(layer.bias.slice(i * c..(i + 1) * c)),
                y.data.view(),
                self.workspace.borrow_mut().view_mut(),
                part.view_mut(),
            )?;
            parts.push(part);
        }
        let shape = AttentionShape {
            queries: pixels,
            keys: pixels,
            heads: 1,
            key_heads: 1,
            head_width: c,
            causal_offset: None,
        };
        let strip = pixels.min(1024);
        let mut scores = self
            .gpu
            .allocate::<u8>(shape.workspace_bytes::<f32>(strip)?)?;
        let problem = Attention {
            shape,
            query: parts[0].view(),
            key: parts[1].view(),
            value: parts[2].view(),
        };
        self.gpu
            .attention_materialized(&problem, strip, scores.view_mut(), y.data.view_mut())?;
        let mut y = self.convolve(&format!("{name}.proj"), &y, 1)?;
        self.add(&x, y.data.view_mut())?;
        Ok(y)
    }

    /// Three resnets, a doubling of the resolution with a convolution, and a
    /// shortcut that copies channels of the input to the four new pixels.
    fn enlarging_stage(&self, stage: usize, time_factor: usize, input: Feature) -> Result<Feature> {
        let name = format!("decoder.up_blocks.{stage}");
        let mut x = self.duplicate(&input)?;
        for i in 0..RESNETS {
            x = self.resnet(&format!("{name}.resnets.{i}"), x)?;
        }
        let mut y = self.convolve(&format!("{name}.upsampler.resample.1"), &x, 2)?;
        drop(x);
        self.gpu.duplicate_upsample_add(
            (input.height, input.width),
            input.channels,
            y.channels,
            time_factor,
            input.data.view(),
            y.data.view_mut(),
        )?;
        Ok(y)
    }
}

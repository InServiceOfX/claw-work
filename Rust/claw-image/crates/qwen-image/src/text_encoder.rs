//! The language layers of Qwen3-VL as a text encoder.
//!
//! The layers are read from disk one at a time and applied to all prompts, so the
//! full BF16 weights are used whatever the size of the GPU. The result is the
//! output of the last layer before the final normalization, which is what the
//! transformer was trained on.

use crate::{AttentionKernel, rotary::RotaryTable};
use anyhow::{Context as _, Result, ensure};
use claw_cuda::{
    Attention, AttentionShape, Bf16, BlockWeights, Context, DeviceBuffer, DeviceSlice, Function,
    ProductScratch, ReusableBlock, RotaryLayout, Rows, Uploader,
};
use claw_tensors::{ModelFiles, dequantize};
use serde::Deserialize;
use std::path::Path;

const PREFIX: &str = "model.language_model";

/// `text_config` of the encoder's config.json.
#[derive(Debug, Clone, Copy, Deserialize)]
pub struct TextEncoderShape {
    #[serde(rename = "num_hidden_layers")]
    pub layers: usize,
    #[serde(rename = "hidden_size")]
    pub width: usize,
    #[serde(rename = "num_attention_heads")]
    pub heads: usize,
    #[serde(rename = "num_key_value_heads")]
    pub key_heads: usize,
    #[serde(rename = "head_dim")]
    pub head_width: usize,
    #[serde(rename = "intermediate_size")]
    pub mlp_width: usize,
    #[serde(rename = "rms_norm_eps")]
    pub epsilon: f32,
    #[serde(rename = "rope_theta")]
    pub theta: f64,
}

impl TextEncoderShape {
    pub fn open(config_json: &Path) -> Result<Self> {
        #[derive(Deserialize)]
        struct Config {
            text_config: TextEncoderShape,
        }
        let text = std::fs::read_to_string(config_json)
            .with_context(|| format!("read {}", config_json.display()))?;
        let config: Config = serde_json::from_str(&text)
            .with_context(|| format!("parse {}", config_json.display()))?;
        Ok(config.text_config)
    }
}

const PARTS: [&str; 11] = [
    "self_attn.q_proj",
    "self_attn.k_proj",
    "self_attn.v_proj",
    "self_attn.o_proj",
    "mlp.gate_proj",
    "mlp.up_proj",
    "mlp.down_proj",
    "self_attn.q_norm",
    "self_attn.k_norm",
    "input_layernorm",
    "post_attention_layernorm",
];

pub struct TextEncoder {
    files: ModelFiles,
    shape: TextEncoderShape,
}

/// Arrays for sequences of up to `rows` tokens.
struct Workspace {
    input: DeviceBuffer<Bf16>,
    query: DeviceBuffer<Bf16>,
    key: DeviceBuffer<Bf16>,
    value: DeviceBuffer<Bf16>,
    wide: DeviceBuffer<f32>,
    projection: DeviceBuffer<f32>,
    product: DeviceBuffer<Bf16>,
    scratch: ProductScratch,
    scores: Option<DeviceBuffer<u8>>,
}

struct Sequence {
    rows: usize,
    hidden: DeviceBuffer<f32>,
    cosine: DeviceBuffer<f32>,
    sine: DeviceBuffer<f32>,
}

impl TextEncoder {
    /// `directory` holds config.json and the safetensors shards.
    pub fn open(directory: &Path) -> Result<Self> {
        let shape = TextEncoderShape::open(&directory.join("config.json"))?;
        let files = ModelFiles::open(directory)?;
        ensure!(
            shape.heads.is_multiple_of(shape.key_heads),
            "query heads are not a multiple of key heads"
        );
        Ok(Self { files, shape })
    }

    pub fn shape(&self) -> &TextEncoderShape {
        &self.shape
    }

    pub fn files(&self) -> &ModelFiles {
        &self.files
    }

    /// Rows of the embedding matrix, read one by one: the matrix itself (1.2 GB)
    /// is not loaded.
    fn embed(&self, ids: &[u32]) -> Result<Vec<f32>> {
        let table = self
            .files
            .tensor(&format!("{PREFIX}.embed_tokens.weight"))?;
        ensure!(
            table.shape.len() == 2 && table.shape[1] == self.shape.width,
            "unexpected embedding shape"
        );
        let row_bytes = table.storage_type.bytes(self.shape.width)?;
        let mut row = vec![0u8; row_bytes];
        let mut out = Vec::with_capacity(ids.len() * self.shape.width);
        for id in ids {
            let id = *id as usize;
            ensure!(id < table.shape[0], "token {id} is outside the vocabulary");
            self.files.read_range(table, id * row_bytes, &mut row)?;
            out.extend(dequantize::to_f32(
                table.storage_type,
                &row,
                self.shape.width,
            )?);
        }
        Ok(out)
    }

    /// Hidden states `[tokens, width]` of every sequence. `progress` receives
    /// (layers done, number of layers).
    pub fn hidden_states(
        &self,
        gpu: &Context,
        uploader: &mut Uploader,
        sequences: &[&[u32]],
        kernel: AttentionKernel,
        mut progress: impl FnMut(usize, usize),
    ) -> Result<Vec<Vec<f32>>> {
        let s = &self.shape;
        let longest = sequences.iter().map(|q| q.len()).max().unwrap_or(0);
        ensure!(
            longest > 0 && sequences.iter().all(|q| !q.is_empty()),
            "there is nothing to encode"
        );
        let mut states = sequences
            .iter()
            .map(|ids| {
                let positions = (0..ids.len() as i64).map(|p| [p]);
                let table = RotaryTable::new([s.head_width], s.theta, positions);
                Ok(Sequence {
                    rows: ids.len(),
                    hidden: gpu.upload(&self.embed(ids)?)?,
                    cosine: gpu.upload(&table.cosine)?,
                    sine: gpu.upload(&table.sine)?,
                })
            })
            .collect::<Result<Vec<_>>>()?;
        let scores = kernel.workspace_bytes(self.attention_shape(longest))?;
        let (q, k) = (s.heads * s.head_width, s.key_heads * s.head_width);
        let mut w = Workspace {
            input: gpu.allocate(longest * s.width.max(q))?,
            query: gpu.allocate(longest * q)?,
            key: gpu.allocate(longest * k)?,
            value: gpu.allocate(longest * k)?,
            wide: gpu.allocate(longest * s.mlp_width.max(q).max(s.width))?,
            projection: gpu.allocate(longest * s.mlp_width)?,
            product: gpu.allocate(longest * s.mlp_width)?,
            scratch: ProductScratch::new(gpu, 0, 0)?,
            scores: (scores > 0).then(|| gpu.allocate(scores)).transpose()?,
        };
        let mut block = ReusableBlock::new(gpu);
        for layer in 0..s.layers {
            let names: Vec<String> = PARTS
                .iter()
                .map(|p| format!("{PREFIX}.layers.{layer}.{p}.weight"))
                .collect();
            let weights = block.load(&self.files, uploader, &names)?;
            for state in &mut states {
                self.layer(gpu, &weights, state, &mut w, kernel)?;
            }
            gpu.synchronize()?;
            progress(layer + 1, s.layers);
        }
        states
            .iter()
            .map(|state| gpu.download(state.hidden.view()))
            .collect()
    }

    fn attention_shape(&self, rows: usize) -> AttentionShape {
        AttentionShape {
            queries: rows,
            keys: rows,
            heads: self.shape.heads,
            key_heads: self.shape.key_heads,
            head_width: self.shape.head_width,
            causal_offset: Some(0),
        }
    }

    /// h += O(attention(N1 h)); h += D(silu(G x) U x), x = N2 h.
    fn layer(
        &self,
        gpu: &Context,
        weights: &BlockWeights<'_>,
        state: &mut Sequence,
        w: &mut Workspace,
        kernel: AttentionKernel,
    ) -> Result<()> {
        let s = &self.shape;
        let rows = state.rows;
        let elements = rows * s.width;
        let shape = Rows {
            rows,
            width: s.width,
        };
        // The normalization vectors are stored as BF16 and read as FP32.
        let vector = |index: usize| -> Result<DeviceBuffer<f32>> {
            let (storage, bytes, length) = weights.vector(index)?;
            let mut v = gpu.allocate::<f32>(length)?;
            gpu.dequantize(storage, bytes, v.view_mut())?;
            Ok(v)
        };
        gpu.rms_normalize(
            shape,
            state.hidden.view(),
            vector(9)?.view(),
            0.,
            s.epsilon,
            w.input.slice_mut(0..elements),
        )?;
        for part in 0..3 {
            let heads = if part == 0 { s.heads } else { s.key_heads };
            let n = rows * heads * s.head_width;
            gpu.multiply(
                weights.matrix(part)?,
                None,
                rows,
                w.input.slice(0..elements),
                DeviceSlice::new(&mut w.wide, 0, n),
                &mut w.scratch,
            )?;
            let target = match part {
                0 => w.query.slice_mut(0..n),
                1 => w.key.slice_mut(0..n),
                _ => {
                    let target = w.value.slice_mut(0..n);
                    gpu.apply(Function::Identity, w.wide.slice(0..n), target)?;
                    continue;
                }
            };
            gpu.rms_normalize_in_place(
                Rows {
                    rows: rows * heads,
                    width: s.head_width,
                },
                w.wide.slice_mut(0..n),
                vector(7 + part)?.view(),
                0.,
                s.epsilon,
            )?;
            gpu.rotate(
                rows,
                heads,
                s.head_width,
                RotaryLayout::Halves,
                w.wide.slice(0..n),
                state.cosine.view(),
                state.sine.view(),
                target,
            )?;
        }
        let q = rows * s.heads * s.head_width;
        let k = rows * s.key_heads * s.head_width;
        let problem = Attention {
            shape: self.attention_shape(rows),
            query: w.query.slice(0..q),
            key: w.key.slice(0..k),
            value: w.value.slice(0..k),
        };
        kernel.run(gpu, &problem, &mut w.scores, w.wide.slice_mut(0..q))?;
        gpu.apply(
            Function::Identity,
            w.wide.slice(0..q),
            w.input.slice_mut(0..q),
        )?;
        gpu.multiply(
            weights.matrix(3)?,
            None,
            rows,
            w.input.slice(0..q),
            DeviceSlice::new(&mut w.wide, 0, elements),
            &mut w.scratch,
        )?;
        gpu.scaled_add(
            shape,
            None,
            w.wide.slice(0..elements),
            state.hidden.view_mut(),
        )?;

        gpu.rms_normalize(
            shape,
            state.hidden.view(),
            vector(10)?.view(),
            0.,
            s.epsilon,
            w.input.slice_mut(0..elements),
        )?;
        let inner = rows * s.mlp_width;
        for (part, target) in [(4, &mut w.wide), (5, &mut w.projection)] {
            gpu.multiply(
                weights.matrix(part)?,
                None,
                rows,
                w.input.slice(0..elements),
                DeviceSlice::new(target, 0, inner),
                &mut w.scratch,
            )?;
        }
        gpu.gated_silu(
            w.wide.slice(0..inner),
            w.projection.slice(0..inner),
            w.product.slice_mut(0..inner),
        )?;
        gpu.multiply(
            weights.matrix(6)?,
            None,
            rows,
            w.product.slice(0..inner),
            DeviceSlice::new(&mut w.wide, 0, elements),
            &mut w.scratch,
        )?;
        gpu.scaled_add(
            shape,
            None,
            w.wide.slice(0..elements),
            state.hidden.view_mut(),
        )
    }
}

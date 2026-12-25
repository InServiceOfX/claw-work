//! The denoising transformer.
//!
//! Tokens of the prompt attend to themselves and to earlier prompt tokens only,
//! and are modulated by the time 0. Their activations therefore depend neither on
//! the image nor on the denoising step, and are computed once per prompt: a
//! [`Prefix`] keeps the keys and values of every block. Each denoising step then
//! evaluates the blocks on the image tokens alone, which attend to the prefix and
//! to each other.
//!
//! The residual stream, all normalizations and all sums are FP32; the factors of
//! the matrix products inside the blocks are BF16.

use crate::{
    AttentionKernel,
    rotary::{RotaryTable, image_positions, text_positions},
};
use anyhow::{Context as _, Result, ensure};
use claw_cuda::{
    Attention, AttentionShape, Bf16, BlockStore, BlockWeights, Context, DeviceBuffer, DeviceSlice,
    Function, Linear, LowRank, ProductScratch, RotaryLayout, Rows, Uploader, View,
};
use claw_tensors::{ModelFiles, StorageType};

const EPSILON: f32 = 1e-6;
const HEAD_WIDTH: usize = 128;
/// Components of a head that encode frame, height and width.
const AXES: [usize; 3] = [16, 56, 56];
const THETA: f64 = 10_000.;
const TIME_FREQUENCIES: usize = 128;

/// Tensors of a block. The first seven are matrices; adapters use their names.
const PARTS: [&str; 9] = [
    "attn.to_q",
    "attn.to_k",
    "attn.to_v",
    "attn.to_out.0",
    "img_mlp.gate_layer",
    "img_mlp.proj",
    "img_mlp.out",
    "attn.norm_q",
    "attn.norm_k",
];
const MATRICES: usize = 7;
const QUERY: usize = 0;
const KEY: usize = 1;
const VALUE: usize = 2;
const OUTPUT: usize = 3;
const GATE: usize = 4;
const PROJECTION: usize = 5;
const REDUCTION: usize = 6;
const QUERY_NORM: usize = 7;
const KEY_NORM: usize = 8;

/// Sizes of the network, read from the shapes of its tensors.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TransformerShape {
    pub channels: usize,
    pub width: usize,
    pub heads: usize,
    pub mlp_width: usize,
    pub text_width: usize,
    pub blocks: usize,
    /// Elements of the largest matrix that is not stored as BF16, or 0.
    pub quantized_elements: usize,
}

pub fn block_tensors(block: usize) -> Vec<String> {
    PARTS
        .iter()
        .map(|p| format!("transformer_blocks.{block}.{p}.weight"))
        .collect()
}

impl TransformerShape {
    pub fn of(files: &ModelFiles) -> Result<Self> {
        let matrix = |name: &str| -> Result<(usize, usize)> {
            let shape = &files.tensor(name)?.shape;
            ensure!(shape.len() == 2, "{name} is not a matrix");
            Ok((shape[0], shape[1]))
        };
        let (width, channels) = matrix("img_in.weight")?;
        let (mlp_width, _) = matrix("transformer_blocks.0.img_mlp.gate_layer.weight")?;
        let (_, text_width) = matrix("txt_in.in_layer.weight")?;
        let blocks = (0..)
            .take_while(|b| files.contains(&block_tensors(*b)[0]))
            .count();
        ensure!(
            width > 0 && width.is_multiple_of(HEAD_WIDTH),
            "the width {width} is not a multiple of {HEAD_WIDTH}"
        );
        let mut quantized_elements = 0;
        for block in 0..blocks {
            let names = block_tensors(block);
            let (w, m) = (width, mlp_width);
            let shapes = [[w, w], [w, w], [w, w], [w, w], [m, w], [m, w], [w, m]];
            for (name, shape) in names.iter().zip(shapes) {
                let tensor = files.tensor_with_shape(name, &shape)?;
                if tensor.storage_type != StorageType::Bf16 {
                    quantized_elements = quantized_elements.max(tensor.elements());
                }
            }
            for name in &names[MATRICES..] {
                files.tensor_with_shape(name, &[HEAD_WIDTH])?;
            }
        }
        Ok(Self {
            channels,
            width,
            heads: width / HEAD_WIDTH,
            mlp_width,
            text_width,
            blocks,
            quantized_elements,
        })
    }
}

/// Scales and gates of the blocks and of the output layer at one time.
pub struct Modulation {
    attention_scale: DeviceBuffer<f32>,
    /// tanh already applied, as for `mlp_gate`.
    attention_gate: DeviceBuffer<f32>,
    mlp_scale: DeviceBuffer<f32>,
    mlp_gate: DeviceBuffer<f32>,
    output_scale: DeviceBuffer<f32>,
}

/// cos(1000 t f_k) followed by sin(1000 t f_k), f_k = 10000^(-k/128).
pub fn time_features(time: f64) -> Vec<f32> {
    let angles: Vec<f64> = (0..TIME_FREQUENCIES)
        .map(|k| 1000. * time * 10_000f64.powf(-(k as f64) / TIME_FREQUENCIES as f64))
        .collect();
    let cosines = angles.iter().map(|a| a.cos() as f32);
    cosines
        .chain(angles.iter().map(|a| a.sin() as f32))
        .collect()
}

/// Modulation at each of `times`. The three matrices involved are needed only
/// here and are released on return.
pub fn modulations(
    gpu: &Context,
    files: &ModelFiles,
    uploader: &mut Uploader,
    times: &[f64],
) -> Result<Vec<Modulation>> {
    let width = TransformerShape::of(files)?.width;
    let first = uploader.load_f32(files, "time_text_embed.timestep_embedder.linear_1.weight")?;
    let second = uploader.load_f32(files, "time_text_embed.timestep_embedder.linear_2.weight")?;
    let blocks = uploader.load_f32(files, "modulation.1.weight")?;
    let output = uploader.load_f32(files, "norm_out.linear.weight")?;
    let map = |weight: &DeviceBuffer<f32>, x: &DeviceBuffer<f32>| {
        let shape = Linear {
            rows: 1,
            input_width: x.len(),
            output_width: weight.len() / x.len(),
        };
        let mut y = gpu.allocate::<f32>(shape.output_width)?;
        gpu.linear(shape, weight.view(), x.view(), 1., 0., y.view_mut())?;
        anyhow::Ok(y)
    };
    times
        .iter()
        .map(|time| {
            let mut h = map(&first, &gpu.upload(&time_features(*time))?)?;
            gpu.apply_in_place(Function::Silu, h.view_mut())?;
            let mut embedding = map(&second, &h)?;
            gpu.apply_in_place(Function::Silu, embedding.view_mut())?;
            let all = map(&blocks, &embedding)?;
            ensure!(all.len() == 4 * width, "unexpected modulation size");
            let part = |i: usize, function| {
                let mut y = gpu.allocate::<f32>(width)?;
                gpu.apply(
                    function,
                    all.slice(i * width..(i + 1) * width),
                    y.view_mut(),
                )?;
                anyhow::Ok(y)
            };
            Ok(Modulation {
                attention_scale: part(0, Function::Identity)?,
                attention_gate: part(1, Function::Tanh)?,
                mlp_scale: part(2, Function::Identity)?,
                mlp_gate: part(3, Function::Tanh)?,
                output_scale: map(&output, &embedding)?,
            })
        })
        .collect()
}

/// Map encoder states `[tokens, text_width]` to block inputs `[tokens, width]`:
/// normalize with scale weight + 1, then a two-layer network with GELU.
pub fn project_text(
    gpu: &Context,
    files: &ModelFiles,
    uploader: &mut Uploader,
    texts: &[&[f32]],
) -> Result<Vec<DeviceBuffer<f32>>> {
    let shape = TransformerShape::of(files)?;
    let scale = uploader.load_f32(files, "txt_in.text_norm.weight")?;
    let first = uploader.load_f32(files, "txt_in.in_layer.weight")?;
    let second = uploader.load_f32(files, "txt_in.out_layer.weight")?;
    texts
        .iter()
        .map(|text| {
            ensure!(
                !text.is_empty() && text.len().is_multiple_of(shape.text_width),
                "text states do not have width {}",
                shape.text_width
            );
            let rows = text.len() / shape.text_width;
            let mut x = gpu.upload(text)?;
            let r = Rows {
                rows,
                width: shape.text_width,
            };
            gpu.rms_normalize_in_place(r, x.view_mut(), scale.view(), 1., EPSILON)?;
            let mut inner = gpu.allocate::<f32>(rows * shape.width)?;
            let l = Linear {
                rows,
                input_width: shape.text_width,
                output_width: shape.width,
            };
            gpu.linear(l, first.view(), x.view(), 1., 0., inner.view_mut())?;
            gpu.apply_in_place(Function::GeluTanh, inner.view_mut())?;
            let mut y = gpu.allocate::<f32>(rows * shape.width)?;
            let l = Linear {
                input_width: shape.width,
                ..l
            };
            gpu.linear(l, second.view(), inner.view(), 1., 0., y.view_mut())?;
            Ok(y)
        })
        .collect()
}

/// Keys and values of the prompt tokens in every block.
pub struct Prefix {
    pub tokens: usize,
    /// `[blocks, tokens, width]`, rotated.
    keys: DeviceBuffer<Bf16>,
    values: DeviceBuffer<Bf16>,
}

impl Prefix {
    pub fn bytes(shape: &TransformerShape, tokens: usize) -> usize {
        4 * shape.blocks * tokens * shape.width
    }
}

struct Rotary {
    cosine: DeviceBuffer<f32>,
    sine: DeviceBuffer<f32>,
}

impl Rotary {
    fn upload(gpu: &Context, table: &RotaryTable) -> Result<Self> {
        Ok(Self {
            cosine: gpu.upload(&table.cosine)?,
            sine: gpu.upload(&table.sine)?,
        })
    }
}

/// Largest numbers of tokens for which a [`Transformer`] reserves memory.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Capacity {
    pub image_tokens: usize,
    pub prefix_tokens: usize,
    /// Tokens for which the two wide MLP arrays are held at once.
    pub mlp_strip: usize,
    pub attention: AttentionKernel,
}

impl Capacity {
    fn rows(&self) -> usize {
        self.image_tokens.max(self.prefix_tokens)
    }

    fn mlp_rows(&self) -> usize {
        self.mlp_strip.min(self.rows())
    }

    fn attention_shape(&self, shape: &TransformerShape) -> AttentionShape {
        AttentionShape {
            queries: self.rows(),
            keys: self.image_tokens + self.prefix_tokens,
            heads: shape.heads,
            key_heads: shape.heads,
            head_width: HEAD_WIDTH,
            causal_offset: None,
        }
    }

    fn wide_elements(&self, shape: &TransformerShape) -> usize {
        (self.rows() * shape.width).max(self.mlp_rows() * shape.mlp_width)
    }

    /// Device bytes of the arrays allocated by [`Workspace::new`].
    pub fn bytes(&self, shape: &TransformerShape, adapter_rank: usize) -> Result<usize> {
        let (rows, keys) = (self.rows(), self.image_tokens + self.prefix_tokens);
        let bf16 =
            2 * rows * shape.width + 2 * keys * shape.width + self.mlp_rows() * shape.mlp_width;
        let fp32 =
            rows * shape.width + self.wide_elements(shape) + self.mlp_rows() * shape.mlp_width;
        Ok(2 * bf16
            + 4 * fp32
            + ProductScratch::bytes(shape.quantized_elements, rows * adapter_rank)
            + self
                .attention
                .workspace_bytes(self.attention_shape(shape))?)
    }
}

struct Workspace {
    capacity: Capacity,
    /// Residual stream `[rows, width]`.
    hidden: DeviceBuffer<f32>,
    /// Input of the current matrix product.
    input: DeviceBuffer<Bf16>,
    query: DeviceBuffer<Bf16>,
    /// `[prefix + rows, width]`
    key: DeviceBuffer<Bf16>,
    value: DeviceBuffer<Bf16>,
    /// Matrix-product outputs; `wide` serves attention and the MLP.
    wide: DeviceBuffer<f32>,
    projection: DeviceBuffer<f32>,
    product: DeviceBuffer<Bf16>,
    scratch: ProductScratch,
    scores: Option<DeviceBuffer<u8>>,
}

impl Workspace {
    fn new(
        gpu: &Context,
        shape: &TransformerShape,
        capacity: Capacity,
        adapter_rank: usize,
    ) -> Result<Self> {
        let rows = capacity.rows();
        let keys = capacity.image_tokens + capacity.prefix_tokens;
        let mlp = capacity.mlp_rows() * shape.mlp_width;
        let scores = capacity
            .attention
            .workspace_bytes(capacity.attention_shape(shape))?;
        Ok(Self {
            capacity,
            hidden: gpu.allocate(rows * shape.width)?,
            input: gpu.allocate(rows * shape.width)?,
            query: gpu.allocate(rows * shape.width)?,
            key: gpu.allocate(keys * shape.width)?,
            value: gpu.allocate(keys * shape.width)?,
            wide: gpu.allocate(capacity.wide_elements(shape))?,
            projection: gpu.allocate(mlp)?,
            product: gpu.allocate(mlp)?,
            scratch: ProductScratch::new(gpu, shape.quantized_elements, rows * adapter_rank)?,
            scores: (scores > 0).then(|| gpu.allocate(scores)).transpose()?,
        })
    }
}

/// Low-rank corrections, for each block and each of its seven matrices.
pub struct Adapter {
    pub rank: usize,
    parts: Vec<[Option<LowRank>; MATRICES]>,
}

impl Adapter {
    /// (rank, device bytes) of the adapter in `files`.
    pub fn size(files: &ModelFiles) -> Result<(usize, usize)> {
        let rank = files
            .tensors()
            .filter(|t| t.name.ends_with(".lora_A.weight"))
            .map(|t| t.shape[0])
            .max()
            .context("the adapter file has no lora_A tensors")?;
        Ok((rank, files.tensors().map(|t| 2 * t.elements()).sum()))
    }

    pub fn load(
        files: &ModelFiles,
        uploader: &mut Uploader,
        shape: &TransformerShape,
        strength: f32,
    ) -> Result<Self> {
        let (rank, _) = Self::size(files)?;
        let mut used = 0;
        let mut parts = Vec::with_capacity(shape.blocks);
        for block in 0..shape.blocks {
            let mut row = [const { None }; MATRICES];
            for (part, entry) in PARTS[..MATRICES].iter().zip(&mut row) {
                let name = |side: &str| {
                    format!("transformer.transformer_blocks.{block}.{part}.lora_{side}.weight")
                };
                if !files.contains(&name("A")) {
                    continue;
                }
                let (down, up) = (files.tensor(&name("A"))?, files.tensor(&name("B"))?);
                let rank = down.shape[0];
                let (input, output) = match *part {
                    "img_mlp.gate_layer" | "img_mlp.proj" => (shape.width, shape.mlp_width),
                    "img_mlp.out" => (shape.mlp_width, shape.width),
                    _ => (shape.width, shape.width),
                };
                ensure!(
                    down.shape == [rank, input] && up.shape == [output, rank],
                    "adapter shapes of {} do not fit the model",
                    name("A")
                );
                *entry = Some(LowRank {
                    rank,
                    strength,
                    down: uploader.load_bf16(files, &name("A"))?,
                    up: uploader.load_bf16(files, &name("B"))?,
                });
                used += 2;
            }
            parts.push(row);
        }
        let present = files.tensors().count();
        ensure!(
            used == present,
            "the adapter has {present} tensors, of which {used} fit this model"
        );
        Ok(Self { rank, parts })
    }
}

/// Which tokens a pass over the blocks evaluates.
enum Pass<'a> {
    /// Prompt tokens; their keys and values are stored.
    Prompt(&'a mut Prefix),
    /// Image tokens, which also attend to the stored prompt tokens.
    Image(&'a Prefix),
}

/// The blocks and the input and output layers for image tokens.
pub struct Transformer {
    gpu: Context,
    shape: TransformerShape,
    blocks: BlockStore,
    adapter: Option<Adapter>,
    image_input: DeviceBuffer<f32>,
    image_output: DeviceBuffer<f32>,
    workspace: Workspace,
    rotary: Option<((usize, usize, usize), Rotary)>,
}

impl Transformer {
    /// Device bytes besides blocks, adapter, prefixes and workspace.
    pub fn fixed_bytes(shape: &TransformerShape, image_tokens: usize) -> usize {
        // Input and output layers, the rotary tables and one modulation set.
        8 * shape.channels * shape.width + 4 * image_tokens * HEAD_WIDTH
    }

    #[allow(clippy::too_many_arguments)]
    pub fn load(
        gpu: &Context,
        files: &ModelFiles,
        uploader: &mut Uploader,
        adapter: Option<Adapter>,
        streamed: &[usize],
        capacity: Capacity,
        keep_cached: bool,
        progress: impl FnMut(usize, usize),
    ) -> Result<Self> {
        let shape = TransformerShape::of(files)?;
        let names: Vec<Vec<String>> = (0..shape.blocks).map(block_tensors).collect();
        let rank = adapter.as_ref().map_or(0, |a| a.rank);
        Ok(Self {
            // Working memory first, so that a plan that does not fit fails early.
            workspace: Workspace::new(gpu, &shape, capacity, rank)?,
            image_input: uploader.load_f32(files, "img_in.weight")?,
            image_output: uploader.load_f32(files, "proj_out.weight")?,
            blocks: BlockStore::load(gpu, files, &names, streamed, keep_cached, progress)?,
            gpu: gpu.clone(),
            shape,
            adapter,
            rotary: None,
        })
    }

    pub fn shape(&self) -> &TransformerShape {
        &self.shape
    }

    /// Evaluate the prompt tokens once. `text` is a result of [`project_text`] and
    /// `modulation` belongs to the time 0.
    pub fn prefix(&mut self, text: View<'_, f32>, modulation: &Modulation) -> Result<Prefix> {
        let width = self.shape.width;
        ensure!(
            text.len().is_multiple_of(width),
            "text input has the wrong width"
        );
        let tokens = text.len() / width;
        ensure!(
            tokens > 0 && tokens <= self.workspace.capacity.prefix_tokens,
            "{tokens} prompt tokens exceed the reserved {}",
            self.workspace.capacity.prefix_tokens
        );
        let mut prefix = Prefix {
            tokens,
            keys: self.gpu.allocate(self.shape.blocks * tokens * width)?,
            values: self.gpu.allocate(self.shape.blocks * tokens * width)?,
        };
        let table = RotaryTable::new(AXES, THETA, text_positions(tokens));
        let rotary = Rotary::upload(&self.gpu, &table)?;
        self.gpu
            .copy(text, self.workspace.hidden.slice_mut(0..tokens * width))?;
        self.evaluate(tokens, &rotary, modulation, Pass::Prompt(&mut prefix))?;
        self.gpu.synchronize()?;
        Ok(prefix)
    }

    /// Velocity `[height * width, channels]` of the latent array `x` of that shape.
    pub fn velocity(
        &mut self,
        x: View<'_, f32>,
        (height, width): (usize, usize),
        modulation: &Modulation,
        prefix: &Prefix,
        velocity: &mut DeviceBuffer<f32>,
    ) -> Result<()> {
        let rows = height * width;
        ensure!(
            rows > 0 && rows <= self.workspace.capacity.image_tokens,
            "{rows} image tokens exceed the reserved {}",
            self.workspace.capacity.image_tokens
        );
        let place = (prefix.tokens, height, width);
        let rotary = match self.rotary.take() {
            Some((at, rotary)) if at == place => rotary,
            _ => {
                let positions = image_positions(prefix.tokens, height, width);
                Rotary::upload(&self.gpu, &RotaryTable::new(AXES, THETA, positions))?
            }
        };
        let s = self.shape;
        let elements = rows * s.width;
        let enter = Linear {
            rows,
            input_width: s.channels,
            output_width: s.width,
        };
        self.gpu.linear(
            enter,
            self.image_input.view(),
            x,
            1.,
            0.,
            self.workspace.hidden.slice_mut(0..elements),
        )?;
        self.evaluate(rows, &rotary, modulation, Pass::Image(prefix))?;
        self.rotary = Some((place, rotary));
        let w = &mut self.workspace;
        self.gpu.layer_normalize(
            Rows {
                rows,
                width: s.width,
            },
            w.hidden.slice(0..elements),
            Some(modulation.output_scale.view()),
            EPSILON,
            w.wide.slice_mut(0..elements),
        )?;
        let leave = Linear {
            rows,
            input_width: s.width,
            output_width: s.channels,
        };
        self.gpu.linear(
            leave,
            self.image_output.view(),
            w.wide.slice(0..elements),
            1.,
            0.,
            velocity.view_mut(),
        )
    }

    /// All blocks on the `rows` tokens held in the residual stream.
    fn evaluate(
        &mut self,
        rows: usize,
        rotary: &Rotary,
        modulation: &Modulation,
        mut pass: Pass<'_>,
    ) -> Result<()> {
        for block in 0..self.shape.blocks {
            let weights = self.blocks.begin(block)?;
            let adapters = self.adapter.as_ref().map(|a| &a.parts[block]);
            let evaluation = Evaluation {
                gpu: &self.gpu,
                shape: &self.shape,
                weights,
                adapters,
                rows,
                block,
            };
            evaluation.attention(&mut self.workspace, rotary, modulation, &mut pass)?;
            evaluation.mlp(&mut self.workspace, modulation)?;
            self.blocks.finish(block)?;
        }
        Ok(())
    }
}

/// One block applied to the residual stream.
struct Evaluation<'a> {
    gpu: &'a Context,
    shape: &'a TransformerShape,
    weights: BlockWeights<'a>,
    adapters: Option<&'a [Option<LowRank>; MATRICES]>,
    rows: usize,
    block: usize,
}

impl Evaluation<'_> {
    fn adapter(&self, part: usize) -> Option<&LowRank> {
        self.adapters.and_then(|a| a[part].as_ref())
    }

    /// h += tanh(g) * O(attention(LN(h) (1 + s)))
    fn attention(
        &self,
        w: &mut Workspace,
        rotary: &Rotary,
        modulation: &Modulation,
        pass: &mut Pass<'_>,
    ) -> Result<()> {
        let (gpu, rows, width) = (self.gpu, self.rows, self.shape.width);
        let elements = rows * width;
        let shape = Rows { rows, width };
        gpu.layer_normalize(
            shape,
            w.hidden.slice(0..elements),
            Some(modulation.attention_scale.view()),
            EPSILON,
            w.input.slice_mut(0..elements),
        )?;
        let before = match pass {
            Pass::Prompt(_) => 0,
            Pass::Image(prefix) => prefix.tokens * width,
        };
        for part in [QUERY, KEY, VALUE] {
            gpu.multiply(
                self.weights.matrix(part)?,
                self.adapter(part),
                rows,
                w.input.slice(0..elements),
                DeviceSlice::new(&mut w.wide, 0, elements),
                &mut w.scratch,
            )?;
            let (target, norm) = match part {
                QUERY => (w.query.slice_mut(0..elements), Some(QUERY_NORM)),
                KEY => (w.key.slice_mut(before..before + elements), Some(KEY_NORM)),
                _ => (w.value.slice_mut(before..before + elements), None),
            };
            let Some(norm) = norm else {
                gpu.apply(Function::Identity, w.wide.slice(0..elements), target)?;
                continue;
            };
            let heads = Rows {
                rows: rows * self.shape.heads,
                width: HEAD_WIDTH,
            };
            let scale = self.weights.vector_f32(norm)?;
            gpu.rms_normalize_in_place(heads, w.wide.slice_mut(0..elements), scale, 0., EPSILON)?;
            gpu.rotate(
                rows,
                self.shape.heads,
                HEAD_WIDTH,
                RotaryLayout::Adjacent,
                w.wide.slice(0..elements),
                rotary.cosine.view(),
                rotary.sine.view(),
                target,
            )?;
        }
        let causal_offset = match pass {
            Pass::Prompt(prefix) => {
                let range = self.block * elements..(self.block + 1) * elements;
                gpu.copy(
                    w.key.slice(0..elements),
                    prefix.keys.slice_mut(range.clone()),
                )?;
                gpu.copy(w.value.slice(0..elements), prefix.values.slice_mut(range))?;
                Some(0)
            }
            Pass::Image(prefix) => {
                let range = self.block * before..(self.block + 1) * before;
                gpu.copy(prefix.keys.slice(range.clone()), w.key.slice_mut(0..before))?;
                gpu.copy(prefix.values.slice(range), w.value.slice_mut(0..before))?;
                None
            }
        };
        let problem = Attention {
            shape: AttentionShape {
                queries: rows,
                keys: before / width + rows,
                heads: self.shape.heads,
                key_heads: self.shape.heads,
                head_width: HEAD_WIDTH,
                causal_offset,
            },
            query: w.query.slice(0..elements),
            key: w.key.slice(0..before + elements),
            value: w.value.slice(0..before + elements),
        };
        w.capacity
            .attention
            .run(gpu, &problem, &mut w.scores, w.wide.slice_mut(0..elements))?;
        gpu.apply(
            Function::Identity,
            w.wide.slice(0..elements),
            w.input.slice_mut(0..elements),
        )?;
        gpu.multiply(
            self.weights.matrix(OUTPUT)?,
            self.adapter(OUTPUT),
            rows,
            w.input.slice(0..elements),
            DeviceSlice::new(&mut w.wide, 0, elements),
            &mut w.scratch,
        )?;
        gpu.scaled_add(
            shape,
            Some(modulation.attention_gate.view()),
            w.wide.slice(0..elements),
            w.hidden.slice_mut(0..elements),
        )
    }

    /// h += tanh(g) * R(silu(G x) P x), x = LN(h) (1 + s)
    fn mlp(&self, w: &mut Workspace, modulation: &Modulation) -> Result<()> {
        let (gpu, width) = (self.gpu, self.shape.width);
        let elements = self.rows * width;
        gpu.layer_normalize(
            Rows {
                rows: self.rows,
                width,
            },
            w.hidden.slice(0..elements),
            Some(modulation.mlp_scale.view()),
            EPSILON,
            w.input.slice_mut(0..elements),
        )?;
        let strip = w.capacity.mlp_rows();
        for start in (0..self.rows).step_by(strip) {
            let rows = strip.min(self.rows - start);
            let inner = rows * self.shape.mlp_width;
            let range = start * width..(start + rows) * width;
            gpu.multiply(
                self.weights.matrix(GATE)?,
                self.adapter(GATE),
                rows,
                w.input.slice(range.clone()),
                DeviceSlice::new(&mut w.wide, 0, inner),
                &mut w.scratch,
            )?;
            gpu.multiply(
                self.weights.matrix(PROJECTION)?,
                self.adapter(PROJECTION),
                rows,
                w.input.slice(range.clone()),
                DeviceSlice::new(&mut w.projection, 0, inner),
                &mut w.scratch,
            )?;
            gpu.gated_silu(
                w.wide.slice(0..inner),
                w.projection.slice(0..inner),
                w.product.slice_mut(0..inner),
            )?;
            gpu.multiply(
                self.weights.matrix(REDUCTION)?,
                self.adapter(REDUCTION),
                rows,
                w.product.slice(0..inner),
                DeviceSlice::new(&mut w.wide, 0, rows * width),
                &mut w.scratch,
            )?;
            gpu.scaled_add(
                Rows { rows, width },
                Some(modulation.mlp_gate.view()),
                w.wide.slice(0..rows * width),
                w.hidden.slice_mut(range),
            )?;
        }
        Ok(())
    }
}

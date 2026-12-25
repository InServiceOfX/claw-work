//! One method per kernel of the C interface, with its shape checks.

use crate::{Bf16, Context, Element, View, ViewMut, context::check, ffi};
use anyhow::{Context as _, Result, ensure};
use claw_tensors::StorageType;
use std::ffi::{c_int, c_long};

/// `rows` vectors of `width` values.
#[derive(Debug, Clone, Copy)]
pub struct Rows {
    pub rows: usize,
    pub width: usize,
}

impl Rows {
    fn elements(self) -> usize {
        self.rows * self.width
    }
}

/// A linear map R^input_width -> R^output_width applied to `rows` vectors.
#[derive(Debug, Clone, Copy)]
pub struct Linear {
    pub rows: usize,
    pub input_width: usize,
    pub output_width: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Function {
    Identity = 0,
    Silu = 1,
    GeluTanh = 2,
    Tanh = 3,
}

/// Which coordinates of a head form the plane number k.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RotaryLayout {
    /// (2k, 2k + 1)
    Adjacent = 0,
    /// (k, k + head_width / 2)
    Halves = 1,
}

#[derive(Debug, Clone, Copy)]
pub struct AttentionShape {
    pub queries: usize,
    pub keys: usize,
    pub heads: usize,
    /// Number of key and value heads, a divisor of `heads`.
    pub key_heads: usize,
    pub head_width: usize,
    /// `Some(m)`: query q sees the keys k <= q + m only.
    pub causal_offset: Option<usize>,
}

/// Arrays of an attention problem: queries `[queries, heads * head_width]`, keys
/// and values `[keys, key_heads * head_width]`.
pub struct Attention<'a, T: Element> {
    pub shape: AttentionShape,
    pub query: View<'a, T>,
    pub key: View<'a, T>,
    pub value: View<'a, T>,
}

impl AttentionShape {
    /// Bytes needed to materialize the scores of `query_strip` queries.
    pub fn workspace_bytes<T: Element>(&self, query_strip: usize) -> Result<usize> {
        let mut bytes = 0;
        // SAFETY: valid output pointer.
        check(unsafe {
            ffi::claw_attention_workspace(
                code::<T>()?,
                self.heads,
                query_strip,
                self.keys,
                &mut bytes,
            )
        })?;
        Ok(bytes)
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Convolution {
    pub height: usize,
    pub width: usize,
    pub input_channels: usize,
    pub output_channels: usize,
    /// Side of the square kernel, odd.
    pub kernel: usize,
    /// 1, or 2 to enlarge the input by nearest neighbor first.
    pub upsample: usize,
}

fn code<T: Element>() -> Result<c_int> {
    T::CODE.context("a floating-point element type is required")
}

fn expect(name: &str, length: usize, wanted: usize) -> Result<()> {
    ensure!(
        length == wanted,
        "{name} holds {length} values, {wanted} required"
    );
    Ok(())
}

// SAFETY for every `unsafe` block below: the context is valid, the pointers come
// from live device buffers whose lengths were compared with the extents that the
// kernel reads and writes, and mutable views exclude aliasing.
impl Context {
    pub fn dequantize<T: Element>(
        &self,
        storage: StorageType,
        source: View<'_, u8>,
        destination: ViewMut<'_, T>,
    ) -> Result<()> {
        let elements = destination.length;
        expect("quantized source", source.length, storage.bytes(elements)?)?;
        check(unsafe {
            ffi::claw_dequantize(
                self.raw(),
                storage.ggml_id() as c_int,
                source.pointer.cast(),
                code::<T>()?,
                destination.pointer.cast(),
                elements,
            )
        })
    }

    /// y = beta y + alpha W x for each row.
    pub fn linear<T: Element>(
        &self,
        shape: Linear,
        weight: View<'_, T>,
        x: View<'_, T>,
        alpha: f32,
        beta: f32,
        y: ViewMut<'_, f32>,
    ) -> Result<()> {
        expect(
            "weight",
            weight.length,
            shape.input_width * shape.output_width,
        )?;
        expect("linear input", x.length, shape.rows * shape.input_width)?;
        expect("linear output", y.length, shape.rows * shape.output_width)?;
        check(unsafe {
            ffi::claw_linear(
                self.raw(),
                code::<T>()?,
                shape.rows,
                shape.input_width,
                shape.output_width,
                weight.pointer.cast(),
                x.pointer.cast(),
                alpha,
                beta,
                y.pointer,
            )
        })
    }

    /// x / sqrt(mean x^2 + epsilon) * (scale + scale_offset), row by row.
    pub fn rms_normalize<T: Element>(
        &self,
        shape: Rows,
        x: View<'_, f32>,
        scale: View<'_, f32>,
        scale_offset: f32,
        epsilon: f32,
        y: ViewMut<'_, T>,
    ) -> Result<()> {
        expect("normalization input", x.length, shape.elements())?;
        expect("normalization scale", scale.length, shape.width)?;
        expect("normalization output", y.length, shape.elements())?;
        check(unsafe {
            ffi::claw_rms_normalize(
                self.raw(),
                shape.rows,
                shape.width,
                x.pointer,
                scale.pointer,
                scale_offset,
                epsilon,
                code::<T>()?,
                y.pointer.cast(),
            )
        })
    }

    /// As [`Self::rms_normalize`], overwriting x.
    pub fn rms_normalize_in_place(
        &self,
        shape: Rows,
        x: ViewMut<'_, f32>,
        scale: View<'_, f32>,
        scale_offset: f32,
        epsilon: f32,
    ) -> Result<()> {
        expect("normalization input", x.length, shape.elements())?;
        expect("normalization scale", scale.length, shape.width)?;
        // The kernel reads a value before the same lane overwrites it, after all
        // sums have been formed.
        check(unsafe {
            ffi::claw_rms_normalize(
                self.raw(),
                shape.rows,
                shape.width,
                x.pointer,
                scale.pointer,
                scale_offset,
                epsilon,
                0,
                x.pointer.cast(),
            )
        })
    }

    /// (x - mean) / sqrt(variance + epsilon) * (1 + scale), row by row.
    pub fn layer_normalize<T: Element>(
        &self,
        shape: Rows,
        x: View<'_, f32>,
        scale: Option<View<'_, f32>>,
        epsilon: f32,
        y: ViewMut<'_, T>,
    ) -> Result<()> {
        expect("normalization input", x.length, shape.elements())?;
        if let Some(scale) = scale {
            expect("normalization scale", scale.length, shape.width)?;
        }
        expect("normalization output", y.length, shape.elements())?;
        check(unsafe {
            ffi::claw_layer_normalize(
                self.raw(),
                shape.rows,
                shape.width,
                x.pointer,
                scale.map_or(std::ptr::null(), |s| s.pointer),
                epsilon,
                code::<T>()?,
                y.pointer.cast(),
            )
        })
    }

    /// Rotate `heads` vectors of `head_width` values per row by tabulated angles.
    #[allow(clippy::too_many_arguments)]
    pub fn rotate<T: Element>(
        &self,
        rows: usize,
        heads: usize,
        head_width: usize,
        layout: RotaryLayout,
        x: View<'_, f32>,
        cosine: View<'_, f32>,
        sine: View<'_, f32>,
        y: ViewMut<'_, T>,
    ) -> Result<()> {
        let elements = rows * heads * head_width;
        expect("rotary input", x.length, elements)?;
        expect("rotary cosine", cosine.length, rows * head_width / 2)?;
        expect("rotary sine", sine.length, rows * head_width / 2)?;
        expect("rotary output", y.length, elements)?;
        check(unsafe {
            ffi::claw_rotate(
                self.raw(),
                rows,
                heads,
                head_width,
                layout as c_int,
                x.pointer,
                cosine.pointer,
                sine.pointer,
                code::<T>()?,
                y.pointer.cast(),
            )
        })
    }

    /// Attention through a score matrix in `workspace`, `query_strip` queries at
    /// a time.
    pub fn attention_materialized<T: Element>(
        &self,
        problem: &Attention<'_, T>,
        query_strip: usize,
        workspace: ViewMut<'_, u8>,
        output: ViewMut<'_, f32>,
    ) -> Result<()> {
        let s = problem.shape;
        check_attention(problem, &output)?;
        check(unsafe {
            ffi::claw_attention_materialized(
                self.raw(),
                code::<T>()?,
                s.queries,
                s.keys,
                s.heads,
                s.key_heads,
                s.head_width,
                s.causal_offset.map_or(-1, |m| m as c_long),
                problem.query.pointer.cast(),
                problem.key.pointer.cast(),
                problem.value.pointer.cast(),
                output.pointer,
                query_strip,
                workspace.pointer.cast(),
                workspace.length,
            )
        })
    }

    /// Attention whose scores stay in shared memory. The head width must be 128.
    pub fn attention_fused(
        &self,
        problem: &Attention<'_, Bf16>,
        output: ViewMut<'_, f32>,
    ) -> Result<()> {
        let s = problem.shape;
        check_attention(problem, &output)?;
        check(unsafe {
            ffi::claw_attention_fused(
                self.raw(),
                s.queries,
                s.keys,
                s.heads,
                s.key_heads,
                s.head_width,
                s.causal_offset.map_or(-1, |m| m as c_long),
                problem.query.pointer.cast(),
                problem.key.pointer.cast(),
                problem.value.pointer.cast(),
                output.pointer,
            )
        })
    }

    pub fn apply<T: Element>(
        &self,
        function: Function,
        x: View<'_, f32>,
        y: ViewMut<'_, T>,
    ) -> Result<()> {
        expect("function output", y.length, x.length)?;
        check(unsafe {
            ffi::claw_apply(
                self.raw(),
                function as c_int,
                x.length,
                x.pointer,
                code::<T>()?,
                y.pointer.cast(),
            )
        })
    }

    pub fn apply_in_place(&self, function: Function, x: ViewMut<'_, f32>) -> Result<()> {
        check(unsafe {
            ffi::claw_apply(
                self.raw(),
                function as c_int,
                x.length,
                x.pointer,
                0,
                x.pointer.cast(),
            )
        })
    }

    /// y = silu(gate) * x, element by element.
    pub fn gated_silu<T: Element>(
        &self,
        gate: View<'_, f32>,
        x: View<'_, f32>,
        y: ViewMut<'_, T>,
    ) -> Result<()> {
        expect("gate", gate.length, x.length)?;
        expect("gated output", y.length, x.length)?;
        check(unsafe {
            ffi::claw_gated_silu(
                self.raw(),
                x.length,
                gate.pointer,
                x.pointer,
                code::<T>()?,
                y.pointer.cast(),
            )
        })
    }

    /// y += scale * x, `scale` depending on the column; `None` means 1.
    pub fn scaled_add(
        &self,
        shape: Rows,
        scale: Option<View<'_, f32>>,
        x: View<'_, f32>,
        y: ViewMut<'_, f32>,
    ) -> Result<()> {
        if let Some(scale) = scale {
            expect("scale", scale.length, shape.width)?;
        }
        expect("addend", x.length, shape.elements())?;
        expect("sum", y.length, shape.elements())?;
        check(unsafe {
            ffi::claw_scaled_add(
                self.raw(),
                shape.rows,
                shape.width,
                scale.map_or(std::ptr::null(), |s| s.pointer),
                x.pointer,
                y.pointer,
            )
        })
    }

    /// y = x * scale + shift, both depending on the column.
    pub fn affine(
        &self,
        shape: Rows,
        scale: View<'_, f32>,
        shift: View<'_, f32>,
        x: View<'_, f32>,
        y: ViewMut<'_, f32>,
    ) -> Result<()> {
        expect("scale", scale.length, shape.width)?;
        expect("shift", shift.length, shape.width)?;
        expect("affine input", x.length, shape.elements())?;
        expect("affine output", y.length, shape.elements())?;
        check(unsafe {
            ffi::claw_affine(
                self.raw(),
                shape.rows,
                shape.width,
                scale.pointer,
                shift.pointer,
                x.pointer,
                y.pointer,
            )
        })
    }

    /// Weight layout `[output_channels, kernel, kernel, input_channels]`.
    pub fn convolve(
        &self,
        shape: Convolution,
        weight: View<'_, f32>,
        bias: Option<View<'_, f32>>,
        x: View<'_, f32>,
        workspace: ViewMut<'_, f32>,
        y: ViewMut<'_, f32>,
    ) -> Result<()> {
        let c = shape;
        let pixels = c.height * c.width;
        expect(
            "convolution weight",
            weight.length,
            c.output_channels * c.kernel * c.kernel * c.input_channels,
        )?;
        if let Some(bias) = bias {
            expect("convolution bias", bias.length, c.output_channels)?;
        }
        expect("convolution input", x.length, pixels * c.input_channels)?;
        expect(
            "convolution output",
            y.length,
            pixels * c.upsample * c.upsample * c.output_channels,
        )?;
        check(unsafe {
            ffi::claw_convolve(
                self.raw(),
                c.height,
                c.width,
                c.input_channels,
                c.output_channels,
                c.kernel,
                c.upsample,
                weight.pointer,
                bias.map_or(std::ptr::null(), |b| b.pointer),
                x.pointer,
                y.pointer,
                workspace.pointer,
                workspace.length,
            )
        })
    }

    /// Add the channel-to-space copy of x `[height, width, input_channels]` to y
    /// `[2 height, 2 width, output_channels]`.
    pub fn duplicate_upsample_add(
        &self,
        size: (usize, usize),
        input_channels: usize,
        output_channels: usize,
        time_factor: usize,
        x: View<'_, f32>,
        y: ViewMut<'_, f32>,
    ) -> Result<()> {
        let (height, width) = size;
        expect("shortcut input", x.length, height * width * input_channels)?;
        expect(
            "shortcut output",
            y.length,
            4 * height * width * output_channels,
        )?;
        check(unsafe {
            ffi::claw_duplicate_upsample_add(
                self.raw(),
                height,
                width,
                input_channels,
                output_channels,
                time_factor,
                x.pointer,
                y.pointer,
            )
        })
    }

    /// Output of the Philox4x32-10 generator, four words per block.
    pub fn philox_bits(&self, seed: u64, sequence: u64, output: ViewMut<'_, u32>) -> Result<()> {
        ensure!(
            output.length.is_multiple_of(4),
            "a Philox block has four words"
        );
        check(unsafe {
            ffi::claw_philox_bits(
                self.raw(),
                seed,
                sequence,
                output.length / 4,
                output.pointer,
            )
        })
    }

    /// Standard normal values; value i depends on (seed, sequence, i) only.
    pub fn normal(&self, seed: u64, sequence: u64, output: ViewMut<'_, f32>) -> Result<()> {
        check(unsafe {
            ffi::claw_philox_normal(self.raw(), seed, sequence, output.length, output.pointer)
        })
    }

    /// x += step * v, v = without + guidance (with - without), or v = with.
    pub fn euler_step(
        &self,
        step: f32,
        guidance: f32,
        with_prompt: View<'_, f32>,
        without_prompt: Option<View<'_, f32>>,
        x: ViewMut<'_, f32>,
    ) -> Result<()> {
        expect("velocity", with_prompt.length, x.length)?;
        if let Some(v) = without_prompt {
            expect("unconditional velocity", v.length, x.length)?;
        }
        check(unsafe {
            ffi::claw_euler_step(
                self.raw(),
                x.length,
                step,
                guidance,
                with_prompt.pointer,
                without_prompt.map_or(std::ptr::null(), |v| v.pointer),
                x.pointer,
            )
        })
    }
}

fn check_attention<T: Element>(
    problem: &Attention<'_, T>,
    output: &ViewMut<'_, f32>,
) -> Result<()> {
    let s = problem.shape;
    let query_elements = s.queries * s.heads * s.head_width;
    let key_elements = s.keys * s.key_heads * s.head_width;
    expect("queries", problem.query.length, query_elements)?;
    expect("keys", problem.key.length, key_elements)?;
    expect("values", problem.value.length, key_elements)?;
    expect("attention output", output.length, query_elements)
}

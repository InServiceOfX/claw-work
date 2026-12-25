//! Sequential CPU routines written from the formulas, for tests.
//!
//! They accumulate in FP64 and share no code with the kernels. Arrays have the
//! layouts documented in `native/Include/claw_cuda.h`.

use crate::{AttentionShape, Convolution, Function, Linear, RotaryLayout, Rows};

pub fn linear(s: Linear, weight: &[f32], x: &[f32], alpha: f32, beta: f32, y: &[f32]) -> Vec<f32> {
    let mut out = Vec::with_capacity(y.len());
    for r in 0..s.rows {
        for i in 0..s.output_width {
            let sum: f64 = (0..s.input_width)
                .map(|j| {
                    f64::from(weight[i * s.input_width + j]) * f64::from(x[r * s.input_width + j])
                })
                .sum();
            let old = f64::from(y[r * s.output_width + i]);
            out.push((f64::from(beta) * old + f64::from(alpha) * sum) as f32);
        }
    }
    out
}

pub fn rms_normalize(s: Rows, x: &[f32], scale: &[f32], offset: f32, epsilon: f32) -> Vec<f32> {
    x.chunks_exact(s.width)
        .flat_map(|row| {
            let mean = row.iter().map(|v| f64::from(*v).powi(2)).sum::<f64>() / s.width as f64;
            let norm = (mean + f64::from(epsilon)).sqrt();
            row.iter()
                .zip(scale)
                .map(move |(v, g)| (f64::from(*v) / norm * f64::from(g + offset)) as f32)
        })
        .collect()
}

pub fn layer_normalize(s: Rows, x: &[f32], scale: Option<&[f32]>, epsilon: f32) -> Vec<f32> {
    let mut out = Vec::with_capacity(x.len());
    for row in x.chunks_exact(s.width) {
        let n = s.width as f64;
        let mean = row.iter().map(|v| f64::from(*v)).sum::<f64>() / n;
        let variance = row
            .iter()
            .map(|v| (f64::from(*v) - mean).powi(2))
            .sum::<f64>()
            / n;
        let deviation = (variance + f64::from(epsilon)).sqrt();
        for (c, v) in row.iter().enumerate() {
            let factor = scale.map_or(1., |g| 1. + f64::from(g[c]));
            out.push(((f64::from(*v) - mean) / deviation * factor) as f32);
        }
    }
    out
}

pub fn rotate(
    rows: usize,
    heads: usize,
    head_width: usize,
    layout: RotaryLayout,
    x: &[f32],
    cosine: &[f32],
    sine: &[f32],
) -> Vec<f32> {
    let pairs = head_width / 2;
    let mut out = vec![0.; x.len()];
    for r in 0..rows {
        for h in 0..heads {
            let start = (r * heads + h) * head_width;
            for k in 0..pairs {
                let (i, j) = match layout {
                    RotaryLayout::Adjacent => (start + 2 * k, start + 2 * k + 1),
                    RotaryLayout::Halves => (start + k, start + k + pairs),
                };
                let (c, s) = (
                    f64::from(cosine[r * pairs + k]),
                    f64::from(sine[r * pairs + k]),
                );
                let (a, b) = (f64::from(x[i]), f64::from(x[j]));
                out[i] = (a * c - b * s) as f32;
                out[j] = (a * s + b * c) as f32;
            }
        }
    }
    out
}

/// softmax_k(<query[q, h], key[k, g]> / sqrt(head_width)) in `[queries, heads, keys]`,
/// zero for the keys that a query does not see.
pub fn attention_weights(s: AttentionShape, query: &[f32], key: &[f32]) -> Vec<f64> {
    let d = s.head_width;
    let sharing = s.heads / s.key_heads;
    let mut out = vec![0f64; s.queries * s.heads * s.keys];
    for (row, weights) in out.chunks_exact_mut(s.keys).enumerate() {
        let (q, h) = (row / s.heads, row % s.heads);
        let visible = s.causal_offset.map_or(s.keys, |m| s.keys.min(q + m + 1));
        let query = &query[row * d..][..d];
        let weights = &mut weights[..visible];
        for (k, score) in weights.iter_mut().enumerate() {
            let key = &key[(k * s.key_heads + h / sharing) * d..][..d];
            let products = query.iter().zip(key);
            let dot: f64 = products.map(|(a, b)| f64::from(*a) * f64::from(*b)).sum();
            *score = dot / (d as f64).sqrt();
        }
        let maximum = weights.iter().copied().fold(f64::NEG_INFINITY, f64::max);
        weights.iter_mut().for_each(|v| *v = (*v - maximum).exp());
        let total: f64 = weights.iter().sum();
        weights.iter_mut().for_each(|v| *v /= total);
    }
    out
}

pub fn attention(s: AttentionShape, query: &[f32], key: &[f32], value: &[f32]) -> Vec<f32> {
    let d = s.head_width;
    let sharing = s.heads / s.key_heads;
    let weights = attention_weights(s, query, key);
    let mut out = vec![0f32; s.queries * s.heads * d];
    for (row, out) in out.chunks_exact_mut(d).enumerate() {
        let g = row % s.heads / sharing;
        for (c, out) in out.iter_mut().enumerate() {
            let sum: f64 = weights[row * s.keys..][..s.keys]
                .iter()
                .enumerate()
                .map(|(k, w)| w * f64::from(value[(k * s.key_heads + g) * d + c]))
                .sum();
            *out = sum as f32;
        }
    }
    out
}

pub fn function(function: Function, x: f32) -> f32 {
    let x = f64::from(x);
    let y = match function {
        Function::Identity => x,
        Function::Silu => x / (1. + (-x).exp()),
        Function::GeluTanh => {
            0.5 * x
                * (1. + ((2. / std::f64::consts::PI).sqrt() * (x + 0.044715 * x.powi(3))).tanh())
        }
        Function::Tanh => x.tanh(),
    };
    y as f32
}

pub fn convolve(s: Convolution, weight: &[f32], bias: &[f32], x: &[f32]) -> Vec<f32> {
    let (rows, columns) = (s.height * s.upsample, s.width * s.upsample);
    let half = s.kernel as isize / 2;
    let mut out = Vec::with_capacity(rows * columns * s.output_channels);
    for r in 0..rows as isize {
        for c in 0..columns as isize {
            for (o, bias) in bias.iter().enumerate() {
                let mut sum = f64::from(*bias);
                for i in 0..s.kernel as isize {
                    for j in 0..s.kernel as isize {
                        let (y, z) = (r + i - half, c + j - half);
                        if y < 0 || z < 0 || y >= rows as isize || z >= columns as isize {
                            continue;
                        }
                        let pixel = y as usize / s.upsample * s.width + z as usize / s.upsample;
                        let entry = (o * s.kernel + i as usize) * s.kernel + j as usize;
                        for n in 0..s.input_channels {
                            sum += f64::from(weight[entry * s.input_channels + n])
                                * f64::from(x[pixel * s.input_channels + n]);
                        }
                    }
                }
                out.push(sum as f32);
            }
        }
    }
    out
}

/// The upstream construction carried out literally: repeat every channel
/// `repeats` times, read the result as (output channel, time, row, column), keep
/// the last time index and interleave rows and columns.
pub fn duplicate_upsample(
    size: (usize, usize),
    input_channels: usize,
    output_channels: usize,
    time_factor: usize,
    x: &[f32],
) -> Vec<f32> {
    let (height, width) = size;
    let repeats = output_channels * time_factor * 4 / input_channels;
    let mut out = vec![0.; 4 * height * width * output_channels];
    for h in 0..height {
        for w in 0..width {
            let pixel = &x[(h * width + w) * input_channels..][..input_channels];
            let repeated: Vec<f32> = pixel
                .iter()
                .flat_map(|v| std::iter::repeat_n(*v, repeats))
                .collect();
            let mut next = repeated.into_iter();
            for c in 0..output_channels {
                for t in 0..time_factor {
                    for r in 0..2 {
                        for s in 0..2 {
                            let v = next.next().unwrap();
                            if t == time_factor - 1 {
                                let at = (2 * h + r) * 2 * width + 2 * w + s;
                                out[at * output_channels + c] = v;
                            }
                        }
                    }
                }
            }
        }
    }
    out
}

pub fn philox4x32(mut c: [u32; 4], mut key: [u32; 2]) -> [u32; 4] {
    for _ in 0..10 {
        let p0 = u64::from(c[0]) * 0xD251_1F53;
        let p1 = u64::from(c[2]) * 0xCD9E_8D57;
        c = [
            (p1 >> 32) as u32 ^ c[1] ^ key[0],
            p1 as u32,
            (p0 >> 32) as u32 ^ c[3] ^ key[1],
            p0 as u32,
        ];
        key = [
            key[0].wrapping_add(0x9E37_79B9),
            key[1].wrapping_add(0xBB67_AE85),
        ];
    }
    c
}

/// Block `index` of the sequence selected by (seed, sequence).
pub fn philox_block(seed: u64, sequence: u64, index: u64) -> [u32; 4] {
    philox4x32(
        [
            index as u32,
            (index >> 32) as u32,
            sequence as u32,
            (sequence >> 32) as u32,
        ],
        [seed as u32, (seed >> 32) as u32],
    )
}

pub fn normal(seed: u64, sequence: u64, elements: usize) -> Vec<f32> {
    let unit = |w: u32| (f64::from(w) + 0.5) / 4294967296.;
    (0..elements.div_ceil(4) as u64)
        .flat_map(|block| {
            let w = philox_block(seed, sequence, block);
            [(w[0], w[1]), (w[2], w[3])].into_iter().flat_map(|(a, b)| {
                let radius = (-2. * unit(a).ln()).sqrt();
                let angle = 2. * std::f64::consts::PI * unit(b);
                [(radius * angle.cos()) as f32, (radius * angle.sin()) as f32]
            })
        })
        .take(elements)
        .collect()
}

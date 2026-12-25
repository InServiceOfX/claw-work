//! Sequential dequantization of ggml storage blocks.
//!
//! Each routine follows `dequantize_row_*` in ggml (`ggml/src/ggml-quants.c`,
//! llama.cpp commit c060ca974) operation by operation. Rust does not contract a
//! multiplication and an addition, so the results are the bitwise reference for
//! GPU kernels that round to nearest after every operation.

use crate::StorageType;
use anyhow::{Result, ensure};

/// Exact conversion of an IEEE binary16 bit pattern.
pub fn f16_to_f32(bits: u16) -> f32 {
    let sign = u32::from(bits >> 15) << 31;
    let exponent = u32::from((bits >> 10) & 0x1f);
    let fraction = u32::from(bits & 0x3ff);
    match exponent {
        // fraction * 2^-24 is exact in binary32.
        0 => f32::from_bits((fraction as f32 * f32::from_bits(0x3380_0000)).to_bits() | sign),
        31 => f32::from_bits(sign | 0x7f80_0000 | (fraction << 13)),
        _ => f32::from_bits(sign | ((exponent + 112) << 23) | (fraction << 13)),
    }
}

/// Exact conversion of a bfloat16 bit pattern.
pub fn bf16_to_f32(bits: u16) -> f32 {
    f32::from_bits(u32::from(bits) << 16)
}

/// Round to the nearest bfloat16, ties to even. NaN stays NaN.
pub fn f32_to_bf16(value: f32) -> u16 {
    let bits = value.to_bits();
    if value.is_nan() {
        return ((bits >> 16) as u16) | 0x0040;
    }
    let kept = bits >> 16;
    let rest = bits & 0xffff;
    let up = rest > 0x8000 || (rest == 0x8000 && kept & 1 == 1);
    (kept + u32::from(up)) as u16
}

fn f16_at(bytes: &[u8], at: usize) -> f32 {
    f16_to_f32(u16::from_le_bytes([bytes[at], bytes[at + 1]]))
}

/// 6-bit scale and minimum of sub-block `j` (ggml `get_scale_min_k4`).
fn scale_and_minimum(j: usize, q: &[u8]) -> (f32, f32) {
    let (scale, minimum) = if j < 4 {
        (q[j] & 63, q[j + 4] & 63)
    } else {
        (
            (q[j + 4] & 0xF) | ((q[j - 4] >> 6) << 4),
            (q[j + 4] >> 4) | ((q[j] >> 6) << 4),
        )
    };
    (f32::from(scale), f32::from(minimum))
}

fn q8_0(block: &[u8], out: &mut [f32]) {
    let d = f16_at(block, 0);
    for (y, q) in out.iter_mut().zip(&block[2..]) {
        *y = f32::from(*q as i8) * d;
    }
}

fn q4_0(block: &[u8], out: &mut [f32]) {
    let d = f16_at(block, 0);
    for (j, packed) in block[2..].iter().enumerate() {
        out[j] = (f32::from(packed & 0xF) - 8.) * d;
        out[j + 16] = (f32::from(packed >> 4) - 8.) * d;
    }
}

fn q4_k(block: &[u8], out: &mut [f32]) {
    let (d, dmin) = (f16_at(block, 0), f16_at(block, 2));
    let (scales, quants) = (&block[4..16], &block[16..144]);
    for sub_block in 0..8 {
        let (scale, minimum) = scale_and_minimum(sub_block, scales);
        let (step, shift) = (d * scale, dmin * minimum);
        for l in 0..32 {
            let packed = quants[32 * (sub_block / 2) + l];
            let q = if sub_block % 2 == 0 {
                packed & 0xF
            } else {
                packed >> 4
            };
            out[32 * sub_block + l] = step * f32::from(q) - shift;
        }
    }
}

fn q5_k(block: &[u8], out: &mut [f32]) {
    let (d, dmin) = (f16_at(block, 0), f16_at(block, 2));
    let (scales, high, low) = (&block[4..16], &block[16..48], &block[48..176]);
    for sub_block in 0..8 {
        let (scale, minimum) = scale_and_minimum(sub_block, scales);
        let (step, shift) = (d * scale, dmin * minimum);
        for l in 0..32 {
            let packed = low[32 * (sub_block / 2) + l];
            let nibble = if sub_block % 2 == 0 {
                packed & 0xF
            } else {
                packed >> 4
            };
            let q = nibble + 16 * ((high[l] >> sub_block) & 1);
            out[32 * sub_block + l] = step * f32::from(q) - shift;
        }
    }
}

fn q6_k(block: &[u8], out: &mut [f32]) {
    let d = f16_at(block, 208);
    for half in 0..2 {
        let low = &block[64 * half..64 * half + 64];
        let high = &block[128 + 32 * half..160 + 32 * half];
        let scales = &block[192 + 8 * half..200 + 8 * half];
        for quarter in 0..4 {
            for l in 0..32 {
                let packed = low[32 * (quarter % 2) + l];
                let nibble = if quarter < 2 {
                    packed & 0xF
                } else {
                    packed >> 4
                };
                let q = nibble | (((high[l] >> (2 * quarter)) & 3) << 4);
                let scale = f32::from(scales[2 * quarter + l / 16] as i8);
                out[128 * half + 32 * quarter + l] = d * scale * (f32::from(q) - 32.);
            }
        }
    }
}

/// Convert `elements` stored values to FP32.
pub fn to_f32(storage_type: StorageType, source: &[u8], elements: usize) -> Result<Vec<f32>> {
    let needed = storage_type.bytes(elements)?;
    ensure!(
        source.len() == needed,
        "{} source holds {} bytes, {needed} required",
        storage_type.name(),
        source.len()
    );
    let (values, bytes) = storage_type.block();
    let mut out = vec![0f32; elements];
    let routine: fn(&[u8], &mut [f32]) = match storage_type {
        StorageType::F32 => |b, y| y[0] = f32::from_le_bytes([b[0], b[1], b[2], b[3]]),
        StorageType::F16 => |b, y| y[0] = f16_at(b, 0),
        StorageType::Bf16 => |b, y| y[0] = bf16_to_f32(u16::from_le_bytes([b[0], b[1]])),
        StorageType::Q8_0 => q8_0,
        StorageType::Q4_0 => q4_0,
        StorageType::Q4K => q4_k,
        StorageType::Q5K => q5_k,
        StorageType::Q6K => q6_k,
    };
    for (y, block) in out.chunks_exact_mut(values).zip(source.chunks_exact(bytes)) {
        routine(block, y);
    }
    Ok(out)
}

//! CPU reference dequantization of GGUF storage blocks.
//!
//! Each routine follows ggml's `dequantize_row_*` (llama.cpp c060ca974,
//! `ggml/src/ggml-quants.c`) operation by operation. Rust never contracts a
//! multiply and an add, so these results are the bitwise oracle for the CUDA
//! C++ kernels in `cuda/Source/Dequantize.cu`, which use round-to-nearest
//! intrinsics for the same reason.
use anyhow::{Result, bail, ensure};

pub const F32: u32 = 0;
pub const F16: u32 = 1;
pub const Q8_0: u32 = 8;
pub const Q5_K: u32 = 13;
pub const Q6_K: u32 = 14;
pub const BF16: u32 = 30;

const SUPER_BLOCK: usize = 256;
const Q5_K_BYTES: usize = 176;
const Q6_K_BYTES: usize = 210;
const Q8_0_BYTES: usize = 34;

pub fn type_name(storage_type: u32) -> &'static str {
    match storage_type {
        F32 => "F32",
        F16 => "F16",
        Q8_0 => "Q8_0",
        Q5_K => "Q5_K",
        Q6_K => "Q6_K",
        BF16 => "BF16",
        _ => "unsupported",
    }
}

/// Bytes occupied by `elements` values of a supported storage type.
pub fn storage_bytes(storage_type: u32, elements: u64) -> Result<u64> {
    let (block, bytes) = match storage_type {
        F32 => (1, 4),
        F16 | BF16 => (1, 2),
        Q8_0 => (32, Q8_0_BYTES as u64),
        Q5_K => (SUPER_BLOCK as u64, Q5_K_BYTES as u64),
        Q6_K => (SUPER_BLOCK as u64, Q6_K_BYTES as u64),
        _ => bail!("unsupported storage type {storage_type}"),
    };
    ensure!(
        elements > 0 && elements.is_multiple_of(block),
        "{} elements do not fill whole {} blocks",
        elements,
        type_name(storage_type)
    );
    (elements / block)
        .checked_mul(bytes)
        .ok_or_else(|| anyhow::anyhow!("storage size overflow"))
}

/// Exact IEEE binary16 to binary32 conversion, subnormals included.
pub fn half_to_f32(bits: u16) -> f32 {
    let sign = u32::from(bits >> 15) << 31;
    let exponent = u32::from((bits >> 10) & 0x1f);
    let mantissa = u32::from(bits & 0x3ff);
    match exponent {
        0 if mantissa == 0 => f32::from_bits(sign),
        0 => {
            // mantissa * 2^-24 is exact in binary32.
            let magnitude = mantissa as f32 * f32::from_bits(0x3380_0000);
            if sign == 0 { magnitude } else { -magnitude }
        }
        31 => f32::from_bits(sign | 0x7f80_0000 | (mantissa << 13)),
        _ => f32::from_bits(sign | ((exponent + 112) << 23) | (mantissa << 13)),
    }
}

fn half_at(bytes: &[u8], at: usize) -> f32 {
    half_to_f32(u16::from_le_bytes([bytes[at], bytes[at + 1]]))
}

fn scale_min_k4(j: usize, q: &[u8]) -> (u8, u8) {
    if j < 4 {
        (q[j] & 63, q[j + 4] & 63)
    } else {
        (
            (q[j + 4] & 0xF) | ((q[j - 4] >> 6) << 4),
            (q[j + 4] >> 4) | ((q[j] >> 6) << 4),
        )
    }
}

fn q5_k_block(block: &[u8], out: &mut [f32]) {
    let d = half_at(block, 0);
    let dmin = half_at(block, 2);
    let scales = &block[4..16];
    let qh = &block[16..48];
    let qs = &block[48..176];
    let mut y = 0;
    for j in 0..4 {
        let (s1, m1) = scale_min_k4(2 * j, scales);
        let (s2, m2) = scale_min_k4(2 * j + 1, scales);
        let (d1, m1) = (d * f32::from(s1), dmin * f32::from(m1));
        let (d2, m2) = (d * f32::from(s2), dmin * f32::from(m2));
        let ql = &qs[32 * j..32 * j + 32];
        let (u1, u2) = (1u8 << (2 * j), 2u8 << (2 * j));
        for l in 0..32 {
            let high = if qh[l] & u1 != 0 { 16 } else { 0 };
            out[y] = d1 * f32::from((ql[l] & 0xF) + high) - m1;
            y += 1;
        }
        for l in 0..32 {
            let high = if qh[l] & u2 != 0 { 16 } else { 0 };
            out[y] = d2 * f32::from((ql[l] >> 4) + high) - m2;
            y += 1;
        }
    }
}

fn q6_k_block(block: &[u8], out: &mut [f32]) {
    let d = half_at(block, 208);
    for n in 0..2 {
        let ql = &block[64 * n..64 * n + 64];
        let qh = &block[128 + 32 * n..128 + 32 * n + 32];
        let sc = &block[192 + 8 * n..192 + 8 * n + 8];
        let y = &mut out[128 * n..128 * n + 128];
        for l in 0..32 {
            let is = l / 16;
            let q1 = (((ql[l] & 0xF) | ((qh[l] & 3) << 4)) as i8).wrapping_sub(32);
            let q2 = (((ql[l + 32] & 0xF) | (((qh[l] >> 2) & 3) << 4)) as i8).wrapping_sub(32);
            let q3 = (((ql[l] >> 4) | (((qh[l] >> 4) & 3) << 4)) as i8).wrapping_sub(32);
            let q4 = (((ql[l + 32] >> 4) | (((qh[l] >> 6) & 3) << 4)) as i8).wrapping_sub(32);
            let s = |k: usize| f32::from(sc[is + k] as i8);
            y[l] = d * s(0) * f32::from(q1);
            y[l + 32] = d * s(2) * f32::from(q2);
            y[l + 64] = d * s(4) * f32::from(q3);
            y[l + 96] = d * s(6) * f32::from(q4);
        }
    }
}

/// Dequantize `elements` values of `storage_type` held in `source`.
pub fn dequantize(storage_type: u32, source: &[u8], elements: usize) -> Result<Vec<f32>> {
    let needed = storage_bytes(storage_type, elements as u64)?;
    ensure!(
        source.len() as u64 == needed,
        "{} source holds {} bytes, {} required",
        type_name(storage_type),
        source.len(),
        needed
    );
    let mut out = vec![0f32; elements];
    match storage_type {
        F32 => {
            for (y, b) in out.iter_mut().zip(source.chunks_exact(4)) {
                *y = f32::from_le_bytes([b[0], b[1], b[2], b[3]]);
            }
        }
        F16 => {
            for (y, b) in out.iter_mut().zip(source.chunks_exact(2)) {
                *y = half_to_f32(u16::from_le_bytes([b[0], b[1]]));
            }
        }
        BF16 => {
            for (y, b) in out.iter_mut().zip(source.chunks_exact(2)) {
                *y = f32::from_bits(u32::from(u16::from_le_bytes([b[0], b[1]])) << 16);
            }
        }
        Q8_0 => {
            for (y, block) in out
                .chunks_exact_mut(32)
                .zip(source.chunks_exact(Q8_0_BYTES))
            {
                let d = half_at(block, 0);
                for (v, q) in y.iter_mut().zip(&block[2..]) {
                    *v = f32::from(*q as i8) * d;
                }
            }
        }
        Q5_K => {
            for (y, block) in out
                .chunks_exact_mut(SUPER_BLOCK)
                .zip(source.chunks_exact(Q5_K_BYTES))
            {
                q5_k_block(block, y);
            }
        }
        Q6_K => {
            for (y, block) in out
                .chunks_exact_mut(SUPER_BLOCK)
                .zip(source.chunks_exact(Q6_K_BYTES))
            {
                q6_k_block(block, y);
            }
        }
        _ => unreachable!("storage_bytes rejected the type"),
    }
    Ok(out)
}

/// Little-endian bytes of an FP32 slice (GGUF F32 tensor payload).
pub fn f32_bytes(values: &[f32]) -> Vec<u8> {
    values.iter().flat_map(|v| v.to_le_bytes()).collect()
}

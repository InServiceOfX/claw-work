//! The CUDA C++ kernels against the CPU reference, bit for bit.
#![cfg(feature = "cuda")]
use claw_weight_space::{cuda, projection, quant};

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn finite_half(&mut self) -> [u8; 2] {
        let bits = (self.next() as u16) & !(0x1F << 10) | (((self.next() % 31) as u16) << 10);
        bits.to_le_bytes()
    }
}

fn random_payload(rng: &mut Rng, ty: u32, elements: usize) -> Vec<u8> {
    let n = quant::storage_bytes(ty, elements as u64).unwrap() as usize;
    let mut b: Vec<u8> = (0..n).map(|_| rng.next() as u8).collect();
    let (block, halves): (usize, &[usize]) = match ty {
        quant::Q5_K => (176, &[0, 2]),
        quant::Q6_K => (210, &[208]),
        quant::Q8_0 => (34, &[0]),
        quant::F16 => (2, &[0]),
        quant::BF16 => (2, &[]),
        _ => (4, &[]),
    };
    for start in (0..n).step_by(block) {
        for h in halves {
            b[start + h..start + h + 2].copy_from_slice(&rng.finite_half());
        }
        if ty == quant::BF16 && b[start + 1] & 0x7F == 0x7F {
            b[start + 1] &= 0xFE; // keep the exponent below all-ones
        }
        if ty == quant::F32 {
            b[start + 3] &= 0x3F; // finite, moderate magnitude
        }
    }
    b
}

#[test]
fn dequantization_matches_reference_bitwise() {
    assert!(cuda::device_count().unwrap() >= 1);
    let mut rng = Rng(0x5eed);
    for ty in [
        quant::Q5_K,
        quant::Q6_K,
        quant::Q8_0,
        quant::F16,
        quant::BF16,
        quant::F32,
    ] {
        let elements = 256 * 37;
        let payload = random_payload(&mut rng, ty, elements);
        let cpu = quant::dequantize(ty, &payload, elements).unwrap();
        let gpu = cuda::dequantize(ty, &payload, elements).unwrap();
        let differ = cpu
            .iter()
            .zip(&gpu)
            .filter(|(a, b)| a.to_bits() != b.to_bits())
            .count();
        assert_eq!(
            differ,
            0,
            "{} differs in {differ} values",
            quant::type_name(ty)
        );
    }
}

#[test]
fn dots_and_projection_match_reference_bitwise() {
    let mut rng = Rng(0xabc);
    let (rows, cols) = (64, 96);
    let w: Vec<f32> = (0..rows * cols)
        .map(|_| (rng.next() % 2001) as f32 / 1000. - 1.)
        .collect();
    let d: Vec<f32> = (0..rows)
        .map(|_| (rng.next() % 2001) as f32 / 1000. - 1.)
        .collect();
    let unit = projection::unit_direction(&d).unwrap();
    let a = projection::column_dots(&w, rows, cols, &unit).unwrap();
    let b = cuda::column_dots(&w, rows, cols, &unit).unwrap();
    assert!(a.iter().zip(&b).all(|(x, y)| x.to_bits() == y.to_bits()));
    let selected = [3usize, 17, 18, 95];
    let mut cpu = w.clone();
    let mut gpu = w.clone();
    projection::project_in_place(&mut cpu, rows, cols, &unit, &selected, 1.).unwrap();
    cuda::project_in_place(&mut gpu, rows, cols, &unit, &selected, 1.).unwrap();
    assert!(
        cpu.iter()
            .zip(&gpu)
            .all(|(x, y)| x.to_bits() == y.to_bits())
    );
    assert!(cuda::project_in_place(&mut gpu, rows, cols, &unit, &[3, 3], 1.).is_err());
    assert!(cuda::project_in_place(&mut gpu, rows, cols, &unit, &[96], 1.).is_err());
}

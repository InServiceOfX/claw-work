use claw_weight_space::quant::{self, dequantize, half_to_f32, storage_bytes};

#[test]
fn every_half_converts_exactly() {
    for bits in 0..=u16::MAX {
        let sign = if bits >> 15 == 1 { -1f64 } else { 1f64 };
        let e = i32::from((bits >> 10) & 31);
        let m = f64::from(bits & 1023);
        let got = half_to_f32(bits);
        match e {
            31 if m == 0. => assert_eq!(got, (sign * f64::INFINITY) as f32),
            31 => assert!(got.is_nan()),
            0 => {
                let want = (sign * m * 2f64.powi(-24)) as f32;
                assert_eq!(got.to_bits(), want.to_bits(), "{bits:#06x}");
            }
            _ => {
                let want = (sign * (1. + m / 1024.) * 2f64.powi(e - 15)) as f32;
                assert_eq!(got.to_bits(), want.to_bits(), "{bits:#06x}");
            }
        }
    }
}

#[test]
fn q8_0_scales_signed_quants() {
    let mut block = 0x3800u16.to_le_bytes().to_vec(); // d = 0.5
    block.extend((-16i8..16).map(|q| q as u8));
    let y = dequantize(quant::Q8_0, &block, 32).unwrap();
    for (i, v) in y.iter().enumerate() {
        assert_eq!(*v, (i as f32 - 16.) * 0.5);
    }
}

#[test]
fn q6_k_layout_and_scales() {
    // Every 6-bit value 40 (low nibble 8, high bits 2) -> q = 8; d = 1.
    let mut block = vec![0x88u8; 128];
    block.extend([0xAAu8; 64]);
    block.extend((1i8..=16).map(|s| s as u8));
    block.extend(0x3C00u16.to_le_bytes());
    let y = dequantize(quant::Q6_K, &block, 256).unwrap();
    for (e, v) in y.iter().enumerate() {
        // ggml layout: half n, quarter, lane l; scale index 8n + l/16 + 2*quarter.
        let (n, r) = (e / 128, e % 128);
        let scale = 8 * n + (r % 32) / 16 + 2 * (r / 32) + 1;
        assert_eq!(*v, 8. * scale as f32, "element {e}");
    }
}

#[test]
fn q5_k_scales_mins_and_high_bit() {
    let mut block = 0x3C00u16.to_le_bytes().to_vec(); // d = 1
    block.extend(0x3800u16.to_le_bytes()); // dmin = 0.5
    // Sub-blocks 0-3: scales 1-4, min of sub-block 0 is 2; sub-blocks 4-7:
    // scales 5-8 in the low nibbles of bytes 8-11, mins 0.
    block.extend([1, 2, 3, 4, 2, 0, 0, 0, 5, 6, 7, 8]);
    block.extend([0xFFu8; 32]); // every high bit set: +16
    block.extend([0u8; 128]); // low nibbles 0
    let y = dequantize(quant::Q5_K, &block, 256).unwrap();
    for (e, v) in y.iter().enumerate() {
        let sub = e / 32;
        let want = (sub + 1) as f32 * 16. - if sub == 0 { 1. } else { 0. };
        assert_eq!(*v, want, "element {e}");
    }
}

#[test]
fn sizes_and_rejections() {
    assert_eq!(storage_bytes(quant::Q5_K, 512).unwrap(), 352);
    assert_eq!(storage_bytes(quant::Q6_K, 256).unwrap(), 210);
    assert_eq!(storage_bytes(quant::Q8_0, 64).unwrap(), 68);
    assert!(storage_bytes(quant::Q5_K, 100).is_err());
    assert!(storage_bytes(12, 256).is_err()); // Q4_K is not supported
    assert!(dequantize(quant::Q8_0, &[0u8; 33], 32).is_err());
}

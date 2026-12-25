use claw_tensors::{
    StorageType,
    dequantize::{bf16_to_f32, f16_to_f32, f32_to_bf16, to_f32},
};

#[test]
fn every_f16_pattern_has_its_defined_value() {
    for bits in 0..=u16::MAX {
        let sign = if bits >> 15 == 1 { -1f64 } else { 1. };
        let exponent = i32::from((bits >> 10) & 31);
        let fraction = f64::from(bits & 1023);
        let got = f16_to_f32(bits);
        let want = match exponent {
            31 if fraction == 0. => sign * f64::INFINITY,
            31 => {
                assert!(got.is_nan());
                continue;
            }
            0 => sign * fraction * 2f64.powi(-24),
            _ => sign * (1. + fraction / 1024.) * 2f64.powi(exponent - 15),
        };
        assert_eq!(got.to_bits(), (want as f32).to_bits(), "{bits:#06x}");
    }
}

#[test]
fn bf16_rounding_is_to_nearest_even() {
    for bits in (0..=u16::MAX).filter(|b| b & 0x7f80 != 0x7f80) {
        assert_eq!(f32_to_bf16(bf16_to_f32(bits)), bits);
    }
    let one = 1f32.to_bits();
    assert_eq!(f32_to_bf16(f32::from_bits(one | 0x8000)), 0x3f80); // tie, even below
    assert_eq!(f32_to_bf16(f32::from_bits(one | 0x1_8000)), 0x3f82); // tie, even above
    assert_eq!(f32_to_bf16(f32::from_bits(one | 0x8001)), 0x3f81);
    assert_eq!(f32_to_bf16(f32::MAX), 0x7f80);
    assert!(bf16_to_f32(f32_to_bf16(f32::NAN)).is_nan());
}

#[test]
fn q8_0_multiplies_signed_values_by_the_scale() {
    let mut block = 0x3800u16.to_le_bytes().to_vec(); // 0.5
    block.extend((-16i8..16).map(|q| q as u8));
    let y = to_f32(StorageType::Q8_0, &block, 32).unwrap();
    for (i, v) in y.iter().enumerate() {
        assert_eq!(*v, (i as f32 - 16.) * 0.5);
    }
}

#[test]
fn q4_0_stores_the_second_half_in_the_high_nibbles() {
    let mut block = 0x4000u16.to_le_bytes().to_vec(); // 2
    block.extend((0u8..16).map(|j| j | ((15 - j) << 4)));
    let y = to_f32(StorageType::Q4_0, &block, 32).unwrap();
    for j in 0..16 {
        assert_eq!(y[j], (j as f32 - 8.) * 2.);
        assert_eq!(y[j + 16], (7. - j as f32) * 2.);
    }
}

/// Scales 1..=8 and a minimum of 2 in sub-block 0 only, d = 1, dmin = 0.5.
fn k_quant_prefix() -> Vec<u8> {
    let mut block = 0x3C00u16.to_le_bytes().to_vec();
    block.extend(0x3800u16.to_le_bytes());
    block.extend([1, 2, 3, 4, 2, 0, 0, 0, 5, 6, 7, 8]);
    block
}

#[test]
fn q4_k_applies_scale_and_minimum_per_sub_block() {
    let mut block = k_quant_prefix();
    block.extend([0x73u8; 128]); // low nibble 3, high nibble 7
    let y = to_f32(StorageType::Q4K, &block, 256).unwrap();
    for (e, v) in y.iter().enumerate() {
        let sub = e / 32;
        let q = if sub % 2 == 0 { 3. } else { 7. };
        let shift = if sub == 0 { 1. } else { 0. };
        assert_eq!(*v, (sub + 1) as f32 * q - shift, "element {e}");
    }
}

#[test]
fn k_quant_scales_above_63_use_the_split_high_bits() {
    // Sub-block 4: low nibble in byte 8, bits 4-5 in the top bits of byte 0.
    let mut block = k_quant_prefix();
    block[4] |= 0b1000_0000; // byte 0 of scales: adds 2 << 4 to scale 4
    block[4 + 4] |= 0b0100_0000; // byte 4: adds 1 << 4 to minimum 4
    block.extend([0x11u8; 128]);
    let y = to_f32(StorageType::Q4K, &block, 256).unwrap();
    assert_eq!(y[0], 1. - 1.); // sub-block 0 is unchanged
    assert_eq!(y[128], (5. + 32.) - 0.5 * 16.);
}

#[test]
fn q5_k_adds_sixteen_for_the_high_bit() {
    let mut block = k_quant_prefix();
    block.extend((0..32).map(|l| if l % 2 == 0 { 0xFFu8 } else { 0x0F }));
    block.extend([0u8; 128]);
    let y = to_f32(StorageType::Q5K, &block, 256).unwrap();
    for (e, v) in y.iter().enumerate() {
        let (sub, l) = (e / 32, e % 32);
        let q = if l % 2 == 0 || sub < 4 { 16. } else { 0. };
        let shift = if sub == 0 { 1. } else { 0. };
        assert_eq!(*v, (sub + 1) as f32 * q - shift, "element {e}");
    }
}

#[test]
fn q6_k_layout_and_scales() {
    // Low nibble 8 and high bits 2 give 40, so q = 8.
    let mut block = vec![0x88u8; 128];
    block.extend([0xAAu8; 64]);
    block.extend((1i8..=16).map(|s| s as u8));
    block.extend(0x3C00u16.to_le_bytes());
    let y = to_f32(StorageType::Q6K, &block, 256).unwrap();
    for (e, v) in y.iter().enumerate() {
        let (half, r) = (e / 128, e % 128);
        let scale = 8 * half + (r % 32) / 16 + 2 * (r / 32) + 1;
        assert_eq!(*v, 8. * scale as f32, "element {e}");
    }
}

#[test]
fn sizes_are_checked() {
    assert_eq!(StorageType::Q4K.bytes(512).unwrap(), 288);
    assert_eq!(StorageType::Q8_0.bytes(4096 * 4096).unwrap(), 17_825_792);
    assert!(StorageType::Q5K.bytes(100).is_err());
    assert!(to_f32(StorageType::Q8_0, &[0u8; 33], 32).is_err());
    assert!(StorageType::from_ggml_id(3).is_err());
    for t in StorageType::ALL {
        assert_eq!(StorageType::from_ggml_id(t.ggml_id()).unwrap(), t);
    }
}

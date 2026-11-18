mod common;
use claw_weight_space::{gguf::Gguf, quant, rewrite};
use std::{collections::BTreeMap, fs};

fn base(path: &std::path::Path) {
    let mut q8 = Vec::new();
    for block in 0..2u8 {
        q8.extend(0x3C00u16.to_le_bytes());
        q8.extend((0..32).map(|i| (i as u8).wrapping_add(block)));
    }
    let mut q6 = vec![0x88u8; 128];
    q6.extend([0xAAu8; 64]);
    q6.extend([2u8; 16]);
    q6.extend(0x3C00u16.to_le_bytes());
    common::write_gguf(
        path,
        &[
            ("general.architecture", "test"),
            ("general.name", "rewrite fixture"),
        ],
        &[
            ("a.weight", vec![32, 2], quant::Q8_0, q8),
            (
                "b.bias",
                vec![3],
                quant::F32,
                common::f32_payload(&[1., 2., 3.]),
            ),
            ("c.weight", vec![256, 1], quant::Q6_K, q6),
        ],
    );
}

#[test]
fn rewrite_changes_only_the_replaced_tensor() {
    let t = common::tempdir();
    let (src, out) = (t.path().join("base.gguf"), t.path().join("out.gguf"));
    base(&src);
    let g = Gguf::inspect(&src).unwrap();
    let a = g.tensor("a.weight").unwrap();
    let values = quant::dequantize(a.storage_type, &g.read_data(&src, a).unwrap(), 64).unwrap();
    let mut edited = values.clone();
    edited[5] = -7.5;
    let map = BTreeMap::from([("a.weight".to_string(), edited.clone())]);
    let replaced = rewrite::write(&src, &out, &map).unwrap();
    let audit = rewrite::audit(&src, &out, &replaced).unwrap();
    assert_eq!(audit.unchanged_tensors, 2);
    let h = Gguf::inspect(&out).unwrap();
    let a2 = h.tensor("a.weight").unwrap();
    assert_eq!(a2.storage_type, quant::F32);
    assert_eq!(
        quant::dequantize(quant::F32, &h.read_data(&out, a2).unwrap(), 64).unwrap(),
        edited
    );
    for name in ["b.bias", "c.weight"] {
        assert_eq!(
            g.read_data(&src, g.tensor(name).unwrap()).unwrap(),
            h.read_data(&out, h.tensor(name).unwrap()).unwrap()
        );
    }
    // Existing output is refused.
    assert!(rewrite::write(&src, &out, &map).is_err());
}

#[test]
fn audit_detects_tampering_and_bad_replacements() {
    let t = common::tempdir();
    let (src, out) = (t.path().join("base.gguf"), t.path().join("out.gguf"));
    base(&src);
    let map = BTreeMap::from([("b.bias".to_string(), vec![4f32, 5., 6.])]);
    let replaced = rewrite::write(&src, &out, &map).unwrap();
    rewrite::audit(&src, &out, &replaced).unwrap();
    let h = Gguf::inspect(&out).unwrap();
    let c = h.tensor("c.weight").unwrap();
    let mut bytes = fs::read(&out).unwrap();
    bytes[c.offset as usize + 3] ^= 1;
    fs::write(&out, &bytes).unwrap();
    assert!(rewrite::audit(&src, &out, &replaced).is_err());
    let wrong = BTreeMap::from([("b.bias".to_string(), vec![1f32, 2.])]);
    assert!(rewrite::write(&src, &t.path().join("x.gguf"), &wrong).is_err());
    let nan = BTreeMap::from([("b.bias".to_string(), vec![1f32, f32::NAN, 2.])]);
    assert!(rewrite::write(&src, &t.path().join("y.gguf"), &nan).is_err());
    let missing = BTreeMap::from([("z".to_string(), vec![1f32])]);
    assert!(rewrite::write(&src, &t.path().join("z.gguf"), &missing).is_err());
}

#[test]
fn rewrite_refuses_output_inside_a_checkout() {
    let t = common::tempdir();
    let src = t.path().join("base.gguf");
    base(&src);
    let inside = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("forbidden.gguf");
    let map = BTreeMap::from([("b.bias".to_string(), vec![4f32, 5., 6.])]);
    assert!(rewrite::write(&src, &inside, &map).is_err());
    assert!(!inside.exists());
}

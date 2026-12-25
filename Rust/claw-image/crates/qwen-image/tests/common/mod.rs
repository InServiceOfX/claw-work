//! Synthetic networks with random weights, written as safetensors files.
#![allow(dead_code)]

use claw_cuda::{Bf16, Context, reference};
use std::{collections::BTreeMap, fmt::Write, path::Path};

pub fn context() -> Context {
    let device = std::env::var("CLAW_TEST_DEVICE").map_or(0, |d| d.parse().unwrap());
    Context::new(device).unwrap()
}

/// Tensors by name: shape, values, and whether they are stored as BF16.
#[derive(Default)]
pub struct Tensors(pub BTreeMap<String, (Vec<usize>, Vec<f32>, bool)>);

impl Tensors {
    /// Normal values of standard deviation `scale`; BF16 tensors hold values that
    /// are exactly representable.
    pub fn random(&mut self, name: &str, shape: &[usize], scale: f32, short: bool) {
        let seed = name
            .bytes()
            .fold(7u64, |h, b| h.wrapping_mul(131) + u64::from(b));
        let values = reference::normal(seed, 1, shape.iter().product())
            .into_iter()
            .map(|v| {
                if short {
                    Bf16::from_f32(v * scale).to_f32()
                } else {
                    v * scale
                }
            })
            .collect();
        self.0.insert(name.into(), (shape.to_vec(), values, short));
    }

    pub fn get(&self, name: &str) -> &[f32] {
        &self
            .0
            .get(name)
            .unwrap_or_else(|| panic!("no tensor {name}"))
            .1
    }

    pub fn write(&self, path: &Path) {
        let (mut header, mut payload) = (String::from("{"), Vec::new());
        for (name, (shape, values, short)) in &self.0 {
            let start = payload.len();
            for v in values {
                if *short {
                    payload.extend(Bf16::from_f32(*v).0.to_le_bytes());
                } else {
                    payload.extend(v.to_le_bytes());
                }
            }
            let kind = if *short { "BF16" } else { "F32" };
            write!(
                header,
                "\"{name}\":{{\"dtype\":\"{kind}\",\"shape\":{shape:?},\"data_offsets\":[{start},{}]}},",
                payload.len()
            )
            .unwrap();
        }
        header.pop();
        header.push('}');
        let mut bytes = (header.len() as u64).to_le_bytes().to_vec();
        bytes.extend(header.as_bytes());
        bytes.extend(payload);
        std::fs::write(path, bytes).unwrap();
    }
}

/// Root mean square of the difference divided by that of `want`.
pub fn relative_error(got: &[f32], want: &[f32]) -> f64 {
    assert_eq!(got.len(), want.len());
    let square = |i: &mut dyn Iterator<Item = f64>| i.map(|v| v * v).sum::<f64>();
    let difference = got
        .iter()
        .zip(want)
        .map(|(a, b)| f64::from(*a) - f64::from(*b));
    let error = square(&mut difference.into_iter());
    let size = square(&mut want.iter().map(|b| f64::from(*b)));
    assert!(error.is_finite(), "values are not finite");
    (error / size).sqrt()
}

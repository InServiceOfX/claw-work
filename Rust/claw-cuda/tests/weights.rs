//! Stored matrices, adapters and streamed blocks.

use anyhow::Result;
use claw_cuda::{
    Bf16, BlockStore, Context, DeviceSlice, Linear, LowRank, ProductScratch, Uploader, reference,
    streamed_blocks,
};
use claw_tensors::ModelFiles;
use std::{fmt::Write, path::PathBuf};
use tempfile::TempDir;

fn context() -> Context {
    let device = std::env::var("CLAW_TEST_DEVICE").map_or(0, |d| d.parse().unwrap());
    Context::new(device).unwrap()
}

/// A safetensors file with BF16 matrices `[output, input]` and one F32 vector per
/// block.
fn write_blocks(dir: &TempDir, blocks: usize, output: usize, input: usize) -> Result<PathBuf> {
    let (mut header, mut payload) = (String::from("{"), Vec::new());
    for b in 0..blocks {
        for (name, short, count) in [("matrix", true, output * input), ("vector", false, 16)] {
            let start = payload.len();
            for v in reference::normal(b as u64, u64::from(short), count) {
                if short {
                    payload.extend(Bf16::from_f32(v).0.to_le_bytes());
                } else {
                    payload.extend(v.to_le_bytes());
                }
            }
            let (kind, shape) = if short {
                ("BF16", format!("{output},{input}"))
            } else {
                ("F32", "16".into())
            };
            write!(
                header,
                "\"{b}.{name}\":{{\"dtype\":\"{kind}\",\"shape\":[{shape}],\"data_offsets\":[{start},{}]}},",
                payload.len()
            )?;
        }
    }
    header.pop();
    header.push('}');
    let mut bytes = (header.len() as u64).to_le_bytes().to_vec();
    bytes.extend(header.as_bytes());
    bytes.extend(payload);
    let path = dir.path().join("blocks.safetensors");
    std::fs::write(&path, bytes)?;
    Ok(path)
}

#[test]
fn streamed_and_resident_blocks_give_identical_results() -> Result<()> {
    let gpu = context();
    let dir = TempDir::new()?;
    let (blocks, output, input, rows) = (7, 96, 64, 5);
    let files = ModelFiles::open(&write_blocks(&dir, blocks, output, input)?)?;
    let names: Vec<Vec<String>> = (0..blocks)
        .map(|b| vec![format!("{b}.matrix"), format!("{b}.vector")])
        .collect();
    let x: Vec<Bf16> = reference::normal(99, 0, rows * input)
        .into_iter()
        .map(Bf16::from_f32)
        .collect();
    let x = gpu.upload(&x)?;
    let mut expected: Option<Vec<Vec<f32>>> = None;
    for streamed in 0..=blocks {
        let chosen = streamed_blocks(blocks, streamed);
        assert_eq!(chosen.len(), streamed);
        let mut store = BlockStore::load(&gpu, &files, &names, &chosen, true, |_, _| ())?;
        let mut scratch = ProductScratch::new(&gpu, 0, 0)?;
        let mut results = Vec::new();
        for _pass in 0..3 {
            for b in 0..blocks {
                let mut y = gpu.allocate::<f32>(rows * output)?;
                let weights = store.begin(b)?;
                let into = DeviceSlice::new(&mut y, 0, rows * output);
                gpu.multiply(weights.matrix(0)?, None, rows, x.view(), into, &mut scratch)?;
                let vector = gpu.download(weights.vector_f32(1)?)?;
                assert_eq!(vector, reference::normal(b as u64, 0, 16));
                store.finish(b)?;
                results.push(gpu.download(y.view())?);
            }
        }
        match &expected {
            None => expected = Some(results),
            Some(expected) => assert_eq!(*expected, results, "{streamed} streamed"),
        }
    }
    Ok(())
}

#[test]
fn streamed_indices_are_distinct_and_spread() {
    for count in 1..40 {
        for streamed in 0..=count {
            let chosen = streamed_blocks(count, streamed);
            assert!(chosen.windows(2).all(|w| w[0] < w[1]) && chosen.iter().all(|i| *i < count));
        }
    }
    assert_eq!(streamed_blocks(32, 4), [4, 12, 20, 28]);
}

#[test]
fn an_adapter_adds_its_low_rank_product() -> Result<()> {
    let gpu = context();
    let dir = TempDir::new()?;
    let (output, input, rows, rank) = (96, 64, 9, 8);
    let files = ModelFiles::open(&write_blocks(&dir, 1, output, input)?)?;
    let short = |seed, n| -> Vec<Bf16> {
        reference::normal(seed, 0, n)
            .into_iter()
            .map(Bf16::from_f32)
            .collect()
    };
    let wide = |v: &[Bf16]| -> Vec<f32> { v.iter().map(|x| x.to_f32()).collect() };
    let (x, a, b) = (
        short(5, rows * input),
        short(6, rank * input),
        short(7, output * rank),
    );
    let adapter = LowRank {
        rank,
        strength: 0.5,
        down: gpu.upload(&a)?,
        up: gpu.upload(&b)?,
    };
    let names = [vec!["0.matrix".to_string()]];
    let store = BlockStore::load(&gpu, &files, &names, &[], true, |_, _| ())?;
    let mut scratch = ProductScratch::new(&gpu, 0, rows * rank)?;
    let mut y = gpu.allocate::<f32>(rows * output)?;
    gpu.multiply(
        store.begin(0)?.matrix(0)?,
        Some(&adapter),
        rows,
        gpu.upload(&x)?.view(),
        DeviceSlice::new(&mut y, 0, rows * output),
        &mut scratch,
    )?;
    let shape = |i, o| Linear {
        rows,
        input_width: i,
        output_width: o,
    };
    let w = files.read_f32("0.matrix")?;
    let zero = vec![0.; rows * output];
    let base = reference::linear(shape(input, output), &w, &wide(&x), 1., 0., &zero);
    let inner = reference::linear(shape(input, rank), &wide(&a), &wide(&x), 1., 0., &zero);
    // The inner product is rounded to BF16 before the second factor.
    let inner: Vec<f32> = inner.iter().map(|v| Bf16::from_f32(*v).to_f32()).collect();
    let want = reference::linear(shape(rank, output), &wide(&b), &inner, 0.5, 1., &base);
    for (g, w) in gpu.download(y.view())?.iter().zip(&want) {
        // An inner value next to a rounding boundary may round the other way.
        assert!((g - w).abs() < 0.03 * (1. + w.abs()), "{g} {w}");
    }
    Ok(())
}

#[test]
fn uploads_larger_than_the_staging_buffer_are_complete() -> Result<()> {
    let gpu = context();
    let dir = TempDir::new()?;
    // 36 MB in one tensor, above the 32 MiB of staging memory.
    let files = ModelFiles::open(&write_blocks(&dir, 1, 3000, 6000)?)?;
    let got = Uploader::new(&gpu, true)?.load_f32(&files, "0.matrix")?;
    assert!(gpu.download(got.view())? == files.read_f32("0.matrix")?);
    Ok(())
}

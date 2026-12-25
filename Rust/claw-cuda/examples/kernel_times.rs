//! Times of the main kernels at the sizes of a 32-block transformer of width 4096
//! for a 1024 x 1024 image. `cargo run --release --example kernel_times -- [DEVICE]`

use anyhow::Result;
use claw_cuda::{Attention, AttentionShape, Bf16, Context, Linear};
use claw_tensors::StorageType;
use std::time::Instant;

fn time(gpu: &Context, name: &str, work: f64, mut body: impl FnMut() -> Result<()>) -> Result<()> {
    body()?;
    gpu.synchronize()?;
    let start = Instant::now();
    const REPEATS: usize = 5;
    for _ in 0..REPEATS {
        body()?;
    }
    gpu.synchronize()?;
    let seconds = start.elapsed().as_secs_f64() / REPEATS as f64;
    println!(
        "{name:<44} {:8.2} ms {:8.2} T/s",
        1e3 * seconds,
        work / seconds / 1e12
    );
    Ok(())
}

fn main() -> Result<()> {
    let device = std::env::args().nth(1).map_or(0, |d| d.parse().unwrap());
    let gpu = Context::new(device)?;
    let (tokens, width, inner) = (4096usize, 4096usize, 12288usize);
    println!("{:<44} {:>11} {:>12}", "kernel", "time", "flop or B");
    let weight = gpu.allocate::<Bf16>(width * inner)?;
    let x = gpu.allocate::<Bf16>(tokens * inner)?;
    let mut y = gpu.allocate::<f32>(tokens * inner)?;
    for (input_width, output_width) in [(width, width), (width, inner), (inner, width)] {
        let shape = Linear {
            rows: tokens,
            input_width,
            output_width,
        };
        let elements = input_width * output_width;
        time(
            &gpu,
            &format!("linear {input_width} -> {output_width}, {tokens} rows"),
            2. * (elements * tokens) as f64,
            || {
                gpu.linear(
                    shape,
                    weight.view().slice(0..elements),
                    x.view().slice(0..tokens * input_width),
                    1.,
                    0.,
                    y.view_mut().slice(0..tokens * output_width),
                )
            },
        )?;
    }
    for storage in [
        StorageType::Bf16,
        StorageType::Q8_0,
        StorageType::Q6K,
        StorageType::Q5K,
        StorageType::Q4K,
    ] {
        let bytes = storage.bytes(width * inner)?;
        let source = gpu.allocate::<u8>(bytes)?;
        let mut target = gpu.allocate::<Bf16>(width * inner)?;
        time(
            &gpu,
            &format!("dequantize {storage:?} to BF16"),
            (bytes + 2 * width * inner) as f64,
            || gpu.dequantize(storage, source.view(), target.view_mut()),
        )?;
    }
    let shape = AttentionShape {
        queries: tokens,
        keys: tokens + 200,
        heads: 32,
        key_heads: 32,
        head_width: 128,
        causal_offset: None,
    };
    let keys = gpu.allocate::<Bf16>(shape.keys * width)?;
    let problem = Attention {
        shape,
        query: keys.view().slice(0..tokens * width),
        key: keys.view(),
        value: keys.view(),
    };
    let work = 4. * (tokens * shape.keys * width) as f64;
    let mut out = gpu.allocate::<f32>(tokens * width)?;
    time(&gpu, "attention, fused", work, || {
        gpu.attention_fused(&problem, out.view_mut())
    })?;
    let mut space = gpu.allocate::<u8>(shape.workspace_bytes::<Bf16>(512)?)?;
    time(&gpu, "attention, materialized, strips of 512", work, || {
        gpu.attention_materialized(&problem, 512, space.view_mut(), out.view_mut())
    })
}

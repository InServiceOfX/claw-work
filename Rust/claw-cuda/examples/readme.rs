//! The example of README.md.

fn main() -> anyhow::Result<()> {
    use claw_cuda::{Context, Linear};

    let gpu = Context::new(0)?;
    let weight = gpu.upload(&[1f32, 2., 3., 4., 5., 6.])?; // [2, 3]: R^3 -> R^2
    let x = gpu.upload(&[1f32, 0., 1.])?; // one row
    let mut y = gpu.allocate::<f32>(2)?;
    let shape = Linear {
        rows: 1,
        input_width: 3,
        output_width: 2,
    };
    gpu.linear(shape, weight.view(), x.view(), 1., 0., y.view_mut())?;
    assert_eq!(gpu.download(y.view())?, [4., 10.]);
    Ok(())
}

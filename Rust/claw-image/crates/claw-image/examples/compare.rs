//! Measurements for the trade study of weight formats.
//!
//! compare weights REFERENCE FILE...   relative error of the matrices of four blocks
//! compare latents REFERENCE PREFIX... relative error of the latent arrays and signal
//!                                     to noise ratio of the images of two runs, where
//!                                     a prefix names files PREFIX-p01-s1.png etc.

use anyhow::{Context, Result, bail, ensure};
use claw_tensors::ModelFiles;
use std::{fs::File, io::BufReader, path::Path};

/// Blocks over the depth of the network; reading all of them takes minutes.
const BLOCKS: [usize; 4] = [0, 10, 21, 31];

/// Rounding to 4 significant bits, the precision of FP8 E4M3 in its normal range. An
/// FP8 file with one scale per tensor cannot have a smaller error.
fn four_bits(v: f32) -> f32 {
    let bits = v.to_bits() & 0x7FFF_FFFF;
    let rounded = (bits + (1 << 19) - 1 + (bits >> 20 & 1)) & !((1 << 20) - 1);
    f32::from_bits(rounded).copysign(v)
}

/// Sums of (a - b)^2 and a^2.
fn squares(a: &[f32], b: &[f32]) -> (f64, f64) {
    a.iter().zip(b).fold((0., 0.), |(d, s), (a, b)| {
        let (a, b) = (f64::from(*a), f64::from(*b));
        (d + (a - b).powi(2), s + a * a)
    })
}

fn weights(reference: &str, files: &[String]) -> Result<()> {
    let reference = ModelFiles::open(Path::new(reference))?;
    let others = files
        .iter()
        .map(|f| ModelFiles::open(Path::new(f)))
        .collect::<Result<Vec<_>>>()?;
    let mut sums = vec![(0., 0.); files.len()];
    let mut worst = vec![(0f64, String::new()); files.len()];
    let mut short = (0., 0.);
    for block in BLOCKS {
        let prefix = format!("transformer_blocks.{block}.");
        let names: Vec<String> = reference
            .tensors()
            .filter(|t| t.name.starts_with(&prefix) && t.shape.len() == 2)
            .map(|t| t.name.clone())
            .collect();
        ensure!(!names.is_empty(), "no matrices in block {block}");
        for name in names {
            let exact = reference.read_f32(&name)?;
            reference.release_pages(reference.tensor(&name)?);
            let rounded: Vec<f32> = exact.iter().copied().map(four_bits).collect();
            let (d, s) = squares(&exact, &rounded);
            short = (short.0 + d, short.1 + s);
            for ((file, sum), worst) in others.iter().zip(&mut sums).zip(&mut worst) {
                let (d, s) = squares(&exact, &file.read_f32(&name)?);
                file.release_pages(file.tensor(&name)?);
                *sum = (sum.0 + d, sum.1 + s);
                if (d / s).sqrt() > worst.0 {
                    *worst = ((d / s).sqrt(), name.clone());
                }
            }
        }
    }
    for ((file, (d, s)), (value, name)) in files.iter().zip(sums).zip(worst) {
        let file = Path::new(file).file_name().unwrap().to_string_lossy();
        println!(
            "{file}: {:.3e}, largest {value:.3e} in {name}",
            (d / s).sqrt()
        );
    }
    println!(
        "rounding to 4 significant bits (bound for FP8): {:.3e}",
        f64::sqrt(short.0 / short.1)
    );
    Ok(())
}

fn pixels(path: &Path) -> Result<Vec<u8>> {
    let file = File::open(path).with_context(|| format!("open {}", path.display()))?;
    let mut reader = png::Decoder::new(BufReader::new(file)).read_info()?;
    let mut bytes = vec![0; reader.output_buffer_size().context("image is too large")?];
    reader.next_frame(&mut bytes)?;
    Ok(bytes)
}

fn latents(reference: &str, prefixes: &[String]) -> Result<()> {
    let path = Path::new(reference);
    let directory = path.parent().context("the prefix needs a directory")?;
    let stem = format!(
        "{}-p",
        path.file_name().context("empty prefix")?.to_string_lossy()
    );
    let mut suffixes: Vec<String> = std::fs::read_dir(directory)?
        .filter_map(|e| e.ok()?.file_name().into_string().ok())
        .filter(|n| n.starts_with(&stem) && n.ends_with(".png"))
        .map(|n| n[stem.len() - 2..n.len() - 4].to_string())
        .collect();
    suffixes.sort();
    ensure!(!suffixes.is_empty(), "no images start with {reference}");
    for prefix in prefixes {
        let (mut errors, mut ratios) = (Vec::new(), Vec::new());
        for suffix in &suffixes {
            let latent = |p: &str| {
                ModelFiles::open(Path::new(&format!("{p}{suffix}.safetensors")))?.read_f32("latent")
            };
            let (d, s) = squares(&latent(reference)?, &latent(prefix)?);
            errors.push((d / s).sqrt());
            let image = |p: &str| pixels(Path::new(&format!("{p}{suffix}.png")));
            let (a, b) = (image(reference)?, image(prefix)?);
            ensure!(a.len() == b.len(), "{suffix}: the images differ in size");
            let square: f64 = a
                .iter()
                .zip(&b)
                .map(|(a, b)| (f64::from(*a) - f64::from(*b)).powi(2))
                .sum::<f64>()
                / a.len() as f64;
            ratios.push(20. * 255f64.log10() - 10. * square.max(1e-12).log10());
        }
        let list = |values: &[f64], digits: usize| {
            let text: Vec<String> = values.iter().map(|v| format!("{v:.digits$}")).collect();
            text.join(" ")
        };
        let median = |values: &[f64]| {
            let mut sorted = values.to_vec();
            sorted.sort_by(f64::total_cmp);
            (sorted[(sorted.len() - 1) / 2] + sorted[sorted.len() / 2]) / 2.
        };
        println!(
            "{prefix}\n  latent error: median {:.4}; {}\n  image PSNR in dB: median {:.1}; {}",
            median(&errors),
            list(&errors, 4),
            median(&ratios),
            list(&ratios, 1)
        );
    }
    println!("order: {}", suffixes.join(" "));
    Ok(())
}

fn main() -> Result<()> {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    match arguments.as_slice() {
        [mode, reference, others @ ..] if !others.is_empty() => match mode.as_str() {
            "weights" => weights(reference, others),
            "latents" => latents(reference, others),
            _ => bail!("unknown mode {mode}"),
        },
        _ => bail!("usage: compare weights|latents REFERENCE OTHER..."),
    }
}

#[cfg(test)]
mod tests {
    use super::four_bits;

    #[test]
    fn four_significant_bits_round_to_nearest_even() {
        // 1.0625 and 1.1875 lie halfway between neighbors 1, 1.125, 1.25.
        for (v, want) in [
            (1., 1.),
            (1.06, 1.),
            (1.0625, 1.),
            (1.07, 1.125),
            (1.1875, 1.25),
            (-1.95, -2.),
            (0., 0.),
        ] {
            assert_eq!(four_bits(v), want, "{v}");
        }
    }
}

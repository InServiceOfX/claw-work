//! PNG files and the records beside them.

use anyhow::{Context, Result, ensure};
use serde::Serialize;
use std::{fs::File, io::BufWriter, path::Path};

/// Map [-1, 1] to 0..=255, rounding to nearest.
fn byte(v: f32) -> u8 {
    ((v.clamp(-1., 1.) * 0.5 + 0.5) * 255.).round() as u8
}

/// Red, green and blue over a white background, from values in [-1, 1].
fn over_white(pixel: &[f32]) -> [u8; 3] {
    let opacity = pixel[3] * 0.5 + 0.5;
    [0, 1, 2].map(|c| byte(opacity * pixel[c] + (1. - opacity)))
}

/// Write `[height, width, 4]` values in [-1, 1]. Fails if the file exists, unless
/// `overwrite` is set.
pub fn write_png(
    path: &Path,
    pixels: &[f32],
    width: usize,
    height: usize,
    keep_transparency: bool,
    overwrite: bool,
) -> Result<()> {
    ensure!(
        pixels.len() == 4 * width * height,
        "pixel array has the wrong size"
    );
    let (color, bytes) = if keep_transparency {
        let bytes: Vec<u8> = pixels.iter().map(|v| byte(*v)).collect();
        (png::ColorType::Rgba, bytes)
    } else {
        (
            png::ColorType::Rgb,
            pixels.chunks_exact(4).flat_map(over_white).collect(),
        )
    };
    let mut options = File::options();
    options.write(true);
    if overwrite {
        options.create(true).truncate(true);
    } else {
        options.create_new(true);
    }
    let file = options
        .open(path)
        .with_context(|| format!("create {}", path.display()))?;
    let mut encoder = png::Encoder::new(BufWriter::new(file), width as u32, height as u32);
    encoder.set_color(color);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.set_source_srgb(png::SrgbRenderingIntent::Perceptual);
    let mut writer = encoder.write_header()?;
    writer.write_image_data(&bytes)?;
    writer.finish()?;
    Ok(())
}

pub fn write_record(path: &Path, record: &impl Serialize) -> Result<()> {
    std::fs::write(path, serde_yaml_ng::to_string(record)?)
        .with_context(|| format!("write {}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_map_to_bytes_and_white_shows_through() {
        assert_eq!([-1., 0., 1., 9.].map(byte), [0, 128, 255, 255]);
        assert_eq!(over_white(&[-1., 0., 1., 1.]), [0, 128, 255]);
        assert_eq!(over_white(&[-1., -1., -1., -1.]), [255; 3]);
    }

    #[test]
    fn files_are_not_replaced_silently() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.png");
        let pixels = [0.5f32; 4 * 6];
        write_png(&path, &pixels, 3, 2, false, false).unwrap();
        assert!(write_png(&path, &pixels, 3, 2, false, false).is_err());
        write_png(&path, &pixels, 3, 2, true, true).unwrap();
        let decoder = png::Decoder::new(std::io::BufReader::new(File::open(&path).unwrap()));
        let reader = decoder.read_info().unwrap();
        let info = reader.info();
        assert_eq!((info.width, info.height), (3, 2));
        assert_eq!(info.color_type, png::ColorType::Rgba);
    }
}

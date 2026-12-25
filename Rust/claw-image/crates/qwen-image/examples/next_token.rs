//! Check of the text encoder on its real weights: with its own output layer it is a
//! language model, so it must predict the next token of ordinary prose well.
//!
//! cargo run --release --example next_token -- DEVICE ENCODER_DIRECTORY TOKENIZER_JSON

use anyhow::{Context as _, Result};
use claw_cuda::{Context, Linear, Rows, Uploader};
use qwen_image::{AttentionKernel, prompt::PromptTokenizer, text_encoder::TextEncoder};
use std::path::PathBuf;

const TEXT: &str = "The capital of France is Paris, and the capital of Italy is Rome. Water \
boils at 100 degrees Celsius at sea level and freezes at 0 degrees. The first president of \
the United States was George Washington. One, two, three, four, five, six, seven, eight.";

fn main() -> Result<()> {
    let mut arguments = std::env::args().skip(1);
    let mut next = |name: &'static str| arguments.next().context(name);
    let device: i32 = next("device index")?.parse()?;
    let encoder = TextEncoder::open(&PathBuf::from(next("encoder directory")?))?;
    let tokenizer = PromptTokenizer::open(&PathBuf::from(next("tokenizer file")?))?;
    let ids = tokenizer.encode(TEXT)?;
    let gpu = Context::new(device)?;
    let mut uploader = Uploader::new(&gpu, false)?;
    let start = std::time::Instant::now();
    let kernel = AttentionKernel::Materialized { query_strip: 512 };
    let states = encoder.hidden_states(&gpu, &mut uploader, &[&ids], kernel, |l, n| {
        eprint!("\rlayer {l} of {n}");
    })?;
    eprintln!(", {:.1} s", start.elapsed().as_secs_f64());

    let (rows, width) = (ids.len(), encoder.shape().width);
    let files = encoder.files();
    let mut hidden = gpu.upload(&states[0])?;
    let scale = uploader.load_f32(files, "model.language_model.norm.weight")?;
    let epsilon = encoder.shape().epsilon;
    gpu.rms_normalize_in_place(
        Rows { rows, width },
        hidden.view_mut(),
        scale.view(),
        0.,
        epsilon,
    )?;
    let name = if files.contains("lm_head.weight") {
        "lm_head.weight"
    } else {
        "model.language_model.embed_tokens.weight"
    };
    let output = uploader.load_f32(files, name)?;
    let vocabulary = output.len() / width;
    let shape = Linear {
        rows,
        input_width: width,
        output_width: vocabulary,
    };
    let mut logits = gpu.allocate::<f32>(rows * vocabulary)?;
    gpu.linear(
        shape,
        output.view(),
        hidden.view(),
        1.,
        0.,
        logits.view_mut(),
    )?;
    let logits = gpu.download(logits.view())?;

    let (mut right, mut information) = (0, 0.);
    for (row, target) in logits.chunks_exact(vocabulary).zip(&ids[1..]) {
        let (best, maximum) =
            row.iter().enumerate().fold(
                (0, f32::MIN),
                |m, (i, v)| if *v > m.1 { (i, *v) } else { m },
            );
        let sum: f64 = row.iter().map(|v| f64::from(v - maximum).exp()).sum();
        information += sum.ln() - f64::from(row[*target as usize] - maximum);
        right += usize::from(best as u32 == *target);
        print!(
            "[{}|{}] ",
            tokenizer.decode(&[*target])?,
            tokenizer.decode(&[best as u32])?
        );
    }
    let n = rows - 1;
    println!(
        "\n{right} of {n} next tokens are the most probable one; {:.2} nats per token \
         (a uniform guess has {:.2})",
        information / n as f64,
        (vocabulary as f64).ln()
    );
    Ok(())
}

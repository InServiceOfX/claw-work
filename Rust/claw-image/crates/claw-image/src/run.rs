//! A job from prompts to files.

use crate::{
    configuration::{Image, Job, Profile, requests},
    output::{write_png, write_record},
    prompt_cache::PromptCache,
};
use anyhow::{Context as _, Result, ensure};
use claw_cuda::Context;
use claw_tensors::{ModelFiles, write_safetensors};
use qwen_image::{
    decoder::Decoder,
    pipeline::{
        DenoiseOptions, EncodedPrompt, ImageRequest, Latent, Progress, denoise, encode_prompts,
    },
    plan::MemoryPlan,
    prompt::PromptTokenizer,
};
use serde::Serialize;
use std::{io::Write as _, path::PathBuf, time::Instant};

const MIB: usize = 1 << 20;

/// Bytes of memory that the operating system can hand out without swapping.
fn available_host_bytes() -> Result<usize> {
    let text = std::fs::read_to_string("/proc/meminfo").context("read /proc/meminfo")?;
    text.lines()
        .find_map(|l| l.strip_prefix("MemAvailable:"))
        .and_then(|v| v.trim().trim_end_matches("kB").trim().parse::<usize>().ok())
        .map(|kib| kib * 1024)
        .context("MemAvailable is missing from /proc/meminfo")
}

/// Page-locked memory that may be used, in bytes. Page-locked memory cannot be swapped out,
/// so 1 GiB stays with the system even if the profile states a budget, and 2 GiB otherwise.
fn host_budget(host_mib: Option<usize>, available: usize) -> Result<usize> {
    let Some(mib) = host_mib else {
        return Ok(available.saturating_sub(2048 * MIB));
    };
    ensure!(
        (mib + 1024) * MIB <= available,
        "memory.host_mib is {mib}, but only {} MiB of host memory are available, and 1024 MiB \
         must stay free",
        available / MIB
    );
    Ok(mib * MIB)
}

/// Options of the denoising phase under the limits of the profile.
pub fn denoise_options(profile: &Profile, gpu: &Context) -> Result<DenoiseOptions> {
    let (free, _) = gpu.memory()?;
    let device_budget = match profile.memory.gpu_mib {
        Some(mib) => {
            ensure!(
                mib * MIB <= free,
                "memory.gpu_mib is {mib}, but only {} MiB of GPU memory are free",
                free / MIB
            );
            mib * MIB
        }
        None => free,
    };
    let host_budget = host_budget(profile.memory.host_mib, available_host_bytes()?)?;
    Ok(DenoiseOptions {
        transformer: profile.model.transformer.clone(),
        adapter: profile
            .model
            .adapter
            .as_ref()
            .map(|a| (a.path.clone(), a.strength)),
        device_budget,
        host_budget,
        mlp_strip: profile.memory.mlp_strip,
        attention: profile.memory.attention.kernel(),
        keep_cached: profile.memory.keep_files_cached,
        temperature_limit: profile.temperature_limit,
    })
}

pub fn describe(plan: &MemoryPlan) -> String {
    let mib = |bytes: usize| bytes.div_ceil(MIB);
    format!(
        "{} of {} blocks on the GPU, {} streamed from {} MiB of page-locked host memory\n\
         GPU memory: weights {} MiB, working arrays {} MiB, reserve {} MiB, total {} MiB",
        plan.blocks - plan.streamed.len(),
        plan.blocks,
        plan.streamed.len(),
        mib(plan.host_bytes),
        mib(plan.weight_bytes),
        mib(plan.working_bytes),
        mib(plan.reserve_bytes),
        mib(plan.device_bytes())
    )
}

/// Replace the current terminal line.
fn status(text: &str) {
    eprint!("\r\x1b[2K{text}");
    std::io::stderr().flush().ok();
}

/// Encoder outputs for `prompts`, from the cache where possible.
pub fn encoded(gpu: &Context, profile: &Profile, prompts: &[&str]) -> Result<Vec<EncodedPrompt>> {
    let cache = profile
        .prompt_cache
        .as_ref()
        .map(|d| PromptCache::open(d, &profile.model.text_encoder))
        .transpose()?;
    let mut found = Vec::with_capacity(prompts.len());
    for prompt in prompts {
        found.push(match &cache {
            Some(cache) => cache.get(prompt)?,
            None => None,
        });
    }
    let missing: Vec<&str> = prompts
        .iter()
        .zip(&found)
        .filter(|(_, f)| f.is_none())
        .map(|(p, _)| *p)
        .collect();
    if !missing.is_empty() {
        let tokenizer = PromptTokenizer::open(&profile.model.tokenizer)?;
        let new = encode_prompts(
            gpu,
            &profile.model.text_encoder,
            &tokenizer,
            &missing,
            profile.memory.attention.kernel(),
            profile.memory.keep_files_cached,
            |layer, layers| status(&format!("encoding: layer {layer} of {layers}")),
        )?;
        eprintln!();
        let mut new = missing.iter().zip(new);
        for entry in found.iter_mut().filter(|f| f.is_none()) {
            let (prompt, encoded) = new.next().unwrap();
            if let Some(cache) = &cache {
                cache.put(prompt, &encoded)?;
            }
            *entry = Some(encoded);
        }
    }
    Ok(found.into_iter().flatten().collect())
}

/// What is written next to each image.
#[derive(Serialize)]
struct Record<'a> {
    #[serde(flatten)]
    image: &'a Image,
    transformer: String,
    adapter: Option<String>,
    adapter_strength: Option<f32>,
    program: String,
    gpu: String,
    streamed_blocks: usize,
    prompt_tokens: usize,
    step_seconds: Vec<f64>,
    decode_seconds: f64,
    peak_gpu_mib: usize,
}

/// Generate every image of the job and return the PNG paths.
pub fn generate(profile: &Profile, job: &Job, overwrite: bool) -> Result<Vec<PathBuf>> {
    let images = job.images(&profile.sampler)?;
    std::fs::create_dir_all(&job.output_directory)
        .with_context(|| format!("create {}", job.output_directory.display()))?;
    let path = |image: &Image, extension: &str| {
        job.output_directory
            .join(format!("{}.{extension}", image.file))
    };
    for (i, image) in images.iter().enumerate() {
        ensure!(
            overwrite || !path(image, "png").exists(),
            "{} exists; choose another base_filename or seed, or pass --overwrite",
            path(image, "png").display()
        );
        ensure!(
            images[..i].iter().all(|other| other.file != image.file),
            "two images of the job would be written to {}",
            path(image, "png").display()
        );
    }
    let gpu = Context::new(profile.device)?;
    let device = claw_cuda::devices()?
        .into_iter()
        .find(|d| d.index == profile.device)
        .context("the selected device is not listed")?;
    let (prompts, requests) = requests(&images);
    plan(
        profile,
        &denoise_options(profile, &gpu)?,
        &prompts,
        &requests,
    )?;
    let start = Instant::now();
    let encoded = encoded(&gpu, profile, &prompts)?;
    eprintln!(
        "{} prompts ready after {:.1} s",
        prompts.len(),
        start.elapsed().as_secs_f64()
    );

    let start = Instant::now();
    let options = denoise_options(profile, &gpu)?;
    let mut streamed = 0;
    let latents = denoise(&gpu, &options, &encoded, &requests, |event| match event {
        Progress::Planned(plan) => {
            streamed = plan.streamed.len();
            eprintln!("{}", describe(&plan));
        }
        Progress::Loading(done, all) => {
            status(&format!("loading: block {done} of {all}"));
            if done == all {
                eprintln!(" after {:.1} s", start.elapsed().as_secs_f64());
            }
        }
        Progress::Cooled(seconds) => status(&format!("paused {seconds:.0} s to cool the GPU")),
        Progress::Step(image, step, steps, seconds) => {
            status(&format!(
                "image {} of {}: step {step} of {steps}, {seconds:.2} s",
                image + 1,
                requests.len()
            ));
            if step == steps {
                eprintln!();
            }
        }
    })?;
    if job.save_latents {
        for (image, latent) in images.iter().zip(&latents) {
            save_latent(&path(image, "safetensors"), latent)?;
        }
    }

    let workspace = profile.memory.decoder_workspace_mib * MIB;
    let decoder = Decoder::load(
        &gpu,
        &profile.model.decoder,
        workspace,
        profile.memory.keep_files_cached,
    )?;
    let mut written = Vec::new();
    for ((image, latent), request) in images.iter().zip(&latents).zip(&requests) {
        if let Some(limit) = profile.temperature_limit {
            gpu.cool_down(limit)?;
        }
        let start = Instant::now();
        let pixels = decoder.decode(&latent.values, latent.size)?;
        let decode_seconds = start.elapsed().as_secs_f64();
        let png = path(image, "png");
        write_png(
            &png,
            &pixels,
            image.width,
            image.height,
            job.keep_transparency,
            overwrite,
        )?;
        let name = |p: &PathBuf| {
            p.file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned()
        };
        let adapter = profile.model.adapter.as_ref();
        write_record(
            &path(image, "yml"),
            &Record {
                image,
                transformer: name(&profile.model.transformer),
                adapter: adapter.map(|a| name(&a.path)),
                adapter_strength: adapter.map(|a| a.strength),
                program: format!("claw-image {}", env!("CARGO_PKG_VERSION")),
                gpu: device.name.clone(),
                streamed_blocks: streamed,
                prompt_tokens: encoded[request.prompt].tokens,
                step_seconds: latent.step_seconds.clone(),
                decode_seconds,
                peak_gpu_mib: gpu.peak_bytes() / MIB,
            },
        )?;
        eprintln!("{} (decoded in {decode_seconds:.1} s)", png.display());
        written.push(png);
    }
    Ok(written)
}

pub fn save_latent(path: &std::path::Path, latent: &Latent) -> Result<()> {
    let (h, w) = latent.size;
    let shape = [h, w, latent.values.len() / (h * w)];
    write_safetensors(path, &[("latent", &shape, &latent.values)], &[])
}

/// Memory plan of a job. Opens every model file and tokenizes the prompts, but reads no
/// weights, so that mistakes appear before the long computation.
fn plan(
    profile: &Profile,
    options: &DenoiseOptions,
    prompts: &[&str],
    requests: &[ImageRequest],
) -> Result<MemoryPlan> {
    ModelFiles::open(&profile.model.text_encoder)?;
    ModelFiles::open(&profile.model.decoder)?;
    let tokenizer = PromptTokenizer::open(&profile.model.tokenizer)?;
    let lengths = prompts
        .iter()
        .map(|p| tokenizer.prompt(p).map(|t| t.ids.len() - t.skipped))
        .collect::<Result<Vec<_>>>()?;
    let (files, adapter) = options.open()?;
    Ok(options
        .plan(&files, adapter.as_ref(), &lengths, requests)?
        .1)
}

/// The memory plan of a job, without computing anything.
pub fn check(profile: &Profile, job: &Job) -> Result<MemoryPlan> {
    let images = job.images(&profile.sampler)?;
    let (prompts, requests) = requests(&images);
    let gpu = Context::new(profile.device)?;
    let options = denoise_options(profile, &gpu)?;
    plan(profile, &options, &prompts, &requests)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn host_budget_leaves_memory_to_the_system() {
        // Default: 2 GiB remain, and a nearly full machine gives no budget.
        assert_eq!(host_budget(None, 9000 * MIB).unwrap(), 6952 * MIB);
        assert_eq!(host_budget(None, 1000 * MIB).unwrap(), 0);
        // An explicit budget may go to 1 GiB, and is refused beyond.
        assert_eq!(host_budget(Some(7700), 8724 * MIB).unwrap(), 7700 * MIB);
        let error = host_budget(Some(7700), 8723 * MIB).unwrap_err().to_string();
        assert!(error.contains("memory.host_mib is 7700"), "{error}");
        assert!(error.contains("8723 MiB"), "{error}");
    }
}

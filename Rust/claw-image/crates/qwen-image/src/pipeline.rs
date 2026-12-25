//! The three phases of a batch: encode the prompts, denoise, decode.
//!
//! Each phase loads its network once, uses it for the whole batch and releases it
//! before the next phase starts.

use crate::{
    AttentionKernel,
    plan::MemoryPlan,
    prompt::PromptTokenizer,
    schedule::{ScheduleOptions, noise_levels},
    text_encoder::TextEncoder,
    transformer::{Adapter, Capacity, Modulation, Prefix, Transformer, TransformerShape},
    transformer::{modulations, project_text},
};
use anyhow::{Context as _, Result, ensure};
use claw_cuda::{Context, DeviceBuffer, Uploader};
use claw_tensors::ModelFiles;
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    time::Instant,
};

/// Pixels per latent cell on each side.
pub const CELL: usize = 16;
/// Heights and widths are multiples of this: upstream groups 2 x 2 latent cells.
pub const SIZE_STEP: usize = 32;

/// Encoder states of a prompt without the system message, `[tokens, width]`.
#[derive(Debug, Clone, PartialEq)]
pub struct EncodedPrompt {
    pub tokens: usize,
    pub states: Vec<f32>,
}

/// Encode `prompts` with the encoder in `directory`.
pub fn encode_prompts(
    gpu: &Context,
    directory: &Path,
    tokenizer: &PromptTokenizer,
    prompts: &[&str],
    kernel: AttentionKernel,
    keep_cached: bool,
    progress: impl FnMut(usize, usize),
) -> Result<Vec<EncodedPrompt>> {
    let encoder = TextEncoder::open(directory)?;
    let tokens = prompts
        .iter()
        .map(|p| tokenizer.prompt(p))
        .collect::<Result<Vec<_>>>()?;
    let ids: Vec<&[u32]> = tokens.iter().map(|t| &t.ids[..]).collect();
    let mut uploader = Uploader::new(gpu, keep_cached)?;
    let states = encoder.hidden_states(gpu, &mut uploader, &ids, kernel, progress)?;
    let width = encoder.shape().width;
    Ok(states
        .into_iter()
        .zip(&tokens)
        .map(|(states, t)| EncodedPrompt {
            tokens: t.ids.len() - t.skipped,
            states: states[t.skipped * width..].to_vec(),
        })
        .collect())
}

/// One image to compute. Prompts are indices into the list of encoded prompts.
#[derive(Debug, Clone, PartialEq)]
pub struct ImageRequest {
    pub prompt: usize,
    /// Prompt of the second evaluation when `guidance` differs from 1.
    pub negative_prompt: Option<usize>,
    pub height: usize,
    pub width: usize,
    pub seed: u64,
    pub guidance: f32,
    pub schedule: ScheduleOptions,
}

impl ImageRequest {
    pub fn cells(&self) -> (usize, usize) {
        (self.height / CELL, self.width / CELL)
    }

    fn check(&self, prompts: usize) -> Result<()> {
        ensure!(
            self.height > 0
                && self.width > 0
                && self.height.is_multiple_of(SIZE_STEP)
                && self.width.is_multiple_of(SIZE_STEP),
            "the image size {} x {} is not a multiple of {SIZE_STEP}",
            self.width,
            self.height
        );
        ensure!(
            self.prompt < prompts && self.negative_prompt.is_none_or(|n| n < prompts),
            "prompt index out of range"
        );
        ensure!(
            self.guidance == 1. || self.negative_prompt.is_some(),
            "guidance {} needs a negative prompt (a single space is the usual one)",
            self.guidance
        );
        Ok(())
    }

    /// The negative prompt, if the guidance makes use of it.
    fn second(&self) -> Option<usize> {
        self.negative_prompt.filter(|_| self.guidance != 1.)
    }
}

/// Files and limits of the denoising phase.
#[derive(Debug, Clone)]
pub struct DenoiseOptions {
    pub transformer: PathBuf,
    pub adapter: Option<(PathBuf, f32)>,
    /// Device and page-locked host bytes that may be used.
    pub device_budget: usize,
    pub host_budget: usize,
    pub mlp_strip: usize,
    pub attention: AttentionKernel,
    pub keep_cached: bool,
    /// Pause between steps while the GPU is this hot, in degrees Celsius.
    pub temperature_limit: Option<i32>,
}

/// Final latent array `[height, width, channels]` of one image.
#[derive(Debug, Clone)]
pub struct Latent {
    pub size: (usize, usize),
    pub values: Vec<f32>,
    pub step_seconds: Vec<f64>,
}

pub enum Progress {
    Planned(MemoryPlan),
    /// (blocks loaded, blocks)
    Loading(usize, usize),
    /// (image, step, steps, seconds)
    Step(usize, usize, usize, f64),
    /// Seconds spent waiting for the GPU to cool.
    Cooled(f64),
}

impl DenoiseOptions {
    pub fn open(&self) -> Result<(ModelFiles, Option<ModelFiles>)> {
        let files = ModelFiles::open(&self.transformer)?;
        let adapter = self
            .adapter
            .as_ref()
            .map(|(path, _)| ModelFiles::open(path))
            .transpose()?;
        Ok((files, adapter))
    }

    /// Placement of the blocks for `requests` with prompts of the given lengths.
    pub fn plan(
        &self,
        files: &ModelFiles,
        adapter: Option<&ModelFiles>,
        prompt_tokens: &[usize],
        requests: &[ImageRequest],
    ) -> Result<(Capacity, MemoryPlan)> {
        ensure!(!requests.is_empty(), "no images were requested");
        for request in requests {
            request.check(prompt_tokens.len())?;
        }
        let tokens = |r: &ImageRequest| r.cells().0 * r.cells().1;
        let both = |r: &ImageRequest| {
            let second = r.second().map_or(0, |n| prompt_tokens[n]);
            (prompt_tokens[r.prompt], second)
        };
        let capacity = Capacity {
            image_tokens: requests.iter().map(tokens).max().unwrap(),
            prefix_tokens: requests
                .iter()
                .map(|r| both(r).0.max(both(r).1))
                .max()
                .unwrap(),
            mlp_strip: self.mlp_strip.max(1),
            attention: self.attention,
        };
        // At most two prefixes are held; the projected prompts are small.
        let held = requests
            .iter()
            .map(|r| both(r).0 + both(r).1)
            .max()
            .unwrap();
        let width = TransformerShape::of(files)?.width;
        let projected = 4 * width * prompt_tokens.iter().sum::<usize>();
        let budget = self.device_budget.saturating_sub(projected);
        let plan = MemoryPlan::new(files, adapter, capacity, &[held], budget, self.host_budget)?;
        Ok((capacity, plan))
    }
}

/// What happens within one image.
enum Event {
    Step(usize, usize, f64),
    Cooled(f64),
}

/// The transformer with everything that depends on prompts and times.
struct Denoiser {
    gpu: Context,
    network: Transformer,
    texts: Vec<DeviceBuffer<f32>>,
    /// Keyed by the bits of the time.
    modulations: BTreeMap<u64, Modulation>,
    /// Prefixes of the prompts in use, at most two.
    prefixes: BTreeMap<usize, Prefix>,
    temperature_limit: Option<i32>,
}

impl Denoiser {
    fn prepare_prefixes(&mut self, request: &ImageRequest) -> Result<()> {
        let needed: Vec<usize> = [Some(request.prompt), request.second()]
            .into_iter()
            .flatten()
            .collect();
        self.prefixes.retain(|prompt, _| needed.contains(prompt));
        for prompt in needed {
            if !self.prefixes.contains_key(&prompt) {
                let at_zero = &self.modulations[&0f64.to_bits()];
                let prefix = self.network.prefix(self.texts[prompt].view(), at_zero)?;
                self.prefixes.insert(prompt, prefix);
            }
        }
        Ok(())
    }

    fn image(&mut self, request: &ImageRequest, mut progress: impl FnMut(Event)) -> Result<Latent> {
        self.prepare_prefixes(request)?;
        let size = request.cells();
        let elements = size.0 * size.1 * self.network.shape().channels;
        let levels = noise_levels(request.schedule, size.0 * size.1)?;
        let mut x = self.gpu.allocate::<f32>(elements)?;
        self.gpu.normal(request.seed, 0, x.view_mut())?;
        let mut with_prompt = self.gpu.allocate::<f32>(elements)?;
        let mut without_prompt = request
            .second()
            .map(|_| self.gpu.allocate::<f32>(elements))
            .transpose()?;
        let steps = levels.len() - 1;
        let mut step_seconds = Vec::with_capacity(steps);
        for (i, pair) in levels.windows(2).enumerate() {
            let start = Instant::now();
            let modulation = &self.modulations[&pair[0].to_bits()];
            let prefix = &self.prefixes[&request.prompt];
            self.network
                .velocity(x.view(), size, modulation, prefix, &mut with_prompt)?;
            if let (Some(prompt), Some(v)) = (request.second(), &mut without_prompt) {
                let prefix = &self.prefixes[&prompt];
                self.network
                    .velocity(x.view(), size, modulation, prefix, v)?;
            }
            self.gpu.euler_step(
                (pair[1] - pair[0]) as f32,
                request.guidance,
                with_prompt.view(),
                without_prompt.as_ref().map(|v| v.view()),
                x.view_mut(),
            )?;
            self.gpu.synchronize()?;
            step_seconds.push(start.elapsed().as_secs_f64());
            progress(Event::Step(i + 1, steps, step_seconds[i]));
            if let Some(limit) = self.temperature_limit {
                let waited = self.gpu.cool_down(limit)?;
                if !waited.is_zero() {
                    progress(Event::Cooled(waited.as_secs_f64()));
                }
            }
        }
        let values = self.gpu.download(x.view())?;
        ensure!(
            values.iter().all(|v| v.is_finite()),
            "the latent array contains values that are not finite"
        );
        Ok(Latent {
            size,
            values,
            step_seconds,
        })
    }
}

/// Compute the latent arrays of all requests.
pub fn denoise(
    gpu: &Context,
    options: &DenoiseOptions,
    prompts: &[EncodedPrompt],
    requests: &[ImageRequest],
    mut progress: impl FnMut(Progress),
) -> Result<Vec<Latent>> {
    let (files, adapter_files) = options.open()?;
    let lengths: Vec<usize> = prompts.iter().map(|p| p.tokens).collect();
    let (capacity, plan) = options.plan(&files, adapter_files.as_ref(), &lengths, requests)?;
    progress(Progress::Planned(plan.clone()));
    let mut times = vec![0.];
    for request in requests {
        let (h, w) = request.cells();
        let levels = noise_levels(request.schedule, h * w)?;
        times.extend(&levels[..levels.len() - 1]);
    }
    times.sort_by(f64::total_cmp);
    times.dedup();
    let mut uploader = Uploader::new(gpu, options.keep_cached)?;
    let sets = modulations(gpu, &files, &mut uploader, &times)?;
    let states: Vec<&[f32]> = prompts.iter().map(|p| &p.states[..]).collect();
    let texts = project_text(gpu, &files, &mut uploader, &states)?;
    let adapter = match (&adapter_files, &options.adapter) {
        (Some(adapter), Some((path, strength))) => {
            let shape = TransformerShape::of(&files)?;
            let adapter = Adapter::load(adapter, &mut uploader, &shape, *strength)
                .with_context(|| format!("load adapter {}", path.display()))?;
            Some(adapter)
        }
        _ => None,
    };
    let network = Transformer::load(
        gpu,
        &files,
        &mut uploader,
        adapter,
        &plan.streamed,
        capacity,
        options.keep_cached,
        |done, all| progress(Progress::Loading(done, all)),
    )?;
    drop(uploader);
    let mut denoiser = Denoiser {
        gpu: gpu.clone(),
        network,
        texts,
        modulations: times.iter().map(|t| t.to_bits()).zip(sets).collect(),
        prefixes: BTreeMap::new(),
        temperature_limit: options.temperature_limit,
    };
    requests
        .iter()
        .enumerate()
        .map(|(image, request)| {
            denoiser.image(request, |event| {
                progress(match event {
                    Event::Step(step, steps, seconds) => {
                        Progress::Step(image, step, steps, seconds)
                    }
                    Event::Cooled(seconds) => Progress::Cooled(seconds),
                });
            })
        })
        .collect()
}

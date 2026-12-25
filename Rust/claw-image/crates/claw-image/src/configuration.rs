//! YAML files: a *profile* describes the machine and the model, a *job* what to
//! draw. Unknown keys are errors.

use anyhow::{Context, Result, ensure};
use qwen_image::{
    AttentionKernel,
    pipeline::{ImageRequest, SIZE_STEP},
    schedule::ScheduleOptions,
};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Profile {
    /// Index in CUDA's own order; `claw-image devices` lists it.
    pub device: i32,
    pub model: Model,
    #[serde(default)]
    pub sampler: Sampler,
    #[serde(default)]
    pub memory: Memory,
    /// Pause between steps when the GPU reaches this temperature in degrees Celsius,
    /// until it is 4 degrees cooler.
    pub temperature_limit: Option<i32>,
    /// Directory for encoder outputs, reused when a prompt occurs again.
    pub prompt_cache: Option<PathBuf>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Model {
    /// GGUF or safetensors file.
    pub transformer: PathBuf,
    pub adapter: Option<AdapterFile>,
    /// Directory with config.json and the safetensors shards.
    pub text_encoder: PathBuf,
    /// tokenizer.json
    pub tokenizer: PathBuf,
    /// Directory with config.json and the safetensors file.
    pub decoder: PathBuf,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AdapterFile {
    pub path: PathBuf,
    #[serde(default = "one")]
    pub strength: f32,
}

fn one() -> f32 {
    1.
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Sampler {
    pub steps: usize,
    pub guidance: f32,
    /// Smallest noise level before 0; null for the few-step adapters.
    pub terminal_level: Option<f64>,
}

/// Settings of the model card for the model without a few-step adapter.
impl Default for Sampler {
    fn default() -> Self {
        Self {
            steps: 35,
            guidance: 5.,
            terminal_level: Some(0.02),
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Memory {
    /// GPU memory that may be used. Default: what is free at the start.
    pub gpu_mib: Option<usize>,
    /// Page-locked host memory for streamed blocks. Default: the available memory
    /// minus 2 GiB. A stated value must leave 1 GiB available.
    pub host_mib: Option<usize>,
    pub mlp_strip: usize,
    pub decoder_workspace_mib: usize,
    /// Leave model files in the page cache after reading them.
    pub keep_files_cached: bool,
    pub attention: AttentionChoice,
}

impl Default for Memory {
    fn default() -> Self {
        Self {
            gpu_mib: None,
            host_mib: None,
            mlp_strip: 4096,
            decoder_workspace_mib: 256,
            keep_files_cached: false,
            attention: AttentionChoice::Fused,
        }
    }
}

#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AttentionChoice {
    Fused,
    Materialized,
}

impl AttentionChoice {
    pub fn kernel(self) -> AttentionKernel {
        match self {
            Self::Fused => AttentionKernel::Fused,
            Self::Materialized => AttentionKernel::Materialized { query_strip: 512 },
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Job {
    pub output_directory: PathBuf,
    pub base_filename: String,
    #[serde(default = "side")]
    pub width: usize,
    #[serde(default = "side")]
    pub height: usize,
    /// Image k of a prompt uses the seed `seed + k`.
    #[serde(default)]
    pub seed: u64,
    #[serde(default = "single")]
    pub number_of_images: usize,
    /// Override the sampler of the profile.
    pub steps: Option<usize>,
    pub guidance: Option<f32>,
    /// Added to the guidance from one image of a prompt to the next.
    #[serde(default)]
    pub guidance_step: f32,
    #[serde(default = "space")]
    pub negative_prompt: String,
    /// Write the transparency channel instead of compositing over white.
    #[serde(default)]
    pub keep_transparency: bool,
    #[serde(default)]
    pub save_latents: bool,
    pub prompts: Vec<PromptEntry>,
}

fn side() -> usize {
    1024
}
fn single() -> usize {
    1
}
fn space() -> String {
    " ".into()
}

/// A prompt, alone or with settings that differ from those of the job.
#[derive(Debug, Clone, Deserialize)]
#[serde(untagged)]
pub enum PromptEntry {
    Text(String),
    Settings(PromptSettings),
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PromptSettings {
    pub prompt: String,
    pub negative_prompt: Option<String>,
    pub width: Option<usize>,
    pub height: Option<usize>,
    pub seed: Option<u64>,
    pub number_of_images: Option<usize>,
}

/// One image of a job with every setting resolved.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Image {
    pub file: String,
    pub prompt: String,
    /// Absent when the guidance is 1, because it is then not evaluated.
    pub negative_prompt: Option<String>,
    pub width: usize,
    pub height: usize,
    pub seed: u64,
    pub steps: usize,
    pub guidance: f32,
    pub terminal_level: Option<f64>,
}

pub fn read<T: DeserializeOwned>(path: &Path) -> Result<T> {
    let text = std::fs::read_to_string(path).with_context(|| format!("read {}", path.display()))?;
    serde_yaml_ng::from_str(&text).with_context(|| format!("parse {}", path.display()))
}

impl Job {
    /// All images in order: for each prompt, its images with increasing seeds.
    pub fn images(&self, sampler: &Sampler) -> Result<Vec<Image>> {
        ensure!(!self.prompts.is_empty(), "the job has no prompts");
        ensure!(
            !self.base_filename.is_empty() && !self.base_filename.contains(['/', '\\']),
            "base_filename must be a file name without a directory"
        );
        let mut images = Vec::new();
        for (number, entry) in self.prompts.iter().enumerate() {
            let own = match entry {
                PromptEntry::Text(prompt) => PromptSettings {
                    prompt: prompt.clone(),
                    ..Default::default()
                },
                PromptEntry::Settings(settings) => settings.clone(),
            };
            let (width, height) = (
                own.width.unwrap_or(self.width),
                own.height.unwrap_or(self.height),
            );
            ensure!(
                width > 0
                    && height > 0
                    && width.is_multiple_of(SIZE_STEP)
                    && height.is_multiple_of(SIZE_STEP),
                "prompt {}: {width} x {height} is not a multiple of {SIZE_STEP}; use for \
                 example {} x {}",
                number + 1,
                width.next_multiple_of(SIZE_STEP).max(SIZE_STEP),
                height.next_multiple_of(SIZE_STEP).max(SIZE_STEP)
            );
            for k in 0..own.number_of_images.unwrap_or(self.number_of_images) {
                let seed = own.seed.unwrap_or(self.seed).wrapping_add(k as u64);
                let guidance =
                    self.guidance.unwrap_or(sampler.guidance) + self.guidance_step * k as f32;
                let negative = own
                    .negative_prompt
                    .as_ref()
                    .unwrap_or(&self.negative_prompt);
                images.push(Image {
                    file: format!("{}-p{:02}-s{seed}", self.base_filename, number + 1),
                    prompt: own.prompt.clone(),
                    negative_prompt: (guidance != 1.).then(|| negative.clone()),
                    width,
                    height,
                    seed,
                    steps: self.steps.unwrap_or(sampler.steps),
                    guidance,
                    terminal_level: sampler.terminal_level,
                });
            }
        }
        ensure!(!images.is_empty(), "the job asks for no images");
        for image in &images {
            ensure!(image.steps > 0, "steps must be at least 1");
            ensure!(
                image.guidance >= 1. && image.guidance.is_finite(),
                "guidance {} is below 1",
                image.guidance
            );
        }
        Ok(images)
    }
}

/// The distinct prompts of `images` and the requests that refer to them.
pub fn requests(images: &[Image]) -> (Vec<&str>, Vec<ImageRequest>) {
    let mut prompts: Vec<&str> = Vec::new();
    let mut index = |text| match prompts.iter().position(|p| *p == text) {
        Some(i) => i,
        None => {
            prompts.push(text);
            prompts.len() - 1
        }
    };
    let requests = images
        .iter()
        .map(|image| ImageRequest {
            prompt: index(&image.prompt),
            negative_prompt: image.negative_prompt.as_deref().map(&mut index),
            height: image.height,
            width: image.width,
            seed: image.seed,
            guidance: image.guidance,
            schedule: ScheduleOptions {
                steps: image.steps,
                terminal: image.terminal_level,
            },
        })
        .collect();
    (prompts, requests)
}

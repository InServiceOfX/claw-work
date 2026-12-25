use anyhow::{Result, ensure};
use clap::{Args, Parser, Subcommand};
use claw_image::{
    configuration::{Job, Profile, PromptEntry, read},
    run,
};
use std::path::PathBuf;

/// Generate images from text with CUDA C++ kernels. Settings come from two YAML
/// files: a profile (machine and model) and a job (what to draw).
#[derive(Parser)]
#[command(version)]
struct Arguments {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Generate the images of a job.
    Generate {
        #[command(flatten)]
        files: Files,
        /// Replace existing images.
        #[arg(long)]
        overwrite: bool,
    },
    /// Print how the model would be placed in memory, without loading it.
    Check {
        #[command(flatten)]
        files: Files,
        /// Prompt length to assume.
        #[arg(long, default_value_t = 300)]
        prompt_tokens: usize,
    },
    /// List the GPUs with the numbers used in profiles.
    Devices,
}

#[derive(Args)]
struct Files {
    /// Machine and model.
    #[arg(long)]
    profile: PathBuf,
    /// Prompts, sizes and seeds.
    #[arg(long)]
    job: PathBuf,
    /// Use this prompt instead of those of the job; may be repeated.
    #[arg(long)]
    prompt: Vec<String>,
    #[arg(long)]
    seed: Option<u64>,
    #[arg(long)]
    width: Option<usize>,
    #[arg(long)]
    height: Option<usize>,
    #[arg(long)]
    steps: Option<usize>,
    #[arg(long)]
    guidance: Option<f32>,
    /// Images per prompt.
    #[arg(long)]
    number_of_images: Option<usize>,
    #[arg(long)]
    base_filename: Option<String>,
    #[arg(long)]
    output_directory: Option<PathBuf>,
}

impl Files {
    fn read(self) -> Result<(Profile, Job)> {
        let profile: Profile = read(&self.profile)?;
        let mut job: Job = read(&self.job)?;
        if !self.prompt.is_empty() {
            job.prompts = self.prompt.into_iter().map(PromptEntry::Text).collect();
        }
        // An option applies to every prompt, also to those with own settings.
        for entry in &mut job.prompts {
            if let PromptEntry::Settings(own) = entry {
                own.seed = self.seed.or(own.seed);
                own.width = self.width.or(own.width);
                own.height = self.height.or(own.height);
                own.number_of_images = self.number_of_images.or(own.number_of_images);
            }
        }
        job.seed = self.seed.unwrap_or(job.seed);
        job.width = self.width.unwrap_or(job.width);
        job.height = self.height.unwrap_or(job.height);
        job.steps = self.steps.or(job.steps);
        job.guidance = self.guidance.or(job.guidance);
        job.number_of_images = self.number_of_images.unwrap_or(job.number_of_images);
        job.base_filename = self.base_filename.unwrap_or(job.base_filename);
        job.output_directory = self.output_directory.unwrap_or(job.output_directory);
        Ok((profile, job))
    }
}

fn main() -> Result<()> {
    match Arguments::parse().command {
        Command::Generate { files, overwrite } => {
            let (profile, job) = files.read()?;
            for path in run::generate(&profile, &job, overwrite)? {
                println!("{}", path.display());
            }
        }
        Command::Check {
            files,
            prompt_tokens,
        } => {
            ensure!(prompt_tokens > 0, "prompt_tokens must be positive");
            let (profile, job) = files.read()?;
            println!(
                "{}",
                run::describe(&run::check(&profile, &job, prompt_tokens)?)
            );
        }
        Command::Devices => {
            for d in claw_cuda::devices()? {
                println!(
                    "{}: {}, {} MiB, compute capability {}.{}",
                    d.index,
                    d.name,
                    d.total_bytes >> 20,
                    d.compute_capability / 10,
                    d.compute_capability % 10
                );
            }
        }
    }
    Ok(())
}

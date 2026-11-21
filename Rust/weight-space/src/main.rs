use anyhow::{Result, ensure};
use clap::{Args, Parser, Subcommand};
use claw_weight_space::{
    assets, discovery,
    edit::Patch,
    engine::Engine,
    evaluation,
    gguf::Gguf,
    pair, projection, quant, referee,
    server::{OwnedServer, ServerConfig},
    write_json_new,
};
use std::{fs::File, path::PathBuf};

#[derive(Parser)]
#[command(
    name = "claw-wsp",
    version,
    about = "Copy-only BF16 editing and controlled local weight-space experiments"
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}
#[derive(Args)]
struct Backend {
    /// Full local Docker image ID (sha256:...), never an automatically pulled tag.
    #[arg(long)]
    image: String,
    /// Explicit GPU UUID or index, as shown by nvidia-smi.
    #[arg(long)]
    gpu: String,
    #[arg(long, default_value_t = 8097)]
    port: u16,
    #[arg(long, default_value_t = 40960)]
    context: usize,
    /// KV-cache type (q8_0, q4_0, ...); omitted keeps llama.cpp's default f16, as every earlier run used.
    #[arg(long)]
    cache_type: Option<String>,
}
impl Backend {
    fn config(self) -> ServerConfig {
        ServerConfig {
            image: self.image,
            gpu: self.gpu,
            port: self.port,
            context: self.context,
            cache_type: self.cache_type,
        }
    }
}
#[derive(Subcommand)]
enum Command {
    Inspect {
        #[arg(long)]
        model: PathBuf,
    },
    Fetch {
        #[arg(long)]
        asset: String,
        #[arg(long)]
        output: PathBuf,
    },
    Patch {
        #[arg(long)]
        model: PathBuf,
        #[arg(long)]
        manifest: PathBuf,
        #[arg(long)]
        patch: PathBuf,
        #[arg(long)]
        output: PathBuf,
    },
    Audit {
        #[arg(long)]
        model: PathBuf,
        #[arg(long)]
        edited: PathBuf,
        #[arg(long)]
        manifest: PathBuf,
        #[arg(long)]
        patch: PathBuf,
    },
    Cases {
        #[arg(long)]
        seed: u64,
        #[arg(long, default_value_t = 24)]
        count: usize,
        #[arg(long)]
        output: PathBuf,
    },
    Evaluate {
        #[arg(long)]
        model: PathBuf,
        #[arg(long)]
        cases: PathBuf,
        #[arg(long)]
        output: PathBuf,
        #[arg(long)]
        arm: String,
        #[arg(long, default_value_t = 8192)]
        max_tokens: usize,
        #[arg(long)]
        no_thinking: bool,
        #[command(flatten)]
        backend: Backend,
    },
    Compare {
        #[arg(long)]
        left: PathBuf,
        #[arg(long)]
        right: PathBuf,
        #[arg(long)]
        output: Option<PathBuf>,
    },
    Project {
        #[arg(long)]
        input: PathBuf,
        #[arg(long)]
        output: PathBuf,
    },
    /// Referee protocol: sample a frozen proof/mutant case file on one checkpoint.
    Referee {
        #[arg(long)]
        model: PathBuf,
        #[arg(long)]
        cases: PathBuf,
        #[arg(long)]
        output: PathBuf,
        /// base, edit, prompt (base weights plus the pre-registered instruction) or discovery.
        #[arg(long)]
        arm: String,
        #[arg(long, default_value_t = 3)]
        samples: usize,
        #[arg(long, default_value_t = 12288)]
        max_tokens: usize,
        #[command(flatten)]
        backend: Backend,
    },
    /// Paired comparison of two referee runs.
    RefereeCompare {
        #[arg(long)]
        left: PathBuf,
        #[arg(long)]
        right: PathBuf,
        #[arg(long)]
        output: Option<PathBuf>,
        /// The runs use different models (and so different `</think>` tokens and tool builds); cases,
        /// seeds, sampling, cap, context and runtime image must still match.
        #[arg(long)]
        cross_model: bool,
    },
    /// Re-grade a finished referee run, splitting each answer at the `</think>` token.
    RefereeRegrade {
        #[arg(long)]
        run: PathBuf,
        #[arg(long)]
        model: PathBuf,
        #[arg(long)]
        output: PathBuf,
        #[command(flatten)]
        backend: Backend,
    },
    /// Token-ID input for the C++ capture tool, from referee runs.
    CaptureInput {
        #[arg(long, num_args = 1.., required = true)]
        runs: Vec<PathBuf>,
        #[arg(long)]
        output: PathBuf,
        #[arg(long)]
        records: PathBuf,
    },
    /// Is short reasoning associated with missed planted errors? (gate statistics)
    Gate {
        #[arg(long)]
        records: PathBuf,
    },
    /// Directions, head scores and an edit plan from captured activations.
    Discover {
        #[arg(long)]
        model: PathBuf,
        #[arg(long)]
        capture: PathBuf,
        #[arg(long)]
        records: PathBuf,
        #[arg(long)]
        fraction: f64,
        #[arg(long, default_value_t = 256)]
        attention_head_width: usize,
        #[arg(long, default_value_t = 128)]
        linear_head_width: usize,
        #[arg(long, default_value_t = Engine::default_name().to_string())]
        engine: String,
        #[arg(long)]
        output: PathBuf,
    },
    /// control.gguf (planned tensors in FP32, unedited) and edited.gguf, audited.
    MakePair {
        #[arg(long)]
        model: PathBuf,
        #[arg(long)]
        plan: PathBuf,
        #[arg(long)]
        output: PathBuf,
        #[arg(long, default_value_t = Engine::default_name().to_string())]
        engine: String,
    },
    /// Dequantize one tensor on the GPU and on the CPU reference; optionally
    /// also with ggml's own routine through the C++ helper `wsp-ggml-dequant`.
    DequantCheck {
        #[arg(long)]
        model: PathBuf,
        #[arg(long)]
        tensor: String,
        #[arg(long)]
        ggml_helper: Option<PathBuf>,
        #[arg(long)]
        scratch: Option<PathBuf>,
    },
    /// Start only an isolated server; Enter/EOF stops the owned container.
    Serve {
        #[arg(long)]
        model: PathBuf,
        #[arg(long)]
        log: PathBuf,
        #[command(flatten)]
        backend: Backend,
    },
}

#[derive(serde::Deserialize)]
struct ProjectionInput {
    weights: Vec<f32>,
    rows: usize,
    cols: usize,
    direction: Vec<f32>,
    selected: Vec<usize>,
    alpha: f32,
}
fn print(value: &impl serde::Serialize) -> Result<()> {
    println!("{}", serde_json::to_string_pretty(value)?);
    Ok(())
}
fn main() -> Result<()> {
    match Cli::parse().command {
        Command::Inspect { model } => print(&Gguf::inspect(&model)?)?,
        Command::Fetch { asset, output } => {
            assets::fetch(&asset, &output)?;
            print(
                &serde_json::json!({"asset":asset,"sha256":claw_weight_space::hash_file(&output)?}),
            )?;
        }
        Command::Patch {
            model,
            manifest,
            patch,
            output,
        } => {
            let (_, r) = Patch::load(&manifest, &patch)?.apply(&model, &output)?;
            print(&r)?;
        }
        Command::Audit {
            model,
            edited,
            manifest,
            patch,
        } => print(&Patch::load(&manifest, &patch)?.audit(&model, &edited)?)?,
        Command::Cases {
            seed,
            count,
            output,
        } => write_json_new(&output, &evaluation::synthetic_cases(seed, count)?)?,
        Command::Evaluate {
            model,
            cases,
            output,
            arm,
            max_tokens,
            no_thinking,
            backend,
        } => {
            let summary = evaluation::run(
                &model,
                &cases,
                &output,
                &arm,
                max_tokens,
                !no_thinking,
                backend.config(),
            )?;
            print(&summary)?;
            ensure!(
                summary["errors"].as_u64() == Some(0),
                "evaluation contains infrastructure/protocol errors; inspect retained results"
            );
        }
        Command::Compare {
            left,
            right,
            output,
        } => {
            let result = evaluation::compare(&left, &right)?;
            if let Some(out) = output {
                write_json_new(&out, &result)?;
            }
            print(&result)?;
        }
        Command::Project { input, output } => {
            ensure!(
                std::fs::metadata(&input)?.len() <= 64 * 1024 * 1024,
                "projection input too large"
            );
            let p: ProjectionInput = serde_json::from_reader(File::open(input)?)?;
            write_json_new(
                &output,
                &projection::project(
                    &p.weights,
                    p.rows,
                    p.cols,
                    &p.direction,
                    &p.selected,
                    p.alpha,
                )?,
            )?;
        }
        Command::Referee {
            model,
            cases,
            output,
            arm,
            samples,
            max_tokens,
            backend,
        } => {
            let summary = referee::run(
                &model,
                &cases,
                &output,
                &arm,
                max_tokens,
                samples,
                backend.config(),
            )?;
            print(&summary)?;
            ensure!(
                summary["errors"].as_u64() == Some(0),
                "referee run contains infrastructure/protocol errors; inspect retained results"
            );
        }
        Command::RefereeRegrade {
            run,
            model,
            output,
            backend,
        } => print(&referee::regrade(&run, &model, &output, backend.config())?)?,
        Command::RefereeCompare {
            left,
            right,
            output,
            cross_model,
        } => {
            let result = referee::compare(&left, &right, cross_model)?;
            if let Some(out) = output {
                write_json_new(&out, &result)?;
            }
            print(&result)?;
        }
        Command::CaptureInput {
            runs,
            output,
            records,
        } => {
            let runs: Vec<&std::path::Path> = runs.iter().map(PathBuf::as_path).collect();
            print(&referee::capture_input(&runs, &output, &records)?)?;
        }
        Command::Gate { records } => print(&discovery::gate(&discovery::read_records(&records)?))?,
        Command::Discover {
            model,
            capture,
            records,
            fraction,
            attention_head_width,
            linear_head_width,
            engine,
            output,
        } => {
            let plan = discovery::plan(
                &model,
                &capture,
                &discovery::read_records(&records)?,
                fraction,
                &discovery::Shapes {
                    attention_head_width,
                    linear_head_width,
                },
                Engine::parse(&engine)?,
            )?;
            write_json_new(&output, &plan)?;
            print(
                &serde_json::json!({"heads_total":plan.heads_total,"selected":plan.selected,"diagnostics":plan.diagnostics["layers"],"gate":plan.diagnostics["gate"]}),
            )?;
        }
        Command::MakePair {
            model,
            plan,
            output,
            engine,
        } => print(&pair::make(
            &model,
            &plan,
            &output,
            Engine::parse(&engine)?,
        )?)?,
        Command::DequantCheck {
            model,
            tensor,
            ggml_helper,
            scratch,
        } => print(&dequant_check(&model, &tensor, ggml_helper, scratch)?)?,
        Command::Serve {
            model,
            log,
            backend,
        } => {
            let s = OwnedServer::start(&model, &log, &backend.config())?;
            println!("{} ready; Enter or EOF stops this experiment server", s.url);
            let mut line = String::new();
            std::io::stdin().read_line(&mut line)?;
        }
    }
    Ok(())
}

fn dequant_check(
    model: &std::path::Path,
    name: &str,
    helper: Option<PathBuf>,
    scratch: Option<PathBuf>,
) -> Result<serde_json::Value> {
    let g = Gguf::inspect(model)?;
    let t = g.tensor(name)?;
    let raw = g.read_data(model, t)?;
    let n = usize::try_from(t.elements()?)?;
    let cpu = quant::dequantize(t.storage_type, &raw, n)?;
    let engine = Engine::parse(Engine::default_name())?;
    let gpu = engine.dequantize(t.storage_type, &raw, n)?;
    let gpu_diff = cpu
        .iter()
        .zip(&gpu)
        .filter(|(a, b)| a.to_bits() != b.to_bits())
        .count();
    let mut result = serde_json::json!({"tensor":name,"type":quant::type_name(t.storage_type),"elements":n,"engine":format!("{engine:?}"),"gpu_vs_cpu_bitwise_differences":gpu_diff});
    if let Some(helper) = helper {
        let dir =
            scratch.ok_or_else(|| anyhow::anyhow!("--scratch is required with --ggml-helper"))?;
        claw_weight_space::ensure_external_output(&dir)?;
        std::fs::create_dir(&dir)?;
        let input = dir.join("tensor.bin");
        let output = dir.join("ggml.f32");
        std::fs::write(&input, &raw)?;
        let status = std::process::Command::new(helper)
            .arg(t.storage_type.to_string())
            .arg(&input)
            .arg(n.to_string())
            .arg(&output)
            .status()?;
        ensure!(status.success(), "ggml helper failed");
        let bytes = std::fs::read(&output)?;
        let oracle = quant::dequantize(quant::F32, &bytes, n)?;
        let differ = cpu
            .iter()
            .zip(&oracle)
            .filter(|(a, b)| a.to_bits() != b.to_bits())
            .count();
        let max_abs = cpu
            .iter()
            .zip(&oracle)
            .map(|(a, b)| (f64::from(*a) - f64::from(*b)).abs())
            .fold(0f64, f64::max);
        let max_rel = cpu
            .iter()
            .zip(&oracle)
            .filter(|(_, b)| **b != 0.)
            .map(|(a, b)| ((f64::from(*a) - f64::from(*b)) / f64::from(*b)).abs())
            .fold(0f64, f64::max);
        result["ggml_oracle_bitwise_differences"] = differ.into();
        result["ggml_oracle_max_abs_difference"] = max_abs.into();
        result["ggml_oracle_max_relative_difference"] = max_rel.into();
    }
    Ok(result)
}

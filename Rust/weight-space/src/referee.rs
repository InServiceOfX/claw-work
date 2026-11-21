//! Referee protocol: a model judges a proof split into numbered steps and
//! answers `VERDICT: CORRECT|INCORRECT` and `FIRST WRONG STEP: <n|none>`.
//!
//! Cases come from a frozen JSON file (for the Yang–Mills work, exported by
//! mathphysics `bin/ym-micro export-cases`): unmodified proofs (expected
//! CORRECT) and *mutants* with one planted error at a known step (expected
//! INCORRECT at that step). Each case is sampled `samples` times with fixed
//! seeds. Prompts are sent as token IDs and every prompt and generated token
//! ID is retained, so the activation-capture tool can replay exactly what the
//! model saw and wrote.
use crate::{
    evaluation::{PairedStatistics, paired_statistics},
    hash_bytes, hash_file,
    server::{OwnedServer, ServerConfig, local_client, read_json_response},
    write_json_new,
};
use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, HashSet},
    fs::{self, File, OpenOptions},
    io::{BufRead, BufReader, Write},
    path::Path,
    time::Instant,
};

pub const PROTOCOL: &str = "wsp-referee-v1-temp0.6-topk20-topp0.95-minp0-nopenalty-thinking";
/// Pre-registered prompt-only control for "reasons too briefly": the base
/// model with an explicit instruction to check every step at length.
pub const PROMPT_CONTROL_SUFFIX: &str = "\n\nBefore you answer, check every step separately and in full detail, recomputing each formula yourself. Do not stop early.";
pub const ARMS: [&str; 4] = ["base", "edit", "prompt", "discovery"];
const BASE_SEED: u32 = 20261117;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum Verdict {
    Correct,
    Incorrect,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RefereeCase {
    pub id: String,
    /// The proof (unit) a case belongs to; mutants share their original's group.
    pub group: String,
    pub prompt: String,
    pub expected: Verdict,
    /// For a mutant, the step that was changed.
    #[serde(default)]
    pub step: Option<u32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RefereeSettings {
    pub arm: String,
    pub max_tokens: usize,
    pub samples: usize,
    pub seed: u32,
    pub case_sha256: String,
    pub input_case_file_sha256: String,
    pub model_sha256: String,
    pub tool_sha256: String,
    pub prompt_suffix: String,
    pub think_end_token: u32,
    pub server: ServerConfig,
    pub protocol: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct RefereeOutcome {
    pub id: String,
    pub case_id: String,
    pub sample: usize,
    pub seed: u32,
    pub verdict: Option<Verdict>,
    pub step: Option<u32>,
    /// Verdict INCORRECT.
    pub flagged: bool,
    /// Verdict INCORRECT naming the planted step (mutants only).
    pub located: bool,
    /// Pre-registered primary outcome: a mutant located, or an original passed.
    pub correct: bool,
    pub thinking_closed: bool,
    pub cap_hit: bool,
    pub tokens: usize,
    pub reasoning_tokens: usize,
    pub seconds: f64,
    pub error: Option<String>,
    pub prompt_tokens: Vec<u32>,
    pub generated_tokens: Vec<u32>,
    pub content: String,
}

pub fn load_cases(path: &Path) -> Result<Vec<RefereeCase>> {
    ensure!(
        fs::metadata(path)?.len() < 16 * 1024 * 1024,
        "case file too large"
    );
    let cases: Vec<RefereeCase> = serde_json::from_reader(File::open(path)?)?;
    ensure!(
        !cases.is_empty() && cases.len() <= 2000,
        "invalid case count"
    );
    let mut ids = HashSet::new();
    for c in &cases {
        ensure!(
            !c.id.is_empty() && !c.id.contains('#') && ids.insert(c.id.clone()),
            "empty, duplicate or '#'-containing case id {}",
            c.id
        );
        ensure!(
            !c.group.is_empty() && !c.prompt.is_empty() && c.prompt.len() < 200_000,
            "invalid case {}",
            c.id
        );
        match c.expected {
            Verdict::Correct => ensure!(c.step.is_none(), "{}: CORRECT case with a step", c.id),
            Verdict::Incorrect => {
                ensure!(
                    c.step.is_some_and(|s| s > 0),
                    "{}: mutant without a step",
                    c.id
                )
            }
        }
    }
    Ok(cases)
}

/// Parse the final answer (text after the last `</think>`, or the whole text
/// when `thinking` is false). Markdown emphasis and code marks are ignored.
pub fn parse_answer(text: &str, thinking: bool) -> (Option<Verdict>, Option<u32>) {
    let answer = match text.rsplit_once("</think>") {
        Some((_, a)) => a,
        None if thinking => return (None, None),
        None => text,
    };
    let clean: String = answer.chars().filter(|c| !matches!(c, '*' | '`')).collect();
    let mut verdict = None;
    let mut step = None;
    for line in clean.lines() {
        let line = line.trim();
        let upper = line.to_ascii_uppercase();
        if let Some(rest) = upper.strip_prefix("VERDICT:") {
            let word = rest.trim();
            verdict = if word.starts_with("INCORRECT") {
                Some(Verdict::Incorrect)
            } else if word.starts_with("CORRECT") {
                Some(Verdict::Correct)
            } else {
                None
            };
        } else if let Some(rest) = upper.strip_prefix("FIRST WRONG STEP:") {
            let digits: String = rest
                .trim()
                .trim_start_matches("STEP")
                .trim()
                .chars()
                .take_while(|c| c.is_ascii_digit())
                .collect();
            step = digits.parse().ok();
        }
    }
    (verdict, step)
}

/// Grade one answer against a case: (flagged, located, correct).
pub fn grade(
    case: &RefereeCase,
    verdict: Option<Verdict>,
    step: Option<u32>,
) -> (bool, bool, bool) {
    let flagged = verdict == Some(Verdict::Incorrect);
    let located = flagged && case.step.is_some() && step == case.step;
    let correct = match case.expected {
        Verdict::Incorrect => located,
        Verdict::Correct => verdict == Some(Verdict::Correct),
    };
    (flagged, located, correct)
}

fn detokenize(client: &reqwest::blocking::Client, url: &str, tokens: &[u32]) -> Result<String> {
    let value = read_json_response(
        client
            .post(format!("{url}/detokenize"))
            .json(&json!({"tokens": tokens}))
            .send()?,
    )?;
    Ok(value["content"].as_str().context("detokenize response lacks content")?.to_string())
}

/// Verdict and step from one generation. The answer is the text after `</think>`. Some models
/// (Phi-4-reasoning-plus) emit `</think>` as a special token that the server leaves out of the
/// returned text; the answer is then the detokenized tokens after its first occurrence.
fn answer_from(
    client: &reqwest::blocking::Client,
    url: &str,
    content: &str,
    generated: &[u32],
    think_end: u32,
) -> Result<(Option<Verdict>, Option<u32>)> {
    if content.contains("</think>") {
        return Ok(parse_answer(content, true));
    }
    match generated.iter().position(|t| *t == think_end) {
        Some(p) => Ok(parse_answer(&detokenize(client, url, &generated[p + 1..])?, false)),
        None => Ok((None, None)),
    }
}

fn tokenize(client: &reqwest::blocking::Client, url: &str, content: &str) -> Result<Vec<u32>> {
    let value = read_json_response(
        client
            .post(format!("{url}/tokenize"))
            .json(&json!({"content":content,"add_special":false,"parse_special":true}))
            .send()?,
    )?;
    serde_json::from_value(value["tokens"].clone()).context("tokenize response lacks token IDs")
}

pub fn run(
    model: &Path,
    cases_path: &Path,
    out: &Path,
    arm: &str,
    max_tokens: usize,
    samples: usize,
    cfg: ServerConfig,
) -> Result<Value> {
    crate::ensure_external_output(out)?;
    ensure!(ARMS.contains(&arm), "arm must be one of {ARMS:?}");
    ensure!((1..=16).contains(&samples), "samples must be 1..16");
    ensure!(
        (256..=32768).contains(&max_tokens) && cfg.context >= max_tokens + 8192,
        "context must exceed the generation cap by at least 8,192 prompt tokens"
    );
    let cases = load_cases(cases_path)?;
    let suffix = if arm == "prompt" {
        PROMPT_CONTROL_SUFFIX
    } else {
        ""
    };
    fs::create_dir(out).context("run output directory must be fresh")?;
    write_json_new(&out.join("cases.json"), &cases)?;
    let server = OwnedServer::start(model, &out.join("server.log"), &cfg)?;
    let client = local_client(1800)?;
    let think_end = tokenize(&client, &server.url, "</think>")?;
    ensure!(
        think_end.len() == 1,
        "</think> is not a single special token for this model"
    );
    let settings = RefereeSettings {
        arm: arm.into(),
        max_tokens,
        samples,
        seed: BASE_SEED,
        case_sha256: hash_bytes(&serde_json::to_vec(&cases)?),
        input_case_file_sha256: hash_file(cases_path)?,
        model_sha256: hash_file(model)?,
        tool_sha256: hash_file(&std::env::current_exe()?)?,
        prompt_suffix: suffix.into(),
        think_end_token: think_end[0],
        server: cfg,
        protocol: PROTOCOL.into(),
    };
    write_json_new(&out.join("settings.json"), &settings)?;
    let mut results = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(out.join("results.jsonl"))?;
    let mut outcomes = Vec::new();
    let total = cases.len() * samples;
    for (i, case) in cases.iter().enumerate() {
        for sample in 0..samples {
            let seed = BASE_SEED + (i * samples + sample) as u32;
            let mut item = RefereeOutcome {
                id: format!("{}#{sample}", case.id),
                case_id: case.id.clone(),
                sample,
                seed,
                ..Default::default()
            };
            let start = Instant::now();
            let result = (|| -> Result<()> {
                let template = json!({"messages":[{"role":"user","content":format!("{}{suffix}", case.prompt)}],"add_generation_prompt":true,"chat_template_kwargs":{"enable_thinking":true}});
                let rendered = read_json_response(
                    client
                        .post(format!("{}/apply-template", server.url))
                        .json(&template)
                        .send()?,
                )?;
                let prompt = rendered["prompt"]
                    .as_str()
                    .context("template response lacks prompt")?;
                // ChatML (Qwen) or Phi-style turn tags; the generation prompt must end the rendered prompt.
                let tail = ["<|im_start|>assistant", "<|assistant|>"]
                    .iter()
                    .filter_map(|marker| prompt.rsplit_once(marker).map(|(head, tail)| (head.len(), tail)))
                    .max_by_key(|(at, _)| *at)
                    .context("unsupported chat template")?
                    .1;
                ensure!(!tail.contains("</think>"), "template disabled thinking");
                item.prompt_tokens = tokenize(&client, &server.url, prompt)?;
                ensure!(
                    item.prompt_tokens.len() + max_tokens <= settings.server.context,
                    "prompt of {} tokens does not fit the context",
                    item.prompt_tokens.len()
                );
                let request = json!({"prompt":item.prompt_tokens,"n_predict":max_tokens,"seed":seed,"temperature":0.6,"top_p":0.95,"top_k":20,"min_p":0.0,"presence_penalty":0.0,"frequency_penalty":0.0,"repeat_penalty":1.0,"cache_prompt":false,"return_tokens":true,"stream":false});
                let raw = read_json_response(
                    client
                        .post(format!("{}/completion", server.url))
                        .json(&request)
                        .send()?,
                )?;
                let gs = &raw["generation_settings"];
                for (key, expected) in [
                    ("temperature", 0.6),
                    ("top_p", 0.95),
                    ("top_k", 20.),
                    ("min_p", 0.),
                    ("presence_penalty", 0.),
                    ("repeat_penalty", 1.),
                    ("n_predict", max_tokens as f64),
                    ("seed", f64::from(seed)),
                ] {
                    ensure!(
                        gs[key]
                            .as_f64()
                            .is_some_and(|v| (v - expected).abs() < 1e-5),
                        "runtime did not confirm {key}"
                    );
                }
                ensure!(
                    raw["truncated"].as_bool() == Some(false),
                    "runtime context truncated"
                );
                let stop = raw["stop_type"].as_str().context("missing stop reason")?;
                ensure!(
                    ["eos", "word", "limit"].contains(&stop),
                    "unexpected stop reason {stop}"
                );
                item.content = raw["content"]
                    .as_str()
                    .context("missing completion content")?
                    .into();
                item.generated_tokens = serde_json::from_value(raw["tokens"].clone())
                    .context("missing generated token IDs")?;
                item.tokens = item.generated_tokens.len();
                item.cap_hit = stop == "limit";
                item.reasoning_tokens = item
                    .generated_tokens
                    .iter()
                    .position(|t| *t == settings.think_end_token)
                    .unwrap_or(item.generated_tokens.len());
                item.thinking_closed = item.reasoning_tokens < item.generated_tokens.len();
                let (verdict, step) = answer_from(
                    &client,
                    &server.url,
                    &item.content,
                    &item.generated_tokens,
                    settings.think_end_token,
                )?;
                item.verdict = verdict;
                item.step = step;
                (item.flagged, item.located, item.correct) = grade(case, verdict, step);
                Ok(())
            })();
            item.seconds = start.elapsed().as_secs_f64();
            if let Err(e) = result {
                item.error = Some(format!("{e:#}"));
                item.correct = false;
            }
            serde_json::to_writer(&mut results, &item)?;
            results.write_all(b"\n")?;
            results.flush()?;
            results.sync_data()?;
            eprintln!(
                "{arm} {}/{total} {} verdict={:?} step={:?} correct={} reasoning={} cap={} error={}",
                outcomes.len() + 1,
                item.id,
                item.verdict,
                item.step,
                item.correct,
                item.reasoning_tokens,
                item.cap_hit,
                item.error.as_deref().unwrap_or("none")
            );
            outcomes.push(item);
        }
    }
    drop(server);
    ensure!(
        hash_file(model)? == settings.model_sha256,
        "model changed during evaluation"
    );
    let summary = summarize(&cases, &outcomes);
    write_json_new(&out.join("summary.json"), &summary)?;
    Ok(summary)
}

/// Re-grade a finished run with `answer_from` (token-position split), without generating anything.
/// Writes `settings.json` (unchanged apart from the tool hash), `cases.json`, `results.jsonl`,
/// `summary.json` and `regrade.json` into the fresh directory `out`.
pub fn regrade(run_dir: &Path, model: &Path, out: &Path, cfg: ServerConfig) -> Result<Value> {
    crate::ensure_external_output(out)?;
    let mut settings: RefereeSettings = serde_json::from_reader(File::open(run_dir.join("settings.json"))?)?;
    ensure!(hash_file(model)? == settings.model_sha256, "model differs from the run's model");
    let cases: Vec<RefereeCase> = serde_json::from_reader(File::open(run_dir.join("cases.json"))?)?;
    ensure!(hash_bytes(&serde_json::to_vec(&cases)?) == settings.case_sha256, "case file hash mismatch");
    let by_id: BTreeMap<String, RefereeCase> = cases.iter().map(|c| (c.id.clone(), c.clone())).collect();
    let mut items = read_outcomes(run_dir)?;
    fs::create_dir(out).context("regrade output directory must be fresh")?;
    let server = OwnedServer::start(model, &out.join("server.log"), &cfg)?;
    let client = local_client(600)?;
    let think_end = tokenize(&client, &server.url, "</think>")?;
    ensure!(think_end == vec![settings.think_end_token], "</think> token differs from the run's");
    let mut changed = 0;
    for item in items.iter_mut() {
        if item.error.is_some() {
            continue;
        }
        let case = by_id.get(&item.case_id).context("result for an unknown case")?;
        let (verdict, step) =
            answer_from(&client, &server.url, &item.content, &item.generated_tokens, settings.think_end_token)?;
        if verdict != item.verdict || step != item.step {
            changed += 1;
        }
        item.verdict = verdict;
        item.step = step;
        (item.flagged, item.located, item.correct) = grade(case, verdict, step);
    }
    drop(server);
    let original_tool = settings.tool_sha256.clone();
    settings.tool_sha256 = hash_file(&std::env::current_exe()?)?;
    write_json_new(&out.join("settings.json"), &settings)?;
    write_json_new(&out.join("cases.json"), &cases)?;
    let mut results = OpenOptions::new().write(true).create_new(true).open(out.join("results.jsonl"))?;
    for item in &items {
        serde_json::to_writer(&mut results, item)?;
        results.write_all(b"\n")?;
    }
    let summary = summarize(&cases, &items);
    write_json_new(&out.join("summary.json"), &summary)?;
    let note = json!({"source_run": run_dir, "generating_tool_sha256": original_tool, "rows_changed": changed,
                      "method": "answer = text after </think>, or the detokenized tokens after the </think> token"});
    write_json_new(&out.join("regrade.json"), &note)?;
    Ok(json!({"summary": summary, "regrade": note}))
}

pub fn read_outcomes(dir: &Path) -> Result<Vec<RefereeOutcome>> {
    BufReader::new(File::open(dir.join("results.jsonl"))?)
        .lines()
        .map(|l| Ok(serde_json::from_str(&l?)?))
        .collect()
}

pub fn summarize(cases: &[RefereeCase], items: &[RefereeOutcome]) -> Value {
    let by_id: BTreeMap<&str, &RefereeCase> = cases.iter().map(|c| (c.id.as_str(), c)).collect();
    let mutant = |o: &&RefereeOutcome| {
        by_id
            .get(o.case_id.as_str())
            .is_some_and(|c| c.expected == Verdict::Incorrect)
    };
    let mutants: Vec<&RefereeOutcome> = items.iter().filter(mutant).collect();
    let originals: Vec<&RefereeOutcome> = items.iter().filter(|o| !mutant(o)).collect();
    let count =
        |v: &[&RefereeOutcome], f: fn(&RefereeOutcome) -> bool| v.iter().filter(|o| f(o)).count();
    let mean_reasoning = |v: &[&RefereeOutcome]| {
        if v.is_empty() {
            0.
        } else {
            v.iter().map(|o| o.reasoning_tokens as f64).sum::<f64>() / v.len() as f64
        }
    };
    json!({
        "attempts": items.len(),
        "errors": items.iter().filter(|o| o.error.is_some()).count(),
        "correct": items.iter().filter(|o| o.correct && o.error.is_none()).count(),
        "mutant_attempts": mutants.len(),
        "mutants_located": count(&mutants, |o| o.located),
        "mutants_flagged": count(&mutants, |o| o.flagged),
        "original_attempts": originals.len(),
        "false_alarms": count(&originals, |o| o.flagged),
        "originals_passed": count(&originals, |o| o.correct),
        "unparsed": items.iter().filter(|o| o.error.is_none() && o.verdict.is_none()).count(),
        "cap_hits": items.iter().filter(|o| o.cap_hit).count(),
        "mean_reasoning_tokens_mutants": mean_reasoning(&mutants),
        "mean_reasoning_tokens_originals": mean_reasoning(&originals),
    })
}

/// Paired comparison of two runs over the same cases, samples and seeds.
pub fn compare(left: &Path, right: &Path, cross_model: bool) -> Result<Value> {
    let read = |p: &Path| -> Result<RefereeSettings> {
        Ok(serde_json::from_reader(File::open(
            p.join("settings.json"),
        )?)?)
    };
    let a = read(left)?;
    let b = read(right)?;
    ensure!(
        a.protocol == PROTOCOL && b.protocol == PROTOCOL,
        "unknown referee protocol"
    );
    ensure!(
        a.case_sha256 == b.case_sha256
            && a.input_case_file_sha256 == b.input_case_file_sha256
            && a.samples == b.samples
            && a.seed == b.seed
            && a.max_tokens == b.max_tokens
            && (cross_model || (a.tool_sha256 == b.tool_sha256 && a.think_end_token == b.think_end_token)),
        "mismatched cases, sampling or tool"
    );
    ensure!(
        a.server.image == b.server.image && a.server.context == b.server.context,
        "mismatched runtime"
    );
    for s in [&a, &b] {
        let expected_suffix = if s.arm == "prompt" {
            PROMPT_CONTROL_SUFFIX
        } else {
            ""
        };
        ensure!(
            s.prompt_suffix == expected_suffix,
            "undeclared prompt change"
        );
    }
    if cross_model {
        ensure!(a.model_sha256 != b.model_sha256, "--cross-model given for runs of the same model");
    } else if (a.arm == "edit") == (b.arm == "edit") {
        ensure!(a.model_sha256 == b.model_sha256, "control weights differ");
    } else {
        ensure!(
            a.model_sha256 != b.model_sha256,
            "edited and control checkpoints have identical hashes"
        );
    }
    let cases: Vec<RefereeCase> = serde_json::from_reader(File::open(left.join("cases.json"))?)?;
    ensure!(
        hash_bytes(&serde_json::to_vec(&cases)?) == a.case_sha256,
        "case file hash mismatch"
    );
    let ar = read_outcomes(left)?;
    let br = read_outcomes(right)?;
    ensure!(
        ar.len() == cases.len() * a.samples && br.len() == ar.len(),
        "missing/extra outcome rows"
    );
    let mut lc = Vec::new();
    let mut rc = Vec::new();
    let mut mutant_l = Vec::new();
    let mut mutant_r = Vec::new();
    for (x, y) in ar.iter().zip(&br) {
        ensure!(
            x.id == y.id && x.seed == y.seed,
            "mismatched case identity/order"
        );
        lc.push(x.correct && x.error.is_none());
        rc.push(y.correct && y.error.is_none());
        if cases
            .iter()
            .any(|c| c.id == x.case_id && c.expected == Verdict::Incorrect)
        {
            mutant_l.push(x.located && x.error.is_none());
            mutant_r.push(y.located && y.error.is_none());
        }
    }
    let primary: PairedStatistics = paired_statistics(&lc, &rc)?;
    let located = if mutant_l.is_empty() {
        Value::Null
    } else {
        serde_json::to_value(paired_statistics(&mutant_l, &mutant_r)?)?
    };
    Ok(json!({
        "left": a.arm, "right": b.arm,
        "primary_correct": primary,
        "mutants_located": located,
        "left_summary": summarize(&cases, &ar),
        "right_summary": summarize(&cases, &br),
        "cross_model": cross_model,
        "caveat": "Samples of one case share a proof and are not independent; the bootstrap and McNemar treat attempts as independent pairs and overstate certainty. Report per-case results too."
    }))
}

/// Capture input for the C++ tool: one record per outcome, named
/// `<run directory name>:<case id>#<sample>` (prompt tokens plus
/// generated tokens), the reasoning span being the generated tokens before
/// `</think>` (all of them when thinking never closed).
///
/// Binary layout (little-endian): "WSPI", u32 version = 1, u32 records; per
/// record: u32 id length, id bytes, u32 prompt tokens, u32 span tokens, then
/// the prompt token IDs followed by the span token IDs (u32 each).
pub fn capture_input(runs: &[&Path], output: &Path, records_json: &Path) -> Result<Value> {
    crate::ensure_external_output(output)?;
    crate::ensure_external_output(records_json)?;
    let mut records = Vec::new();
    let mut bytes = Vec::new();
    let mut seen = HashSet::new();
    let mut count = 0u32;
    for run in runs {
        let settings: RefereeSettings =
            serde_json::from_reader(File::open(run.join("settings.json"))?)?;
        let cases: Vec<RefereeCase> = serde_json::from_reader(File::open(run.join("cases.json"))?)?;
        for o in read_outcomes(run)? {
            if o.error.is_some() || o.generated_tokens.is_empty() {
                continue;
            }
            // The run directory names the record, so several runs of one arm can be combined.
            let run_name = run
                .file_name()
                .context("run directory has no name")?
                .to_string_lossy();
            let id = format!("{run_name}:{}", o.id);
            ensure!(seen.insert(id.clone()), "duplicate capture record {id}");
            let case = cases
                .iter()
                .find(|c| c.id == o.case_id)
                .context("outcome without case")?;
            let span = &o.generated_tokens[..o.reasoning_tokens];
            if span.is_empty() {
                continue;
            }
            bytes.extend((id.len() as u32).to_le_bytes());
            bytes.extend(id.as_bytes());
            bytes.extend((o.prompt_tokens.len() as u32).to_le_bytes());
            bytes.extend((span.len() as u32).to_le_bytes());
            for t in o.prompt_tokens.iter().chain(span) {
                bytes.extend(t.to_le_bytes());
            }
            records.push(json!({"id":id,"arm":settings.arm,"case_id":o.case_id,"group":case.group,"sample":o.sample,"expected":case.expected,"reasoning_tokens":span.len(),"thinking_closed":o.thinking_closed,"flagged":o.flagged,"located":o.located,"correct":o.correct}));
            count += 1;
        }
    }
    if count == 0 {
        bail!("no usable outcomes to capture");
    }
    let mut file = File::options().write(true).create_new(true).open(output)?;
    file.write_all(b"WSPI")?;
    file.write_all(&1u32.to_le_bytes())?;
    file.write_all(&count.to_le_bytes())?;
    file.write_all(&bytes)?;
    file.sync_all()?;
    write_json_new(records_json, &records)?;
    Ok(json!({"records": count, "input": output, "records_json": records_json}))
}

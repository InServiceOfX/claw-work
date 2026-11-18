//! Discovery of a "reasons too briefly" direction and of the attention and
//! linear-attention heads that write along it (after ThinkEdit,
//! arXiv:2503.22048, §§3–4), from activations captured on the model's own
//! referee answers.
//!
//! Pre-registered rules (fixed before any held-out evaluation):
//! - Contrast within a case: for every case with at least two usable samples,
//!   sort its samples by reasoning length; the shorter half is "short", the
//!   longer half "long" (a middle sample of an odd count is dropped). The
//!   layer-L direction d_L is the mean over cases of
//!   mean(long l_out_L) - mean(short l_out_L). Contrasting within a case
//!   removes the proof's own content from the difference.
//! - Head score: u_L = -d_L / |d_L| (the short direction). For head h with
//!   input columns C_h of the layer's output matrix W_L, and a short sample's
//!   mean head input x, the head's mean write along u_L is
//!   sum_{i in C_h} (u_L^T W_L[:, i]) x_i. The score is its mean over short
//!   samples. Heads are ranked over all layers; the top `fraction` with a
//!   positive score are selected.
//! - Edit: W_L <- W_L - u u^T W_L M_h for the selected heads' columns (alpha 1).
use crate::{engine::Engine, gguf::Gguf, hash_file};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    fs::File,
    io::{BufReader, Read},
    path::Path,
};

pub const KIND_RESIDUAL: u32 = 0; // l_out-L: residual stream after layer L
pub const KIND_ATTENTION_INPUT: u32 = 1; // attn_gated-L: input of attn_output
pub const KIND_LINEAR_INPUT: u32 = 2; // final_output-L: input of ssm_out

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Slot {
    pub kind: u32,
    pub layer: u32,
    pub width: u32,
}

/// Per-sample mean activations over the reasoning span, as written by the
/// C++ capture tool (`capture/`). Layout (little-endian): "WSPA", u32 version
/// = 1, u32 slots, u32 records; slots as (kind, layer, width) u32 triples;
/// per record: u32 id length, id bytes, u32 span tokens, then the FP32 means
/// of every slot in slot order.
pub struct Capture {
    pub slots: Vec<Slot>,
    pub ids: Vec<String>,
    pub span_tokens: Vec<u32>,
    stride: usize,
    offsets: Vec<usize>,
    values: Vec<f32>,
}

impl Capture {
    pub fn read(path: &Path) -> Result<Self> {
        let mut r = BufReader::new(File::open(path)?);
        fn read_u32(r: &mut impl Read) -> Result<u32> {
            let mut b = [0u8; 4];
            r.read_exact(&mut b)?;
            Ok(u32::from_le_bytes(b))
        }
        let mut u32_at = || read_u32(&mut r);
        ensure!(
            u32_at()? == u32::from_le_bytes(*b"WSPA"),
            "not a capture file"
        );
        ensure!(u32_at()? == 1, "unsupported capture version");
        let n_slots = u32_at()? as usize;
        let n_records = u32_at()? as usize;
        ensure!(
            (1..=4096).contains(&n_slots) && (1..=100_000).contains(&n_records),
            "implausible capture header"
        );
        let mut slots = Vec::with_capacity(n_slots);
        let mut offsets = Vec::with_capacity(n_slots);
        let mut stride = 0usize;
        for _ in 0..n_slots {
            let slot = Slot {
                kind: u32_at()?,
                layer: u32_at()?,
                width: u32_at()?,
            };
            ensure!(
                slot.kind <= KIND_LINEAR_INPUT && (1..=1 << 20).contains(&slot.width),
                "invalid slot"
            );
            offsets.push(stride);
            stride += slot.width as usize;
            slots.push(slot);
        }
        ensure!(
            stride.checked_mul(n_records).is_some_and(|n| n <= 1 << 31),
            "capture too large to load"
        );
        let mut ids = Vec::with_capacity(n_records);
        let mut span_tokens = Vec::with_capacity(n_records);
        let mut values = vec![0f32; stride * n_records];
        let mut buf = vec![0u8; stride * 4];
        for record in 0..n_records {
            let len = read_u32(&mut r)? as usize;
            ensure!(len <= 4096, "record id too long");
            let mut id = vec![0u8; len];
            r.read_exact(&mut id)?;
            ids.push(String::from_utf8(id)?);
            span_tokens.push(read_u32(&mut r)?);
            r.read_exact(&mut buf)?;
            for (v, b) in values[record * stride..(record + 1) * stride]
                .iter_mut()
                .zip(buf.chunks_exact(4))
            {
                *v = f32::from_le_bytes([b[0], b[1], b[2], b[3]]);
            }
        }
        let mut probe = [0u8; 1];
        ensure!(r.read(&mut probe)? == 0, "trailing bytes after capture");
        ensure!(
            values.iter().all(|v| v.is_finite()),
            "nonfinite captured activation"
        );
        Ok(Self {
            slots,
            ids,
            span_tokens,
            stride,
            offsets,
            values,
        })
    }

    pub fn slot_index(&self, kind: u32, layer: u32) -> Option<usize> {
        self.slots
            .iter()
            .position(|s| s.kind == kind && s.layer == layer)
    }

    pub fn vector(&self, record: usize, slot: usize) -> &[f32] {
        let start = record * self.stride + self.offsets[slot];
        &self.values[start..start + self.slots[slot].width as usize]
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct Record {
    pub id: String,
    pub case_id: String,
    pub expected: crate::referee::Verdict,
    pub reasoning_tokens: usize,
    pub located: bool,
    pub correct: bool,
}

/// The short/long split of each case: (short record indices, long record indices).
pub fn contrast_groups(records: &[Record]) -> Vec<(Vec<usize>, Vec<usize>)> {
    let mut by_case: BTreeMap<&str, Vec<usize>> = BTreeMap::new();
    for (i, r) in records.iter().enumerate() {
        by_case.entry(r.case_id.as_str()).or_default().push(i);
    }
    let mut groups = Vec::new();
    for (_, mut members) in by_case {
        if members.len() < 2 {
            continue;
        }
        members.sort_by_key(|&i| (records[i].reasoning_tokens, records[i].id.clone()));
        let half = members.len() / 2;
        let short = members[..half].to_vec();
        let long = members[members.len() - half..].to_vec();
        if records[*short.last().unwrap()].reasoning_tokens
            < records[*long.first().unwrap()].reasoning_tokens
        {
            groups.push((short, long));
        }
    }
    groups
}

fn mean_of(capture: &Capture, rows: &[usize], slot: usize) -> Vec<f64> {
    let width = capture.slots[slot].width as usize;
    let mut m = vec![0f64; width];
    for &r in rows {
        for (a, v) in m.iter_mut().zip(capture.vector(r, slot)) {
            *a += f64::from(*v);
        }
    }
    for a in &mut m {
        *a /= rows.len() as f64;
    }
    m
}

/// d_L = mean over cases of (mean long - mean short) at slot `slot`.
pub fn direction(
    capture: &Capture,
    groups: &[(Vec<usize>, Vec<usize>)],
    slot: usize,
) -> Result<Vec<f64>> {
    ensure!(!groups.is_empty(), "no case has a short/long contrast");
    let width = capture.slots[slot].width as usize;
    let mut d = vec![0f64; width];
    for (short, long) in groups {
        let s = mean_of(capture, short, slot);
        let l = mean_of(capture, long, slot);
        for ((a, x), y) in d.iter_mut().zip(&l).zip(&s) {
            *a += x - y;
        }
    }
    for a in &mut d {
        *a /= groups.len() as f64;
    }
    Ok(d)
}

fn norm(v: &[f64]) -> f64 {
    v.iter().map(|x| x * x).sum::<f64>().sqrt()
}

fn cosine(a: &[f64], b: &[f64]) -> f64 {
    let d: f64 = a.iter().zip(b).map(|(x, y)| x * y).sum();
    d / (norm(a) * norm(b))
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HeadScore {
    pub layer: u32,
    pub tensor: String,
    pub head: usize,
    pub columns: [usize; 2],
    pub score: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TensorEdit {
    pub tensor: String,
    /// Unit vector (FP64) in the tensor's output space.
    pub direction: Vec<f64>,
    pub columns: Vec<usize>,
    pub alpha: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Plan {
    pub model_sha256: String,
    pub capture_sha256: String,
    pub fraction: f64,
    pub heads_total: usize,
    pub selected: Vec<HeadScore>,
    pub edits: Vec<TensorEdit>,
    pub diagnostics: Value,
}

pub struct Shapes {
    pub attention_head_width: usize,
    pub linear_head_width: usize,
}

/// Does short reasoning go with missed errors? Pre-registered gate statistics
/// over the mutants: mean reasoning length of located versus missed samples,
/// and, within cases that have both, how often the missed sample is shorter.
pub fn gate(records: &[Record]) -> Value {
    use crate::referee::Verdict;
    let mutants: Vec<&Record> = records
        .iter()
        .filter(|r| r.expected == Verdict::Incorrect)
        .collect();
    let mean = |v: &[&Record]| {
        if v.is_empty() {
            Value::Null
        } else {
            json!(v.iter().map(|r| r.reasoning_tokens as f64).sum::<f64>() / v.len() as f64)
        }
    };
    let located: Vec<&Record> = mutants.iter().copied().filter(|r| r.located).collect();
    let missed: Vec<&Record> = mutants.iter().copied().filter(|r| !r.located).collect();
    let mut by_case: BTreeMap<&str, (Vec<usize>, Vec<usize>)> = BTreeMap::new();
    for r in &mutants {
        let e = by_case.entry(r.case_id.as_str()).or_default();
        if r.located {
            e.0.push(r.reasoning_tokens);
        } else {
            e.1.push(r.reasoning_tokens);
        }
    }
    let (mut pairs, mut missed_shorter, mut ties) = (0usize, 0usize, 0usize);
    for (hit, miss) in by_case.values() {
        for h in hit {
            for m in miss {
                pairs += 1;
                if m < h {
                    missed_shorter += 1;
                } else if m == h {
                    ties += 1;
                }
            }
        }
    }
    json!({
        "mutant_samples": mutants.len(),
        "located": located.len(),
        "missed": missed.len(),
        "mean_reasoning_located": mean(&located),
        "mean_reasoning_missed": mean(&missed),
        "within_case_pairs": pairs,
        "within_case_missed_shorter": missed_shorter,
        "within_case_ties": ties,
        "reading": "The target is supported only if missed samples are shorter than located ones within the same case clearly more than half the time."
    })
}

/// Compute directions, score every attention and linear-attention head, and
/// select the top `fraction` with a positive score.
pub fn plan(
    model: &Path,
    capture_path: &Path,
    records: &[Record],
    fraction: f64,
    shapes: &Shapes,
    engine: Engine,
) -> Result<Plan> {
    ensure!(
        fraction > 0. && fraction <= 1.,
        "fraction must be in (0, 1]"
    );
    let capture = Capture::read(capture_path)?;
    ensure!(
        capture.ids.len() == records.len()
            && capture.ids.iter().zip(records).all(|(a, b)| *a == b.id),
        "capture and record list disagree"
    );
    for (i, r) in records.iter().enumerate() {
        ensure!(
            capture.span_tokens[i] as usize == r.reasoning_tokens,
            "{}: span length mismatch",
            r.id
        );
    }
    let groups = contrast_groups(records);
    ensure!(
        groups.len() >= 4,
        "fewer than four cases have a usable contrast"
    );
    let short: Vec<usize> = groups.iter().flat_map(|g| g.0.iter().copied()).collect();
    let g = Gguf::inspect(model)?;
    let mut scores = Vec::new();
    let mut layers = Vec::new();
    let mut directions: BTreeMap<String, Vec<f64>> = BTreeMap::new();
    let (even, odd): (Vec<_>, Vec<_>) = groups
        .iter()
        .cloned()
        .enumerate()
        .partition(|(i, _)| i % 2 == 0);
    let even: Vec<_> = even.into_iter().map(|x| x.1).collect();
    let odd: Vec<_> = odd.into_iter().map(|x| x.1).collect();
    for slot in 0..capture.slots.len() {
        let s = capture.slots[slot];
        if s.kind != KIND_RESIDUAL {
            continue;
        }
        let (tensor, input_kind, head_width) = if g
            .tensor(&format!("blk.{}.attn_output.weight", s.layer))
            .is_ok()
        {
            (
                format!("blk.{}.attn_output.weight", s.layer),
                KIND_ATTENTION_INPUT,
                shapes.attention_head_width,
            )
        } else if g.tensor(&format!("blk.{}.ssm_out.weight", s.layer)).is_ok() {
            (
                format!("blk.{}.ssm_out.weight", s.layer),
                KIND_LINEAR_INPUT,
                shapes.linear_head_width,
            )
        } else {
            continue;
        };
        let Some(input_slot) = capture.slot_index(input_kind, s.layer) else {
            continue;
        };
        let d = direction(&capture, &groups, slot)?;
        let d_norm = norm(&d);
        ensure!(
            d_norm.is_finite() && d_norm > 0.,
            "zero direction at layer {}",
            s.layer
        );
        let split_cosine = if even.is_empty() || odd.is_empty() {
            f64::NAN
        } else {
            cosine(
                &direction(&capture, &even, slot)?,
                &direction(&capture, &odd, slot)?,
            )
        };
        let unit_short: Vec<f64> = d.iter().map(|x| -x / d_norm).collect();
        let t = g.tensor(&tensor)?;
        let (rows, cols) = t.matrix_shape()?;
        ensure!(
            rows == d.len() && cols == capture.slots[input_slot].width as usize,
            "{tensor}: shape does not match the captured widths"
        );
        ensure!(
            cols % head_width == 0,
            "{tensor}: head width does not divide {cols}"
        );
        let w = engine.dequantize(t.storage_type, &g.read_data(model, t)?, rows * cols)?;
        let dots = engine.column_dots(&w, rows, cols, &unit_short)?;
        for head in 0..cols / head_width {
            let range = head * head_width..(head + 1) * head_width;
            let mut total = 0f64;
            for &r in &short {
                let x = capture.vector(r, input_slot);
                total += range
                    .clone()
                    .map(|i| dots[i] * f64::from(x[i]))
                    .sum::<f64>();
            }
            scores.push(HeadScore {
                layer: s.layer,
                tensor: tensor.clone(),
                head,
                columns: [range.start, range.end],
                score: total / short.len() as f64,
            });
        }
        layers.push(json!({"layer":s.layer,"tensor":tensor,"direction_norm":d_norm,"split_half_cosine":split_cosine}));
        directions.insert(tensor, d.iter().map(|x| x / d_norm).collect());
    }
    ensure!(
        !scores.is_empty(),
        "no scorable heads in this model/capture"
    );
    let heads_total = scores.len();
    scores.sort_by(|a, b| b.score.total_cmp(&a.score));
    let k = ((heads_total as f64) * fraction).round().max(1.) as usize;
    let selected: Vec<HeadScore> = scores
        .iter()
        .take(k)
        .filter(|h| h.score > 0.)
        .cloned()
        .collect();
    let mut by_tensor: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    for h in &selected {
        by_tensor
            .entry(h.tensor.clone())
            .or_default()
            .extend(h.columns[0]..h.columns[1]);
    }
    let edits = by_tensor
        .into_iter()
        .map(|(tensor, columns)| TensorEdit {
            direction: directions[&tensor].clone(),
            tensor,
            columns,
            alpha: 1.,
        })
        .collect();
    Ok(Plan {
        model_sha256: hash_file(model)?,
        capture_sha256: hash_file(capture_path)?,
        fraction,
        heads_total,
        selected,
        edits,
        diagnostics: json!({
            "cases_with_contrast": groups.len(),
            "short_samples": short.len(),
            "layers": layers,
            "top_scores": scores.iter().take(40).collect::<Vec<_>>(),
            "gate": gate(records),
        }),
    })
}

pub fn read_records(path: &Path) -> Result<Vec<Record>> {
    serde_json::from_reader(File::open(path)?).context("records JSON")
}

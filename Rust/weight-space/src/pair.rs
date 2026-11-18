//! Build the two checkpoints of a fair comparison from one plan:
//! `control.gguf`, where each planned tensor is dequantized to FP32 but not
//! edited, and `edited.gguf`, where the same FP32 tensor is also projected.
//! Every other byte of both files equals the base checkpoint, so the two
//! differ only by the projection, never by the change of precision.
use crate::{
    discovery::Plan,
    engine::Engine,
    gguf::Gguf,
    hash_file, quant, rewrite,
    rewrite::{ReplacedTensor, RewriteAudit},
    write_json_new,
};
use anyhow::{Context, Result, ensure};
use serde::Serialize;
use std::{collections::BTreeMap, fs, path::Path};

#[derive(Debug, Serialize)]
pub struct TensorChange {
    pub tensor: String,
    pub original_type: String,
    pub selected_columns: usize,
    pub changed_entries: usize,
    pub relative_frobenius_change: f64,
    pub max_abs_selected_component_after: f64,
    pub cpu_reference_bitwise_equal: bool,
}

#[derive(Debug, Serialize)]
pub struct PairReceipt {
    pub base_sha256: String,
    pub plan_sha256: String,
    pub engine: String,
    pub control: RewriteAudit,
    pub edited: RewriteAudit,
    pub changes: Vec<TensorChange>,
}

pub fn make(model: &Path, plan_path: &Path, out: &Path, engine: Engine) -> Result<PairReceipt> {
    crate::ensure_external_output(out)?;
    let plan: Plan = serde_json::from_reader(fs::File::open(plan_path)?)?;
    let base_sha256 = hash_file(model)?;
    ensure!(
        base_sha256 == plan.model_sha256,
        "plan was computed for a different checkpoint"
    );
    ensure!(!plan.edits.is_empty(), "plan selects no heads");
    let g = Gguf::inspect(model)?;
    let mut control = BTreeMap::new();
    let mut edited = BTreeMap::new();
    let mut changes = Vec::new();
    for e in &plan.edits {
        let t = g.tensor(&e.tensor)?;
        let (rows, cols) = t.matrix_shape()?;
        ensure!(
            e.direction.len() == rows && e.direction.iter().all(|x| x.is_finite()),
            "{}: direction length/values invalid",
            e.tensor
        );
        let unit_norm = e.direction.iter().map(|x| x * x).sum::<f64>().sqrt();
        ensure!(
            (unit_norm - 1.).abs() < 1e-9,
            "{}: direction is not a unit vector",
            e.tensor
        );
        ensure!(
            e.alpha.is_finite() && e.alpha > 0. && e.alpha <= 1.,
            "alpha must be in (0, 1]"
        );
        let raw = g.read_data(model, t)?;
        let values = engine.dequantize(t.storage_type, &raw, rows * cols)?;
        let reference = quant::dequantize(t.storage_type, &raw, rows * cols)?;
        let mut bitwise = values
            .iter()
            .zip(&reference)
            .all(|(a, b)| a.to_bits() == b.to_bits());
        ensure!(bitwise, "{}: GPU and CPU dequantization differ", e.tensor);
        let mut projected = values.clone();
        engine.project_in_place(
            &mut projected,
            rows,
            cols,
            &e.direction,
            &e.columns,
            e.alpha,
        )?;
        let mut expected = values.clone();
        crate::projection::project_in_place(
            &mut expected,
            rows,
            cols,
            &e.direction,
            &e.columns,
            e.alpha,
        )?;
        bitwise &= projected
            .iter()
            .zip(&expected)
            .all(|(a, b)| a.to_bits() == b.to_bits());
        ensure!(bitwise, "{}: GPU and CPU projection differ", e.tensor);
        ensure!(
            projected.iter().all(|v| v.is_finite()),
            "{}: nonfinite projection",
            e.tensor
        );
        let selected: std::collections::HashSet<usize> = e.columns.iter().copied().collect();
        let mut changed = 0usize;
        let (mut delta2, mut base2) = (0f64, 0f64);
        for r in 0..rows {
            for c in 0..cols {
                let (a, b) = (values[r * cols + c], projected[r * cols + c]);
                base2 += f64::from(a).powi(2);
                if a.to_bits() != b.to_bits() {
                    ensure!(
                        selected.contains(&c),
                        "{}: unselected column {c} changed",
                        e.tensor
                    );
                    changed += 1;
                    delta2 += (f64::from(b) - f64::from(a)).powi(2);
                }
            }
        }
        let after = crate::projection::column_dots(&projected, rows, cols, &e.direction)?;
        let max_component = e
            .columns
            .iter()
            .map(|c| after[*c].abs())
            .fold(0f64, f64::max);
        changes.push(TensorChange {
            tensor: e.tensor.clone(),
            original_type: quant::type_name(t.storage_type).into(),
            selected_columns: e.columns.len(),
            changed_entries: changed,
            relative_frobenius_change: (delta2 / base2).sqrt(),
            max_abs_selected_component_after: max_component,
            cpu_reference_bitwise_equal: bitwise,
        });
        control.insert(e.tensor.clone(), values);
        edited.insert(e.tensor.clone(), projected);
    }
    fs::create_dir(out).context("pair output directory must be fresh")?;
    let write_audited =
        |name: &str, tensors: &BTreeMap<String, Vec<f32>>| -> Result<RewriteAudit> {
            let path = out.join(name);
            let replaced: Vec<ReplacedTensor> = rewrite::write(model, &path, tensors)?;
            rewrite::audit(model, &path, &replaced)
        };
    let control_audit = write_audited("control.gguf", &control)?;
    let edited_audit = write_audited("edited.gguf", &edited)?;
    ensure!(
        control_audit.output_sha256 != edited_audit.output_sha256,
        "edit changed nothing"
    );
    let receipt = PairReceipt {
        base_sha256,
        plan_sha256: hash_file(plan_path)?,
        engine: format!("{engine:?}"),
        control: control_audit,
        edited: edited_audit,
        changes,
    };
    write_json_new(&out.join("receipt.json"), &receipt)?;
    Ok(receipt)
}

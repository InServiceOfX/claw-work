//! End to end on a synthetic model: capture file -> plan -> control/edited pair.
mod common;
use claw_weight_space::{
    discovery::{self, Capture, Shapes},
    engine::Engine,
    gguf::Gguf,
    pair, quant, write_json_new,
};
use serde_json::json;
use std::{fs, path::Path};

// Output-major W (rows = 2 outputs, cols = 4 inputs); heads of width 2.
// Column dots with the short direction u = (-1, 0) are (0, 0, 1, 1): only
// head 1 (columns 2, 3) writes along "short".
const W: [f32; 8] = [0., 0., -1., -1., 1., 1., 0., 0.];

fn write_capture(path: &Path, rows: &[(&str, [f32; 2], [f32; 4], u32)]) {
    let mut b = b"WSPA".to_vec();
    for v in [1u32, 2, rows.len() as u32, 0, 0, 2, 1, 0, 4] {
        b.extend(v.to_le_bytes());
    }
    for (id, residual, input, span) in rows {
        b.extend((id.len() as u32).to_le_bytes());
        b.extend(id.as_bytes());
        b.extend(span.to_le_bytes());
        for v in residual.iter().chain(input) {
            b.extend(v.to_le_bytes());
        }
    }
    fs::write(path, b).unwrap();
}

#[test]
fn discovery_selects_the_head_writing_along_short_and_the_pair_removes_it() {
    let t = common::tempdir();
    let model = t.path().join("model.gguf");
    common::write_gguf(
        &model,
        &[("general.architecture", "test")],
        &[
            (
                "blk.0.attn_output.weight",
                vec![4, 2],
                quant::F32,
                common::f32_payload(&W),
            ),
            (
                "output_norm.weight",
                vec![2],
                quant::F32,
                common::f32_payload(&[1., 1.]),
            ),
        ],
    );
    // Four cases, two samples each: the long sample's residual is (+1, c),
    // the short one's (-1, c); every head input is 1.
    let mut rows = Vec::new();
    let mut records = Vec::new();
    let ids: Vec<String> = (0..8)
        .map(|i| format!("discovery:c{}#{}", i / 2, i % 2))
        .collect();
    for (i, id) in ids.iter().enumerate() {
        let long = i % 2 == 1;
        let c = (i / 2) as f32;
        let span = if long { 900 } else { 100 };
        rows.push((
            id.as_str(),
            [if long { 1. } else { -1. }, c],
            [1f32; 4],
            span,
        ));
        records.push(json!({"id":id,"case_id":format!("c{}", i / 2),"expected":"INCORRECT","reasoning_tokens":span,"located":long,"correct":long}));
    }
    let capture = t.path().join("capture.bin");
    write_capture(&capture, &rows);
    let parsed = Capture::read(&capture).unwrap();
    assert_eq!(parsed.ids, ids);
    let records_path = t.path().join("records.json");
    fs::write(&records_path, serde_json::to_vec(&records).unwrap()).unwrap();
    let records = discovery::read_records(&records_path).unwrap();
    assert_eq!(discovery::contrast_groups(&records).len(), 4);
    let gate = discovery::gate(&records);
    assert_eq!(gate["within_case_missed_shorter"], 4);
    let shapes = Shapes {
        attention_head_width: 2,
        linear_head_width: 2,
    };
    let plan = discovery::plan(&model, &capture, &records, 0.5, &shapes, Engine::Cpu).unwrap();
    assert_eq!(plan.heads_total, 2);
    assert_eq!(plan.selected.len(), 1);
    assert_eq!(
        (plan.selected[0].head, plan.selected[0].columns),
        (1, [2, 4])
    );
    assert!((plan.selected[0].score - 2.).abs() < 1e-12);
    assert_eq!(plan.edits[0].columns, vec![2, 3]);
    assert_eq!(plan.edits[0].direction, vec![1., 0.]);
    let plan_path = t.path().join("plan.json");
    write_json_new(&plan_path, &plan).unwrap();
    let out = t.path().join("pair");
    let receipt = pair::make(&model, &plan_path, &out, Engine::Cpu).unwrap();
    assert_eq!(receipt.changes[0].changed_entries, 2);
    assert!(receipt.changes[0].max_abs_selected_component_after < 1e-12);
    let read = |name: &str| {
        let p = out.join(name);
        let g = Gguf::inspect(&p).unwrap();
        let t = g.tensor("blk.0.attn_output.weight").unwrap();
        quant::dequantize(t.storage_type, &g.read_data(&p, t).unwrap(), 8).unwrap()
    };
    assert_eq!(read("control.gguf"), W.to_vec());
    assert_eq!(read("edited.gguf"), vec![0., 0., 0., 0., 1., 1., 0., 0.]);
    // A plan for a different checkpoint is refused.
    let other = t.path().join("other.gguf");
    common::write_gguf(
        &other,
        &[("general.architecture", "test")],
        &[(
            "blk.0.attn_output.weight",
            vec![4, 2],
            quant::F32,
            common::f32_payload(&[0.; 8]),
        )],
    );
    assert!(pair::make(&other, &plan_path, &t.path().join("pair2"), Engine::Cpu).is_err());
}

#[test]
fn records_without_contrast_are_refused() {
    let t = common::tempdir();
    let capture = t.path().join("capture.bin");
    write_capture(&capture, &[("a#0", [1., 0.], [1.; 4], 5)]);
    let records: Vec<discovery::Record> = serde_json::from_value(json!([{"id":"a#0","case_id":"a","expected":"CORRECT","reasoning_tokens":5,"located":false,"correct":true}])).unwrap();
    let model = t.path().join("m.gguf");
    common::write_gguf(
        &model,
        &[("general.architecture", "test")],
        &[(
            "blk.0.attn_output.weight",
            vec![4, 2],
            quant::F32,
            common::f32_payload(&W),
        )],
    );
    let shapes = Shapes {
        attention_head_width: 2,
        linear_head_width: 2,
    };
    assert!(discovery::plan(&model, &capture, &records, 0.5, &shapes, Engine::Cpu).is_err());
}

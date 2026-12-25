//! The encoder layers on a small random network against a sequential evaluation.

mod common;

use anyhow::Result;
use claw_cuda::{AttentionShape, Function, Linear, RotaryLayout, Rows, Uploader, reference};
use common::{Tensors, context, relative_error};
use qwen_image::{AttentionKernel, rotary::RotaryTable, text_encoder::TextEncoder};
use tempfile::TempDir;

const LAYERS: usize = 2;
const WIDTH: usize = 96;
const MLP: usize = 160;
const VOCABULARY: usize = 50;

fn network() -> Tensors {
    let mut t = Tensors::default();
    let p = "model.language_model";
    t.random(
        &format!("{p}.embed_tokens.weight"),
        &[VOCABULARY, WIDTH],
        1.,
        true,
    );
    for l in 0..LAYERS {
        for (name, out, input) in [
            ("self_attn.q_proj", 4 * 128, WIDTH),
            ("self_attn.k_proj", 2 * 128, WIDTH),
            ("self_attn.v_proj", 2 * 128, WIDTH),
            ("self_attn.o_proj", WIDTH, 4 * 128),
            ("mlp.gate_proj", MLP, WIDTH),
            ("mlp.up_proj", MLP, WIDTH),
            ("mlp.down_proj", WIDTH, MLP),
        ] {
            let scale = (input as f32).powf(-0.5);
            t.random(
                &format!("{p}.layers.{l}.{name}.weight"),
                &[out, input],
                scale,
                true,
            );
        }
        for (name, width) in [
            ("self_attn.q_norm", 128),
            ("self_attn.k_norm", 128),
            ("input_layernorm", WIDTH),
            ("post_attention_layernorm", WIDTH),
        ] {
            t.random(&format!("{p}.layers.{l}.{name}.weight"), &[width], 1., true);
        }
    }
    t
}

fn definition(t: &Tensors, ids: &[u32]) -> Vec<f32> {
    let n = ids.len();
    let table = t.get("model.language_model.embed_tokens.weight");
    let mut h: Vec<f32> = ids
        .iter()
        .flat_map(|i| table[*i as usize * WIDTH..][..WIDTH].to_vec())
        .collect();
    let rotary = RotaryTable::new([128], 5e6, (0..n as i64).map(|p| [p]));
    for l in 0..LAYERS {
        let get = |name: &str| t.get(&format!("model.language_model.layers.{l}.{name}.weight"));
        let product = |name: &str, x: &[f32]| {
            let w = get(name);
            let input_width = x.len() / n;
            let s = Linear {
                rows: n,
                input_width,
                output_width: w.len() / input_width,
            };
            reference::linear(s, w, x, 1., 0., &vec![0.; n * s.output_width])
        };
        let norm = |name: &str, x: &[f32], width: usize| {
            let r = Rows {
                rows: x.len() / width,
                width,
            };
            reference::rms_normalize(r, x, get(name), 0., 1e-6)
        };
        let x = norm("input_layernorm", &h, WIDTH);
        let rotated = |name: &str, scale: &str, heads: usize| {
            let y = norm(scale, &product(name, &x), 128);
            let layout = RotaryLayout::Halves;
            reference::rotate(n, heads, 128, layout, &y, &rotary.cosine, &rotary.sine)
        };
        let shape = AttentionShape {
            queries: n,
            keys: n,
            heads: 4,
            key_heads: 2,
            head_width: 128,
            causal_offset: Some(0),
        };
        let o = reference::attention(
            shape,
            &rotated("self_attn.q_proj", "self_attn.q_norm", 4),
            &rotated("self_attn.k_proj", "self_attn.k_norm", 2),
            &product("self_attn.v_proj", &x),
        );
        h.iter_mut()
            .zip(product("self_attn.o_proj", &o))
            .for_each(|(h, y)| *h += y);
        let x = norm("post_attention_layernorm", &h, WIDTH);
        let inner: Vec<f32> = product("mlp.gate_proj", &x)
            .iter()
            .zip(product("mlp.up_proj", &x))
            .map(|(g, u)| reference::function(Function::Silu, *g) * u)
            .collect();
        h.iter_mut()
            .zip(product("mlp.down_proj", &inner))
            .for_each(|(h, y)| *h += y);
    }
    h
}

#[test]
fn layers_match_the_definition_for_a_batch_of_prompts() -> Result<()> {
    let gpu = context();
    let dir = TempDir::new()?;
    let network = network();
    network.write(&dir.path().join("encoder.safetensors"));
    let config = format!(
        r#"{{"text_config":{{"num_hidden_layers":{LAYERS},"hidden_size":{WIDTH},
        "num_attention_heads":4,"num_key_value_heads":2,"head_dim":128,
        "intermediate_size":{MLP},"rms_norm_eps":1e-6,"rope_theta":5000000}}}}"#
    );
    std::fs::write(dir.path().join("config.json"), config)?;
    let encoder = TextEncoder::open(dir.path())?;
    let mut uploader = Uploader::new(&gpu, true)?;
    let prompts: [&[u32]; 3] = [&[3], &[7, 7, 1, 49, 0, 12, 30], &[5, 6, 7]];
    let kernel = AttentionKernel::Materialized { query_strip: 4 };
    let got = encoder.hidden_states(&gpu, &mut uploader, &prompts, kernel, |_, _| ())?;
    for (ids, got) in prompts.iter().zip(&got) {
        let error = relative_error(got, &definition(&network, ids));
        println!("{} tokens: relative error {error:.2e}", ids.len());
        assert!(error < 1.5e-2, "{error}");
    }
    let outside: [&[u32]; 1] = [&[50]];
    assert!(
        encoder
            .hidden_states(&gpu, &mut uploader, &outside, kernel, |_, _| ())
            .is_err()
    );
    Ok(())
}

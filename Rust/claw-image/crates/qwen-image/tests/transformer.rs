//! The transformer with a prefix cache against the definition: one sequence of
//! prompt and image tokens with a block-causal mask, evaluated sequentially.

mod common;

use anyhow::Result;
use claw_cuda::{
    AttentionShape, Context, Function, Linear, RotaryLayout, Rows, Uploader, reference,
};
use claw_tensors::ModelFiles;
use common::{Tensors, context, relative_error};
use qwen_image::{
    AttentionKernel,
    rotary::{RotaryTable, image_positions, text_positions},
    transformer::{
        Adapter, Capacity, Transformer, TransformerShape, modulations, project_text, time_features,
    },
};
use tempfile::TempDir;

const CHANNELS: usize = 8;
const WIDTH: usize = 256;
const MLP: usize = 384;
const TEXT: usize = 48;
const BLOCKS: usize = 3;
const MODULES: [(&str, usize, usize); 7] = [
    ("attn.to_q", WIDTH, WIDTH),
    ("attn.to_k", WIDTH, WIDTH),
    ("attn.to_v", WIDTH, WIDTH),
    ("attn.to_out.0", WIDTH, WIDTH),
    ("img_mlp.gate_layer", MLP, WIDTH),
    ("img_mlp.proj", MLP, WIDTH),
    ("img_mlp.out", WIDTH, MLP),
];

fn network() -> Tensors {
    let mut t = Tensors::default();
    let mut add = |name: &str, out: usize, input: usize| {
        t.random(name, &[out, input], (input as f32).powf(-0.5), true);
    };
    add("img_in.weight", WIDTH, CHANNELS);
    add("proj_out.weight", CHANNELS, WIDTH);
    add("txt_in.in_layer.weight", WIDTH, TEXT);
    add("txt_in.out_layer.weight", WIDTH, WIDTH);
    add(
        "time_text_embed.timestep_embedder.linear_1.weight",
        WIDTH,
        256,
    );
    add(
        "time_text_embed.timestep_embedder.linear_2.weight",
        WIDTH,
        WIDTH,
    );
    add("modulation.1.weight", 4 * WIDTH, WIDTH);
    add("norm_out.linear.weight", WIDTH, WIDTH);
    for b in 0..BLOCKS {
        for (module, out, input) in MODULES {
            add(
                &format!("transformer_blocks.{b}.{module}.weight"),
                out,
                input,
            );
        }
    }
    t.random("txt_in.text_norm.weight", &[TEXT], 0.3, false);
    for b in 0..BLOCKS {
        for n in ["norm_q", "norm_k"] {
            t.random(
                &format!("transformer_blocks.{b}.attn.{n}.weight"),
                &[128],
                1.,
                false,
            );
        }
    }
    t
}

fn adapter() -> Tensors {
    let mut t = Tensors::default();
    for b in 0..BLOCKS {
        for (module, out, input) in MODULES {
            let name = format!("transformer.transformer_blocks.{b}.{module}");
            t.random(&format!("{name}.lora_A.weight"), &[4, input], 0.1, true);
            t.random(&format!("{name}.lora_B.weight"), &[out, 4], 0.2, true);
        }
    }
    t
}

fn multiply(t: &Tensors, name: &str, x: &[f32], input_width: usize) -> Vec<f32> {
    let w = t.get(name);
    let shape = Linear {
        rows: x.len() / input_width,
        input_width,
        output_width: w.len() / input_width,
    };
    let zero = vec![0.; shape.rows * shape.output_width];
    reference::linear(shape, w, x, 1., 0., &zero)
}

fn map(f: Function, x: &[f32]) -> Vec<f32> {
    x.iter().map(|v| reference::function(f, *v)).collect()
}

/// Velocity of the image tokens from the joint sequence.
fn definition(
    t: &Tensors,
    lora: Option<(&Tensors, f32)>,
    text: &[f32],
    x: &[f32],
    (height, width): (usize, usize),
    time: f64,
) -> Vec<f32> {
    let tokens = text.len() / TEXT;
    let all = tokens + height * width;
    // Entrances.
    let r = Rows {
        rows: tokens,
        width: TEXT,
    };
    let h = reference::rms_normalize(r, text, t.get("txt_in.text_norm.weight"), 1., 1e-6);
    let h = multiply(t, "txt_in.in_layer.weight", &h, TEXT);
    let mut h = multiply(
        t,
        "txt_in.out_layer.weight",
        &map(Function::GeluTanh, &h),
        WIDTH,
    );
    h.extend(multiply(t, "img_in.weight", x, CHANNELS));
    // Modulation at time 0 for the prompt and at `time` for the image.
    let embed = |time: f64| {
        let e = time_features(time);
        let e = multiply(
            t,
            "time_text_embed.timestep_embedder.linear_1.weight",
            &e,
            256,
        );
        let e = map(Function::Silu, &e);
        let e = multiply(
            t,
            "time_text_embed.timestep_embedder.linear_2.weight",
            &e,
            WIDTH,
        );
        map(Function::Silu, &e)
    };
    let sets = [0., time].map(|s| multiply(t, "modulation.1.weight", &embed(s), WIDTH));
    let factor =
        |token: usize, part: usize, c: usize| sets[usize::from(token >= tokens)][part * WIDTH + c];
    let mut positions: Vec<_> = text_positions(tokens).collect();
    positions.extend(image_positions(tokens, height, width));
    let table = RotaryTable::new([16, 56, 56], 10_000., positions);
    let rows = Rows {
        rows: all,
        width: WIDTH,
    };
    for b in 0..BLOCKS {
        let product = |module: &str, x: &[f32], input: usize| {
            let name = format!("transformer_blocks.{b}.{module}.weight");
            let mut y = multiply(t, &name, x, input);
            if let Some((a, strength)) = lora {
                let name = format!("transformer.transformer_blocks.{b}.{module}");
                let inner = multiply(a, &format!("{name}.lora_A.weight"), x, input);
                let extra = multiply(a, &format!("{name}.lora_B.weight"), &inner, 4);
                y.iter_mut()
                    .zip(extra)
                    .for_each(|(y, e)| *y += strength * e);
            }
            y
        };
        let modulated = |h: &[f32], part: usize| -> Vec<f32> {
            reference::layer_normalize(rows, h, None, 1e-6)
                .iter()
                .enumerate()
                .map(|(i, v)| v * (1. + factor(i / WIDTH, part, i % WIDTH)))
                .collect()
        };
        let add = |h: &mut [f32], y: &[f32], part: usize| {
            for (i, (h, y)) in h.iter_mut().zip(y).enumerate() {
                *h += factor(i / WIDTH, part, i % WIDTH).tanh() * y;
            }
        };
        let u = modulated(&h, 0);
        let rotated = |module: &str, norm: &str| {
            let y = product(module, &u, WIDTH);
            let scale = t.get(&format!("transformer_blocks.{b}.attn.{norm}.weight"));
            let r = Rows {
                rows: 2 * all,
                width: 128,
            };
            let y = reference::rms_normalize(r, &y, scale, 0., 1e-6);
            let layout = RotaryLayout::Adjacent;
            reference::rotate(all, 2, 128, layout, &y, &table.cosine, &table.sine)
        };
        let (q, k) = (
            rotated("attn.to_q", "norm_q"),
            rotated("attn.to_k", "norm_k"),
        );
        let v = product("attn.to_v", &u, WIDTH);
        // Prompt rows see earlier prompt tokens; image rows see everything.
        let shape = AttentionShape {
            queries: tokens,
            keys: all,
            heads: 2,
            key_heads: 2,
            head_width: 128,
            causal_offset: Some(0),
        };
        let (prompt, image) = q.split_at(tokens * WIDTH);
        let mut o = reference::attention(shape, prompt, &k, &v);
        let shape = AttentionShape {
            queries: height * width,
            causal_offset: None,
            ..shape
        };
        o.extend(reference::attention(shape, image, &k, &v));
        add(&mut h, &product("attn.to_out.0", &o, WIDTH), 1);
        let u = modulated(&h, 2);
        let gate = map(Function::Silu, &product("img_mlp.gate_layer", &u, WIDTH));
        let inner: Vec<f32> = product("img_mlp.proj", &u, WIDTH)
            .iter()
            .zip(gate)
            .map(|(p, g)| p * g)
            .collect();
        add(&mut h, &product("img_mlp.out", &inner, MLP), 3);
    }
    let scale = multiply(t, "norm_out.linear.weight", &embed(time), WIDTH);
    let image = Rows {
        rows: height * width,
        width: WIDTH,
    };
    let h = reference::layer_normalize(image, &h[tokens * WIDTH..], Some(&scale), 1e-6);
    multiply(t, "proj_out.weight", &h, WIDTH)
}

struct Case {
    streamed: Vec<usize>,
    capacity: Capacity,
    strength: Option<f32>,
}

/// Velocities at two times, evaluated with one prefix.
fn cached(
    gpu: &Context,
    dir: &TempDir,
    case: &Case,
    text: &[f32],
    x: &[f32],
    size: (usize, usize),
    times: [f64; 2],
) -> Result<Vec<Vec<f32>>> {
    let files = ModelFiles::open(&dir.path().join("model.safetensors"))?;
    let mut uploader = Uploader::new(gpu, true)?;
    let shape = TransformerShape::of(&files)?;
    let sets = modulations(gpu, &files, &mut uploader, &[0., times[0], times[1]])?;
    let text = project_text(gpu, &files, &mut uploader, &[text])?;
    let adapter = case
        .strength
        .map(|s| {
            let files = ModelFiles::open(&dir.path().join("adapter.safetensors"))?;
            Adapter::load(&files, &mut uploader, &shape, s)
        })
        .transpose()?;
    let mut network = Transformer::load(
        gpu,
        &files,
        &mut uploader,
        adapter,
        &case.streamed,
        case.capacity,
        true,
        |_, _| (),
    )?;
    let prefix = network.prefix(text[0].view(), &sets[0])?;
    let x = gpu.upload(x)?;
    sets[1..]
        .iter()
        .map(|set| {
            let mut v = gpu.allocate(x.len())?;
            network.velocity(x.view(), size, set, &prefix, &mut v)?;
            gpu.download(v.view())
        })
        .collect()
}

fn write_network() -> Result<(TempDir, Tensors, Tensors)> {
    let dir = TempDir::new()?;
    let (network, adapter) = (network(), adapter());
    network.write(&dir.path().join("model.safetensors"));
    adapter.write(&dir.path().join("adapter.safetensors"));
    Ok((dir, network, adapter))
}

const MATERIALIZED: AttentionKernel = AttentionKernel::Materialized { query_strip: 11 };

fn capacity(attention: AttentionKernel) -> Capacity {
    Capacity {
        image_tokens: 24,
        prefix_tokens: 10,
        mlp_strip: 24,
        attention,
    }
}

#[test]
fn shape_is_read_from_the_tensors() -> Result<()> {
    let (dir, ..) = write_network()?;
    let files = ModelFiles::open(&dir.path().join("model.safetensors"))?;
    let want = TransformerShape {
        channels: CHANNELS,
        width: WIDTH,
        heads: 2,
        mlp_width: MLP,
        text_width: TEXT,
        blocks: BLOCKS,
        quantized_elements: 0,
    };
    assert_eq!(TransformerShape::of(&files)?, want);
    Ok(())
}

#[test]
fn the_prefix_cache_reproduces_the_block_causal_definition() -> Result<()> {
    let gpu = context();
    let (dir, network, lora) = write_network()?;
    let (tokens, size, times) = (7, (4, 6), [0.8, 0.3]);
    let text: Vec<f32> = reference::normal(31, 0, tokens * TEXT)
        .iter()
        .map(|v| 5. * v)
        .collect();
    let x = reference::normal(32, 0, size.0 * size.1 * CHANNELS);
    for strength in [None, Some(0.75)] {
        let case = Case {
            streamed: vec![],
            capacity: capacity(MATERIALIZED),
            strength,
        };
        let got = cached(&gpu, &dir, &case, &text, &x, size, times)?;
        for (got, time) in got.iter().zip(times) {
            let want = definition(
                &network,
                strength.map(|s| (&lora, s)),
                &text,
                &x,
                size,
                time,
            );
            let error = relative_error(got, &want);
            println!("time {time} adapter {strength:?}: relative error {error:.2e}");
            // BF16 factors: rounding unit 3.9e-3 per product.
            assert!(error < 1.5e-2, "{error}");
        }
        // The comparison is sensitive: a slightly different time is far outside.
        let other = definition(
            &network,
            strength.map(|s| (&lora, s)),
            &text,
            &x,
            size,
            times[0] - 0.01,
        );
        assert!(relative_error(&got[0], &other) > 5e-2);
    }
    Ok(())
}

#[test]
fn streaming_and_strips_do_not_change_the_result() -> Result<()> {
    let gpu = context();
    let (dir, ..) = write_network()?;
    let text = reference::normal(33, 0, 5 * TEXT);
    let x = reference::normal(34, 0, 12 * CHANNELS);
    let run = |streamed: Vec<usize>, capacity: Capacity| {
        let case = Case {
            streamed,
            capacity,
            strength: Some(1.),
        };
        cached(&gpu, &dir, &case, &text, &x, (3, 4), [1., 0.5])
    };
    let base = run(vec![], capacity(MATERIALIZED))?;
    for streamed in [vec![1], vec![0, 2], vec![0, 1, 2]] {
        assert_eq!(run(streamed, capacity(MATERIALIZED))?, base);
    }
    let strips = Capacity {
        mlp_strip: 5,
        ..capacity(MATERIALIZED)
    };
    for (a, b) in run(vec![], strips)?.iter().zip(&base) {
        // cuBLAS may order the sums differently for another number of rows.
        assert!(relative_error(a, b) < 5e-3);
    }
    Ok(())
}

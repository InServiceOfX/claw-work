//! Every kernel against its sequential reference. Needs a GPU of compute
//! capability 8.6; `CLAW_TEST_DEVICE` selects one (default 0).

use anyhow::Result;
use claw_cuda::{
    Attention, AttentionShape, Bf16, Context, Convolution, Element, Function, Linear, RotaryLayout,
    Rows, StreamKind, reference,
};
use claw_tensors::{StorageType, dequantize};

fn context() -> Context {
    let device = std::env::var("CLAW_TEST_DEVICE").map_or(0, |d| d.parse().unwrap());
    Context::new(device).unwrap()
}

/// Deterministic values, roughly normal.
fn values(seed: u64, count: usize) -> Vec<f32> {
    reference::normal(seed, 0, count)
}

/// Values already representable in BF16, so that inputs carry no rounding.
fn short_values(seed: u64, count: usize) -> (Vec<f32>, Vec<Bf16>) {
    let short: Vec<Bf16> = values(seed, count)
        .into_iter()
        .map(Bf16::from_f32)
        .collect();
    (short.iter().map(|v| v.to_f32()).collect(), short)
}

/// Largest deviation divided by the root mean square of the expected values.
fn relative_error(got: &[f32], want: &[f32]) -> f64 {
    assert_eq!(got.len(), want.len());
    let square = want.iter().map(|v| f64::from(*v).powi(2)).sum::<f64>() / want.len() as f64;
    let largest = got
        .iter()
        .zip(want)
        .map(|(a, b)| (f64::from(*a) - f64::from(*b)).abs())
        .fold(
            0.,
            |m: f64, d| if d.is_nan() { f64::INFINITY } else { m.max(d) },
        );
    largest / square.sqrt().max(1e-30)
}

fn assert_close(what: &str, got: &[f32], want: &[f32], tolerance: f64) {
    let error = relative_error(got, want);
    assert!(
        error <= tolerance,
        "{what}: error {error:.2e} > {tolerance:.0e}"
    );
}

#[test]
fn dequantization_is_bitwise_equal_to_the_reference() -> Result<()> {
    let gpu = context();
    for storage in StorageType::ALL {
        let elements = 256 * 37;
        let mut state = 0x9E37_79B9u32;
        let mut source: Vec<u8> = (0..storage.bytes(elements)?)
            .map(|_| {
                state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                (state >> 24) as u8
            })
            .collect();
        // Random bits include infinities and NaN in the scales; clear the top
        // exponent bit of every half so that all values are finite.
        let (_, block) = storage.block();
        let halves: &[usize] = match storage {
            StorageType::Q6K => &[208],
            StorageType::Q4K | StorageType::Q5K => &[0, 2],
            StorageType::F32 => &[2],
            _ => &[0],
        };
        for b in source.chunks_exact_mut(block) {
            halves.iter().for_each(|h| b[h + 1] &= 0xBF);
        }
        let want = dequantize::to_f32(storage, &source, elements)?;
        let device = gpu.upload(&source)?;
        let mut full = gpu.allocate::<f32>(elements)?;
        gpu.dequantize(storage, device.view(), full.view_mut())?;
        let mut short = gpu.allocate::<Bf16>(elements)?;
        gpu.dequantize(storage, device.view(), short.view_mut())?;
        for (i, (a, w)) in gpu.download(full.view())?.iter().zip(&want).enumerate() {
            assert_eq!(a.to_bits(), w.to_bits(), "{} value {i}", storage.name());
        }
        for (a, w) in gpu.download(short.view())?.iter().zip(&want) {
            assert_eq!(*a, Bf16::from_f32(*w), "{} bf16", storage.name());
        }
    }
    Ok(())
}

#[test]
fn linear_maps_with_both_factor_types() -> Result<()> {
    let gpu = context();
    for (rows, input_width, output_width) in [(1, 64, 96), (17, 128, 64), (33, 48, 80)] {
        let shape = Linear {
            rows,
            input_width,
            output_width,
        };
        let (w, w_short) = short_values(1, input_width * output_width);
        let (x, x_short) = short_values(2, rows * input_width);
        let old = values(3, rows * output_width);
        for (alpha, beta) in [(1., 0.), (0.5, 1.)] {
            let want = reference::linear(shape, &w, &x, alpha, beta, &old);
            let mut y = gpu.upload(&old)?;
            let (a, b) = (gpu.upload(&w_short)?, gpu.upload(&x_short)?);
            gpu.linear(shape, a.view(), b.view(), alpha, beta, y.view_mut())?;
            assert_close("bf16 linear", &gpu.download(y.view())?, &want, 1e-5);
            let mut y = gpu.upload(&old)?;
            let (a, b) = (gpu.upload(&w)?, gpu.upload(&x)?);
            gpu.linear(shape, a.view(), b.view(), alpha, beta, y.view_mut())?;
            assert_close("fp32 linear", &gpu.download(y.view())?, &want, 1e-5);
        }
    }
    Ok(())
}

#[test]
fn normalizations_for_narrow_and_wide_rows() -> Result<()> {
    let gpu = context();
    for (rows, width) in [(1, 128), (131, 128), (3, 4096), (5, 100)] {
        let shape = Rows { rows, width };
        let x: Vec<f32> = values(4, rows * width)
            .iter()
            .map(|v| 3. * v + 1.)
            .collect();
        let g = values(5, width);
        let (dx, dg) = (gpu.upload(&x)?, gpu.upload(&g)?);
        let mut y = gpu.allocate::<f32>(rows * width)?;
        for offset in [0., 1.] {
            let want = reference::rms_normalize(shape, &x, &g, offset, 1e-6);
            gpu.rms_normalize(shape, dx.view(), dg.view(), offset, 1e-6, y.view_mut())?;
            assert_close("rms", &gpu.download(y.view())?, &want, 1e-5);
            let mut z = gpu.upload(&x)?;
            gpu.rms_normalize_in_place(shape, z.view_mut(), dg.view(), offset, 1e-6)?;
            assert_eq!(gpu.download(z.view())?, gpu.download(y.view())?);
        }
        for scale in [None, Some(&g)] {
            let want = reference::layer_normalize(shape, &x, scale.map(|s| &s[..]), 1e-6);
            gpu.layer_normalize(
                shape,
                dx.view(),
                scale.map(|_| dg.view()),
                1e-6,
                y.view_mut(),
            )?;
            assert_close("layer", &gpu.download(y.view())?, &want, 2e-5);
        }
        let mut short = gpu.allocate::<Bf16>(rows * width)?;
        gpu.layer_normalize(shape, dx.view(), None, 1e-6, short.view_mut())?;
        gpu.layer_normalize(shape, dx.view(), None, 1e-6, y.view_mut())?;
        let rounded: Vec<Bf16> = gpu
            .download(y.view())?
            .into_iter()
            .map(Bf16::from_f32)
            .collect();
        assert_eq!(gpu.download(short.view())?, rounded);
    }
    // A zero row stays zero when epsilon keeps the denominator positive.
    let zero = gpu.upload(&[0f32; 64])?;
    let one = gpu.upload(&[1f32; 64])?;
    let mut y = gpu.allocate::<f32>(64)?;
    let shape = Rows { rows: 1, width: 64 };
    gpu.rms_normalize(shape, zero.view(), one.view(), 0., 1e-30, y.view_mut())?;
    assert_eq!(gpu.download(y.view())?, [0.; 64]);
    Ok(())
}

#[test]
fn rotations_in_both_layouts() -> Result<()> {
    let gpu = context();
    let (rows, heads, width) = (19, 3, 128);
    let x = values(6, rows * heads * width);
    let angles = values(7, rows * width / 2);
    let cosine: Vec<f32> = angles.iter().map(|a| a.cos()).collect();
    let sine: Vec<f32> = angles.iter().map(|a| a.sin()).collect();
    let (dx, dc, ds) = (gpu.upload(&x)?, gpu.upload(&cosine)?, gpu.upload(&sine)?);
    let mut y = gpu.allocate::<f32>(x.len())?;
    for layout in [RotaryLayout::Adjacent, RotaryLayout::Halves] {
        let want = reference::rotate(rows, heads, width, layout, &x, &cosine, &sine);
        gpu.rotate(
            rows,
            heads,
            width,
            layout,
            dx.view(),
            dc.view(),
            ds.view(),
            y.view_mut(),
        )?;
        let got = gpu.download(y.view())?;
        assert_close("rotation", &got, &want, 1e-6);
        // Rotations preserve the length of every head vector.
        for (a, b) in got.chunks_exact(width).zip(x.chunks_exact(width)) {
            let n = |v: &[f32]| v.iter().map(|t| f64::from(*t).powi(2)).sum::<f64>();
            assert!((n(a) / n(b) - 1.).abs() < 1e-6);
        }
    }
    Ok(())
}

/// Rounding the weights P to BF16 changes an output entry by at most
/// u * sum_k P_k |V_k| with the unit roundoff u = 2^-8; the remaining operations
/// are in FP32. `magnitude` is that sum.
fn assert_within_weight_rounding(what: &str, got: &[f32], want: &[f32], magnitude: &[f32]) {
    let mut largest = 0f64;
    for ((a, w), m) in got.iter().zip(want).zip(magnitude) {
        let error = (f64::from(*a) - f64::from(*w)).abs();
        assert!(!error.is_nan(), "{what}: NaN");
        largest = largest.max(error / f64::from(*m));
    }
    let bound = 1.01 * 2f64.powi(-8);
    assert!(largest <= bound, "{what}: {largest:.2e} > {bound:.2e}");
}

fn attention_shapes() -> Vec<AttentionShape> {
    let shape = |queries, keys, heads, key_heads, causal_offset| AttentionShape {
        queries,
        keys,
        heads,
        key_heads,
        head_width: 128,
        causal_offset,
    };
    vec![
        shape(1, 1, 1, 1, None),
        shape(1, 77, 2, 2, None),
        shape(16, 16, 2, 2, Some(0)),
        shape(37, 37, 4, 4, Some(0)),
        shape(50, 83, 4, 4, None),
        shape(40, 61, 4, 4, Some(21)),
        shape(45, 45, 8, 2, Some(0)),
        shape(130, 200, 3, 3, None),
    ]
}

#[test]
fn materialized_attention_in_both_precisions_and_any_strip() -> Result<()> {
    let gpu = context();
    for shape in attention_shapes() {
        let row = shape.head_width;
        let (q, qs) = short_values(8, shape.queries * shape.heads * row);
        let (k, ks) = short_values(9, shape.keys * shape.key_heads * row);
        let (v, vs) = short_values(10, shape.keys * shape.key_heads * row);
        let want = reference::attention(shape, &q, &k, &v);
        let absolute: Vec<f32> = v.iter().map(|x| x.abs()).collect();
        let magnitude = reference::attention(shape, &q, &k, &absolute);
        for strip in [shape.queries, 16, 7] {
            let mut y = gpu.allocate::<f32>(want.len())?;
            let mut space = gpu.allocate::<u8>(shape.workspace_bytes::<f32>(strip)?)?;
            let (a, b, c) = (gpu.upload(&q)?, gpu.upload(&k)?, gpu.upload(&v)?);
            let problem = Attention {
                shape,
                query: a.view(),
                key: b.view(),
                value: c.view(),
            };
            gpu.attention_materialized(&problem, strip, space.view_mut(), y.view_mut())?;
            assert_close("fp32 attention", &gpu.download(y.view())?, &want, 2e-5);
            let (a, b, c) = (gpu.upload(&qs)?, gpu.upload(&ks)?, gpu.upload(&vs)?);
            let problem = Attention {
                shape,
                query: a.view(),
                key: b.view(),
                value: c.view(),
            };
            gpu.attention_materialized(&problem, strip, space.view_mut(), y.view_mut())?;
            let got = gpu.download(y.view())?;
            assert_within_weight_rounding("bf16 attention", &got, &want, &magnitude);
        }
    }
    Ok(())
}

/// The fused kernel multiplies the values by weights w_k that are the softmax
/// weights P_k, each rounded to BF16, divided by the sum of the rounded weights.
/// Then sum_k w_k = 1 and
///   |sum_k w_k V_k - O| <= u / (1 - u) sum_k P_k |V_k - O|,   u = 2^-8.
/// The rest of the arithmetic is in FP32.
#[test]
fn fused_attention_is_a_convex_combination_with_rounded_weights() -> Result<()> {
    let gpu = context();
    let mut shapes = attention_shapes();
    let large = |queries, keys, causal_offset| AttentionShape {
        queries,
        keys,
        heads: 4,
        key_heads: 2,
        head_width: 128,
        causal_offset,
    };
    shapes.push(large(64, 64, None));
    shapes.push(large(65, 129, None));
    shapes.push(large(200, 330, Some(130)));
    shapes.push(large(150, 150, Some(0)));
    // Larger scores make a softmax more concentrated; keys that grow with their index
    // move the running maximum from tile to tile.
    for (shape, scale) in shapes.iter().flat_map(|s| [(*s, 0.1), (*s, 1.), (*s, 24.)]) {
        let d = shape.head_width;
        let rounded = |values: Vec<f32>| -> (Vec<f32>, Vec<Bf16>) {
            let short: Vec<Bf16> = values.into_iter().map(Bf16::from_f32).collect();
            (short.iter().map(|v| v.to_f32()).collect(), short)
        };
        let q = values(8, shape.queries * shape.heads * d);
        let (q, qs) = rounded(q.iter().map(|v| v * scale).collect());
        let k = values(9, shape.keys * shape.key_heads * d);
        let growth = |i: usize| 0.5 + (i / (shape.key_heads * d)) as f32 / shape.keys as f32;
        let (k, ks) = rounded(k.iter().enumerate().map(|(i, v)| v * growth(i)).collect());
        let (v, vs) = short_values(10, k.len());
        let weights = reference::attention_weights(shape, &q, &k);
        let want = reference::attention(shape, &q, &k, &v);

        let (a, b, c) = (gpu.upload(&qs)?, gpu.upload(&ks)?, gpu.upload(&vs)?);
        let problem = Attention {
            shape,
            query: a.view(),
            key: b.view(),
            value: c.view(),
        };
        let mut y = gpu.allocate::<f32>(want.len())?;
        gpu.attention_fused(&problem, y.view_mut())?;
        let got = gpu.download(y.view())?;
        let sharing = shape.heads / shape.key_heads;
        for (i, (got, want)) in got.iter().zip(&want).enumerate() {
            let (row, column) = (i / d, i % d);
            let g = row % shape.heads / sharing;
            let (mut spread, mut size) = (0., 0.);
            for (k, w) in weights[row * shape.keys..][..shape.keys].iter().enumerate() {
                let value = f64::from(v[(k * shape.key_heads + g) * d + column]);
                spread += w * (value - f64::from(*want)).abs();
                size += w * value.abs();
            }
            let u = 2f64.powi(-8);
            // FP32 part: the scores have size |q||k| / sqrt(d), and an absolute error
            // of a score is a relative error of its weight.
            let bound = u / (1. - u) * spread + 1e-5 * f64::from(1f32.max(scale)) * size + 1e-7;
            let error = f64::from((got - want).abs());
            assert!(
                error <= bound,
                "{shape:?}, scale {scale}, entry {i}: {got} for {want}, error {error:.2e} > {bound:.2e}"
            );
        }
    }
    Ok(())
}

#[test]
fn fused_attention_refuses_other_head_widths() -> Result<()> {
    let gpu = context();
    let shape = AttentionShape {
        queries: 1,
        keys: 1,
        heads: 1,
        key_heads: 1,
        head_width: 64,
        causal_offset: None,
    };
    let x = gpu.upload(&[Bf16::from_f32(1.); 64])?;
    let problem = Attention {
        shape,
        query: x.view(),
        key: x.view(),
        value: x.view(),
    };
    let mut y = gpu.allocate::<f32>(64)?;
    let message = format!(
        "{:#}",
        gpu.attention_fused(&problem, y.view_mut()).unwrap_err()
    );
    assert!(message.contains("128"), "{message}");
    Ok(())
}
#[test]
fn pointwise_maps_and_sums() -> Result<()> {
    let gpu = context();
    let (rows, width) = (13, 77);
    let n = rows * width;
    let x: Vec<f32> = values(11, n).iter().map(|v| 4. * v).collect();
    let (g, old) = (values(12, n), values(13, n));
    let (s, t) = (values(14, width), values(15, width));
    let dx = gpu.upload(&x)?;
    let mut y = gpu.allocate::<f32>(n)?;
    for f in [
        Function::Identity,
        Function::Silu,
        Function::GeluTanh,
        Function::Tanh,
    ] {
        let want: Vec<f32> = x.iter().map(|v| reference::function(f, *v)).collect();
        gpu.apply(f, dx.view(), y.view_mut())?;
        assert_close("function", &gpu.download(y.view())?, &want, 1e-6);
        let mut z = gpu.upload(&x)?;
        gpu.apply_in_place(f, z.view_mut())?;
        assert_eq!(gpu.download(z.view())?, gpu.download(y.view())?);
    }
    let want: Vec<f32> = g
        .iter()
        .zip(&x)
        .map(|(g, x)| reference::function(Function::Silu, *g) * x)
        .collect();
    gpu.gated_silu(gpu.upload(&g)?.view(), dx.view(), y.view_mut())?;
    assert_close("gated silu", &gpu.download(y.view())?, &want, 1e-6);
    let shape = Rows { rows, width };
    let (ds, dt) = (gpu.upload(&s)?, gpu.upload(&t)?);
    for scale in [false, true] {
        let mut z = gpu.upload(&old)?;
        gpu.scaled_add(shape, scale.then(|| ds.view()), dx.view(), z.view_mut())?;
        let want: Vec<f32> = (0..n)
            .map(|i| old[i] + if scale { s[i % width] * x[i] } else { x[i] })
            .collect();
        assert_close("scaled add", &gpu.download(z.view())?, &want, 1e-6);
    }
    gpu.affine(shape, ds.view(), dt.view(), dx.view(), y.view_mut())?;
    let want: Vec<f32> = (0..n).map(|i| x[i] * s[i % width] + t[i % width]).collect();
    assert_close("affine", &gpu.download(y.view())?, &want, 1e-6);
    Ok(())
}

#[test]
fn convolution_does_not_depend_on_the_strips() -> Result<()> {
    let gpu = context();
    for (height, width, kernel, upsample) in [
        (5, 7, 3, 1),
        (5, 7, 3, 2),
        (6, 4, 1, 1),
        (1, 1, 3, 1),
        (4, 9, 5, 1),
    ] {
        let shape = Convolution {
            height,
            width,
            input_channels: 6,
            output_channels: 5,
            kernel,
            upsample,
        };
        let neighborhood = kernel * kernel * 6;
        let w = values(16, 5 * neighborhood);
        let (b, x) = (values(17, 5), values(18, height * width * 6));
        let want = reference::convolve(shape, &w, &b, &x);
        let (dw, db, dx) = (gpu.upload(&w)?, gpu.upload(&b)?, gpu.upload(&x)?);
        for strip in [1, 4, 1000] {
            let mut space = gpu.allocate::<f32>(strip * neighborhood)?;
            let mut y = gpu.allocate::<f32>(want.len())?;
            gpu.convolve(
                shape,
                dw.view(),
                Some(db.view()),
                dx.view(),
                space.view_mut(),
                y.view_mut(),
            )?;
            assert_close("convolution", &gpu.download(y.view())?, &want, 1e-5);
        }
    }
    Ok(())
}

#[test]
fn duplicating_shortcut_matches_the_literal_construction() -> Result<()> {
    let gpu = context();
    // (input channels, output channels, time factor) as they occur in video
    // autoencoders: equal counts, halved counts, with and without a time axis.
    for (input, output, time) in [(8, 8, 2), (8, 8, 1), (8, 4, 1), (8, 4, 2), (12, 6, 1)] {
        let x = values(19, 3 * 5 * input);
        let old = values(20, 4 * 3 * 5 * output);
        let copy = reference::duplicate_upsample((3, 5), input, output, time, &x);
        let want: Vec<f32> = old.iter().zip(&copy).map(|(a, b)| a + b).collect();
        let mut y = gpu.upload(&old)?;
        gpu.duplicate_upsample_add(
            (3, 5),
            input,
            output,
            time,
            gpu.upload(&x)?.view(),
            y.view_mut(),
        )?;
        assert_eq!(gpu.download(y.view())?, want, "{input} {output} {time}");
    }
    Ok(())
}

#[test]
fn philox_reproduces_the_published_vectors() -> Result<()> {
    // Known answers for philox4x32-10 distributed with Random123.
    assert_eq!(
        reference::philox4x32([0; 4], [0; 2]),
        [0x6627_e8d5, 0xe169_c58d, 0xbc57_ac4c, 0x9b00_dbd8]
    );
    assert_eq!(
        reference::philox4x32([u32::MAX; 4], [u32::MAX; 2]),
        [0x408f_276d, 0x41c8_3b0e, 0xa20b_c7c6, 0x6d54_51fd]
    );
    assert_eq!(
        reference::philox4x32(
            [0x243f_6a88, 0x85a3_08d3, 0x1319_8a2e, 0x0370_7344],
            [0xa409_3822, 0x299f_31d0]
        ),
        [0xd16c_fe09, 0x94fd_cceb, 0x5001_e420, 0x2412_6ea1]
    );
    let gpu = context();
    let (seed, sequence) = (0x0123_4567_89ab_cdef, 7);
    let mut bits = gpu.allocate::<u32>(4 * 1001)?;
    gpu.philox_bits(seed, sequence, bits.view_mut())?;
    let want: Vec<u32> = (0..1001)
        .flat_map(|b| reference::philox_block(seed, sequence, b))
        .collect();
    assert_eq!(gpu.download(bits.view())?, want);
    for count in [1, 2, 3, 50_000] {
        let mut y = gpu.allocate::<f32>(count)?;
        gpu.normal(seed, sequence, y.view_mut())?;
        let got = gpu.download(y.view())?;
        assert_close(
            "normal",
            &got,
            &reference::normal(seed, sequence, count),
            1e-6,
        );
        if count == 50_000 {
            let mean = got.iter().sum::<f32>() / count as f32;
            let square = got.iter().map(|v| v * v).sum::<f32>() / count as f32;
            assert!(mean.abs() < 0.02 && (square - 1.).abs() < 0.03);
        }
    }
    Ok(())
}

#[test]
fn euler_step_with_and_without_guidance() -> Result<()> {
    let gpu = context();
    let (x, a, b) = (values(21, 999), values(22, 999), values(23, 999));
    let (da, db) = (gpu.upload(&a)?, gpu.upload(&b)?);
    let mut y = gpu.upload(&x)?;
    gpu.euler_step(-0.25, 5., da.view(), Some(db.view()), y.view_mut())?;
    let want: Vec<f32> = (0..999)
        .map(|i| x[i] - 0.25 * (b[i] + 5. * (a[i] - b[i])))
        .collect();
    assert_close("guided step", &gpu.download(y.view())?, &want, 1e-6);
    let mut y = gpu.upload(&x)?;
    gpu.euler_step(0.5, 5., da.view(), None, y.view_mut())?;
    let want: Vec<f32> = (0..999).map(|i| x[i] + 0.5 * a[i]).collect();
    assert_close("plain step", &gpu.download(y.view())?, &want, 1e-6);
    Ok(())
}

#[test]
fn streamed_copies_arrive_in_event_order() -> Result<()> {
    let gpu = context();
    let mut host = gpu.allocate_host(1 << 20)?;
    let mut slot = gpu.allocate::<u8>(1 << 19)?;
    host[..1 << 19].fill(1);
    host[1 << 19..].fill(2);
    let (ready, free) = (gpu.create_event()?, gpu.create_event()?);
    let mut kept = Vec::new();
    for part in 0..2usize {
        free.wait(StreamKind::Transfer)?;
        let range = part << 19..(part + 1) << 19;
        gpu.enqueue_copy(StreamKind::Transfer, &host, range, slot.view_mut())?;
        ready.record(StreamKind::Transfer)?;
        ready.wait(StreamKind::Compute)?;
        let mut copy = gpu.allocate::<u8>(1 << 19)?;
        gpu.copy(slot.view(), copy.view_mut())?;
        free.record(StreamKind::Compute)?;
        kept.push(copy);
    }
    gpu.synchronize()?;
    for (part, copy) in kept.iter().enumerate() {
        assert!(
            gpu.download(copy.view())?
                .iter()
                .all(|v| *v == part as u8 + 1)
        );
    }
    Ok(())
}

#[test]
fn lengths_are_checked_and_memory_is_counted() -> Result<()> {
    let gpu = context();
    let before = gpu.allocated_bytes();
    let x = gpu.upload(&[1f32; 8])?;
    let mut y = gpu.allocate::<f32>(7)?;
    assert_eq!(gpu.allocated_bytes(), before + 60);
    assert!((1..120).contains(&gpu.temperature()?));
    let e = gpu
        .apply(Function::Silu, x.view(), y.view_mut())
        .unwrap_err();
    assert!(e.to_string().contains("holds 7 values"));
    drop(y);
    assert_eq!(
        (gpu.allocated_bytes(), gpu.peak_bytes()),
        (before + 32, before + 60)
    );
    let e = gpu.allocate::<u8>(1 << 45).err().unwrap().to_string();
    assert!(e.contains("cannot allocate"), "{e}");
    fn is_float<T: Element>() -> bool {
        T::CODE.is_some()
    }
    assert!(is_float::<f32>() && is_float::<Bf16>() && !is_float::<u8>());
    Ok(())
}

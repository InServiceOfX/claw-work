use anyhow::{Result, ensure};
use std::collections::HashSet;

/// Unit FP64 copy of a nonzero finite direction.
pub fn unit_direction(direction: &[f32]) -> Result<Vec<f64>> {
    ensure!(
        !direction.is_empty() && direction.iter().all(|v| v.is_finite()),
        "empty or nonfinite direction"
    );
    let norm = direction
        .iter()
        .map(|x| f64::from(*x).powi(2))
        .sum::<f64>()
        .sqrt();
    ensure!(norm.is_finite() && norm > 0., "zero or invalid direction");
    Ok(direction.iter().map(|x| f64::from(*x) / norm).collect())
}

/// dots[c] = sum_r unit[r] * W[r, c], accumulated sequentially in r in FP64.
/// CPU twin of the CUDA C++ `wsp_column_dots`; the two agree bit for bit.
pub fn column_dots(w: &[f32], rows: usize, cols: usize, unit: &[f64]) -> Result<Vec<f64>> {
    ensure!(
        rows > 0 && cols > 0 && rows.checked_mul(cols) == Some(w.len()) && unit.len() == rows,
        "invalid matrix/direction shape"
    );
    let mut dots = vec![0f64; cols];
    for (c, dot) in dots.iter_mut().enumerate() {
        let mut sum = 0f64;
        for r in 0..rows {
            sum += unit[r] * f64::from(w[r * cols + c]);
        }
        *dot = sum;
    }
    Ok(dots)
}

/// In place: W[:, c] <- W[:, c] - alpha * u (u^T W[:, c]) for each selected c.
/// CPU twin of the CUDA C++ `wsp_project_columns`.
pub fn project_in_place(
    w: &mut [f32],
    rows: usize,
    cols: usize,
    unit: &[f64],
    selected: &[usize],
    alpha: f64,
) -> Result<()> {
    ensure!(
        rows > 0 && cols > 0 && rows.checked_mul(cols) == Some(w.len()) && unit.len() == rows,
        "invalid matrix shape"
    );
    ensure!(!selected.is_empty(), "empty selection");
    ensure!(alpha.is_finite(), "nonfinite alpha");
    let mut seen = HashSet::new();
    ensure!(
        selected.iter().all(|c| *c < cols && seen.insert(*c)),
        "duplicate or invalid column"
    );
    for &c in selected {
        let mut dot = 0f64;
        for r in 0..rows {
            dot += unit[r] * f64::from(w[r * cols + c]);
        }
        for r in 0..rows {
            w[r * cols + c] = (f64::from(w[r * cols + c]) - alpha * unit[r] * dot) as f32;
        }
    }
    Ok(())
}

/// Output-major W[out,in]; only selected input columns are projected.
pub fn project(
    w: &[f32],
    rows: usize,
    cols: usize,
    direction: &[f32],
    selected: &[usize],
    alpha: f32,
) -> Result<Vec<f32>> {
    ensure!(
        rows > 0 && cols > 0 && rows.checked_mul(cols) == Some(w.len()),
        "invalid matrix shape"
    );
    ensure!(
        direction.len() == rows && !selected.is_empty(),
        "invalid direction/selection"
    );
    ensure!(
        alpha.is_finite() && w.iter().all(|v| v.is_finite()),
        "nonfinite projection input"
    );
    let unit = unit_direction(direction)?;
    let mut out = w.to_vec();
    project_in_place(&mut out, rows, cols, &unit, selected, f64::from(alpha))?;
    ensure!(out.iter().all(|x| x.is_finite()), "projection overflow");
    Ok(out)
}

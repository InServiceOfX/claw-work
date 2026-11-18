//! Where numerical work runs. `Cuda` uses the CUDA C++ library (feature
//! `cuda`); `Cpu` uses the sequential Rust reference implementations, which
//! are also the bitwise oracle for the GPU results.
use anyhow::{Result, bail};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Engine {
    Cpu,
    Cuda,
}

impl Engine {
    pub fn parse(name: &str) -> Result<Self> {
        match name {
            "cpu" => Ok(Self::Cpu),
            "cuda" if cfg!(feature = "cuda") => Ok(Self::Cuda),
            "cuda" => bail!("this build has no CUDA support; rebuild with --features cuda"),
            _ => bail!("engine must be cuda or cpu"),
        }
    }

    pub fn default_name() -> &'static str {
        if cfg!(feature = "cuda") {
            "cuda"
        } else {
            "cpu"
        }
    }

    pub fn dequantize(self, storage_type: u32, source: &[u8], elements: usize) -> Result<Vec<f32>> {
        match self {
            Self::Cpu => crate::quant::dequantize(storage_type, source, elements),
            Self::Cuda => cuda_dequantize(storage_type, source, elements),
        }
    }

    pub fn column_dots(
        self,
        w: &[f32],
        rows: usize,
        cols: usize,
        unit: &[f64],
    ) -> Result<Vec<f64>> {
        match self {
            Self::Cpu => crate::projection::column_dots(w, rows, cols, unit),
            Self::Cuda => cuda_column_dots(w, rows, cols, unit),
        }
    }

    pub fn project_in_place(
        self,
        w: &mut [f32],
        rows: usize,
        cols: usize,
        unit: &[f64],
        selected: &[usize],
        alpha: f64,
    ) -> Result<()> {
        match self {
            Self::Cpu => crate::projection::project_in_place(w, rows, cols, unit, selected, alpha),
            Self::Cuda => cuda_project(w, rows, cols, unit, selected, alpha),
        }
    }
}

#[cfg(feature = "cuda")]
fn cuda_dequantize(t: u32, s: &[u8], n: usize) -> Result<Vec<f32>> {
    crate::cuda::dequantize(t, s, n)
}
#[cfg(feature = "cuda")]
fn cuda_column_dots(w: &[f32], r: usize, c: usize, u: &[f64]) -> Result<Vec<f64>> {
    crate::cuda::column_dots(w, r, c, u)
}
#[cfg(feature = "cuda")]
fn cuda_project(w: &mut [f32], r: usize, c: usize, u: &[f64], s: &[usize], a: f64) -> Result<()> {
    crate::cuda::project_in_place(w, r, c, u, s, a)
}
#[cfg(not(feature = "cuda"))]
fn cuda_dequantize(_: u32, _: &[u8], _: usize) -> Result<Vec<f32>> {
    bail!("built without CUDA")
}
#[cfg(not(feature = "cuda"))]
fn cuda_column_dots(_: &[f32], _: usize, _: usize, _: &[f64]) -> Result<Vec<f64>> {
    bail!("built without CUDA")
}
#[cfg(not(feature = "cuda"))]
fn cuda_project(_: &mut [f32], _: usize, _: usize, _: &[f64], _: &[usize], _: f64) -> Result<()> {
    bail!("built without CUDA")
}

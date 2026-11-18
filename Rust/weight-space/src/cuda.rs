//! Safe wrappers over the CUDA C++ library in `cuda/` (feature `cuda`).
//! All GPU computation in this crate goes through these functions.
use anyhow::{Result, bail, ensure};
use std::ffi::CStr;

unsafe extern "C" {
    fn wsp_cuda_last_error() -> *const std::ffi::c_char;
    fn wsp_cuda_device_count() -> i32;
    fn wsp_dequantize(
        storage_type: i32,
        source: *const u8,
        source_bytes: usize,
        destination: *mut f32,
        elements: usize,
    ) -> i32;
    fn wsp_column_dots(
        w: *const f32,
        rows: usize,
        columns: usize,
        unit: *const f64,
        dots: *mut f64,
    ) -> i32;
    fn wsp_project_columns(
        w: *mut f32,
        rows: usize,
        columns: usize,
        unit: *const f64,
        selected: *const u32,
        selected_count: usize,
        alpha: f64,
    ) -> i32;
}

fn status(code: i32, what: &str) -> Result<()> {
    if code == 0 {
        return Ok(());
    }
    // SAFETY: the library returns a pointer to a thread-local, NUL-terminated string.
    let message = unsafe { CStr::from_ptr(wsp_cuda_last_error()) }
        .to_string_lossy()
        .into_owned();
    bail!("{what} failed ({code}): {message}")
}

pub fn device_count() -> Result<usize> {
    // SAFETY: no arguments.
    let n = unsafe { wsp_cuda_device_count() };
    ensure!(n >= 0, "CUDA device query failed");
    Ok(n as usize)
}

pub fn dequantize(storage_type: u32, source: &[u8], elements: usize) -> Result<Vec<f32>> {
    let expected = crate::quant::storage_bytes(storage_type, elements as u64)?;
    ensure!(source.len() as u64 == expected, "source size mismatch");
    let mut out = vec![0f32; elements];
    // SAFETY: pointers and lengths come from live slices of the checked sizes.
    let code = unsafe {
        wsp_dequantize(
            storage_type as i32,
            source.as_ptr(),
            source.len(),
            out.as_mut_ptr(),
            elements,
        )
    };
    status(code, "CUDA dequantize")?;
    Ok(out)
}

pub fn column_dots(w: &[f32], rows: usize, cols: usize, unit: &[f64]) -> Result<Vec<f64>> {
    ensure!(
        rows > 0 && cols > 0 && rows.checked_mul(cols) == Some(w.len()) && unit.len() == rows,
        "invalid matrix/direction shape"
    );
    let mut dots = vec![0f64; cols];
    // SAFETY: lengths validated above.
    let code = unsafe { wsp_column_dots(w.as_ptr(), rows, cols, unit.as_ptr(), dots.as_mut_ptr()) };
    status(code, "CUDA column dots")?;
    Ok(dots)
}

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
    ensure!(
        alpha.is_finite() && !selected.is_empty(),
        "invalid projection"
    );
    let columns: Vec<u32> = selected
        .iter()
        .map(|c| u32::try_from(*c))
        .collect::<std::result::Result<_, _>>()?;
    // SAFETY: lengths validated above; the library checks indices and duplicates.
    let code = unsafe {
        wsp_project_columns(
            w.as_mut_ptr(),
            rows,
            cols,
            unit.as_ptr(),
            columns.as_ptr(),
            columns.len(),
            alpha,
        )
    };
    status(code, "CUDA projection")
}

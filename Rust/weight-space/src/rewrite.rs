//! Copy a GGUF checkpoint with selected tensors replaced by FP32 payloads.
//!
//! The metadata section is copied byte for byte. The descriptor table keeps
//! its order, names and shapes; only replaced tensors change type (to F32)
//! and, consequently, every payload offset may move. Unreplaced payloads are
//! copied byte for byte. `audit` re-reads both files independently.
use crate::{
    gguf::{Gguf, Tensor},
    hash_bytes, quant,
};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fs::File,
    io::{BufWriter, Read, Seek, SeekFrom, Write},
    path::Path,
};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ReplacedTensor {
    pub name: String,
    pub original_type: String,
    pub original_sha256: String,
    pub f32_sha256: String,
    pub elements: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RewriteAudit {
    pub base_sha256: String,
    pub output_sha256: String,
    pub metadata_bytes_identical: u64,
    pub unchanged_tensors: usize,
    pub replaced: Vec<ReplacedTensor>,
}

fn align(n: u64, alignment: u64) -> u64 {
    n.div_ceil(alignment) * alignment
}

fn copy_range(src: &mut File, start: u64, len: u64, out: &mut impl Write) -> Result<()> {
    src.seek(SeekFrom::Start(start))?;
    let copied = std::io::copy(&mut src.take(len), out)?;
    ensure!(copied == len, "short read while copying");
    Ok(())
}

fn hash_range(src: &mut File, start: u64, len: u64) -> Result<String> {
    src.seek(SeekFrom::Start(start))?;
    let mut hasher = Sha256::new();
    let mut take = src.take(len);
    let mut buf = vec![0; 1 << 20];
    let mut total = 0u64;
    loop {
        let n = take.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
        total += n as u64;
    }
    ensure!(total == len, "short read while hashing");
    Ok(format!("{:x}", hasher.finalize()))
}

/// Write `output` (which must not exist) from `base`, replacing each named
/// tensor's payload by the given FP32 values. Returns the per-tensor record.
pub fn write(
    base: &Path,
    output: &Path,
    replacements: &BTreeMap<String, Vec<f32>>,
) -> Result<Vec<ReplacedTensor>> {
    crate::ensure_external_output(output)?;
    ensure!(!replacements.is_empty(), "no tensors to replace");
    let g = Gguf::inspect(base)?;
    let mut src = File::open(base)?;
    let mut records = Vec::new();
    for (name, values) in replacements {
        let t = g.tensor(name)?;
        ensure!(
            values.len() as u64 == t.elements()?,
            "{name}: replacement has {} values, tensor has {}",
            values.len(),
            t.elements()?
        );
        ensure!(
            values.iter().all(|v| v.is_finite()),
            "{name}: nonfinite replacement"
        );
        records.push(ReplacedTensor {
            name: name.clone(),
            original_type: quant::type_name(t.storage_type).into(),
            original_sha256: hash_bytes(&g.read_data(base, t)?),
            f32_sha256: hash_bytes(&quant::f32_bytes(values)),
            elements: t.elements()?,
        });
    }
    let order = g.table_order();
    // Offsets of the rewritten payloads, relative to the data section.
    let mut offsets = Vec::with_capacity(order.len());
    let mut sizes = Vec::with_capacity(order.len());
    let mut cursor = 0u64;
    for t in &order {
        let size = if replacements.contains_key(&t.name) {
            t.elements()?.checked_mul(4).context("size overflow")?
        } else {
            t.data_bytes()?
        };
        cursor = align(cursor, g.alignment);
        offsets.push(cursor);
        sizes.push(size);
        cursor = cursor.checked_add(size).context("size overflow")?;
    }
    let file = File::options().write(true).create_new(true).open(output)?;
    let mut out = BufWriter::with_capacity(8 << 20, file);
    copy_range(&mut src, 0, g.table_start, &mut out)?;
    for (t, offset) in order.iter().zip(&offsets) {
        out.write_all(&(t.name.len() as u64).to_le_bytes())?;
        out.write_all(t.name.as_bytes())?;
        out.write_all(&(t.dimensions.len() as u32).to_le_bytes())?;
        for d in &t.dimensions {
            out.write_all(&d.to_le_bytes())?;
        }
        let storage = if replacements.contains_key(&t.name) {
            quant::F32
        } else {
            t.storage_type
        };
        out.write_all(&storage.to_le_bytes())?;
        out.write_all(&offset.to_le_bytes())?;
    }
    let mut position = out.stream_position()?;
    let data_start = align(position, g.alignment);
    out.write_all(&vec![0u8; (data_start - position) as usize])?;
    position = data_start;
    for ((t, offset), size) in order.iter().zip(&offsets).zip(&sizes) {
        let target = data_start + offset;
        out.write_all(&vec![0u8; (target - position) as usize])?;
        match replacements.get(&t.name) {
            Some(values) => out.write_all(&quant::f32_bytes(values))?,
            None => copy_range(&mut src, t.offset, *size, &mut out)?,
        }
        position = target + size;
    }
    let file = out.into_inner().map_err(|e| e.into_error())?;
    file.sync_all()?;
    Ok(records)
}

/// Independently re-read `base` and `output` and verify that `output` differs
/// only in the listed replacements. Returns hashes and counts.
pub fn audit(base: &Path, output: &Path, replaced: &[ReplacedTensor]) -> Result<RewriteAudit> {
    let a = Gguf::inspect(base)?;
    let b = Gguf::inspect(output)?;
    ensure!(
        a.architecture == b.architecture && a.alignment == b.alignment,
        "architecture/alignment changed"
    );
    ensure!(
        a.table_start == b.table_start,
        "metadata section length changed"
    );
    let mut fa = File::open(base)?;
    let mut fb = File::open(output)?;
    ensure!(
        hash_range(&mut fa, 0, a.table_start)? == hash_range(&mut fb, 0, b.table_start)?,
        "metadata bytes changed"
    );
    let expected: BTreeMap<&str, &ReplacedTensor> =
        replaced.iter().map(|r| (r.name.as_str(), r)).collect();
    ensure!(
        expected.len() == replaced.len(),
        "duplicate replacement records"
    );
    let ta = a.table_order();
    let tb = b.table_order();
    ensure!(ta.len() == tb.len(), "tensor count changed");
    let mut unchanged = 0;
    let mut seen = 0;
    let mut end = 0u64;
    for (x, y) in ta.iter().zip(&tb) {
        ensure!(
            x.name == y.name && x.dimensions == y.dimensions,
            "descriptor order/name/shape changed at {}",
            x.name
        );
        let (size_y, hash_y) = payload(&mut fb, y)?;
        end = end.max(y.offset + size_y);
        match expected.get(x.name.as_str()) {
            Some(r) => {
                ensure!(y.storage_type == quant::F32, "{} not stored as F32", x.name);
                ensure!(
                    quant::type_name(x.storage_type) == r.original_type
                        && payload(&mut fa, x)?.1 == r.original_sha256,
                    "{}: base tensor does not match the receipt",
                    x.name
                );
                ensure!(
                    hash_y == r.f32_sha256,
                    "{}: replacement payload hash mismatch",
                    x.name
                );
                seen += 1;
            }
            None => {
                ensure!(
                    x.storage_type == y.storage_type,
                    "{}: storage type changed",
                    x.name
                );
                ensure!(
                    payload(&mut fa, x)?.1 == hash_y,
                    "{}: unreplaced payload changed",
                    x.name
                );
                unchanged += 1;
            }
        }
    }
    ensure!(
        seen == replaced.len(),
        "replacement record names a missing tensor"
    );
    ensure!(end == b.file_len, "unexpected trailing bytes");
    Ok(RewriteAudit {
        base_sha256: crate::hash_file(base)?,
        output_sha256: crate::hash_file(output)?,
        metadata_bytes_identical: a.table_start,
        unchanged_tensors: unchanged,
        replaced: replaced.to_vec(),
    })
}

fn payload(f: &mut File, t: &Tensor) -> Result<(u64, String)> {
    let size = t.data_bytes()?;
    Ok((size, hash_range(f, t.offset, size)?))
}

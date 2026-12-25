//! safetensors header and sharded index.

use crate::{StorageType, TensorInfo, gguf::check_ranges};
use anyhow::{Context, Result, bail, ensure};
use serde_json::Value;
use std::{
    collections::BTreeSet,
    fs::File,
    os::unix::fs::FileExt,
    path::{Path, PathBuf},
};

const MAXIMUM_HEADER: u64 = 100 << 20;

pub(crate) fn read_header(file: &File) -> Result<Vec<TensorInfo>> {
    let file_length = file.metadata()?.len();
    ensure!(file_length > 8, "file is too short");
    let mut length = [0u8; 8];
    file.read_exact_at(&mut length, 0)?;
    let length = u64::from_le_bytes(length);
    ensure!(
        length <= MAXIMUM_HEADER && length + 8 <= file_length,
        "not a safetensors file, or truncated header"
    );
    let mut text = vec![0u8; length as usize];
    file.read_exact_at(&mut text, 8)?;
    let header: Value = serde_json::from_slice(&text).context("header is not JSON")?;
    let entries = header.as_object().context("header is not an object")?;
    let mut tensors = Vec::with_capacity(entries.len());
    for (name, entry) in entries {
        if name == "__metadata__" {
            continue;
        }
        tensors
            .push(descriptor(name, entry, 8 + length).with_context(|| format!("tensor {name}"))?);
    }
    check_ranges(&tensors, file_length)?;
    Ok(tensors)
}

fn descriptor(name: &str, entry: &Value, data_start: u64) -> Result<TensorInfo> {
    let storage_type = match entry["dtype"].as_str().context("missing dtype")? {
        "F32" => StorageType::F32,
        "F16" => StorageType::F16,
        "BF16" => StorageType::Bf16,
        other => bail!("unsupported safetensors dtype {other}"),
    };
    let shape = entry["shape"]
        .as_array()
        .context("missing shape")?
        .iter()
        .map(|v| Ok(usize::try_from(v.as_u64().context("invalid shape")?)?))
        .collect::<Result<Vec<usize>>>()?;
    let elements = shape
        .iter()
        .try_fold(1usize, |n, d| n.checked_mul(*d))
        .context("shape overflow")?;
    let range = entry["data_offsets"]
        .as_array()
        .context("missing data_offsets")?;
    ensure!(range.len() == 2, "invalid data_offsets");
    let start = range[0].as_u64().context("invalid data_offsets")?;
    let end = range[1].as_u64().context("invalid data_offsets")?;
    let bytes = storage_type.bytes(elements)?;
    ensure!(
        end.checked_sub(start) == Some(bytes as u64),
        "payload length does not match the shape"
    );
    Ok(TensorInfo {
        name: name.to_owned(),
        shape,
        storage_type,
        file: 0,
        offset: data_start.checked_add(start).context("offset overflow")?,
        bytes,
    })
}

/// Files named by a `*.safetensors.index.json`, all in the directory of the index.
pub(crate) fn shards_of_index(index: &Path) -> Result<Vec<PathBuf>> {
    let text =
        std::fs::read_to_string(index).with_context(|| format!("read {}", index.display()))?;
    let value: Value = serde_json::from_str(&text).context("index is not JSON")?;
    let map = value["weight_map"]
        .as_object()
        .context("index has no weight_map")?;
    let names = map
        .values()
        .map(|v| v.as_str().context("invalid weight_map"))
        .collect::<Result<BTreeSet<&str>>>()?;
    ensure!(!names.is_empty(), "index names no files");
    let directory = index.parent().unwrap_or(Path::new("."));
    names
        .into_iter()
        .map(|name| {
            ensure!(
                Path::new(name).file_name().is_some_and(|f| f == name),
                "index names a file outside its directory: {name}"
            );
            Ok(directory.join(name))
        })
        .collect()
}

/// Write FP32 arrays and string metadata as a safetensors file. The file appears
/// under its name only when it is complete.
pub fn write(
    path: &Path,
    arrays: &[(&str, &[usize], &[f32])],
    metadata: &[(&str, &str)],
) -> Result<()> {
    let mut header = serde_json::Map::new();
    if !metadata.is_empty() {
        let entries = metadata.iter().map(|(k, v)| (k.to_string(), (*v).into()));
        header.insert("__metadata__".into(), Value::Object(entries.collect()));
    }
    let mut end = 0;
    for (name, shape, values) in arrays {
        ensure!(
            shape.iter().product::<usize>() == values.len(),
            "{name}: shape and length differ"
        );
        let start = end;
        end += 4 * values.len();
        let entry =
            serde_json::json!({"dtype": "F32", "shape": shape, "data_offsets": [start, end]});
        ensure!(
            header.insert(name.to_string(), entry).is_none(),
            "repeated name {name}"
        );
    }
    let mut text = serde_json::to_vec(&Value::Object(header))?;
    text.resize(text.len().next_multiple_of(8), b' ');
    let mut bytes = Vec::with_capacity(8 + text.len() + end);
    bytes.extend((text.len() as u64).to_le_bytes());
    bytes.extend(text);
    for (_, _, values) in arrays {
        values.iter().for_each(|v| bytes.extend(v.to_le_bytes()));
    }
    let mut partial = path.as_os_str().to_owned();
    partial.push(".partial");
    let partial = PathBuf::from(partial);
    std::fs::write(&partial, bytes).with_context(|| format!("write {}", partial.display()))?;
    std::fs::rename(&partial, path).with_context(|| format!("write {}", path.display()))
}

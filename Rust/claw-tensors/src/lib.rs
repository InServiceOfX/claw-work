//! Read-only access to model weights stored as GGUF or safetensors.
//!
//! The crate knows nothing about model architectures and nothing about CUDA.
//! It turns a path into a table of [`TensorInfo`] values and copies byte ranges
//! into memory owned by the caller, for example page-locked staging memory.
//!
//! Shapes are always written slowest axis first, so a linear map
//! `R^in -> R^out` has shape `[out, in]` in both formats. GGUF stores its axes in
//! the opposite order; the reader reverses them.

pub mod dequantize;
mod gguf;
mod safetensors;
mod storage;

use anyhow::{Context, Result, bail, ensure};
use std::{
    collections::BTreeMap,
    fs::File,
    io::Read,
    os::{fd::AsRawFd, unix::fs::FileExt},
    path::{Path, PathBuf},
};

pub use safetensors::write as write_safetensors;
pub use storage::StorageType;

/// Descriptor of one stored tensor.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TensorInfo {
    pub name: String,
    /// Slowest axis first; `[out, in]` for a linear map.
    pub shape: Vec<usize>,
    pub storage_type: StorageType,
    /// Index of the containing file in [`ModelFiles::paths`].
    pub file: usize,
    /// Absolute byte offset of the payload in that file.
    pub offset: u64,
    /// Payload length in bytes.
    pub bytes: usize,
}

impl TensorInfo {
    pub fn elements(&self) -> usize {
        self.shape.iter().product()
    }
}

/// One or more model files opened for reading.
#[derive(Debug)]
pub struct ModelFiles {
    paths: Vec<PathBuf>,
    files: Vec<File>,
    tensors: BTreeMap<String, TensorInfo>,
}

impl ModelFiles {
    /// Open a `.gguf` file, a `.safetensors` file, a safetensors index
    /// (`*.safetensors.index.json`) or a directory that contains exactly one
    /// index or one safetensors file.
    pub fn open(path: &Path) -> Result<Self> {
        let paths = resolve(path)?;
        let mut files = Vec::new();
        let mut tensors = BTreeMap::new();
        for (index, path) in paths.iter().enumerate() {
            let file = File::open(path).with_context(|| format!("open {}", path.display()))?;
            reject_lfs_pointer(&file, path)?;
            let found = if is_gguf(&file)? {
                gguf::read_header(&file)
            } else {
                safetensors::read_header(&file)
            }
            .with_context(|| format!("read header of {}", path.display()))?;
            for mut tensor in found {
                tensor.file = index;
                let name = tensor.name.clone();
                ensure!(
                    tensors.insert(name.clone(), tensor).is_none(),
                    "tensor {name} occurs in more than one file"
                );
            }
            files.push(file);
        }
        Ok(Self {
            paths,
            files,
            tensors,
        })
    }

    pub fn paths(&self) -> &[PathBuf] {
        &self.paths
    }

    pub fn tensors(&self) -> impl Iterator<Item = &TensorInfo> {
        self.tensors.values()
    }

    pub fn contains(&self, name: &str) -> bool {
        self.tensors.contains_key(name)
    }

    pub fn tensor(&self, name: &str) -> Result<&TensorInfo> {
        self.tensors.get(name).with_context(|| {
            format!(
                "tensor {name} is missing from {}",
                self.paths
                    .first()
                    .map(|p| p.display().to_string())
                    .unwrap_or_default()
            )
        })
    }

    /// Descriptor of a tensor whose shape must equal `shape`.
    pub fn tensor_with_shape(&self, name: &str, shape: &[usize]) -> Result<&TensorInfo> {
        let tensor = self.tensor(name)?;
        ensure!(
            tensor.shape == shape,
            "tensor {name} has shape {:?}, expected {shape:?}",
            tensor.shape
        );
        Ok(tensor)
    }

    /// Copy the raw payload of `tensor` into `destination`, whose length must be
    /// `tensor.bytes`.
    pub fn read_into(&self, tensor: &TensorInfo, destination: &mut [u8]) -> Result<()> {
        ensure!(
            destination.len() == tensor.bytes,
            "{}: destination holds {} bytes, payload has {}",
            tensor.name,
            destination.len(),
            tensor.bytes
        );
        self.files[tensor.file]
            .read_exact_at(destination, tensor.offset)
            .with_context(|| format!("read tensor {}", tensor.name))
    }

    /// Copy `destination.len()` bytes of the payload, starting at byte `start`.
    pub fn read_range(
        &self,
        tensor: &TensorInfo,
        start: usize,
        destination: &mut [u8],
    ) -> Result<()> {
        ensure!(
            start
                .checked_add(destination.len())
                .is_some_and(|end| end <= tensor.bytes),
            "{}: range exceeds the payload",
            tensor.name
        );
        self.files[tensor.file]
            .read_exact_at(destination, tensor.offset + start as u64)
            .with_context(|| format!("read tensor {}", tensor.name))
    }

    pub fn read(&self, tensor: &TensorInfo) -> Result<Vec<u8>> {
        let mut bytes = vec![0; tensor.bytes];
        self.read_into(tensor, &mut bytes)?;
        Ok(bytes)
    }

    /// Payload converted to FP32 by the sequential routines of [`dequantize`].
    pub fn read_f32(&self, name: &str) -> Result<Vec<f32>> {
        let tensor = self.tensor(name)?;
        dequantize::to_f32(tensor.storage_type, &self.read(tensor)?, tensor.elements())
    }

    /// Ask the kernel to start reading the payload into the page cache.
    pub fn will_need(&self, tensor: &TensorInfo) {
        self.advise(tensor, libc::POSIX_FADV_WILLNEED);
    }

    /// Tell the kernel that the cached pages of this payload can be dropped, so
    /// that a multi-gigabyte load does not push other programs out of memory.
    pub fn release_pages(&self, tensor: &TensorInfo) {
        self.advise(tensor, libc::POSIX_FADV_DONTNEED);
    }

    fn advise(&self, tensor: &TensorInfo, advice: libc::c_int) {
        // SAFETY: the descriptor is open for the lifetime of `self`; the call
        // only gives advice about a byte range and its status can be ignored.
        unsafe {
            libc::posix_fadvise(
                self.files[tensor.file].as_raw_fd(),
                tensor.offset as libc::off_t,
                tensor.bytes as libc::off_t,
                advice,
            );
        }
    }
}

fn resolve(path: &Path) -> Result<Vec<PathBuf>> {
    let is_index = |p: &Path| p.to_string_lossy().ends_with(".safetensors.index.json");
    if is_index(path) {
        return safetensors::shards_of_index(path);
    }
    if !path.is_dir() {
        return Ok(vec![path.to_path_buf()]);
    }
    let mut indices = Vec::new();
    let mut singles = Vec::new();
    for entry in std::fs::read_dir(path).with_context(|| format!("list {}", path.display()))? {
        let entry = entry?.path();
        if is_index(&entry) {
            indices.push(entry);
        } else if entry.extension().is_some_and(|e| e == "safetensors") {
            singles.push(entry);
        }
    }
    match (indices.as_slice(), singles.as_slice()) {
        ([index], _) => safetensors::shards_of_index(index),
        ([], [single]) => Ok(vec![single.clone()]),
        _ => bail!(
            "{} must contain one safetensors index or one safetensors file",
            path.display()
        ),
    }
}

fn is_gguf(file: &File) -> Result<bool> {
    let mut magic = [0u8; 4];
    Ok(file.read_exact_at(&mut magic, 0).is_ok() && &magic == b"GGUF")
}

/// A repository cloned without its large files holds small text pointers.
fn reject_lfs_pointer(file: &File, path: &Path) -> Result<()> {
    if file.metadata()?.len() > 1024 {
        return Ok(());
    }
    let mut text = String::new();
    if File::open(path)?.read_to_string(&mut text).is_ok()
        && text.starts_with("version https://git-lfs.github.com/spec/")
    {
        let size = text
            .lines()
            .find_map(|l| l.strip_prefix("size "))
            .unwrap_or("unknown");
        bail!(
            "{} is a Git LFS pointer; its {size}-byte content has not been fetched",
            path.display()
        );
    }
    Ok(())
}

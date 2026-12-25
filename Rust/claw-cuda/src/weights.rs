//! Weight matrices in any storage type, low-rank adapters, and blocks of weights
//! that live on the GPU or are streamed to it from page-locked host memory.

use crate::{Bf16, Context, DeviceBuffer, Event, HostBuffer, Linear, StreamKind, View, ViewMut};
use anyhow::{Context as _, Result, ensure};
use claw_tensors::{ModelFiles, StorageType, TensorInfo};

/// Size of the page-locked buffer through which files are copied to the GPU.
const STAGING_BYTES: usize = 32 << 20;
/// Offsets of the tensors inside a block are multiples of this.
const ALIGNMENT: usize = 256;

/// Copies file payloads to device memory in pieces, so that no more than
/// `STAGING_BYTES` of host memory is used whatever the size of the tensor.
pub struct Uploader {
    gpu: Context,
    staging: HostBuffer,
    /// Leave the file in the page cache of the operating system.
    keep_cached: bool,
}

impl Uploader {
    pub fn new(gpu: &Context, keep_cached: bool) -> Result<Self> {
        Ok(Self {
            gpu: gpu.clone(),
            staging: gpu.allocate_host(STAGING_BYTES)?,
            keep_cached,
        })
    }

    pub fn copy(
        &mut self,
        files: &ModelFiles,
        tensor: &TensorInfo,
        destination: &mut DeviceBuffer<u8>,
        offset: usize,
    ) -> Result<()> {
        for start in (0..tensor.bytes).step_by(STAGING_BYTES) {
            let length = STAGING_BYTES.min(tensor.bytes - start);
            files.read_range(tensor, start, &mut self.staging[..length])?;
            let at = offset + start;
            self.gpu.enqueue_copy(
                StreamKind::Compute,
                &self.staging,
                0..length,
                destination.slice_mut(at..at + length),
            )?;
            self.gpu.synchronize()?;
        }
        if !self.keep_cached {
            files.release_pages(tensor);
        }
        Ok(())
    }

    /// The whole tensor converted to FP32 on the GPU.
    pub fn load_f32(&mut self, files: &ModelFiles, name: &str) -> Result<DeviceBuffer<f32>> {
        let (tensor, raw) = self.load_raw(files, name)?;
        let mut values = self.gpu.allocate(tensor.elements())?;
        self.gpu
            .dequantize(tensor.storage_type, raw.view(), values.view_mut())?;
        Ok(values)
    }

    /// The whole tensor converted to BF16 on the GPU.
    pub fn load_bf16(&mut self, files: &ModelFiles, name: &str) -> Result<DeviceBuffer<Bf16>> {
        let (tensor, raw) = self.load_raw(files, name)?;
        let mut values = self.gpu.allocate(tensor.elements())?;
        self.gpu
            .dequantize(tensor.storage_type, raw.view(), values.view_mut())?;
        Ok(values)
    }

    fn load_raw(
        &mut self,
        files: &ModelFiles,
        name: &str,
    ) -> Result<(TensorInfo, DeviceBuffer<u8>)> {
        let tensor = files.tensor(name)?.clone();
        let mut raw = self.gpu.allocate(tensor.bytes)?;
        self.copy(files, &tensor, &mut raw, 0)?;
        Ok((tensor, raw))
    }
}

/// A linear map R^input_width -> R^output_width in its storage type.
#[derive(Clone, Copy)]
pub struct StoredMatrix<'a> {
    pub storage: StorageType,
    pub bytes: View<'a, u8>,
    pub input_width: usize,
    pub output_width: usize,
}

/// The map x -> strength * up (down x) of rank `rank`, added to a stored matrix.
pub struct LowRank {
    pub rank: usize,
    pub strength: f32,
    /// `[rank, input_width]`
    pub down: DeviceBuffer<Bf16>,
    /// `[output_width, rank]`
    pub up: DeviceBuffer<Bf16>,
}

/// Device memory for products with stored matrices.
pub struct ProductScratch {
    weight: Option<DeviceBuffer<Bf16>>,
    low_rank: Option<(DeviceBuffer<f32>, DeviceBuffer<Bf16>)>,
}

impl ProductScratch {
    /// `weight_elements`: size of the largest quantized matrix, 0 if all are BF16.
    /// `low_rank_elements`: largest rows * rank, 0 without adapters.
    pub fn new(gpu: &Context, weight_elements: usize, low_rank_elements: usize) -> Result<Self> {
        Ok(Self {
            weight: (weight_elements > 0)
                .then(|| gpu.allocate(weight_elements))
                .transpose()?,
            low_rank: if low_rank_elements > 0 {
                Some((
                    gpu.allocate(low_rank_elements)?,
                    gpu.allocate(low_rank_elements)?,
                ))
            } else {
                None
            },
        })
    }

    pub fn bytes(weight_elements: usize, low_rank_elements: usize) -> usize {
        2 * weight_elements + 6 * low_rank_elements
    }
}

impl Context {
    /// y = W x + sum over the adapter, for `rows` vectors. A quantized W is first
    /// expanded to BF16 in the scratch memory.
    pub fn multiply(
        &self,
        matrix: StoredMatrix<'_>,
        adapter: Option<&LowRank>,
        rows: usize,
        x: View<'_, Bf16>,
        mut y: DeviceSlice<'_, f32>,
        scratch: &mut ProductScratch,
    ) -> Result<()> {
        let shape = Linear {
            rows,
            input_width: matrix.input_width,
            output_width: matrix.output_width,
        };
        if matrix.storage == StorageType::Bf16 {
            self.linear(shape, matrix.bytes.as_bf16(), x, 1., 0., y.view_mut())?;
        } else {
            let elements = matrix.input_width * matrix.output_width;
            let expanded = scratch
                .weight
                .as_mut()
                .context("no scratch memory for a quantized matrix")?;
            ensure!(expanded.len() >= elements, "weight scratch is too small");
            self.dequantize(
                matrix.storage,
                matrix.bytes,
                expanded.slice_mut(0..elements),
            )?;
            self.linear(shape, expanded.slice(0..elements), x, 1., 0., y.view_mut())?;
        }
        if let Some(adapter) = adapter {
            let n = rows * adapter.rank;
            let (wide, narrow) = scratch
                .low_rank
                .as_mut()
                .context("no scratch memory for an adapter")?;
            ensure!(wide.len() >= n, "adapter scratch is too small");
            let down = Linear {
                rows,
                input_width: matrix.input_width,
                output_width: adapter.rank,
            };
            let up = Linear {
                rows,
                input_width: adapter.rank,
                output_width: matrix.output_width,
            };
            self.linear(down, adapter.down.view(), x, 1., 0., wide.slice_mut(0..n))?;
            self.apply(
                crate::Function::Identity,
                wide.slice(0..n),
                narrow.slice_mut(0..n),
            )?;
            self.linear(
                up,
                adapter.up.view(),
                narrow.slice(0..n),
                adapter.strength,
                1.,
                y.view_mut(),
            )?;
        }
        Ok(())
    }
}

/// A mutable part of a device buffer that can be borrowed repeatedly.
pub struct DeviceSlice<'a, T: crate::Element> {
    buffer: &'a mut DeviceBuffer<T>,
    start: usize,
    length: usize,
}

impl<'a, T: crate::Element> DeviceSlice<'a, T> {
    pub fn new(buffer: &'a mut DeviceBuffer<T>, start: usize, length: usize) -> Self {
        assert!(start + length <= buffer.len());
        Self {
            buffer,
            start,
            length,
        }
    }

    pub fn view_mut(&mut self) -> ViewMut<'_, T> {
        self.buffer.slice_mut(self.start..self.start + self.length)
    }
}

/// Position of one tensor inside the contiguous bytes of its block.
#[derive(Debug, Clone)]
struct Part {
    tensor: TensorInfo,
    offset: usize,
}

enum Residence {
    Device(DeviceBuffer<u8>),
    /// Page-locked copy, transferred to a slot before each use.
    Host(HostBuffer),
}

struct Block {
    parts: Vec<Part>,
    bytes: usize,
    residence: Residence,
}

/// Two device slots that receive the streamed blocks alternately.
struct Stream {
    /// Streamed blocks in the order of evaluation.
    order: Vec<usize>,
    slots: [DeviceBuffer<u8>; 2],
    /// The slot holds the block that was last sent to it.
    filled: [Event; 2],
    /// The kernels that read the slot have finished.
    released: [Event; 2],
    /// Number of transfers enqueued and of blocks evaluated so far. Transfer
    /// number t carries block order[t mod len] to slot t mod 2.
    sent: usize,
    used: usize,
}

/// Weights of a sequence of blocks that are evaluated cyclically in order.
///
/// A resident block stays in device memory. A streamed block is copied from
/// page-locked host memory on the transfer stream while earlier blocks are being
/// evaluated on the compute stream; events order the copy after the last use of
/// its slot and the evaluation after the copy.
pub struct BlockStore {
    gpu: Context,
    blocks: Vec<Block>,
    stream: Option<Stream>,
}

/// Bytes of a block with the given tensors.
fn layout(files: &ModelFiles, names: &[String]) -> Result<(Vec<Part>, usize)> {
    let mut bytes = 0;
    let mut parts = Vec::with_capacity(names.len());
    for name in names {
        let tensor = files.tensor(name)?.clone();
        let offset = bytes;
        bytes += tensor.bytes.next_multiple_of(ALIGNMENT);
        parts.push(Part { tensor, offset });
    }
    Ok((parts, bytes))
}

/// Indices of the blocks to stream when `streamed` of `count` cannot be
/// resident, spread evenly so that every transfer overlaps with the evaluation of
/// resident blocks.
pub fn streamed_blocks(count: usize, streamed: usize) -> Vec<usize> {
    (0..streamed.min(count))
        .map(|i| (2 * i + 1) * count / (2 * streamed.min(count)))
        .collect()
}

impl BlockStore {
    /// Sizes in bytes of the blocks whose tensors are listed in `names`.
    pub fn block_sizes(files: &ModelFiles, names: &[Vec<String>]) -> Result<Vec<usize>> {
        names.iter().map(|n| Ok(layout(files, n)?.1)).collect()
    }

    /// Load all blocks; those listed in `streamed` go to page-locked host memory.
    /// `progress` receives (blocks loaded, number of blocks).
    pub fn load(
        gpu: &Context,
        files: &ModelFiles,
        names: &[Vec<String>],
        streamed: &[usize],
        keep_cached: bool,
        mut progress: impl FnMut(usize, usize),
    ) -> Result<Self> {
        ensure!(
            streamed.windows(2).all(|w| w[0] < w[1])
                && streamed.last().is_none_or(|l| *l < names.len()),
            "streamed blocks must be increasing indices"
        );
        let mut uploader = Uploader::new(gpu, keep_cached)?;
        let layouts = names
            .iter()
            .map(|n| layout(files, n))
            .collect::<Result<Vec<_>>>()?;
        // Read in file order: on a hard disk, seeks would dominate otherwise.
        let mut order: Vec<usize> = (0..names.len()).collect();
        order.sort_by_key(|i| {
            layouts[*i]
                .0
                .first()
                .map(|p| (p.tensor.file, p.tensor.offset))
        });
        let mut blocks: Vec<Option<Block>> = (0..names.len()).map(|_| None).collect();
        for (done, index) in order.into_iter().enumerate() {
            let (parts, bytes) = layouts[index].clone();
            let residence = if streamed.contains(&index) {
                let mut host = gpu.allocate_host(bytes)?;
                for part in &parts {
                    let range = part.offset..part.offset + part.tensor.bytes;
                    files.read_into(&part.tensor, &mut host[range])?;
                    if !keep_cached {
                        files.release_pages(&part.tensor);
                    }
                }
                Residence::Host(host)
            } else {
                let mut device = gpu.allocate(bytes)?;
                for part in &parts {
                    uploader.copy(files, &part.tensor, &mut device, part.offset)?;
                }
                Residence::Device(device)
            };
            blocks[index] = Some(Block {
                parts,
                bytes,
                residence,
            });
            progress(done + 1, names.len());
        }
        let blocks: Vec<Block> = blocks.into_iter().flatten().collect();
        let stream = if streamed.is_empty() {
            None
        } else {
            let largest = streamed.iter().map(|i| blocks[*i].bytes).max().unwrap();
            Some(Stream {
                order: streamed.to_vec(),
                slots: [gpu.allocate(largest)?, gpu.allocate(largest)?],
                filled: [gpu.create_event()?, gpu.create_event()?],
                released: [gpu.create_event()?, gpu.create_event()?],
                sent: 0,
                used: 0,
            })
        };
        let mut store = Self {
            gpu: gpu.clone(),
            blocks,
            stream,
        };
        store.send_next()?;
        store.send_next()?;
        Ok(store)
    }

    pub fn len(&self) -> usize {
        self.blocks.len()
    }

    pub fn is_empty(&self) -> bool {
        self.blocks.is_empty()
    }

    /// Enqueue the next transfer into the slot that becomes free first.
    fn send_next(&mut self) -> Result<()> {
        let Some(stream) = &mut self.stream else {
            return Ok(());
        };
        let slot = stream.sent % 2;
        let block = &self.blocks[stream.order[stream.sent % stream.order.len()]];
        let Residence::Host(host) = &block.residence else {
            unreachable!("streamed blocks are in host memory");
        };
        stream.released[slot].wait(StreamKind::Transfer)?;
        self.gpu.enqueue_copy(
            StreamKind::Transfer,
            host,
            0..block.bytes,
            stream.slots[slot].slice_mut(0..block.bytes),
        )?;
        stream.filled[slot].record(StreamKind::Transfer)?;
        stream.sent += 1;
        Ok(())
    }

    /// Weights of block `index`. Kernels enqueued afterwards on the compute
    /// stream find them in place. Call [`Self::finish`] after the last of them.
    pub fn begin(&self, index: usize) -> Result<BlockWeights<'_>> {
        let block = &self.blocks[index];
        let bytes = match &block.residence {
            Residence::Device(buffer) => buffer.view(),
            Residence::Host(_) => {
                let stream = self.stream.as_ref().unwrap();
                ensure!(
                    stream.order[stream.used % stream.order.len()] == index,
                    "streamed blocks must be evaluated in cyclic order"
                );
                let slot = stream.used % 2;
                stream.filled[slot].wait(StreamKind::Compute)?;
                stream.slots[slot].slice(0..block.bytes)
            }
        };
        Ok(BlockWeights {
            parts: &block.parts,
            bytes,
        })
    }

    /// Declare that all kernels reading block `index` have been enqueued.
    pub fn finish(&mut self, index: usize) -> Result<()> {
        if let Residence::Host(_) = self.blocks[index].residence {
            let stream = self.stream.as_mut().unwrap();
            stream.released[stream.used % 2].record(StreamKind::Compute)?;
            stream.used += 1;
            self.send_next()?;
        }
        Ok(())
    }
}

/// Tensors of one block, addressed by their position in the list of names.
#[derive(Clone, Copy)]
pub struct BlockWeights<'a> {
    parts: &'a [Part],
    bytes: View<'a, u8>,
}

impl<'a> BlockWeights<'a> {
    fn part(&self, index: usize) -> (&'a TensorInfo, View<'a, u8>) {
        let part = &self.parts[index];
        (
            &part.tensor,
            self.bytes
                .slice(part.offset..part.offset + part.tensor.bytes),
        )
    }

    pub fn matrix(&self, index: usize) -> Result<StoredMatrix<'a>> {
        let (tensor, bytes) = self.part(index);
        ensure!(
            tensor.shape.len() == 2,
            "tensor {} is not a matrix",
            tensor.name
        );
        Ok(StoredMatrix {
            storage: tensor.storage_type,
            bytes,
            input_width: tensor.shape[1],
            output_width: tensor.shape[0],
        })
    }

    /// Storage type, bytes and length of a tensor of rank one.
    pub fn vector(&self, index: usize) -> Result<(StorageType, View<'a, u8>, usize)> {
        let (tensor, bytes) = self.part(index);
        ensure!(
            tensor.shape.len() == 1,
            "tensor {} is not a vector",
            tensor.name
        );
        Ok((tensor.storage_type, bytes, tensor.shape[0]))
    }

    pub fn vector_f32(&self, index: usize) -> Result<View<'a, f32>> {
        let (tensor, bytes) = self.part(index);
        ensure!(
            tensor.storage_type == StorageType::F32,
            "tensor {} is not stored as F32",
            tensor.name
        );
        Ok(bytes.as_f32())
    }
}

/// Device memory for one block whose contents are replaced from disk, for
/// networks that are traversed once.
pub struct ReusableBlock {
    gpu: Context,
    parts: Vec<Part>,
    buffer: Option<DeviceBuffer<u8>>,
}

impl ReusableBlock {
    pub fn new(gpu: &Context) -> Self {
        Self {
            gpu: gpu.clone(),
            parts: Vec::new(),
            buffer: None,
        }
    }

    /// Replace the contents by the named tensors. Kernels that read the previous
    /// contents have finished when this returns.
    pub fn load(
        &mut self,
        files: &ModelFiles,
        uploader: &mut Uploader,
        names: &[String],
    ) -> Result<BlockWeights<'_>> {
        let (parts, bytes) = layout(files, names)?;
        self.gpu.synchronize()?;
        if self.buffer.as_ref().is_none_or(|b| b.len() < bytes) {
            self.buffer = None;
            self.buffer = Some(self.gpu.allocate(bytes)?);
        }
        let buffer = self.buffer.as_mut().unwrap();
        for part in &parts {
            uploader.copy(files, &part.tensor, buffer, part.offset)?;
        }
        self.parts = parts;
        Ok(BlockWeights {
            parts: &self.parts,
            bytes: buffer.slice(0..bytes),
        })
    }
}

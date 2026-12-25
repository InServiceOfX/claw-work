//! How many transformer blocks stay on the GPU.

use crate::transformer::{Adapter, Capacity, Prefix, Transformer, TransformerShape, block_tensors};
use anyhow::{Result, ensure};
use claw_cuda::{BlockStore, streamed_blocks};
use claw_tensors::ModelFiles;

/// Device memory outside the control of this program: buffers of cuBLAS, kernel
/// code and fragmentation.
pub const RESERVE_BYTES: usize = 300 << 20;

/// Memory needed for the denoising phase and the placement of the blocks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MemoryPlan {
    pub blocks: usize,
    /// Indices of blocks kept in page-locked host memory.
    pub streamed: Vec<usize>,
    /// Device bytes of blocks and streaming slots.
    pub weight_bytes: usize,
    /// Device bytes of everything else that the program allocates.
    pub working_bytes: usize,
    pub reserve_bytes: usize,
    /// Page-locked host bytes.
    pub host_bytes: usize,
}

impl MemoryPlan {
    pub fn device_bytes(&self) -> usize {
        self.weight_bytes + self.working_bytes + self.reserve_bytes
    }

    /// Keep as many blocks on the GPU as `device_budget` allows and stream the
    /// others, if they fit in `host_budget`. `prefix_tokens` lists the lengths of
    /// all prompts that are held at the same time.
    pub fn new(
        files: &ModelFiles,
        adapter: Option<&ModelFiles>,
        capacity: Capacity,
        prefix_tokens: &[usize],
        device_budget: usize,
        host_budget: usize,
    ) -> Result<Self> {
        let shape = TransformerShape::of(files)?;
        let names: Vec<Vec<String>> = (0..shape.blocks).map(block_tensors).collect();
        let sizes = BlockStore::block_sizes(files, &names)?;
        let (rank, adapter_bytes) = adapter.map_or(Ok((0, 0)), Adapter::size)?;
        // Prompts before projection, latent array and velocities are small; they
        // are covered by one residual stream.
        let working_bytes = capacity.bytes(&shape, rank)?
            + adapter_bytes
            + Transformer::fixed_bytes(&shape, capacity.image_tokens)
            + prefix_tokens
                .iter()
                .map(|n| Prefix::bytes(&shape, *n) + 4 * n * shape.width)
                .sum::<usize>()
            + 16 * capacity.image_tokens * shape.channels;
        let mib = |bytes: usize| bytes.div_ceil(1 << 20);
        for count in 0..=shape.blocks {
            let streamed = streamed_blocks(shape.blocks, count);
            let host_bytes = streamed.iter().map(|i| sizes[*i]).sum::<usize>();
            let largest = streamed.iter().map(|i| sizes[*i]).max().unwrap_or(0);
            let resident: usize = sizes.iter().sum::<usize>() - host_bytes;
            let plan = Self {
                blocks: shape.blocks,
                weight_bytes: resident + 2 * largest,
                working_bytes,
                reserve_bytes: RESERVE_BYTES,
                host_bytes,
                streamed,
            };
            if plan.device_bytes() <= device_budget {
                ensure!(
                    host_bytes <= host_budget,
                    "{count} of {} blocks do not fit in {} MiB of GPU memory and need {} MiB \
                     of page-locked host memory; the host budget is {} MiB. Free host \
                     memory, or use a smaller weight file or a smaller image",
                    shape.blocks,
                    mib(device_budget),
                    mib(host_bytes),
                    mib(host_budget)
                );
                return Ok(plan);
            }
        }
        anyhow::bail!(
            "working memory of {} MiB plus two block slots do not fit in {} MiB of GPU memory; \
             reduce the image size or mlp_strip",
            mib(working_bytes + RESERVE_BYTES),
            mib(device_budget)
        )
    }
}

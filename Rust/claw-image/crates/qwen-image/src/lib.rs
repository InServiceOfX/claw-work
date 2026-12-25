//! Qwen-Image 2.1 text-to-image inference.
//!
//! The model has three networks, evaluated one after the other:
//!
//! 1. [`text_encoder`]: 36 causal decoder layers of Qwen3-VL-8B turn a prompt of
//!    n tokens into an n x 4096 array.
//! 2. [`transformer`]: 32 blocks predict the velocity of the denoising flow for the
//!    latent array of the image.
//! 3. [`decoder`]: a convolutional network turns the final latent array into
//!    pixels, 16 on each side per latent cell.
//!
//! All GPU computation goes through `claw-cuda`. The upstream reference and the
//! deliberate differences from it are recorded in `docs/MODEL_PORT.md`.

pub mod decoder;
pub mod pipeline;
pub mod plan;
pub mod prompt;
pub mod rotary;
pub mod schedule;
pub mod text_encoder;
pub mod transformer;

use anyhow::Result;
use claw_cuda::{Attention, Bf16, Context, DeviceBuffer};

/// Which kernel evaluates attention with BF16 inputs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AttentionKernel {
    /// Scores stay in shared memory.
    #[default]
    Fused,
    /// Scores of this many queries at a time are written to device memory.
    Materialized { query_strip: usize },
}

impl AttentionKernel {
    fn workspace_bytes(self, shape: claw_cuda::AttentionShape) -> Result<usize> {
        match self {
            Self::Fused => Ok(0),
            Self::Materialized { query_strip } => {
                shape.workspace_bytes::<Bf16>(query_strip.min(shape.queries))
            }
        }
    }

    fn run(
        self,
        gpu: &Context,
        problem: &Attention<'_, Bf16>,
        workspace: &mut Option<DeviceBuffer<u8>>,
        output: claw_cuda::ViewMut<'_, f32>,
    ) -> Result<()> {
        match self {
            Self::Fused => gpu.attention_fused(problem, output),
            Self::Materialized { query_strip } => gpu.attention_materialized(
                problem,
                query_strip.min(problem.shape.queries),
                workspace
                    .as_mut()
                    .expect("materialized attention has a workspace")
                    .view_mut(),
                output,
            ),
        }
    }
}

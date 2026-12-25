//! Safe Rust access to the common CUDA C++ modules in `native/`.
//!
//! All GPU computation is in CUDA C++ (`native/Source`). This crate owns device
//! memory, checks array lengths before each call, and holds the sequential
//! routines in [`reference`] against which the kernels are tested.
//!
//! Kernels are enqueued on one compute stream in call order. A call returns
//! before the kernel has run; [`Context::synchronize`] and
//! [`Context::copy_to_host`] wait.

mod context;
mod ffi;
mod operations;
pub mod reference;
mod weights;

pub use context::{
    Context, DeviceBuffer, DeviceDescription, Element, Event, HostBuffer, StreamKind, View,
    ViewMut, devices,
};
pub use operations::{
    Attention, AttentionShape, Convolution, Function, Linear, RotaryLayout, Rows,
};
pub use weights::{
    BlockStore, BlockWeights, DeviceSlice, LowRank, ProductScratch, ReusableBlock, StoredMatrix,
    Uploader, streamed_blocks,
};

/// A bfloat16 bit pattern.
#[repr(transparent)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Bf16(pub u16);

impl Bf16 {
    pub fn from_f32(value: f32) -> Self {
        Self(claw_tensors::dequantize::f32_to_bf16(value))
    }

    pub fn to_f32(self) -> f32 {
        claw_tensors::dequantize::bf16_to_f32(self.0)
    }
}

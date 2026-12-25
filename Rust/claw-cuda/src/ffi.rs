//! Declarations of `native/Include/claw_cuda.h`.

use std::ffi::{c_char, c_int, c_long, c_void};

#[repr(C)]
pub struct RawContext {
    _private: [u8; 0],
}

#[repr(C)]
pub struct RawEvent {
    _private: [u8; 0],
}

unsafe extern "C" {
    pub fn claw_last_error() -> *const c_char;
    pub fn claw_device_count(count: *mut c_int) -> c_int;
    pub fn claw_device_describe(
        device: c_int,
        name: *mut c_char,
        name_capacity: usize,
        total_bytes: *mut usize,
        compute_capability: *mut c_int,
    ) -> c_int;
    pub fn claw_context_create(device: c_int, context: *mut *mut RawContext) -> c_int;
    pub fn claw_context_destroy(context: *mut RawContext);
    pub fn claw_memory_information(
        context: *mut RawContext,
        free_bytes: *mut usize,
        total_bytes: *mut usize,
    ) -> c_int;
    pub fn claw_temperature(context: *mut RawContext, celsius: *mut c_int) -> c_int;
    pub fn claw_device_allocate(
        context: *mut RawContext,
        bytes: usize,
        pointer: *mut *mut c_void,
    ) -> c_int;
    pub fn claw_device_free(context: *mut RawContext, pointer: *mut c_void) -> c_int;
    pub fn claw_host_allocate(
        context: *mut RawContext,
        bytes: usize,
        pointer: *mut *mut c_void,
    ) -> c_int;
    pub fn claw_host_free(context: *mut RawContext, pointer: *mut c_void) -> c_int;
    pub fn claw_copy_to_device(
        context: *mut RawContext,
        stream: c_int,
        destination: *mut c_void,
        source: *const c_void,
        bytes: usize,
    ) -> c_int;
    pub fn claw_copy_to_host(
        context: *mut RawContext,
        destination: *mut c_void,
        source: *const c_void,
        bytes: usize,
    ) -> c_int;
    pub fn claw_copy_on_device(
        context: *mut RawContext,
        destination: *mut c_void,
        source: *const c_void,
        bytes: usize,
    ) -> c_int;
    pub fn claw_synchronize(context: *mut RawContext, stream: c_int) -> c_int;
    pub fn claw_event_create(context: *mut RawContext, event: *mut *mut RawEvent) -> c_int;
    pub fn claw_event_destroy(event: *mut RawEvent);
    pub fn claw_event_record(
        context: *mut RawContext,
        stream: c_int,
        event: *mut RawEvent,
    ) -> c_int;
    pub fn claw_event_wait(context: *mut RawContext, stream: c_int, event: *mut RawEvent) -> c_int;
    pub fn claw_event_synchronize(context: *mut RawContext, event: *mut RawEvent) -> c_int;

    pub fn claw_dequantize(
        context: *mut RawContext,
        storage: c_int,
        source: *const c_void,
        element: c_int,
        destination: *mut c_void,
        elements: usize,
    ) -> c_int;
    pub fn claw_linear(
        context: *mut RawContext,
        element: c_int,
        rows: usize,
        input_width: usize,
        output_width: usize,
        weight: *const c_void,
        x: *const c_void,
        alpha: f32,
        beta: f32,
        y: *mut f32,
    ) -> c_int;
    pub fn claw_rms_normalize(
        context: *mut RawContext,
        rows: usize,
        width: usize,
        x: *const f32,
        scale: *const f32,
        scale_offset: f32,
        epsilon: f32,
        element: c_int,
        y: *mut c_void,
    ) -> c_int;
    pub fn claw_layer_normalize(
        context: *mut RawContext,
        rows: usize,
        width: usize,
        x: *const f32,
        scale: *const f32,
        epsilon: f32,
        element: c_int,
        y: *mut c_void,
    ) -> c_int;
    pub fn claw_rotate(
        context: *mut RawContext,
        rows: usize,
        heads: usize,
        head_width: usize,
        layout: c_int,
        x: *const f32,
        cosine: *const f32,
        sine: *const f32,
        element: c_int,
        y: *mut c_void,
    ) -> c_int;
    pub fn claw_attention_workspace(
        element: c_int,
        heads: usize,
        query_strip: usize,
        keys: usize,
        bytes: *mut usize,
    ) -> c_int;
    pub fn claw_attention_materialized(
        context: *mut RawContext,
        element: c_int,
        queries: usize,
        keys: usize,
        heads: usize,
        key_heads: usize,
        head_width: usize,
        causal_offset: c_long,
        query: *const c_void,
        key: *const c_void,
        value: *const c_void,
        output: *mut f32,
        query_strip: usize,
        workspace: *mut c_void,
        workspace_bytes: usize,
    ) -> c_int;
    pub fn claw_attention_fused(
        context: *mut RawContext,
        queries: usize,
        keys: usize,
        heads: usize,
        key_heads: usize,
        head_width: usize,
        causal_offset: c_long,
        query: *const u16,
        key: *const u16,
        value: *const u16,
        output: *mut f32,
    ) -> c_int;
    pub fn claw_apply(
        context: *mut RawContext,
        function: c_int,
        elements: usize,
        x: *const f32,
        element: c_int,
        y: *mut c_void,
    ) -> c_int;
    pub fn claw_gated_silu(
        context: *mut RawContext,
        elements: usize,
        gate: *const f32,
        x: *const f32,
        element: c_int,
        y: *mut c_void,
    ) -> c_int;
    pub fn claw_scaled_add(
        context: *mut RawContext,
        rows: usize,
        width: usize,
        scale: *const f32,
        x: *const f32,
        y: *mut f32,
    ) -> c_int;
    pub fn claw_affine(
        context: *mut RawContext,
        rows: usize,
        width: usize,
        scale: *const f32,
        shift: *const f32,
        x: *const f32,
        y: *mut f32,
    ) -> c_int;
    pub fn claw_convolve(
        context: *mut RawContext,
        height: usize,
        width: usize,
        input_channels: usize,
        output_channels: usize,
        kernel: usize,
        upsample: usize,
        weight: *const f32,
        bias: *const f32,
        x: *const f32,
        y: *mut f32,
        workspace: *mut f32,
        workspace_elements: usize,
    ) -> c_int;
    pub fn claw_duplicate_upsample_add(
        context: *mut RawContext,
        height: usize,
        width: usize,
        input_channels: usize,
        output_channels: usize,
        time_factor: usize,
        x: *const f32,
        y: *mut f32,
    ) -> c_int;
    pub fn claw_philox_bits(
        context: *mut RawContext,
        seed: u64,
        sequence: u64,
        blocks: usize,
        output: *mut u32,
    ) -> c_int;
    pub fn claw_philox_normal(
        context: *mut RawContext,
        seed: u64,
        sequence: u64,
        elements: usize,
        output: *mut f32,
    ) -> c_int;
    pub fn claw_euler_step(
        context: *mut RawContext,
        elements: usize,
        step: f32,
        guidance: f32,
        with_prompt: *const f32,
        without_prompt: *const f32,
        x: *mut f32,
    ) -> c_int;
}

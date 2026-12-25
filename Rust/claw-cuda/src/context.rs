use crate::{Bf16, ffi};
use anyhow::{Result, bail, ensure};
use std::{
    cell::Cell,
    ffi::{CStr, c_char, c_int, c_void},
    marker::PhantomData,
    ops::{Deref, DerefMut, Range},
    rc::Rc,
    time::Duration,
};

pub(crate) fn check(status: c_int) -> Result<()> {
    if status == 0 {
        return Ok(());
    }
    // SAFETY: the library returns a NUL-terminated string owned by this thread.
    let message = unsafe { CStr::from_ptr(ffi::claw_last_error()) };
    bail!("{}", message.to_string_lossy())
}

#[derive(Debug, Clone)]
pub struct DeviceDescription {
    pub index: i32,
    pub name: String,
    pub total_bytes: usize,
    /// Ten times the major plus the minor number, for example 86.
    pub compute_capability: i32,
}

/// CUDA devices in the order in which CUDA numbers them.
pub fn devices() -> Result<Vec<DeviceDescription>> {
    let mut count = 0;
    // SAFETY: `count` is a valid output pointer.
    check(unsafe { ffi::claw_device_count(&mut count) })?;
    (0..count)
        .map(|index| {
            let mut name = [0 as c_char; 256];
            let (mut total_bytes, mut compute_capability) = (0, 0);
            // SAFETY: all output pointers are valid and the capacity is given.
            check(unsafe {
                ffi::claw_device_describe(
                    index,
                    name.as_mut_ptr(),
                    name.len(),
                    &mut total_bytes,
                    &mut compute_capability,
                )
            })?;
            // SAFETY: the library terminates the name within the capacity.
            let name = unsafe { CStr::from_ptr(name.as_ptr()) };
            Ok(DeviceDescription {
                index,
                name: name.to_string_lossy().into_owned(),
                total_bytes,
                compute_capability,
            })
        })
        .collect()
}

fn cool_down(
    limit: i32,
    mut temperature: impl FnMut() -> Result<i32>,
    mut sleep: impl FnMut(Duration),
) -> Result<Duration> {
    const PAUSE: Duration = Duration::from_millis(500);
    let mut waited = Duration::ZERO;
    if temperature()? >= limit {
        while temperature()? > limit - 4 {
            ensure!(
                waited < Duration::from_secs(600),
                "the GPU is still above {} degrees Celsius after ten minutes without work",
                limit - 4
            );
            sleep(PAUSE);
            waited += PAUSE;
        }
    }
    Ok(waited)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StreamKind {
    /// Kernels and copies that belong to them.
    Compute = 0,
    /// Copies of weights that run beside the kernels.
    Transfer = 1,
}

struct Owner {
    raw: *mut ffi::RawContext,
    allocated: Cell<usize>,
    peak: Cell<usize>,
}

impl Drop for Owner {
    fn drop(&mut self) {
        // SAFETY: created by claw_context_create and destroyed once.
        unsafe { ffi::claw_context_destroy(self.raw) }
    }
}

/// One GPU with its streams. Clones refer to the same context.
#[derive(Clone)]
pub struct Context {
    owner: Rc<Owner>,
}

impl Context {
    pub fn new(device: i32) -> Result<Self> {
        let mut raw = std::ptr::null_mut();
        // SAFETY: `raw` is a valid output pointer.
        check(unsafe { ffi::claw_context_create(device, &mut raw) })?;
        Ok(Self {
            owner: Rc::new(Owner {
                raw,
                allocated: Cell::new(0),
                peak: Cell::new(0),
            }),
        })
    }

    pub(crate) fn raw(&self) -> *mut ffi::RawContext {
        self.owner.raw
    }

    /// (free, total) bytes of GPU memory, all processes counted.
    pub fn memory(&self) -> Result<(usize, usize)> {
        let (mut free, mut total) = (0, 0);
        // SAFETY: valid context and output pointers.
        check(unsafe { ffi::claw_memory_information(self.raw(), &mut free, &mut total) })?;
        Ok((free, total))
    }

    /// Temperature of the GPU in degrees Celsius.
    pub fn temperature(&self) -> Result<i32> {
        let mut celsius = 0;
        // SAFETY: valid context and output pointer.
        check(unsafe { ffi::claw_temperature(self.raw(), &mut celsius) })?;
        Ok(celsius)
    }

    /// If the GPU is at `limit` degrees Celsius or above, wait until it has cooled by
    /// 4 degrees. Returns the time spent waiting. Call it when the GPU is idle.
    pub fn cool_down(&self, limit: i32) -> Result<Duration> {
        cool_down(limit, || self.temperature(), std::thread::sleep)
    }

    /// Bytes now allocated through this context.
    pub fn allocated_bytes(&self) -> usize {
        self.owner.allocated.get()
    }

    /// Largest value of [`Self::allocated_bytes`] since the last reset.
    pub fn peak_bytes(&self) -> usize {
        self.owner.peak.get()
    }

    pub fn reset_peak(&self) {
        self.owner.peak.set(self.owner.allocated.get());
    }

    pub fn synchronize(&self) -> Result<()> {
        for stream in [StreamKind::Transfer, StreamKind::Compute] {
            // SAFETY: valid context.
            check(unsafe { ffi::claw_synchronize(self.raw(), stream as c_int) })?;
        }
        Ok(())
    }

    /// Uninitialized device memory for `length` values.
    pub fn allocate<T: Element>(&self, length: usize) -> Result<DeviceBuffer<T>> {
        let bytes = length
            .checked_mul(size_of::<T>())
            .ok_or_else(|| anyhow::anyhow!("allocation size overflow"))?;
        let mut pointer = std::ptr::null_mut();
        // SAFETY: valid context and output pointer.
        check(unsafe { ffi::claw_device_allocate(self.raw(), bytes, &mut pointer) })?;
        let allocated = self.owner.allocated.get() + bytes;
        self.owner.allocated.set(allocated);
        self.owner.peak.set(self.owner.peak.get().max(allocated));
        Ok(DeviceBuffer {
            context: self.clone(),
            pointer: pointer.cast(),
            length,
        })
    }

    /// Device memory holding a copy of `values`.
    pub fn upload<T: Element>(&self, values: &[T]) -> Result<DeviceBuffer<T>> {
        let mut buffer = self.allocate(values.len())?;
        self.copy_to_device(values, buffer.view_mut())?;
        Ok(buffer)
    }

    /// Copy from ordinary host memory; returns when `source` may be reused.
    pub fn copy_to_device<T: Element>(
        &self,
        source: &[T],
        destination: ViewMut<'_, T>,
    ) -> Result<()> {
        ensure!(source.len() == destination.length, "copy length mismatch");
        // SAFETY: lengths agree; the synchronization ends the use of `source`.
        check(unsafe {
            ffi::claw_copy_to_device(
                self.raw(),
                StreamKind::Compute as c_int,
                destination.pointer.cast(),
                source.as_ptr().cast(),
                size_of_val(source),
            )
        })?;
        check(unsafe { ffi::claw_synchronize(self.raw(), StreamKind::Compute as c_int) })
    }

    /// Enqueue a copy from page-locked memory. The caller must not change
    /// `source` before an event recorded after this copy has completed; reading
    /// it is always allowed.
    pub fn enqueue_copy(
        &self,
        stream: StreamKind,
        source: &HostBuffer,
        range: Range<usize>,
        destination: ViewMut<'_, u8>,
    ) -> Result<()> {
        ensure!(
            range.end <= source.bytes && range.len() == destination.length,
            "copy range mismatch"
        );
        // SAFETY: the range is inside the allocation, whose release waits for
        // the streams.
        check(unsafe {
            ffi::claw_copy_to_device(
                self.raw(),
                stream as c_int,
                destination.pointer.cast(),
                source.pointer.add(range.start).cast(),
                range.len(),
            )
        })
    }

    pub fn copy_to_host<T: Element>(
        &self,
        source: View<'_, T>,
        destination: &mut [T],
    ) -> Result<()> {
        ensure!(source.length == destination.len(), "copy length mismatch");
        // SAFETY: lengths agree and the call waits for completion.
        check(unsafe {
            ffi::claw_copy_to_host(
                self.raw(),
                destination.as_mut_ptr().cast(),
                source.pointer.cast(),
                size_of_val(destination),
            )
        })
    }

    pub fn download<T: Element>(&self, source: View<'_, T>) -> Result<Vec<T>> {
        let mut values = vec![T::default(); source.length];
        self.copy_to_host(source, &mut values)?;
        Ok(values)
    }

    pub fn copy<T: Element>(&self, source: View<'_, T>, destination: ViewMut<'_, T>) -> Result<()> {
        ensure!(source.length == destination.length, "copy length mismatch");
        // SAFETY: lengths agree and the borrows exclude overlap.
        check(unsafe {
            ffi::claw_copy_on_device(
                self.raw(),
                destination.pointer.cast(),
                source.pointer.cast(),
                source.length * size_of::<T>(),
            )
        })
    }

    /// Page-locked host memory, zero-filled.
    pub fn allocate_host(&self, bytes: usize) -> Result<HostBuffer> {
        let mut pointer: *mut c_void = std::ptr::null_mut();
        // SAFETY: valid context and output pointer; the memory is initialized
        // before a reference to it exists.
        unsafe {
            check(ffi::claw_host_allocate(self.raw(), bytes, &mut pointer))?;
            std::ptr::write_bytes(pointer.cast::<u8>(), 0, bytes);
        }
        Ok(HostBuffer {
            context: self.clone(),
            pointer: pointer.cast(),
            bytes,
        })
    }

    pub fn create_event(&self) -> Result<Event> {
        let mut raw = std::ptr::null_mut();
        // SAFETY: valid context and output pointer.
        check(unsafe { ffi::claw_event_create(self.raw(), &mut raw) })?;
        Ok(Event {
            context: self.clone(),
            raw,
        })
    }
}

/// A point in the work of a stream. An event that was never recorded counts as
/// completed.
pub struct Event {
    context: Context,
    raw: *mut ffi::RawEvent,
}

impl Event {
    /// Mark the end of the work enqueued so far on `stream`.
    pub fn record(&self, stream: StreamKind) -> Result<()> {
        // SAFETY: both handles are valid.
        check(unsafe { ffi::claw_event_record(self.context.raw(), stream as c_int, self.raw) })
    }

    /// Let later work on `stream` start only after the marked point.
    pub fn wait(&self, stream: StreamKind) -> Result<()> {
        // SAFETY: both handles are valid.
        check(unsafe { ffi::claw_event_wait(self.context.raw(), stream as c_int, self.raw) })
    }

    /// Block the calling thread until the marked point is reached.
    pub fn synchronize(&self) -> Result<()> {
        // SAFETY: both handles are valid.
        check(unsafe { ffi::claw_event_synchronize(self.context.raw(), self.raw) })
    }
}

impl Drop for Event {
    fn drop(&mut self) {
        // SAFETY: created by claw_event_create and destroyed once; CUDA defers
        // the release if the event is still pending.
        unsafe { ffi::claw_event_destroy(self.raw) }
    }
}

mod sealed {
    pub trait Sealed {}
    impl Sealed for f32 {}
    impl Sealed for super::Bf16 {}
    impl Sealed for u8 {}
    impl Sealed for u32 {}
}

/// Types that may live in device memory.
pub trait Element: sealed::Sealed + Copy + Default {
    /// Identifier of floating-point types in the C interface.
    const CODE: Option<c_int>;
}
impl Element for f32 {
    const CODE: Option<c_int> = Some(0);
}
impl Element for Bf16 {
    const CODE: Option<c_int> = Some(1);
}
impl Element for u8 {
    const CODE: Option<c_int> = None;
}
impl Element for u32 {
    const CODE: Option<c_int> = None;
}

/// Owned device memory. Its release waits for the kernels that use it, because
/// `cudaFree` synchronizes with the device.
pub struct DeviceBuffer<T: Element> {
    context: Context,
    pointer: *mut T,
    length: usize,
}

impl<T: Element> DeviceBuffer<T> {
    #[allow(clippy::len_without_is_empty)] // never empty by construction
    pub fn len(&self) -> usize {
        self.length
    }

    pub fn view(&self) -> View<'_, T> {
        View {
            pointer: self.pointer,
            length: self.length,
            lifetime: PhantomData,
        }
    }

    pub fn view_mut(&mut self) -> ViewMut<'_, T> {
        ViewMut {
            pointer: self.pointer,
            length: self.length,
            lifetime: PhantomData,
        }
    }

    pub fn slice(&self, range: Range<usize>) -> View<'_, T> {
        self.view().slice(range)
    }

    pub fn slice_mut(&mut self, range: Range<usize>) -> ViewMut<'_, T> {
        self.view_mut().slice(range)
    }
}

impl<T: Element> Drop for DeviceBuffer<T> {
    fn drop(&mut self) {
        // SAFETY: allocated by claw_device_allocate and freed once.
        unsafe { ffi::claw_device_free(self.context.raw(), self.pointer.cast()) };
        let owner = &self.context.owner;
        owner
            .allocated
            .set(owner.allocated.get() - self.length * size_of::<T>());
    }
}

/// Borrowed device array.
#[derive(Clone, Copy)]
pub struct View<'a, T: Element> {
    pub(crate) pointer: *const T,
    pub(crate) length: usize,
    lifetime: PhantomData<&'a T>,
}

impl<T: Element> View<'_, T> {
    #[allow(clippy::len_without_is_empty)]
    pub fn len(&self) -> usize {
        self.length
    }

    /// Panics if the range is not inside the array, as for slices.
    pub fn slice(self, range: Range<usize>) -> Self {
        assert!(range.start <= range.end && range.end <= self.length);
        Self {
            // SAFETY: the offset stays inside the allocation.
            pointer: unsafe { self.pointer.add(range.start) },
            length: range.len(),
            lifetime: PhantomData,
        }
    }
}

impl<'a> View<'a, u8> {
    /// The same bytes read as FP32 values.
    pub fn as_f32(self) -> View<'a, f32> {
        assert!(self.length.is_multiple_of(4) && (self.pointer as usize).is_multiple_of(4));
        View {
            pointer: self.pointer.cast(),
            length: self.length / 4,
            lifetime: PhantomData,
        }
    }

    /// The same bytes read as bfloat16 values.
    pub fn as_bf16(self) -> View<'a, Bf16> {
        assert!(self.length.is_multiple_of(2) && (self.pointer as usize).is_multiple_of(2));
        View {
            pointer: self.pointer.cast(),
            length: self.length / 2,
            lifetime: PhantomData,
        }
    }
}

/// Exclusively borrowed device array.
pub struct ViewMut<'a, T: Element> {
    pub(crate) pointer: *mut T,
    pub(crate) length: usize,
    lifetime: PhantomData<&'a mut T>,
}

impl<T: Element> ViewMut<'_, T> {
    #[allow(clippy::len_without_is_empty)]
    pub fn len(&self) -> usize {
        self.length
    }

    pub fn slice(self, range: Range<usize>) -> Self {
        assert!(range.start <= range.end && range.end <= self.length);
        Self {
            // SAFETY: the offset stays inside the allocation.
            pointer: unsafe { self.pointer.add(range.start) },
            length: range.len(),
            lifetime: PhantomData,
        }
    }
}

/// Owned page-locked host memory.
pub struct HostBuffer {
    context: Context,
    pointer: *mut u8,
    bytes: usize,
}

impl Deref for HostBuffer {
    type Target = [u8];
    fn deref(&self) -> &[u8] {
        // SAFETY: the allocation is initialized and owned by `self`.
        unsafe { std::slice::from_raw_parts(self.pointer, self.bytes) }
    }
}

impl DerefMut for HostBuffer {
    fn deref_mut(&mut self) -> &mut [u8] {
        // SAFETY: as above, with exclusive access on the host.
        unsafe { std::slice::from_raw_parts_mut(self.pointer, self.bytes) }
    }
}

impl Drop for HostBuffer {
    fn drop(&mut self) {
        // SAFETY: allocated by claw_host_allocate and freed once; the call waits
        // for pending copies.
        unsafe { ffi::claw_host_free(self.context.raw(), self.pointer.cast()) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Waiting time when the temperature falls by one degree per reading.
    fn wait(start: i32, limit: i32) -> Result<Duration> {
        let mut now = start + 1;
        let read = || {
            now -= 1;
            Ok(now)
        };
        cool_down(limit, read, |_| ())
    }

    #[test]
    fn cooling_starts_at_the_limit_and_ends_below_it() {
        assert_eq!(wait(83, 84).unwrap(), Duration::ZERO);
        // Readings 84 (start), 83, 82, 81 wait; 80 ends it.
        assert_eq!(wait(84, 84).unwrap(), Duration::from_millis(1500));
        let stuck = cool_down(84, || Ok(90), |_| ());
        assert!(stuck.unwrap_err().to_string().contains("80 degrees"));
    }
}

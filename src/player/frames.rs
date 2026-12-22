//! Decoded pictures on their way from an engine's thread to the renderer.

use std::alloc::{Layout, alloc_zeroed, dealloc, handle_alloc_error};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};

/// Engines use SIMD copies, which want aligned memory.
pub const ALIGN: usize = 64;

pub struct Buffer {
    ptr: *mut u8,
    len: usize,
}

// The buffer owns its memory and is only reachable through &self / &mut self.
unsafe impl Send for Buffer {}
unsafe impl Sync for Buffer {}

impl Buffer {
    pub fn new(len: usize) -> Self {
        let len = len.max(1);
        let layout = Layout::from_size_align(len, ALIGN).expect("frame size");
        let ptr = unsafe { alloc_zeroed(layout) };
        if ptr.is_null() {
            handle_alloc_error(layout);
        }
        Self { ptr, len }
    }

    pub fn len(&self) -> usize {
        self.len
    }

    pub fn as_ptr(&self) -> *mut u8 {
        self.ptr
    }

    pub fn as_slice(&self) -> &[u8] {
        unsafe { std::slice::from_raw_parts(self.ptr, self.len) }
    }
}

impl Drop for Buffer {
    fn drop(&mut self) {
        unsafe { dealloc(self.ptr, Layout::from_size_align_unchecked(self.len, ALIGN)) }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PixelFormat {
    /// Three planes, 8 bits per sample.
    I420,
    /// Three planes, 10 bits per sample in the low bits of 16-bit little-endian words.
    I420P10,
    /// One plane of R, G, B, unused.
    Rgbx,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PictureLayout {
    pub format: PixelFormat,
    pub width: u32,
    pub height: u32,
    /// Bytes per row of each plane.
    pub pitches: [usize; 3],
    /// Rows of each plane.
    pub lines: [usize; 3],
}

impl PictureLayout {
    pub fn new(format: PixelFormat, width: u32, height: u32) -> Self {
        let pad = |bytes: usize| bytes.div_ceil(ALIGN) * ALIGN;
        let (w, h) = (width as usize, height as usize);
        let (pitches, lines) = match format {
            PixelFormat::I420 => ([pad(w), pad(w.div_ceil(2)), pad(w.div_ceil(2))], [h, h.div_ceil(2), h.div_ceil(2)]),
            PixelFormat::I420P10 => ([pad(w * 2), pad(w.div_ceil(2) * 2), pad(w.div_ceil(2) * 2)], [h, h.div_ceil(2), h.div_ceil(2)]),
            PixelFormat::Rgbx => ([pad(w * 4), 0, 0], [h, 0, 0]),
        };
        Self { format, width, height, pitches, lines }
    }

    pub fn offset(&self, plane: usize) -> usize {
        // Two spare rows per plane: some decoders' copy loops write whole macroblock rows.
        (0..plane).map(|p| self.pitches[p] * (self.lines[p] + 2)).sum()
    }

    pub fn size(&self) -> usize {
        self.offset(3)
    }
}

pub struct Frame {
    pub layout: PictureLayout,
    pub buffer: Buffer,
}

/// Holds the newest picture and recycles the memory of old ones.
pub struct FrameSink {
    state: Mutex<SinkState>,
    frames: AtomicU64,
    target: AtomicU32,
    wake: Box<dyn Fn() + Send + Sync>,
}

#[derive(Default)]
struct SinkState {
    latest: Option<Frame>,
    spare: Vec<Buffer>,
}

impl FrameSink {
    pub fn new(wake: impl Fn() + Send + Sync + 'static) -> Self {
        Self { state: Mutex::default(), frames: AtomicU64::new(0), target: AtomicU32::new(0), wake: Box::new(wake) }
    }

    pub fn buffer(&self, size: usize) -> Buffer {
        let mut state = self.state.lock().unwrap();
        while let Some(buffer) = state.spare.pop() {
            if buffer.len() == size.max(1) {
                return buffer;
            }
        }
        drop(state);
        Buffer::new(size)
    }

    pub fn publish(&self, frame: Frame) {
        let old = self.state.lock().unwrap().latest.replace(frame);
        if let Some(old) = old {
            self.recycle(old.buffer);
        }
        self.frames.fetch_add(1, Ordering::Relaxed);
        (self.wake)();
    }

    pub fn take(&self) -> Option<Frame> {
        self.state.lock().unwrap().latest.take()
    }

    pub fn recycle(&self, buffer: Buffer) {
        let mut state = self.state.lock().unwrap();
        if state.spare.len() < 3 {
            state.spare.push(buffer);
        }
    }

    /// Pictures shown so far.
    pub fn count(&self) -> u64 {
        self.frames.load(Ordering::Relaxed)
    }

    /// The height of the area on screen in pixels, for engines that scale while rendering. 0: unknown.
    pub fn set_target_height(&self, pixels: u32) {
        self.target.store(pixels, Ordering::Relaxed);
    }

    pub fn target_height(&self) -> u32 {
        self.target.load(Ordering::Relaxed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn layout_of_odd_sizes() {
        let l = PictureLayout::new(PixelFormat::I420, 853, 481);
        assert_eq!(l.pitches, [896, 448, 448]);
        assert_eq!(l.lines, [481, 241, 241]);
        assert_eq!(l.size(), 896 * 483 + 2 * 448 * 243);
        let l = PictureLayout::new(PixelFormat::I420P10, 3840, 1606);
        assert_eq!(l.pitches, [7680, 3840, 3840]);
    }

    #[test]
    fn newest_frame_wins_and_memory_is_reused() {
        let sink = FrameSink::new(|| {});
        let layout = PictureLayout::new(PixelFormat::Rgbx, 4, 4);
        let first = sink.buffer(layout.size());
        let ptr = first.as_ptr();
        sink.publish(Frame { layout, buffer: first });
        sink.publish(Frame { layout, buffer: Buffer::new(layout.size()) });
        assert_eq!(sink.count(), 2);
        assert_eq!(sink.buffer(layout.size()).as_ptr(), ptr);
        assert!(sink.take().is_some() && sink.take().is_none());
    }
}

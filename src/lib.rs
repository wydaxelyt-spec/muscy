//! Muscy's audio engine with a plain C interface for WebAssembly.
#[allow(dead_code)] // some helpers are only used by tests
mod dsp;

use dsp::{Processor, Settings};
use std::sync::Arc;

/// A decoded song, interleaved stereo.
pub struct Track {
    pub samples: Vec<f32>,
    pub rate: u32,
}

impl Track {
    pub fn frames(&self) -> usize {
        self.samples.len() / 2
    }
}

pub struct Engine {
    track: Arc<Track>,
    processor: Processor,
    settings: Settings,
    block: Vec<f32>,
}

/// Room for `frames` stereo frames, to be filled and passed to `m_new`.
#[no_mangle]
pub extern "C" fn m_alloc(frames: usize) -> *mut f32 {
    Box::into_raw(vec![0.0f32; frames * 2].into_boxed_slice()) as *mut f32
}

/// # Safety
/// `samples` must come from `m_alloc(frames)` and not be used again.
#[no_mangle]
pub unsafe extern "C" fn m_new(samples: *mut f32, frames: usize, rate: u32) -> *mut Engine {
    let slice = std::ptr::slice_from_raw_parts_mut(samples, frames * 2);
    let samples = Box::from_raw(slice).into_vec();
    let track = Arc::new(Track { samples, rate });
    let settings = Settings::default();
    Box::into_raw(Box::new(Engine {
        processor: Processor::new(track.clone(), settings, 0),
        track,
        settings,
        block: Vec::new(),
    }))
}

/// # Safety
/// `e` must come from `m_new` (applies to all functions below too).
#[no_mangle]
pub unsafe extern "C" fn m_set(e: *mut Engine, speed: f32, follow: u32, bass_db: f32, bass_hz: f32, drive_db: f32) {
    let e = &mut *e;
    e.settings = Settings {
        speed: speed.clamp(dsp::MIN_SPEED, dsp::MAX_SPEED),
        pitch_follows_speed: follow != 0,
        bass_db: bass_db.clamp(0.0, dsp::MAX_BASS_DB),
        bass_hz,
        drive_db: drive_db.clamp(0.0, dsp::MAX_DRIVE_DB),
    };
    e.processor.set(e.settings);
}

#[no_mangle]
pub unsafe extern "C" fn m_seek(e: *mut Engine, frame: usize) {
    let e = &mut *e;
    e.processor = Processor::new(e.track.clone(), e.settings, frame.min(e.track.frames()));
}

/// Renders the next block; returns its length in floats, 0 when finished.
#[no_mangle]
pub unsafe extern "C" fn m_block(e: *mut Engine) -> usize {
    let e = &mut *e;
    e.block.clear();
    while e.block.is_empty() && e.processor.render(&mut e.block) {}
    e.block.len()
}

#[no_mangle]
pub unsafe extern "C" fn m_ptr(e: *mut Engine) -> *const f32 {
    (*e).block.as_ptr()
}

#[no_mangle]
pub unsafe extern "C" fn m_position(e: *mut Engine) -> usize {
    (*e).processor.position()
}

#[no_mangle]
pub unsafe extern "C" fn m_latency(e: *mut Engine) -> usize {
    (*e).processor.latency()
}

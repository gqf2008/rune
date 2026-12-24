#![allow(unsafe_code)]
//! OpenHarmony `OH_AudioRenderer` output sink (`libohaudio.so`) for `AudioOutput`.
//!
//! OHAudio pulls PCM through its `onWriteData` callback; Rune's audio worker pushes PCM into a
//! bounded byte queue. `available_frames()` reports free queue space and `pace()` provides a
//! bounded sleep, so the worker streams at the device's real hardware clock rate without busy
//! spinning. `AUDIOSTREAM_USAGE_MUSIC` routes playback to the loud speaker so voice messages
//! and microphone-test loopback are audible; capture uses `VOICE_COMMUNICATION` for OS AEC.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

use super::{AudioBackend, AudioOutputError, OpenedSink, ReopenSpec, SinkDevice, SinkError, SinkWaker};
use super::types::SampleFormat;

/// Converts interleaved input bytes in `format` into S16LE bytes (used for OHAudio's S16LE sink).
pub(super) fn pcm_to_s16le(format: SampleFormat, pcm: &[u8], out: &mut Vec<u8>) {
    out.clear();
    match format {
        SampleFormat::I16 => {
            let whole = pcm.len() & !1;
            out.extend_from_slice(&pcm[..whole]);
        }
        SampleFormat::F32 => {
            let quads = pcm.as_chunks::<4>().0;
            out.reserve(quads.len() * 2);
            for q in quads {
                let v = f32::from_le_bytes([q[0], q[1], q[2], q[3]]).clamp(-1.0, 1.0);
                out.extend_from_slice(&((v * 32767.0) as i16).to_le_bytes());
            }
        }
    }
}

pub(super) fn pop_into_queue(queue: &Arc<Mutex<VecDeque<u8>>>, dst: &mut [u8]) {
    let mut q = queue.lock().unwrap_or_else(|e| e.into_inner());
    for b in dst.iter_mut() {
        *b = q.pop_front().unwrap_or(0);
    }
}

#[cfg(target_env = "ohos")]
mod imp {
    use super::*;
    use std::ffi::c_void;

    const AUDIOSTREAM_SUCCESS: i32 = 0;
    const AUDIOSTREAM_TYPE_RENDERER: i32 = 1;
    const AUDIOSTREAM_SAMPLE_S16LE: i32 = 1;
    const AUDIOSTREAM_ENCODING_TYPE_RAW: i32 = 0;
    const AUDIOSTREAM_LATENCY_MODE_FAST: i32 = 1;
    const AUDIOSTREAM_USAGE_MUSIC: i32 = 1;
    const AUDIOSTREAM_USAGE_VOICE_COMMUNICATION: i32 = 2;
    const MAX_QUEUED_BYTES: usize = 96_000; // ~0.5 s of stereo 48 kHz S16LE ceiling

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct RendererCallbacks {
        on_write_data: extern "C" fn(*mut c_void, *mut c_void, *mut c_void, i32) -> i32,
        on_stream_event: extern "C" fn(*mut c_void, *mut c_void, i32) -> i32,
        on_interrupt: extern "C" fn(*mut c_void, *mut c_void, i32, i32) -> i32,
        on_error: extern "C" fn(*mut c_void, *mut c_void, i32) -> i32,
    }

    #[link(name = "ohaudio")]
    unsafe extern "C" {
        fn OH_AudioStreamBuilder_Create(builder: *mut *mut c_void, ty: i32) -> i32;
        fn OH_AudioStreamBuilder_Destroy(builder: *mut c_void) -> i32;
        fn OH_AudioStreamBuilder_SetSamplingRate(builder: *mut c_void, rate: i32) -> i32;
        fn OH_AudioStreamBuilder_SetChannelCount(builder: *mut c_void, ch: i32) -> i32;
        fn OH_AudioStreamBuilder_SetSampleFormat(builder: *mut c_void, fmt: i32) -> i32;
        fn OH_AudioStreamBuilder_SetEncodingType(builder: *mut c_void, enc: i32) -> i32;
        fn OH_AudioStreamBuilder_SetLatencyMode(builder: *mut c_void, mode: i32) -> i32;
        fn OH_AudioStreamBuilder_SetRendererInfo(builder: *mut c_void, usage: i32) -> i32;
        fn OH_AudioStreamBuilder_SetRendererCallback(
            builder: *mut c_void,
            callbacks: RendererCallbacks,
            user_data: *mut c_void,
        ) -> i32;
        fn OH_AudioStreamBuilder_GenerateRenderer(builder: *mut c_void, out: *mut *mut c_void) -> i32;
        fn OH_AudioRenderer_Start(renderer: *mut c_void) -> i32;
        fn OH_AudioRenderer_Stop(renderer: *mut c_void) -> i32;
        fn OH_AudioRenderer_Release(renderer: *mut c_void) -> i32;
    }

    struct RenderCtx {
        queue: Arc<Mutex<VecDeque<u8>>>,
    }

    extern "C" fn on_write_data(
        _renderer: *mut c_void,
        user_data: *mut c_void,
        buffer: *mut c_void,
        length: i32,
    ) -> i32 {
        if user_data.is_null() || buffer.is_null() || length <= 0 {
            return AUDIOSTREAM_SUCCESS;
        }
        // SAFETY: ctx outlives renderer (freed after Release); buffer has `length` writable bytes.
        unsafe {
            let ctx = &*(user_data.cast::<RenderCtx>());
            let dst = std::slice::from_raw_parts_mut(buffer.cast::<u8>(), length as usize);
            pop_into_queue(&ctx.queue, dst);
        }
        AUDIOSTREAM_SUCCESS
    }

    extern "C" fn noop_stream(_r: *mut c_void, _u: *mut c_void, _e: i32) -> i32 { AUDIOSTREAM_SUCCESS }
    extern "C" fn noop_intr(_r: *mut c_void, _u: *mut c_void, _t: i32, _h: i32) -> i32 { AUDIOSTREAM_SUCCESS }
    extern "C" fn noop_err(_r: *mut c_void, _u: *mut c_void, _e: i32) -> i32 { AUDIOSTREAM_SUCCESS }

    pub(super) struct OhosSink {
        renderer: *mut c_void,
        ctx: Option<Box<RenderCtx>>,
        queue: Arc<Mutex<VecDeque<u8>>>,
        format: SampleFormat,
        channels: usize,
        frame_bytes: usize,
        scratch: Vec<u8>,
    }

    // SAFETY: renderer handle is only touched by Rune's serial audio worker thread; OHAudio's
    // callback touches only `queue` behind its Mutex.
    unsafe impl Send for OhosSink {}

    impl Drop for OhosSink {
        fn drop(&mut self) {
            // SAFETY: renderer is non-null and released once here before ctx drops.
            unsafe {
                let _ = OH_AudioRenderer_Stop(self.renderer);
                let _ = OH_AudioRenderer_Release(self.renderer);
            }
            self.ctx.take();
        }
    }

    impl SinkDevice for OhosSink {
        fn backend(&self) -> AudioBackend {
            AudioBackend::OhAudio
        }

        fn write(&mut self, pcm: &[u8]) -> Result<usize, SinkError> {
            if pcm.is_empty() || self.channels == 0 {
                return Ok(0);
            }
            pcm_to_s16le(self.format, pcm, &mut self.scratch);
            let bytes = self.scratch.len();
            if bytes == 0 {
                return Ok(0);
            }
            let mut q = self.queue.lock().unwrap_or_else(|e| e.into_inner());
            let room_bytes = MAX_QUEUED_BYTES.saturating_sub(q.len()) / self.frame_bytes * self.frame_bytes;
            let take = bytes.min(room_bytes) / 2 * 2;
            q.extend(self.scratch[..take].iter().copied());
            Ok(take / self.frame_bytes)
        }

        fn available_frames(&mut self) -> Result<Option<usize>, SinkError> {
            let q = self.queue.lock().unwrap_or_else(|e| e.into_inner());
            let free = (MAX_QUEUED_BYTES.saturating_sub(q.len())) / self.frame_bytes.max(1);
            Ok(Some(free))
        }

        fn latency_frames(&mut self) -> Result<u64, SinkError> {
            let q = self.queue.lock().unwrap_or_else(|e| e.into_inner());
            Ok((q.len() / self.frame_bytes.max(1)) as u64)
        }

        fn flush(&mut self) -> Result<(), SinkError> {
            self.queue.lock().unwrap_or_else(|e| e.into_inner()).clear();
            Ok(())
        }

        fn set_waker(&mut self, _waker: SinkWaker) {}

        fn pace(&self) -> std::time::Duration {
            std::time::Duration::from_millis(4)
        }
    }

    pub fn open(spec: &ReopenSpec) -> Result<OpenedSink, AudioOutputError> {
        if spec.channels == 0 || spec.sample_rate == 0 {
            return Err(AudioOutputError::InvalidSpec("zero rate/channels".into()));
        }
        // SAFETY: standard OHAudio builder lifecycle with checked pointers and cleanup on error.
        unsafe {
            let mut builder: *mut c_void = std::ptr::null_mut();
            let rc = OH_AudioStreamBuilder_Create(&mut builder, AUDIOSTREAM_TYPE_RENDERER);
            if rc != AUDIOSTREAM_SUCCESS || builder.is_null() {
                return Err(AudioOutputError::OpenFailed(format!("renderer builder create ({rc})")));
            }
            let queue = Arc::new(Mutex::new(VecDeque::with_capacity(48_000)));
            let mut ctx = Box::new(RenderCtx { queue: Arc::clone(&queue) });
            let ctx_ptr: *mut RenderCtx = &mut *ctx;
            let callbacks = RendererCallbacks {
                on_write_data,
                on_stream_event: noop_stream,
                on_interrupt: noop_intr,
                on_error: noop_err,
            };
            let mut renderer: *mut c_void = std::ptr::null_mut();
            let gen_rc = (|| {
                let mut r = OH_AudioStreamBuilder_SetSamplingRate(builder, spec.sample_rate as i32);
                if r != AUDIOSTREAM_SUCCESS { return r; }
                r = OH_AudioStreamBuilder_SetChannelCount(builder, spec.channels as i32);
                if r != AUDIOSTREAM_SUCCESS { return r; }
                r = OH_AudioStreamBuilder_SetSampleFormat(builder, AUDIOSTREAM_SAMPLE_S16LE);
                if r != AUDIOSTREAM_SUCCESS { return r; }
                r = OH_AudioStreamBuilder_SetEncodingType(builder, AUDIOSTREAM_ENCODING_TYPE_RAW);
                if r != AUDIOSTREAM_SUCCESS { return r; }
                let usage = if spec.earpiece_route { AUDIOSTREAM_USAGE_VOICE_COMMUNICATION } else { AUDIOSTREAM_USAGE_MUSIC };
                r = OH_AudioStreamBuilder_SetRendererInfo(builder, usage);
                if r != AUDIOSTREAM_SUCCESS { return r; }
                if !spec.earpiece_route { let _ = OH_AudioStreamBuilder_SetLatencyMode(builder, AUDIOSTREAM_LATENCY_MODE_FAST); }
                r = OH_AudioStreamBuilder_SetRendererCallback(builder, callbacks, ctx_ptr.cast::<c_void>());
                if r != AUDIOSTREAM_SUCCESS { return r; }
                OH_AudioStreamBuilder_GenerateRenderer(builder, &mut renderer)
            })();
            let _ = OH_AudioStreamBuilder_Destroy(builder);
            if gen_rc != AUDIOSTREAM_SUCCESS || renderer.is_null() {
                return Err(AudioOutputError::OpenFailed(format!("GenerateRenderer failed ({gen_rc})")));
            }
            let start_rc = OH_AudioRenderer_Start(renderer);
            if start_rc != AUDIOSTREAM_SUCCESS {
                let _ = OH_AudioRenderer_Release(renderer);
                return Err(AudioOutputError::OpenFailed(format!("OH_AudioRenderer_Start failed ({start_rc})")));
            }
            let frame_bytes = 2 * usize::from(spec.channels);
            Ok(OpenedSink {
                device: Box::new(OhosSink {
                    renderer,
                    ctx: Some(ctx),
                    queue,
                    format: spec.format,
                    channels: usize::from(spec.channels),
                    frame_bytes: frame_bytes.max(2),
                    scratch: Vec::with_capacity(8192),
                }),
                sample_rate: spec.sample_rate,
                channels: spec.channels,
            })
        }
    }
}

#[cfg(target_env = "ohos")]
pub(super) const IS_SUPPORTED: bool = cfg!(target_env = "ohos");
#[cfg(target_env = "ohos")]
pub(super) use imp::open;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pcm_to_s16le_converts_i16_passthrough_and_f32_saturation() {
        let i16_bytes: Vec<u8> = [0i16, -16384, 16384].iter().flat_map(|v| v.to_le_bytes()).collect();
        let mut out = Vec::new();
        pcm_to_s16le(SampleFormat::I16, &i16_bytes, &mut out);
        assert_eq!(out, i16_bytes);

        let f32_bytes: Vec<u8> = [0.0f32, 0.5, -1.5, 2.0].iter().flat_map(|v| v.to_le_bytes()).collect();
        pcm_to_s16le(SampleFormat::F32, &f32_bytes, &mut out);
        let got: Vec<i16> = out.chunks_exact(2).map(|b| i16::from_le_bytes([b[0], b[1]])).collect();
        assert_eq!(got, vec![0, 16383, -32767, 32767]);
    }

    #[test]
    fn pop_into_queue_pops_samples_and_zero_fills_underrun() {
        let q = Arc::new(Mutex::new(VecDeque::from(vec![1u8, 2, 3])));
        let mut dst = [9u8; 5];
        pop_into_queue(&q, &mut dst);
        assert_eq!(dst, [1, 2, 3, 0, 0]);
        assert!(q.lock().unwrap().is_empty());
    }
}

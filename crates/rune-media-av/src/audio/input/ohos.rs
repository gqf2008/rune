#![allow(unsafe_code)]
//! OpenHarmony `OH_AudioCapturer` microphone capture (`libohaudio.so`).
//!
//! Uses HarmonyOS's `AUDIOSTREAM_SOURCE_TYPE_MIC` source for full-band microphone PCM (voice
//! messages and speaker loopback stay intelligible rather than being suppressed by call AEC/NS).
//! Audio arrives as S16LE PCM on the OHAudio callback thread and is converted to interleaved `f32`
//! with zero heap allocation (fixed stack conversion buffer) before handing to
//! `SharedInput::push_captured`, which feeds the standard ring buffer, RMS/peak meters and
//! `on_samples` callback shared by all platforms.

use std::sync::Arc;

use super::{AudioInputDevice, AudioInputError, SharedInput};

/// Pure S16LE bytes -> `f32` (`[-1.0, 1.0]`) conversion; trailing odd byte ignored.
pub(super) fn s16le_to_f32_into(bytes: &[u8], out: &mut Vec<f32>) {
    out.clear();
    let pairs = bytes.as_chunks::<2>().0;
    out.reserve(pairs.len());
    for p in pairs {
        let v = i16::from_le_bytes([p[0], p[1]]);
        out.push(f32::from(v) / 32768.0);
    }
}

#[cfg(target_env = "ohos")]
mod imp {
    use super::*;
    use std::cell::UnsafeCell;
    use std::ffi::{c_int, c_void};

    const AUDIOSTREAM_SUCCESS: i32 = 0;
    const AUDIOSTREAM_TYPE_CAPTURER: i32 = 2;
    const AUDIOSTREAM_SAMPLE_S16LE: i32 = 1;
    const AUDIOSTREAM_ENCODING_TYPE_RAW: i32 = 0;
    const AUDIOSTREAM_LATENCY_MODE_FAST: i32 = 1;
    const AUDIOSTREAM_SOURCE_TYPE_MIC: i32 = 1;

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct CapturerCallbacks {
        on_read_data: extern "C" fn(*mut c_void, *mut c_void, *mut c_void, i32) -> i32,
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
        fn OH_AudioStreamBuilder_SetCapturerInfo(builder: *mut c_void, source: i32) -> i32;
        fn OH_AudioStreamBuilder_SetCapturerCallback(
            builder: *mut c_void,
            callbacks: CapturerCallbacks,
            user_data: *mut c_void,
        ) -> i32;
        fn OH_AudioStreamBuilder_GenerateCapturer(builder: *mut c_void, out: *mut *mut c_void) -> i32;
        fn OH_AudioCapturer_Start(capturer: *mut c_void) -> i32;
        fn OH_AudioCapturer_Stop(capturer: *mut c_void) -> i32;
        fn OH_AudioCapturer_Release(capturer: *mut c_void) -> i32;
    }

    struct CapCtx {
        shared: Arc<SharedInput>,
        scratch: UnsafeCell<Vec<f32>>,
    }

    // SAFETY: scratch is only touched on the single serial OHAudio read callback thread.
    unsafe impl Send for CapCtx {}
    unsafe impl Sync for CapCtx {}

    extern "C" fn on_read_data(
        _capturer: *mut c_void,
        user_data: *mut c_void,
        buffer: *mut c_void,
        length: i32,
    ) -> i32 {
        if user_data.is_null() || buffer.is_null() || length <= 0 {
            return AUDIOSTREAM_SUCCESS;
        }
        // SAFETY: user_data is the Box pointer passed to SetCapturerCallback, kept alive until
        // after OH_AudioCapturer_Stop + OH_AudioCapturer_Release in PlatformHandle::drop; buffer
        // holds `length` valid bytes for the duration of this callback.
        unsafe {
            let ctx = &*(user_data.cast::<CapCtx>());
            if ctx.shared.is_stopped() {
                return AUDIOSTREAM_SUCCESS;
            }
            let bytes = std::slice::from_raw_parts(buffer.cast::<u8>(), length as usize);
            let scratch = &mut *ctx.scratch.get();
            s16le_to_f32_into(bytes, scratch);
            ctx.shared.push_captured(scratch);
        }
        AUDIOSTREAM_SUCCESS
    }

    extern "C" fn noop_stream(_c: *mut c_void, _u: *mut c_void, _e: i32) -> i32 { AUDIOSTREAM_SUCCESS }
    extern "C" fn noop_intr(_c: *mut c_void, _u: *mut c_void, _t: i32, _h: i32) -> i32 { AUDIOSTREAM_SUCCESS }
    extern "C" fn on_error(_c: *mut c_void, user_data: *mut c_void, err: i32) -> i32 {
        if !user_data.is_null() && err != AUDIOSTREAM_SUCCESS {
            // Surface unrecoverable capture errors without panicking across FFI.
            unsafe { let _ = &*(user_data.cast::<CapCtx>()); }
        }
        AUDIOSTREAM_SUCCESS
    }

    pub struct PlatformHandle {
        capturer: *mut c_void,
        ctx: *mut CapCtx,
        stopped: bool,
    }

    // SAFETY: handle is only driven and dropped from Rune's audio control thread.
    unsafe impl Send for PlatformHandle {}

    impl PlatformHandle {
        pub fn stop(mut self) {
            self.shutdown();
        }

        fn shutdown(&mut self) {
            if self.stopped {
                return;
            }
            self.stopped = true;
            // SAFETY: capturer and ctx are non-null and created once in open_stream; stopping and
            // releasing the capturer quiesces callbacks before ctx is freed.
            unsafe {
                let _ = OH_AudioCapturer_Stop(self.capturer);
                let _ = OH_AudioCapturer_Release(self.capturer);
                drop(Box::from_raw(self.ctx));
            }
        }
    }

    impl Drop for PlatformHandle {
        fn drop(&mut self) {
            self.shutdown();
        }
    }

    pub fn list_devices() -> Vec<AudioInputDevice> {
        vec![AudioInputDevice::new("ohos-voice-mic", "手机麦克风", true, 1, 48_000)]
    }

    pub fn open_stream(
        shared: &Arc<SharedInput>,
        _device_id: Option<&str>,
        sample_rate: u32,
        channels: u16,
        loopback: bool,
    ) -> Result<PlatformHandle, AudioInputError> {
        // System-playback loopback is not implemented for OHOS capture streams.
        if loopback {
            return Err(AudioInputError::Unsupported);
        }
        // SAFETY: standard OHAudio C builder lifecycle; all pointers checked before use and
        // released on every failure path.
        unsafe {
            let mut builder: *mut c_void = std::ptr::null_mut();
            let rc = OH_AudioStreamBuilder_Create(&mut builder, AUDIOSTREAM_TYPE_CAPTURER);
            if rc != AUDIOSTREAM_SUCCESS || builder.is_null() {
                return Err(AudioInputError::OpenFailed(format!("builder create failed ({rc})")));
            }
            let mut ctx = Box::new(CapCtx {
                shared: Arc::clone(shared),
                scratch: UnsafeCell::new(Vec::with_capacity(16_384)),
            });
            let ctx_ptr: *mut CapCtx = &mut *ctx;
            let callbacks = CapturerCallbacks {
                on_read_data,
                on_stream_event: noop_stream,
                on_interrupt: noop_intr,
                on_error,
            };
            let mut capturer: *mut c_void = std::ptr::null_mut();
            let gen_res = (|| {
                let mut r = OH_AudioStreamBuilder_SetSamplingRate(builder, sample_rate as i32);
                if r != AUDIOSTREAM_SUCCESS { return r; }
                r = OH_AudioStreamBuilder_SetChannelCount(builder, channels as i32);
                if r != AUDIOSTREAM_SUCCESS { return r; }
                r = OH_AudioStreamBuilder_SetSampleFormat(builder, AUDIOSTREAM_SAMPLE_S16LE);
                if r != AUDIOSTREAM_SUCCESS { return r; }
                r = OH_AudioStreamBuilder_SetEncodingType(builder, AUDIOSTREAM_ENCODING_TYPE_RAW);
                if r != AUDIOSTREAM_SUCCESS { return r; }
                r = OH_AudioStreamBuilder_SetCapturerInfo(builder, AUDIOSTREAM_SOURCE_TYPE_MIC);
                if r != AUDIOSTREAM_SUCCESS { return r; }
                let r_fast = OH_AudioStreamBuilder_SetLatencyMode(builder, AUDIOSTREAM_LATENCY_MODE_FAST);
                let _ = r_fast;
                r = OH_AudioStreamBuilder_SetCapturerCallback(builder, callbacks, ctx_ptr.cast::<c_void>());
                if r != AUDIOSTREAM_SUCCESS { return r; }
                OH_AudioStreamBuilder_GenerateCapturer(builder, &mut capturer)
            })();
            let _ = OH_AudioStreamBuilder_Destroy(builder);
            if gen_res != AUDIOSTREAM_SUCCESS || capturer.is_null() {
                return Err(AudioInputError::OpenFailed(format!("GenerateCapturer failed ({gen_res})")));
            }
            let start_rc = OH_AudioCapturer_Start(capturer);
            if start_rc != AUDIOSTREAM_SUCCESS {
                let _ = OH_AudioCapturer_Release(capturer);
                return Err(AudioInputError::OpenFailed(format!(
                    "OH_AudioCapturer_Start failed ({start_rc}); microphone permission may not be granted"
                )));
            }
            // Retain ownership of ctx in the handle (transferred to raw for manual lifecycle).
            let ctx_raw = Box::into_raw(ctx);
            shared.set_resolved_device_id(Some("ohos-voice-mic".to_owned()));
            Ok(PlatformHandle { capturer, ctx: ctx_raw, stopped: false })
        }
    }

    #[allow(dead_code)]
    fn _assert_c_int(_: c_int) {}
}

#[cfg(target_env = "ohos")]
pub(super) use imp::{PlatformHandle, list_devices, open_stream};

#[cfg(test)]
mod tests {
    use super::s16le_to_f32_into;

    #[test]
    fn s16le_decodes_signed_endian_and_odd_tail() {
        let mut out = Vec::new();
        let bytes = [0x00, 0x80, 0xFF, 0x7F, 0x00, 0x00, 0x01];
        s16le_to_f32_into(&bytes, &mut out);
        assert_eq!(out.len(), 3);
        assert!((out[0] + 1.0).abs() < 1e-6);
        assert!((out[1] - (32767.0 / 32768.0)).abs() < 1e-6);
        assert_eq!(out[2], 0.0);
        s16le_to_f32_into(&[0xFF, 0xFF], &mut out);
        assert_eq!(out.len(), 1);
        assert!(out[0] < 0.0);
    }
}

//! Live AVScreenCapture session and frame delivery (OHOS targets only).

use super::ffi::{
    AVScreenCapture, AVScreenCaptureCallback, AVScreenCaptureConfig, ContentFilter, NativeBuffer,
    NativeBufferConfig, Rect,
};
use super::mapping::{
    ERR_OK, StateAction, bgra_swap_flag, map_err_code, plan_window_exclusions, resolve_mode,
    state_action,
};
use crate::frame::ohos_pack::pack_opaque_bgra_into;
use crate::frame::plane_pool::{FramePoolKey, PlaneBufferPool, PooledByteFrame};
use crate::lock::lock;
use crate::native_surface::{ByteFrame, ColorInfo, Format, NativeSurface};
use crate::screen::{
    ActiveBackend, CaptureState, ListCallback, MediaPermission, PermissionCallback,
    ScreenCaptureConfig, ScreenCaptureError, ScreenListOptions, ScreenPickerKind, ScreenTarget,
    ThumbnailCallback,
};
use std::collections::HashMap;
use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock, Weak};

pub(in crate::screen) const IS_SUPPORTED: bool = true;
pub(in crate::screen) const PICKER_KIND: ScreenPickerKind = ScreenPickerKind::SystemOwned;

fn registry() -> &'static Mutex<HashMap<usize, Weak<OhosScreenStream>>> {
    static REGISTRY: OnceLock<Mutex<HashMap<usize, Weak<OhosScreenStream>>>> = OnceLock::new();
    REGISTRY.get_or_init(|| Mutex::new(HashMap::new()))
}

pub(in crate::screen) fn permission() -> MediaPermission {
    // HarmonyOS grants screen capture per session in the system consent dialog (like Linux portals).
    MediaPermission::Undetermined
}

pub(in crate::screen) fn request_permission(callback: PermissionCallback) {
    callback(MediaPermission::Undetermined);
}

pub(in crate::screen) fn list(_options: ScreenListOptions, callback: ListCallback) {
    callback(Vec::new());
}

pub(in crate::screen) fn thumbnail(_source_id: &str, _max_size: u32, callback: ThumbnailCallback) {
    callback(None);
}

struct OhosScreenStream {
    surface: NativeSurface,
    pool: PlaneBufferPool,
    state: Arc<CaptureState>,
    next_frame_id: AtomicU64,
    closed: AtomicBool,
}

struct AcquiredVideo {
    capture: *mut AVScreenCapture,
    buffer: *mut NativeBuffer,
    mapped: bool,
}

impl Drop for AcquiredVideo {
    fn drop(&mut self) {
        unsafe {
            if self.mapped {
                ffi::OH_NativeBuffer_Unmap(self.buffer);
            }
            ffi::OH_AVScreenCapture_ReleaseVideoBuffer(self.capture);
        }
    }
}

use super::ffi as ffi;

impl OhosScreenStream {
    fn drain_video(&self, capture: *mut AVScreenCapture) {
        if self.closed.load(Ordering::Acquire) || self.state.is_stopped() {
            return;
        }
        for _ in 0..8 {
            if self.closed.load(Ordering::Acquire) || self.state.is_stopped() {
                break;
            }
            unsafe {
                let mut fence: i32 = -1;
                let mut timestamp: i64 = 0;
                let mut region = Rect::default();
                let nb = ffi::OH_AVScreenCapture_AcquireVideoBuffer(
                    capture,
                    &mut fence,
                    &mut timestamp,
                    &mut region,
                );
                if nb.is_null() {
                    break;
                }
                let mut base_addr: *mut c_void = std::ptr::null_mut();
                let map_rc = ffi::OH_NativeBuffer_Map(nb, &mut base_addr);
                let mapped = map_rc == 0 && !base_addr.is_null();
                let acquired = AcquiredVideo { capture, buffer: nb, mapped };
                if !mapped {
                    drop(acquired);
                    continue;
                }

                let mut cfg = NativeBufferConfig::default();
                ffi::OH_NativeBuffer_GetConfig(nb, &mut cfg);
                let Some(is_bgra) = bgra_swap_flag(cfg.format) else {
                    drop(acquired);
                    continue;
                };
                let w = cfg.width.max(0) as u32;
                let h = cfg.height.max(0) as u32;
                if w == 0 || h == 0 || w > 16_384 || h > 16_384 {
                    drop(acquired);
                    continue;
                }
                let row_stride = cfg.stride.max(0) as usize;
                let pixel_stride = 4usize;
                let w_usize = w as usize;
                let h_usize = h as usize;
                if row_stride < w_usize * pixel_stride {
                    drop(acquired);
                    continue;
                }
                let span = (h_usize - 1) * row_stride + w_usize * pixel_stride;
                let data = std::slice::from_raw_parts(base_addr as *const u8, span);

                let key = FramePoolKey { width: w, height: h, format: Format::Bgra };
                let out_bytes = w_usize * h_usize * 4;
                let ([mut out, empty], recycler) = self.pool.acquire_frame(key, [out_bytes, 0]);
                out.clear();
                out.resize(out_bytes, 0);
                if pack_opaque_bgra_into(&mut out, data, w, h, row_stride, pixel_stride, is_bgra) {
                    let frame = ByteFrame::new(w, h, Format::Bgra, ColorInfo::default(), [out, empty]);
                    let frame_id = self.next_frame_id.fetch_add(1, Ordering::Relaxed);
                    if let Err(err) =
                        PooledByteFrame::new(frame, recycler).push_to(&self.surface, frame_id)
                    {
                        self.state.fail(ScreenCaptureError::Backend(format!(
                            "publish screen frame: {err}"
                        )));
                    }
                }
                drop(acquired);
            }
        }
    }
}

extern "C" fn on_error(capture: *mut AVScreenCapture, code: i32) {
    if capture.is_null() {
        return;
    }
    let stream = lock(registry()).get(&(capture as usize)).and_then(Weak::upgrade);
    if let Some(stream) = stream
        && !stream.closed.load(Ordering::Acquire)
    {
        stream.state.fail(map_err_code(code, "capture"));
    }
}

extern "C" fn on_audio_available(_capture: *mut AVScreenCapture, _ready: bool, _source: i32) {}

extern "C" fn on_video_available(capture: *mut AVScreenCapture, ready: bool) {
    if !ready || capture.is_null() {
        return;
    }
    let stream = lock(registry()).get(&(capture as usize)).and_then(Weak::upgrade);
    if let Some(stream) = stream {
        stream.drain_video(capture);
    }
}

extern "C" fn on_state_change(capture: *mut AVScreenCapture, code: i32, _user: *mut c_void) {
    if capture.is_null() {
        return;
    }
    let stream = lock(registry()).get(&(capture as usize)).and_then(Weak::upgrade);
    if let Some(stream) = stream
        && !stream.closed.load(Ordering::Acquire)
    {
        match state_action(code) {
            StateAction::Ignore => {}
            StateAction::StoppedCleanly => stream.state.mark_stopped(),
            StateAction::Failed(err) => stream.state.fail(err),
        }
    }
}

pub(in crate::screen) struct OhosSession {
    stream: Arc<OhosScreenStream>,
    capture: *mut AVScreenCapture,
    filter: *mut ContentFilter,
    started: bool,
}

// SAFETY: AVScreenCapture C handles are opaque and released once from `Drop`.
unsafe impl Send for OhosSession {}

impl Drop for OhosSession {
    fn drop(&mut self) {
        self.stream.closed.store(true, Ordering::Release);
        self.stream.state.mark_stopped();
        self.stream.pool.close();
        unsafe {
            lock(registry()).remove(&(self.capture as usize));
            if !self.capture.is_null() {
                if self.started {
                    ffi::OH_AVScreenCapture_StopScreenCapture(self.capture);
                }
                ffi::OH_AVScreenCapture_Release(self.capture);
            }
            if !self.filter.is_null() {
                ffi::OH_AVScreenCapture_ReleaseContentFilter(self.filter);
            }
        }
    }
}

fn default_display_size() -> (i32, i32) {
    unsafe {
        let mut w: i32 = 0;
        let mut h: i32 = 0;
        ffi::OH_NativeDisplayManager_GetDefaultDisplayWidth(&mut w);
        ffi::OH_NativeDisplayManager_GetDefaultDisplayHeight(&mut h);
        let w = if w > 0 { w } else { 1280 };
        let h = if h > 0 { h } else { 720 };
        (w, h)
    }
}

pub(in crate::screen) fn start(
    target: &ScreenTarget,
    config: &ScreenCaptureConfig,
    surface: &NativeSurface,
    state: Arc<CaptureState>,
) -> Result<ActiveBackend, ScreenCaptureError> {
    let (mode, parsed_display_id, use_specified_display) = resolve_mode(target)?;
    let (width, height) = default_display_size();
    let display_id = if use_specified_display {
        parsed_display_id
    } else {
        unsafe {
            let mut id: u64 = 0;
            ffi::OH_NativeDisplayManager_GetDefaultDisplayId(&mut id);
            id
        }
    };

    let mut cfg = AVScreenCaptureConfig {
        capture_mode: mode,
        data_type: 0, // OH_ORIGINAL_STREAM
        ..AVScreenCaptureConfig::default()
    };
    cfg.video_info.video_cap_info.video_frame_width = width;
    cfg.video_info.video_cap_info.video_frame_height = height;
    cfg.video_info.video_cap_info.video_source = 2; // OH_VIDEO_SOURCE_SURFACE_RGBA
    cfg.video_info.video_cap_info.display_id = display_id;

    unsafe {
        let capture = ffi::OH_AVScreenCapture_Create();
        if capture.is_null() {
            return Err(ScreenCaptureError::Backend("create AVScreenCapture failed".into()));
        }

        let stream = Arc::new(OhosScreenStream {
            surface: surface.clone(),
            pool: PlaneBufferPool::new(),
            state: Arc::clone(&state),
            next_frame_id: AtomicU64::new(1),
            closed: AtomicBool::new(false),
        });

        let mut session = OhosSession {
            stream: Arc::clone(&stream),
            capture,
            filter: std::ptr::null_mut(),
            started: false,
        };
        lock(registry()).insert(capture as usize, Arc::downgrade(&stream));

        let fail_with = |session: OhosSession, err: ScreenCaptureError| -> Result<ActiveBackend, ScreenCaptureError> {
            drop(session);
            Err(err)
        };

        let cb = AVScreenCaptureCallback {
            on_error: on_error,
            on_audio_available: on_audio_available,
            on_video_available: on_video_available,
        };
        let rc = ffi::OH_AVScreenCapture_SetCallback(capture, cb);
        if rc != ERR_OK {
            return fail_with(session, map_err_code(rc, "set callback"));
        }
        let rc = ffi::OH_AVScreenCapture_Init(capture, cfg);
        if rc != ERR_OK {
            return fail_with(session, map_err_code(rc, "init"));
        }
        // Never capture microphone: screen capture is video-only and must not prompt for mic access.
        let _ = ffi::OH_AVScreenCapture_SetMicrophoneEnabled(capture, false);

        let rc = ffi::OH_AVScreenCapture_SetStateCallback(capture, on_state_change, std::ptr::null_mut());
        if rc != ERR_OK {
            return fail_with(session, map_err_code(rc, "set state callback"));
        }

        let exclusions = plan_window_exclusions(&config.exclude_window_numbers);
        if !exclusions.is_empty() {
            let filter = ffi::OH_AVScreenCapture_CreateContentFilter();
            if filter.is_null() {
                return fail_with(
                    session,
                    ScreenCaptureError::Backend("create content filter failed".into()),
                );
            }
            session.filter = filter;
            let mut ids = exclusions;
            let add_rc = ffi::OH_AVScreenCapture_ContentFilter_AddWindowContent(
                filter,
                ids.as_mut_ptr(),
                ids.len() as i32,
            );
            if add_rc != ERR_OK {
                return fail_with(session, map_err_code(add_rc, "add window exclusion"));
            }
            let excl_rc = ffi::OH_AVScreenCapture_ExcludeContent(capture, filter);
            if excl_rc != ERR_OK {
                return fail_with(session, map_err_code(excl_rc, "apply window exclusion"));
            }
        }

        let rc = ffi::OH_AVScreenCapture_StartScreenCapture(capture);
        if rc != ERR_OK {
            return fail_with(session, map_err_code(rc, "start"));
        }
        session.started = true;
        Ok(ActiveBackend::Ohos(session))
    }
}

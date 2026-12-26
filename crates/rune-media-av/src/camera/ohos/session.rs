//! Live CameraKit session, receiver registry and NDK frame packing (OHOS targets only).

#![allow(unsafe_code)]

use super::ffi;
use super::profiles;
use super::ffi::{
    CAMERA_CONFLICT_CAMERA, CAMERA_DEVICE_DISABLED, CAMERA_DEVICE_PREEMPTED, CAMERA_FORMAT_YUV_420_SP,
    CAMERA_INVALID_ARGUMENT, CAMERA_OK, CAMERA_OPERATION_NOT_ALLOWED, CameraDeviceRaw, CameraManager,
    CameraOutputCapability, CameraProfile,
    CaptureSession, ImageReceiverNative, ImageReceiverOptions, ImageSize, PreviewOutput, CameraInput,
    ImageNative, NativeBuffer,
};
use super::super::{
    CameraConfig, CameraDevice, CameraError, CameraPosition, CaptureState, MediaPermission,
};
use crate::frame::ohos_pack::{PlaneView, pack_semiplanar_yuv_into, pack_yuv420_nv12_into};
use crate::frame::plane_pool::{FramePoolKey, PlaneBufferPool, PooledByteFrame};
use crate::lock::lock;
use crate::native_surface::{ByteFrame, ColorInfo, Format, Matrix, NativeSurface};
use rune_core::permission::{PermissionKind, PermissionState};
use std::collections::HashMap;
use std::ffi::{CStr, CString, c_void};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock, Weak};

pub(in crate::camera) const IS_SUPPORTED: bool = true;
/// `NATIVEBUFFER_PIXEL_FMT_YCRCB_420_SP` (NV21) from `native_buffer.h`.
const NATIVEBUFFER_PIXEL_FMT_YCRCB_420_SP: i32 = 25;

/// Active streams keyed by receiver pointer address (`usize` keeps the map `Send + Sync` without
/// trusting raw pointer lifetimes: each entry holds a `Weak`, upgraded before touching anything).
fn registry() -> &'static Mutex<HashMap<usize, Weak<OhosStream>>> {
    static REGISTRY: OnceLock<Mutex<HashMap<usize, Weak<OhosStream>>>> = OnceLock::new();
    REGISTRY.get_or_init(|| Mutex::new(HashMap::new()))
}

struct MappedPlane {
    buffer: *mut NativeBuffer,
    ptr: *mut u8,
    len: usize,
    row_stride: usize,
    pixel_stride: usize,
}

impl MappedPlane {
    /// Maps one component buffer of `image`. The returned pointer is borrowed from `image` (not
    /// refcount-incremented), so `Drop` only unmaps and never unreferences the buffer.
    unsafe fn map(image: *mut ImageNative, component: u32, default_pixel_stride: i32) -> Option<Self> {
        let mut buffer: *mut NativeBuffer = std::ptr::null_mut();
        if unsafe { ffi::OH_ImageNative_GetByteBuffer(image, component, &mut buffer) } != ffi::IMAGE_SUCCESS
            || buffer.is_null()
        {
            return None;
        }
        let mut size: usize = 0;
        if unsafe { ffi::OH_ImageNative_GetBufferSize(image, component, &mut size) } != ffi::IMAGE_SUCCESS
            || size == 0
        {
            return None;
        }
        let mut row_stride: i32 = 0;
        let row_rc = unsafe { ffi::OH_ImageNative_GetRowStride(image, component, &mut row_stride) };
        if row_rc != ffi::IMAGE_SUCCESS || row_stride <= 0 {
            return None;
        }
        let mut pixel_stride: i32 = 0;
        let px_rc = unsafe { ffi::OH_ImageNative_GetPixelStride(image, component, &mut pixel_stride) };
        if px_rc != ffi::IMAGE_SUCCESS || pixel_stride <= 0 {
            pixel_stride = default_pixel_stride;
        }
        let mut addr: *mut c_void = std::ptr::null_mut();
        if unsafe { ffi::OH_NativeBuffer_Map(buffer, &mut addr) } != 0 || addr.is_null() {
            return None;
        }
        Some(Self {
            buffer,
            ptr: addr as *mut u8,
            len: size,
            row_stride: row_stride as usize,
            pixel_stride: pixel_stride as usize,
        })
    }

    fn view(&self) -> PlaneView<'_> {
        // SAFETY: mapped above with `len` bytes and unmapped only on Drop after packing finishes.
        let data = unsafe { std::slice::from_raw_parts(self.ptr, self.len) };
        PlaneView { data, row_stride: self.row_stride, pixel_stride: self.pixel_stride }
    }
}

impl Drop for MappedPlane {
    fn drop(&mut self) {
        unsafe {
            ffi::OH_NativeBuffer_Unmap(self.buffer);
        }
    }
}

struct SingleBufferMap {
    buffer: *mut NativeBuffer,
    ptr: *mut u8,
    len: usize,
}

impl SingleBufferMap {
    /// Maps `buffer` without taking ownership of the reference (unmapped on Drop, never unreffed).
    unsafe fn map(buffer: *mut NativeBuffer, len: usize) -> Option<Self> {
        if buffer.is_null() || len == 0 {
            return None;
        }
        let mut addr: *mut c_void = std::ptr::null_mut();
        if unsafe { ffi::OH_NativeBuffer_Map(buffer, &mut addr) } != 0 || addr.is_null() {
            return None;
        }
        Some(Self {
            buffer,
            ptr: addr as *mut u8,
            len,
        })
    }

    fn slice(&self) -> &[u8] {
        unsafe { std::slice::from_raw_parts(self.ptr, self.len) }
    }
}

impl Drop for SingleBufferMap {
    fn drop(&mut self) {
        unsafe {
            ffi::OH_NativeBuffer_Unmap(self.buffer);
        }
    }
}

struct ImageGuard(*mut ImageNative);

impl Drop for ImageGuard {
    fn drop(&mut self) {
        unsafe {
            ffi::OH_ImageNative_Release(self.0);
        }
    }
}

struct OhosStream {
    surface: NativeSurface,
    pool: PlaneBufferPool,
    state: Arc<CaptureState>,
    next_frame_id: AtomicU64,
    closed: AtomicBool,
}

impl OhosStream {
    fn drain_latest(&self, receiver: *mut ImageReceiverNative) {
        if self.closed.load(Ordering::Acquire) || self.state.is_stopped() {
            return;
        }
        let mut image: *mut ImageNative = std::ptr::null_mut();
        if unsafe { ffi::OH_ImageReceiverNative_ReadLatestImage(receiver, &mut image) }
            != ffi::IMAGE_SUCCESS
            || image.is_null()
        {
            return;
        }
        let _image_guard = ImageGuard(image);

        let mut size = ImageSize { width: 0, height: 0 };
        if unsafe { ffi::OH_ImageNative_GetImageSize(image, &mut size) } != ffi::IMAGE_SUCCESS
            || size.width == 0
            || size.height == 0
            || size.width % 2 != 0
            || size.height % 2 != 0
        {
            return;
        }
        let (w, h) = (size.width, size.height);

        let mut nb_y: *mut NativeBuffer = std::ptr::null_mut();
        if unsafe { ffi::OH_ImageNative_GetByteBuffer(image, ffi::IMAGE_COMPONENT_Y, &mut nb_y) }
            != ffi::IMAGE_SUCCESS
            || nb_y.is_null()
        {
            return;
        }
        let mut buf_len: usize = 0;
        if unsafe { ffi::OH_ImageNative_GetBufferSize(image, ffi::IMAGE_COMPONENT_Y, &mut buf_len) }
            != ffi::IMAGE_SUCCESS
            || buf_len == 0
        {
            return;
        }
        let mut nb_u: *mut NativeBuffer = std::ptr::null_mut();
        let _ =
            unsafe { ffi::OH_ImageNative_GetByteBuffer(image, ffi::IMAGE_COMPONENT_U, &mut nb_u) };
        let mut nb_v: *mut NativeBuffer = std::ptr::null_mut();
        let _ =
            unsafe { ffi::OH_ImageNative_GetByteBuffer(image, ffi::IMAGE_COMPONENT_V, &mut nb_v) };

        let y_bytes = (w as usize).saturating_mul(h as usize);
        let uv_bytes = ((w / 2) as usize).saturating_mul((h / 2) as usize).saturating_mul(2);
        let key = FramePoolKey { width: w, height: h, format: Format::Nv12Video };
        let ([mut y_out, mut uv_out], recycler) = self.pool.acquire_frame(key, [y_bytes, uv_bytes]);
        y_out.clear();
        uv_out.clear();
        y_out.resize(y_bytes, 0);
        uv_out.resize(uv_bytes, 0);

        let packed_ok = if !nb_u.is_null() && (nb_u == nb_y || nb_v.is_null()) {
            // Single-buffer semi-planar layout (NV12 fmt 24 / NV21 fmt 25 in NATIVEBUFFER_PIXEL_FMT).
            let Some(mapped) = (unsafe { SingleBufferMap::map(nb_y, buf_len) }) else {
                return;
            };
            let mut cfg = ffi::NativeBufferConfig::default();
            unsafe { ffi::OH_NativeBuffer_GetConfig(nb_y, &mut cfg) };
            let mut row_stride = cfg.stride as usize;
            if row_stride < w as usize {
                let mut rs: i32 = 0;
                if unsafe { ffi::OH_ImageNative_GetRowStride(image, ffi::IMAGE_COMPONENT_Y, &mut rs) }
                    == ffi::IMAGE_SUCCESS
                    && rs > 0
                {
                    row_stride = rs as usize;
                }
            }
            let v_first = cfg.format == NATIVEBUFFER_PIXEL_FMT_YCRCB_420_SP;
            pack_semiplanar_yuv_into(
                &mut y_out,
                &mut uv_out,
                w,
                h,
                row_stride,
                mapped.slice(),
                v_first,
            )
        } else {
            // Distinct component NativeBuffers (planar I420 or separate U/V allocations).
            let Some(y_plane) = (unsafe { MappedPlane::map(image, ffi::IMAGE_COMPONENT_Y, 1) }) else {
                return;
            };
            let Some(u_plane) = (unsafe { MappedPlane::map(image, ffi::IMAGE_COMPONENT_U, 1) }) else {
                return;
            };
            let Some(v_plane) = (unsafe { MappedPlane::map(image, ffi::IMAGE_COMPONENT_V, 1) }) else {
                return;
            };
            pack_yuv420_nv12_into(
                &mut y_out,
                &mut uv_out,
                w,
                h,
                &y_plane.view(),
                &u_plane.view(),
                &v_plane.view(),
            )
        };
        if !packed_ok {
            return;
        }

        let frame = ByteFrame::new(
            w,
            h,
            Format::Nv12Video,
            ColorInfo { matrix: Matrix::Bt601, ..ColorInfo::default() },
            [y_out, uv_out],
        );
        let frame_id = self.next_frame_id.fetch_add(1, Ordering::Relaxed);
        if let Err(err) = PooledByteFrame::new(frame, recycler).push_to(&self.surface, frame_id) {
            self.state.fail(CameraError::Backend(format!(
                "publish camera frame: {err}"
            )));
        }
    }
}

extern "C" fn on_image_available(receiver: *mut ImageReceiverNative) {
    if receiver.is_null() {
        return;
    }
    let stream = lock(registry()).get(&(receiver as usize)).and_then(Weak::upgrade);
    if let Some(stream) = stream {
        stream.drain_latest(receiver);
    }
}

fn permission_state_to_media(state: PermissionState) -> MediaPermission {
    match state {
        PermissionState::Granted => MediaPermission::Granted,
        PermissionState::Denied => MediaPermission::Denied,
        PermissionState::Unknown => MediaPermission::Undetermined,
    }
}

pub(in crate::camera) fn permission() -> MediaPermission {
    permission_state_to_media(rune_core::permission::state(PermissionKind::Camera))
}

pub(in crate::camera) fn request_permission(
    callback: Box<dyn FnOnce(MediaPermission) + Send>,
) {
    rune_core::permission::request(PermissionKind::Camera, move |state| {
        callback(permission_state_to_media(state));
    });
}

fn map_camera_error(rc: i32, context: &str) -> CameraError {
    match rc {
        CAMERA_INVALID_ARGUMENT => {
            CameraError::InvalidConfig(format!("camera invalid argument during {context} (code {rc})"))
        }
        CAMERA_OPERATION_NOT_ALLOWED | CAMERA_DEVICE_DISABLED => {
            CameraError::PermissionDenied(format!("camera access denied during {context} (code {rc})"))
        }
        CAMERA_CONFLICT_CAMERA => {
            CameraError::Busy(format!("camera is busy during {context} (code {rc})"))
        }
        CAMERA_DEVICE_PREEMPTED => {
            CameraError::DeviceNotFound(format!("camera preempted during {context} (code {rc})"))
        }
        _ => CameraError::Backend(format!("camera {context} failed (code {rc})")),
    }
}

struct CameraList {
    mgr: *mut CameraManager,
    ptr: *mut CameraDeviceRaw,
    count: u32,
}

impl Drop for CameraList {
    fn drop(&mut self) {
        unsafe {
            if !self.ptr.is_null() {
                ffi::OH_CameraManager_DeleteSupportedCameras(self.mgr, self.ptr, self.count);
            }
        }
    }
}

fn with_manager<T>(f: impl FnOnce(*mut CameraManager) -> Result<T, CameraError>) -> Result<T, CameraError> {
    unsafe {
        let mut mgr: *mut CameraManager = std::ptr::null_mut();
        let rc = ffi::OH_Camera_GetCameraManager(&mut mgr);
        if rc != CAMERA_OK || mgr.is_null() {
            return Err(map_camera_error(rc, "get manager"));
        }
        let out = f(mgr);
        ffi::OH_Camera_DeleteCameraManager(mgr);
        out
    }
}

fn query_devices(mgr: *mut CameraManager) -> Result<CameraList, CameraError> {
    unsafe {
        let mut ptr: *mut CameraDeviceRaw = std::ptr::null_mut();
        let mut count: u32 = 0;
        let rc = ffi::OH_CameraManager_GetSupportedCameras(mgr, &mut ptr, &mut count);
        if rc != CAMERA_OK {
            return Err(map_camera_error(rc, "enumerate devices"));
        }
        Ok(CameraList { mgr, ptr, count })
    }
}

fn device_id(raw: &CameraDeviceRaw) -> String {
    if raw.camera_id.is_null() {
        String::new()
    } else {
        unsafe { CStr::from_ptr(raw.camera_id) }.to_string_lossy().into_owned()
    }
}

pub(in crate::camera) fn list_devices() -> Vec<CameraDevice> {
    with_manager(|mgr| {
        let list = query_devices(mgr)?;
        if list.ptr.is_null() || list.count == 0 {
            return Ok(Vec::new());
        }
        let raws = unsafe { std::slice::from_raw_parts(list.ptr, list.count as usize) };
        let positions: Vec<i32> = raws.iter().map(|d| d.camera_position).collect();
        let default_idx = profiles::default_device_index(&positions);
        let mut out = Vec::with_capacity(raws.len());
        for (idx, raw) in raws.iter().enumerate() {
            let id = device_id(raw);
            if id.is_empty() {
                continue;
            }
            let pos = profiles::position_from_raw(raw.camera_position);
            let label = match pos {
                CameraPosition::Front => "Front Camera",
                CameraPosition::Back => "Back Camera",
                _ => "Camera",
            };
            out.push(CameraDevice::new(id, label, Some(idx) == default_idx, pos));
        }
        Ok(out)
    })
    .unwrap_or_default()
}

#[derive(Default)]
struct RawHandles {
    input: *mut CameraInput,
    session: *mut CaptureSession,
    preview: *mut PreviewOutput,
    receiver: *mut ImageReceiverNative,
}

// SAFETY: raw handles are only dereferenced inside `teardown` (called once) or `start` setup.
unsafe impl Send for RawHandles {}

impl RawHandles {
    unsafe fn teardown(&mut self, registered: bool) {
        unsafe {
            if registered && !self.receiver.is_null() {
                lock(registry()).remove(&(self.receiver as usize));
                ffi::OH_ImageReceiverNative_Off(self.receiver);
            }
            if !self.session.is_null() {
                ffi::OH_CaptureSession_Stop(self.session);
            }
            if !self.preview.is_null() {
                ffi::OH_PreviewOutput_Stop(self.preview);
            }
            if !self.input.is_null() {
                ffi::OH_CameraInput_Close(self.input);
            }
            if !self.preview.is_null() {
                ffi::OH_PreviewOutput_Release(self.preview);
            }
            if !self.session.is_null() {
                ffi::OH_CaptureSession_Release(self.session);
            }
            if !self.input.is_null() {
                ffi::OH_CameraInput_Release(self.input);
            }
            if !self.receiver.is_null() {
                ffi::OH_ImageReceiverNative_Release(self.receiver);
            }
        }
    }
}

pub(in crate::camera) struct OhosSession {
    stream: Arc<OhosStream>,
    mgr: *mut CameraManager,
    handles: Mutex<Option<RawHandles>>,
    registered: bool,
}

// SAFETY: CameraKit NDK handles are opaque C pointers designed for cross-thread use; `teardown`
// releases them once and `closed` guards callback work against use-after-close.
unsafe impl Send for OhosSession {}

impl Drop for OhosSession {
    fn drop(&mut self) {
        self.stream.closed.store(true, Ordering::Release);
        self.stream.pool.close();
        if let Some(mut handles) = lock(&self.handles).take() {
            unsafe { handles.teardown(self.registered) };
        }
        unsafe {
            ffi::OH_Camera_DeleteCameraManager(self.mgr);
        }
    }
}

fn pick_profile(
    mgr: *mut CameraManager,
    raw_dev: &CameraDeviceRaw,
    config: &CameraConfig,
) -> Result<CameraProfile, CameraError> {
    unsafe {
        let mut cap: *mut CameraOutputCapability = std::ptr::null_mut();
        let rc = ffi::OH_CameraManager_GetSupportedCameraOutputCapability(mgr, raw_dev, &mut cap);
        if rc != CAMERA_OK || cap.is_null() {
            return Err(map_camera_error(rc, "query output capability"));
        }
        struct CapGuard {
            mgr: *mut CameraManager,
            cap: *mut CameraOutputCapability,
        }
        impl Drop for CapGuard {
            fn drop(&mut self) {
                unsafe {
                    ffi::OH_CameraManager_DeleteSupportedCameraOutputCapability(self.mgr, self.cap);
                }
            }
        }
        let _guard = CapGuard { mgr, cap };

        let mut yuv_sizes = Vec::new();
        let mut yuv_profiles = Vec::new();
        for idx in 0..(*cap).preview_profiles_size as usize {
            let pptr = *(*cap).preview_profiles.add(idx);
            if pptr.is_null() {
                continue;
            }
            let prof = *pptr;
            if prof.format == CAMERA_FORMAT_YUV_420_SP
                && prof.size.width % 2 == 0
                && prof.size.height % 2 == 0
            {
                yuv_sizes.push((prof.size.width, prof.size.height));
                yuv_profiles.push(prof);
            }
        }
        let chosen_idx = profiles::choose_profile_index(&yuv_sizes, config.width, config.height)
            .ok_or_else(|| {
                CameraError::Unsupported("camera reports no YUV420 preview profile".into())
            })?;
        Ok(yuv_profiles[chosen_idx])
    }
}

pub(in crate::camera) fn start(
    config: &CameraConfig,
    surface: &NativeSurface,
    state: Arc<CaptureState>,
) -> Result<OhosSession, CameraError> {
    if permission() != MediaPermission::Granted {
        return Err(CameraError::PermissionDenied(
            "camera permission is not granted; call Camera::request_permission first".into(),
        ));
    }

    // SAFETY: manager handle is owned by `OhosSession` on success and deleted after all child
    // session/input/preview handles are released in `Drop`.
    let mgr = unsafe {
        let mut mgr: *mut CameraManager = std::ptr::null_mut();
        let rc = ffi::OH_Camera_GetCameraManager(&mut mgr);
        if rc != CAMERA_OK || mgr.is_null() {
            return Err(map_camera_error(rc, "get manager"));
        }
        mgr
    };

    let result = start_with_manager(mgr, config, surface, state);
    match result {
        Ok((stream, handles, registered)) => {
            Ok(OhosSession { stream, mgr, handles: Mutex::new(Some(handles)), registered })
        }
        Err(err) => {
            unsafe {
                ffi::OH_Camera_DeleteCameraManager(mgr);
            }
            Err(err)
        }
    }
}

fn start_with_manager(
    mgr: *mut CameraManager,
    config: &CameraConfig,
    surface: &NativeSurface,
    state: Arc<CaptureState>,
) -> Result<(Arc<OhosStream>, RawHandles, bool), CameraError> {
    let list = query_devices(mgr)?;
    if list.ptr.is_null() || list.count == 0 {
        return Err(CameraError::DeviceNotFound("no camera devices found".into()));
    }
    let raws = unsafe { std::slice::from_raw_parts(list.ptr, list.count as usize) };
    let target_idx = if let Some(want_id) = config.device_id.as_deref() {
        raws.iter()
            .position(|d| device_id(d) == want_id)
            .ok_or_else(|| CameraError::DeviceNotFound(format!("camera device '{want_id}' not found")))?
    } else {
        let positions: Vec<i32> = raws.iter().map(|d| d.camera_position).collect();
        profiles::default_device_index(&positions).unwrap_or(0)
    };
    let raw_dev = &raws[target_idx];
    let profile = pick_profile(mgr, raw_dev, config)?;

    let mut handles = RawHandles::default();
    let mut registered = false;

    let setup_result: Result<Arc<OhosStream>, CameraError> = (|| unsafe {
        let rc = ffi::OH_CameraManager_CreateCameraInput(mgr, raw_dev, &mut handles.input);
        if rc != CAMERA_OK || handles.input.is_null() {
            return Err(map_camera_error(rc, "create input"));
        }

        let mut options: *mut ImageReceiverOptions = std::ptr::null_mut();
        let mut rc = ffi::OH_ImageReceiverOptions_Create(&mut options);
        if rc == ffi::IMAGE_SUCCESS && !options.is_null() {
            rc = ffi::OH_ImageReceiverOptions_SetSize(
                options,
                ImageSize { width: profile.size.width, height: profile.size.height },
            );
        }
        if rc == ffi::IMAGE_SUCCESS {
            rc = ffi::OH_ImageReceiverOptions_SetCapacity(options, 8);
        }
        if rc == ffi::IMAGE_SUCCESS {
            rc = ffi::OH_ImageReceiverNative_Create(options, &mut handles.receiver);
        }
        if !options.is_null() {
            ffi::OH_ImageReceiverOptions_Release(options);
        }
        if rc != ffi::IMAGE_SUCCESS || handles.receiver.is_null() {
            return Err(CameraError::Backend(format!(
                "create camera image receiver failed (code {rc})"
            )));
        }

        let mut surface_id: u64 = 0;
        if ffi::OH_ImageReceiverNative_GetReceivingSurfaceId(handles.receiver, &mut surface_id)
            != ffi::IMAGE_SUCCESS
        {
            return Err(CameraError::Backend("get camera receiver surface id failed".into()));
        }
        let surface_id_cstr = CString::new(surface_id.to_string())
            .map_err(|_| CameraError::Backend("invalid surface id string".into()))?;

        let stream = Arc::new(OhosStream {
            surface: surface.clone(),
            pool: PlaneBufferPool::new(),
            state: Arc::clone(&state),
            next_frame_id: AtomicU64::new(1),
            closed: AtomicBool::new(false),
        });
        lock(registry()).insert(handles.receiver as usize, Arc::downgrade(&stream));
        registered = true;
        if ffi::OH_ImageReceiverNative_On(handles.receiver, on_image_available) != ffi::IMAGE_SUCCESS
        {
            return Err(CameraError::Backend("register camera frame callback failed".into()));
        }

        let rc = ffi::OH_CameraManager_CreateCaptureSession(mgr, &mut handles.session);
        if rc != CAMERA_OK || handles.session.is_null() {
            return Err(map_camera_error(rc, "create capture session"));
        }
        let rc = ffi::OH_CameraManager_CreatePreviewOutput(
            mgr,
            &profile,
            surface_id_cstr.as_ptr(),
            &mut handles.preview,
        );
        if rc != CAMERA_OK || handles.preview.is_null() {
            return Err(map_camera_error(rc, "create preview output"));
        }

        // Standard CameraKit NDK order: open input before session configuration.
        let rc = ffi::OH_CameraInput_Open(handles.input);
        if rc != CAMERA_OK {
            return Err(map_camera_error(rc, "open camera input"));
        }
        let rc = ffi::OH_CaptureSession_BeginConfig(handles.session);
        if rc != CAMERA_OK {
            return Err(map_camera_error(rc, "begin session config"));
        }
        let rc = ffi::OH_CaptureSession_AddInput(handles.session, handles.input);
        if rc != CAMERA_OK {
            return Err(map_camera_error(rc, "add camera input"));
        }
        let rc = ffi::OH_CaptureSession_AddPreviewOutput(handles.session, handles.preview);
        if rc != CAMERA_OK {
            return Err(map_camera_error(rc, "add preview output"));
        }
        let rc = ffi::OH_CaptureSession_CommitConfig(handles.session);
        if rc != CAMERA_OK {
            return Err(map_camera_error(rc, "commit session config"));
        }
        let rc = ffi::OH_CaptureSession_Start(handles.session);
        if rc != CAMERA_OK {
            return Err(map_camera_error(rc, "start capture session"));
        }
        if let Some(fps) = config.fps {
            let _ = ffi::OH_PreviewOutput_SetFrameRate(handles.preview, fps as i32, fps as i32);
        }
        Ok(stream)
    })();

    match setup_result {
        Ok(stream) => Ok((stream, handles, registered)),
        Err(err) => {
            unsafe { handles.teardown(registered) };
            Err(err)
        }
    }
}

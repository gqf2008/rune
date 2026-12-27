//! Raw OpenHarmony CameraKit / ImageReceiver / NativeBuffer C ABI declarations and layout locks.

#![allow(non_camel_case_types, non_snake_case, dead_code)]

use std::ffi::{c_char, c_void};

pub type CameraManager = c_void;
pub type CameraDevice = c_void;
pub type CameraInput = c_void;
pub type CaptureSession = c_void;
pub type PreviewOutput = c_void;
pub type ImageReceiverOptions = c_void;
pub type ImageReceiverNative = c_void;
pub type ImageNative = c_void;
pub type NativeBuffer = c_void;

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CameraSize {
    pub width: u32,
    pub height: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CameraProfile {
    pub format: i32,
    pub size: CameraSize,
}

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct CameraOutputCapability {
    pub preview_profiles: *mut *mut CameraProfile,
    pub preview_profiles_size: u32,
    pub photo_profiles: *mut c_void,
    pub photo_profiles_size: u32,
    pub video_profiles: *mut c_void,
    pub video_profiles_size: u32,
    pub metadata_profiles: *mut c_void,
    pub metadata_profiles_size: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct CameraDeviceRaw {
    pub camera_id: *mut c_char,
    pub camera_position: i32,
    pub camera_type: i32,
    pub connection_type: i32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ImageSize {
    pub width: u32,
    pub height: u32,
}

pub const CAMERA_OK: i32 = 0;
pub const CAMERA_INVALID_ARGUMENT: i32 = 7400101;
pub const CAMERA_OPERATION_NOT_ALLOWED: i32 = 7400102;
pub const CAMERA_CONFLICT_CAMERA: i32 = 7400107;
pub const CAMERA_DEVICE_DISABLED: i32 = 7400108;
pub const CAMERA_DEVICE_PREEMPTED: i32 = 7400109;

pub const CAMERA_POSITION_BACK: i32 = 1;
pub const CAMERA_POSITION_FRONT: i32 = 2;
pub const CAMERA_FORMAT_YUV_420_SP: i32 = 1003;
pub const CAMERA_FORMAT_RGBA_8888: i32 = 3;

/// `OHOS_IMAGE_COMPONENT_FORMAT_*` values from `image_mdk.h`.
pub const IMAGE_COMPONENT_Y: u32 = 1;
pub const IMAGE_COMPONENT_U: u32 = 2;
pub const IMAGE_COMPONENT_V: u32 = 3;
pub const IMAGE_SUCCESS: i32 = 0;

const _: () = {
    assert!(std::mem::size_of::<CameraSize>() == 8);
    assert!(std::mem::size_of::<CameraProfile>() == 12);
    assert!(std::mem::size_of::<CameraOutputCapability>() == 64);
    assert!(std::mem::size_of::<CameraDeviceRaw>() == 24);
    assert!(std::mem::size_of::<ImageSize>() == 8);
};

pub type ImageArrivalCallback = extern "C" fn(*mut ImageReceiverNative);

#[link(name = "ohcamera")]
unsafe extern "C" {
    pub fn OH_Camera_GetCameraManager(out: *mut *mut CameraManager) -> i32;
    pub fn OH_Camera_DeleteCameraManager(mgr: *mut CameraManager) -> i32;

    pub fn OH_CameraManager_GetSupportedCameras(
        mgr: *mut CameraManager,
        cameras: *mut *mut CameraDeviceRaw,
        size: *mut u32,
    ) -> i32;
    pub fn OH_CameraManager_DeleteSupportedCameras(
        mgr: *mut CameraManager,
        cameras: *mut CameraDeviceRaw,
        size: u32,
    ) -> i32;
    pub fn OH_CameraManager_GetSupportedCameraOutputCapability(
        mgr: *mut CameraManager,
        camera: *const CameraDeviceRaw,
        out: *mut *mut CameraOutputCapability,
    ) -> i32;
    pub fn OH_CameraManager_DeleteSupportedCameraOutputCapability(
        mgr: *mut CameraManager,
        cap: *mut CameraOutputCapability,
    ) -> i32;
    pub fn OH_CameraManager_CreateCameraInput(
        mgr: *mut CameraManager,
        camera: *const CameraDeviceRaw,
        out: *mut *mut CameraInput,
    ) -> i32;
    pub fn OH_CameraManager_CreateCaptureSession(
        mgr: *mut CameraManager,
        out: *mut *mut CaptureSession,
    ) -> i32;
    pub fn OH_CameraManager_CreatePreviewOutput(
        mgr: *mut CameraManager,
        profile: *const CameraProfile,
        surface_id: *const c_char,
        out: *mut *mut PreviewOutput,
    ) -> i32;

    pub fn OH_CameraInput_Open(input: *mut CameraInput) -> i32;
    pub fn OH_CameraInput_Close(input: *mut CameraInput) -> i32;
    pub fn OH_CameraInput_Release(input: *mut CameraInput) -> i32;

    pub fn OH_CaptureSession_BeginConfig(session: *mut CaptureSession) -> i32;
    pub fn OH_CaptureSession_AddInput(session: *mut CaptureSession, input: *mut CameraInput) -> i32;
    pub fn OH_CaptureSession_AddPreviewOutput(
        session: *mut CaptureSession,
        output: *mut PreviewOutput,
    ) -> i32;
    pub fn OH_CaptureSession_CommitConfig(session: *mut CaptureSession) -> i32;
    pub fn OH_CaptureSession_Start(session: *mut CaptureSession) -> i32;
    pub fn OH_CaptureSession_Stop(session: *mut CaptureSession) -> i32;
    pub fn OH_CaptureSession_Release(session: *mut CaptureSession) -> i32;

    pub fn OH_PreviewOutput_Start(output: *mut PreviewOutput) -> i32;
    pub fn OH_PreviewOutput_Stop(output: *mut PreviewOutput) -> i32;
    pub fn OH_PreviewOutput_Release(output: *mut PreviewOutput) -> i32;
}

#[link(name = "image_receiver")]
unsafe extern "C" {
    pub fn OH_ImageReceiverOptions_Create(out: *mut *mut ImageReceiverOptions) -> i32;
    pub fn OH_ImageReceiverOptions_SetSize(options: *mut ImageReceiverOptions, size: ImageSize) -> i32;
    pub fn OH_ImageReceiverOptions_SetCapacity(options: *mut ImageReceiverOptions, capacity: i32) -> i32;
    pub fn OH_ImageReceiverOptions_Release(options: *mut ImageReceiverOptions) -> i32;

    pub fn OH_ImageReceiverNative_Create(
        options: *mut ImageReceiverOptions,
        out: *mut *mut ImageReceiverNative,
    ) -> i32;
    pub fn OH_ImageReceiverNative_GetReceivingSurfaceId(
        receiver: *mut ImageReceiverNative,
        surface_id: *mut u64,
    ) -> i32;
    pub fn OH_ImageReceiverNative_ReadLatestImage(
        receiver: *mut ImageReceiverNative,
        out: *mut *mut ImageNative,
    ) -> i32;
    pub fn OH_ImageReceiverNative_On(
        receiver: *mut ImageReceiverNative,
        callback: ImageArrivalCallback,
    ) -> i32;
    pub fn OH_ImageReceiverNative_Off(receiver: *mut ImageReceiverNative) -> i32;
    pub fn OH_ImageReceiverNative_Release(receiver: *mut ImageReceiverNative) -> i32;
}

#[link(name = "ohimage")]
unsafe extern "C" {
    pub fn OH_ImageNative_GetImageSize(image: *mut ImageNative, size: *mut ImageSize) -> i32;
    pub fn OH_ImageNative_GetByteBuffer(
        image: *mut ImageNative,
        component_type: u32,
        out: *mut *mut NativeBuffer,
    ) -> i32;
    pub fn OH_ImageNative_GetBufferSize(
        image: *mut ImageNative,
        component_type: u32,
        size: *mut usize,
    ) -> i32;
    pub fn OH_ImageNative_GetRowStride(
        image: *mut ImageNative,
        component_type: u32,
        stride: *mut i32,
    ) -> i32;
    pub fn OH_ImageNative_GetPixelStride(
        image: *mut ImageNative,
        component_type: u32,
        stride: *mut i32,
    ) -> i32;
    pub fn OH_ImageNative_Release(image: *mut ImageNative) -> i32;
}

#[link(name = "native_buffer")]
unsafe extern "C" {
    pub fn OH_NativeBuffer_Map(buffer: *mut NativeBuffer, vir_addr: *mut *mut c_void) -> i32;
    pub fn OH_NativeBuffer_GetConfig(buffer: *mut NativeBuffer, config: *mut NativeBufferConfig);
    pub fn OH_NativeBuffer_Unmap(buffer: *mut NativeBuffer) -> i32;
}

#[link(name = "ohcamera")]
unsafe extern "C" {
    pub fn OH_PreviewOutput_SetFrameRate(
        output: *mut PreviewOutput,
        min_fps: i32,
        max_fps: i32,
    ) -> i32;
}

#[repr(C)]
#[derive(Default, Clone, Copy, Debug)]
pub struct NativeBufferConfig {
    pub width: i32,
    pub height: i32,
    pub format: i32,
    pub usage: i32,
    pub stride: i32,
}

const _: () = assert!(std::mem::size_of::<NativeBufferConfig>() == 20);

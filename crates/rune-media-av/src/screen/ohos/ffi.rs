//! Raw OpenHarmony AVScreenCapture / NativeBuffer / DisplayManager C ABI declarations and layout locks.

#![allow(non_camel_case_types, non_snake_case, dead_code)]

use std::ffi::c_void;

pub type AVScreenCapture = c_void;
pub type ContentFilter = c_void;
pub type NativeBuffer = c_void;

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct AudioCaptureInfo {
    pub audio_sample_rate: i32,
    pub audio_channels: i32,
    pub audio_source: i32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct AudioEncInfo {
    pub audio_bit_rate: i32,
    pub audio_codec_format: i32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct AudioInfo {
    pub mic_cap_info: AudioCaptureInfo,
    pub inner_cap_info: AudioCaptureInfo,
    pub audio_enc_info: AudioEncInfo,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct VideoCaptureInfo {
    pub display_id: u64,
    pub mission_ids: *mut i32,
    pub mission_ids_len: i32,
    pub video_frame_width: i32,
    pub video_frame_height: i32,
    pub video_source: i32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct VideoEncInfo {
    pub video_codec: i32,
    pub video_bit_rate: i32,
    pub video_frame_rate: i32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct VideoInfo {
    pub video_cap_info: VideoCaptureInfo,
    pub video_enc_info: VideoEncInfo,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct RecorderInfo {
    pub url: *mut i8,
    pub url_len: u32,
    pub file_format: i32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct AVScreenCaptureConfig {
    pub capture_mode: i32,
    pub data_type: i32,
    pub audio_info: AudioInfo,
    pub video_info: VideoInfo,
    pub recorder_info: RecorderInfo,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct Plane {
    pub offset: u64,
    pub row_stride: u32,
    pub column_stride: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct Planes {
    pub plane_count: u32,
    pub planes: [Plane; 4],
}

pub type OnError = extern "C" fn(*mut AVScreenCapture, i32);
pub type OnAudioAvailable = extern "C" fn(*mut AVScreenCapture, bool, i32);
pub type OnVideoAvailable = extern "C" fn(*mut AVScreenCapture, bool);
pub type OnStateChange = extern "C" fn(*mut AVScreenCapture, i32, *mut c_void);

#[repr(C)]
#[derive(Clone, Copy)]
pub struct AVScreenCaptureCallback {
    pub on_error: OnError,
    pub on_audio_available: OnAudioAvailable,
    pub on_video_available: OnVideoAvailable,
}

const _: () = {
    assert!(std::mem::size_of::<AudioCaptureInfo>() == 12);
    assert!(std::mem::size_of::<AudioInfo>() == 32);
    assert!(std::mem::size_of::<VideoCaptureInfo>() == 32);
    assert!(std::mem::size_of::<VideoEncInfo>() == 12);
    assert!(std::mem::size_of::<VideoInfo>() == 48);
    assert!(std::mem::size_of::<RecorderInfo>() == 16);
    assert!(std::mem::size_of::<AVScreenCaptureConfig>() == 104);
    assert!(std::mem::size_of::<Rect>() == 16);
    assert!(std::mem::size_of::<Plane>() == 16);
    assert!(std::mem::size_of::<Planes>() == 72);
    assert!(std::mem::size_of::<AVScreenCaptureCallback>() == 24);
};

pub const CAPTURE_OK: i32 = 0;

#[link(name = "native_avscreen_capture")]
unsafe extern "C" {
    pub fn OH_AVScreenCapture_Create() -> *mut AVScreenCapture;
    pub fn OH_AVScreenCapture_Init(
        capture: *mut AVScreenCapture,
        config: AVScreenCaptureConfig,
    ) -> i32;
    pub fn OH_AVScreenCapture_StartScreenCapture(capture: *mut AVScreenCapture) -> i32;
    pub fn OH_AVScreenCapture_StopScreenCapture(capture: *mut AVScreenCapture) -> i32;
    pub fn OH_AVScreenCapture_Release(capture: *mut AVScreenCapture) -> i32;
    pub fn OH_AVScreenCapture_SetCallback(
        capture: *mut AVScreenCapture,
        callback: AVScreenCaptureCallback,
    ) -> i32;
    pub fn OH_AVScreenCapture_SetStateCallback(
        capture: *mut AVScreenCapture,
        callback: OnStateChange,
        user_data: *mut c_void,
    ) -> i32;
    pub fn OH_AVScreenCapture_SetMicrophoneEnabled(
        capture: *mut AVScreenCapture,
        is_microphone: bool,
    ) -> i32;
    pub fn OH_AVScreenCapture_AcquireVideoBuffer(
        capture: *mut AVScreenCapture,
        fence: *mut i32,
        timestamp: *mut i64,
        region: *mut Rect,
    ) -> *mut NativeBuffer;
    pub fn OH_AVScreenCapture_ReleaseVideoBuffer(capture: *mut AVScreenCapture) -> i32;
    pub fn OH_AVScreenCapture_CreateContentFilter() -> *mut ContentFilter;
    pub fn OH_AVScreenCapture_ReleaseContentFilter(filter: *mut ContentFilter) -> i32;
    pub fn OH_AVScreenCapture_ContentFilter_AddWindowContent(
        filter: *mut ContentFilter,
        window_ids: *mut i32,
        window_count: i32,
    ) -> i32;
    pub fn OH_AVScreenCapture_ExcludeContent(
        capture: *mut AVScreenCapture,
        filter: *mut ContentFilter,
    ) -> i32;
}

#[link(name = "native_buffer")]
unsafe extern "C" {
    pub fn OH_NativeBuffer_GetConfig(buffer: *mut NativeBuffer, config: *mut NativeBufferConfig);
    pub fn OH_NativeBuffer_MapPlanes(
        buffer: *mut NativeBuffer,
        vir_addr: *mut *mut c_void,
        out_planes: *mut Planes,
    ) -> i32;
    pub fn OH_NativeBuffer_Unmap(buffer: *mut NativeBuffer) -> i32;
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct NativeBufferConfig {
    pub width: i32,
    pub height: i32,
    pub format: i32,
    pub usage: i32,
    pub stride: i32,
}

const _: () = {
    assert!(std::mem::size_of::<NativeBufferConfig>() == 20);
};

#[link(name = "native_display_manager")]
unsafe extern "C" {
    pub fn OH_NativeDisplayManager_GetDefaultDisplayWidth(display_width: *mut i32) -> i32;
    pub fn OH_NativeDisplayManager_GetDefaultDisplayHeight(display_height: *mut i32) -> i32;
    pub fn OH_NativeDisplayManager_GetDefaultDisplayId(display_id: *mut u64) -> i32;
}

//! OpenHarmony CameraKit NDK camera backend (`libohcamera.so` + ImageReceiver).
//!
//! Captures `CAMERA_FORMAT_YUV_420_SP` preview profiles into an `OH_ImageReceiverNative` surface,
//! packs per-component Y/U/V buffers (queried explicitly by component type so NV12 and NV21 memory
//! layouts both produce correct interleaved UV) into pooled NV12 `ByteFrame` planes, and pushes
//! them into [`NativeSurface`](crate::NativeSurface) from the receiver callback thread. All heavy
//! objects live behind `Arc`/`Weak` with raw pointers accessed only inside the session owner or
//! callback argument, so teardown racing an in-flight callback is use-after-free free.

mod profiles;

#[cfg(target_env = "ohos")]
#[allow(unsafe_code)]
mod ffi;

#[cfg(target_env = "ohos")]
#[allow(unsafe_code)]
mod session;

#[cfg(target_env = "ohos")]
pub(in crate::camera) use session::{IS_SUPPORTED, list_devices, permission, request_permission, start, OhosSession};

#[cfg(test)]
mod tests;

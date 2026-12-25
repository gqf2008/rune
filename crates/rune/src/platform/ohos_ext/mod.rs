//! OpenHarmony host services (hardware input, haptics, deep links, native file/photo pickers)
//! shared by `platform::ohos` C ABI exports and `embed::ohos::OhosLayerHost`. Pure translation
//! and serialization logic compiles on host test targets so it is unit-testable off-device.

#[cfg(target_env = "ohos")]
pub(crate) mod c_abi;
pub(crate) mod haptics;
pub(crate) mod input;
pub(crate) mod links;
pub(crate) mod network;
pub(crate) mod picker;

#[cfg(test)]
mod tests;

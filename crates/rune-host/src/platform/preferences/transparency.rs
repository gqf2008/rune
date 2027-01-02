//! Platform `reduced_transparency` readers, presets, and deterministic parsers.

/// `RUNE_REDUCE_TRANSPARENCY=1`: [`super::reduced_transparency`] on, for captures and checks.
#[doc(hidden)] pub fn reduced_transparency_preset() -> bool {
    #[cfg(not(any(test, feature = "test-hooks")))]
    {
        static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
        *ON.get_or_init(|| std::env::var_os("RUNE_REDUCE_TRANSPARENCY").is_some_and(|v| v == "1"))
    }
    #[cfg(any(test, feature = "test-hooks"))]
    {
        std::env::var_os("RUNE_REDUCE_TRANSPARENCY").is_some_and(|v| v == "1")
    }
}

/// Decodes Windows' `HKCU\Software\Microsoft\Windows\CurrentVersion\Themes\Personalize`
/// `EnableTransparency` DWORD: `0` means transparency effects are off (reduce transparency);
/// `1` or a missing value means transparency effects are on.
#[cfg(any(test, feature = "test-hooks", target_os = "windows"))]
#[doc(hidden)] pub fn windows_enable_transparency_is_reduced(value: Option<u32>) -> bool {
    value == Some(0)
}

#[cfg(target_os = "windows")]
#[doc(hidden)] pub fn read_windows() -> bool {
    #[cfg(feature = "windows-system-material")]
    if let Some(enabled) = crate::window::shell_hooks::system_material_windows_advanced_effects_if_started() {
        return !enabled;
    }
    let val = rune_core::win_reg::CURRENT_USER
        .open(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize")
        .ok()
        .and_then(|key| crate::platform::win32::win_com::read_u32_lossless(&key, "EnableTransparency"));
    windows_enable_transparency_is_reduced(val)
}

/// Maps Android's `WindowManager.isCrossWindowBlurEnabled()` (API 31+) to Rune's
/// `reduced_transparency` preference. Cross-window blur only controls whether windows may blur
/// content behind them (and is disabled by battery saver or on unsupported devices), so it never
/// counts as an accessibility request to disable in-window `backdrop_blur`.
#[cfg(any(test, feature = "test-hooks", target_os = "android"))]
#[doc(hidden)] pub fn android_cross_window_blur_is_reduced(_blur_enabled: Option<bool>) -> bool {
    false
}

#[cfg(target_os = "android")]
static ANDROID_REDUCED_TRANSPARENCY: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

/// Updates Android's cached `reduced_transparency` flag pushed from `dev.rune.RuneView`.
#[cfg(target_os = "android")]
#[doc(hidden)] pub fn set_android_reduced_transparency(reduced: bool) {
    ANDROID_REDUCED_TRANSPARENCY.store(reduced, std::sync::atomic::Ordering::Relaxed);
}

#[cfg(target_os = "android")]
#[doc(hidden)] pub fn read_android() -> bool {
    ANDROID_REDUCED_TRANSPARENCY.load(std::sync::atomic::Ordering::Relaxed)
}

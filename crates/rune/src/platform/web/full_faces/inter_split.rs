//! Browser driver for lazily loading the bundled cut-Inter fallback faces from a split Wasm chunk.
//!
//! Under `web-inter-split` + `embedded-sans` + `--cfg rune_wasm_split` on
//! `wasm32-unknown-unknown` (without `web-platform-text`), emits a `.rune_split_points` boundary
//! named `rune-inter-fallback` whose entry initializes the cached cut-Inter `FontBlob`s and
//! advances the global font epoch. In all other builds, `install` is a zero-cost no-op.

#[cfg(all(
    target_arch = "wasm32",
    target_os = "unknown",
    rune_wasm_split,
    feature = "web-inter-split",
    feature = "embedded-sans",
    not(feature = "web-platform-text"),
))]
mod imp {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};

    const CHUNK_NAME: &str = "rune-inter-fallback";
    const SECTION_ENTRY: &[u8; 61] =
        b"__rune_split_impl_rune_inter_fallback_v1\trune-inter-fallback\n";

    static STARTED: AtomicBool = AtomicBool::new(false);

    #[allow(unsafe_code)]
    const _: () = {
        #[used]
        #[unsafe(link_section = ".rune_split_points")]
        static __RUNE_SPLIT_POINT: [u8; 61] = *SECTION_ENTRY;
        #[used]
        #[unsafe(export_name = "__rune_split_guard_rune_inter_fallback_v1")]
        static __RUNE_SPLIT_UNIQUE_GUARD: u8 = 0;
    };

    /// Split-chunk entrypoint initializing the bundled cut-Inter fallback `FontBlob`s.
    ///
    /// # Safety
    /// Must only be invoked by `crate::split::loader::__call_sync_split::<()>` with a valid,
    /// non-null, aligned `MaybeUninit<()>` out-pointer after the `rune-inter-fallback` chunk loads.
    #[doc(hidden)]
    #[allow(unsafe_code, dead_code)]
    #[inline(never)]
    #[unsafe(export_name = "__rune_split_impl_rune_inter_fallback_v1")]
    pub unsafe extern "C" fn __rune_split_impl_rune_inter_fallback_v1(
        out: *mut core::ffi::c_void,
    ) -> *mut core::ffi::c_void {
        crate::text::full_faces::install_cut_inter();
        // SAFETY: caller provides an exclusively writable `MaybeUninit<()>` slot.
        unsafe {
            out.cast::<()>().write(());
        }
        core::ptr::null_mut()
    }

    async fn load_inter_chunk() -> Result<(), crate::split::SplitError> {
        #[allow(unsafe_code)]
        // SAFETY: `__rune_split_impl_rune_inter_fallback_v1` is the matching zero-arg `()` split
        // entrypoint registered in `.rune_split_points` under `CHUNK_NAME`.
        let fut = unsafe {
            crate::split::loader::__call_sync_split::<()>(CHUNK_NAME, {
                unsafe extern "C" {
                    #[link_name = "__rune_split_impl_rune_inter_fallback_v1"]
                    fn __rune_split_import(
                        args: *mut core::ffi::c_void,
                    ) -> *mut core::ffi::c_void;
                }
                __rune_split_import
            })
        };
        fut.await
    }

    /// Installs the one-shot loader hook that fetches and instantiates `rune-inter-fallback` the
    /// first time a text system needs the bundled cut-Inter fallback faces.
    pub(in super::super) fn install(wake: Arc<dyn Fn() + Send + Sync>) {
        crate::text::full_faces::set_cut_inter_loader(Arc::new(move || {
            if STARTED.swap(true, Ordering::AcqRel) {
                return;
            }
            let wake = Arc::clone(&wake);
            rune_core::web_promise::spawn_local(async move {
                match load_inter_chunk().await {
                    Ok(()) => wake(),
                    Err(err) => {
                        web_sys::console::warn_1(
                            &format!("rune: failed to load {CHUNK_NAME} chunk: {err}").into(),
                        );
                    }
                }
            });
        }));
    }
}

#[cfg(not(all(
    target_arch = "wasm32",
    target_os = "unknown",
    rune_wasm_split,
    feature = "web-inter-split",
    feature = "embedded-sans",
    not(feature = "web-platform-text"),
)))]
mod imp {
    use std::sync::Arc;

    #[inline(always)]
    pub(in super::super) fn install(_wake: Arc<dyn Fn() + Send + Sync>) {}
}

pub(super) use imp::install;

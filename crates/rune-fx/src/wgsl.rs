//! Embedded WGSL shader sources (`wgsl_gen.rs.inc`).
//!
//! - Full non-`wasm32` (and `test`) builds embed raw LF `src/shaders/*.wgsl` via `include_str!`.
//! - `wasm32` embeds comment- and whitespace-stripped literals matching
//!   `rune_render_core::wgsl_minify::minify` (so `CLIP` stays byte-identical to
//!   `rune-render-core`'s minified `clip.wgsl` for linker `.rodata` merging).
//! - Compiler-free direct native builds (Apple with `metal-backend`, Windows, Linux, and Android
//!   without `wgsl-compiler` or `metal-wgsl-compiler`, outside `#[cfg(test)]`) emit pre-hashed
//!   `"b3:<64-hex>"` BLAKE3 sentinels decoded directly by `rune-gpu`'s precompiled archives,
//!   omitting `CLIP`, `COMMON`, and raw `.wgsl` text.

include!("wgsl_gen.rs.inc");

// Per-pipeline `#[cold] #[inline(never)]` accessors keep each WGSL literal's relocation inside its
// own function so `rune split --profile` can move unused effect shaders into cold chunks.
// `black_box` stops LLVM IPSCCP from folding constant `&'static str` returns into callers under
// fat LTO.
macro_rules! wgsl_accessor {
    ($(#[$meta:meta])* $fn_name:ident => $const_name:ident) => {
        $(#[$meta])*
        #[cold]
        #[inline(never)]
        pub(crate) fn $fn_name() -> &'static str {
            core::hint::black_box($const_name)
        }
    };
}

// Crate-local copy of `crates/rune/src/shaders/clip.wgsl` (kept byte-identical by
// `tests::clip_wgsl_matches_rune`) so `rune-fx` builds without reaching outside its crate root
// under name-version vendoring (e.g. Nix `importCargoLock`) or `cargo package`, while keeping
// `rune-fx` free of a runtime dependency on `rune`.
wgsl_accessor!(
    #[cfg(not(all(any(all(target_vendor = "apple", feature = "metal-backend", not(feature = "metal-wgsl-compiler"), not(feature = "wgsl-compiler")), all(target_os = "windows", not(feature = "wgsl-compiler")), all(any(target_os = "linux", target_os = "android"), not(feature = "wgsl-compiler"))), not(test))))]
    clip => CLIP
);
wgsl_accessor!(
    #[cfg(not(all(any(all(target_vendor = "apple", feature = "metal-backend", not(feature = "metal-wgsl-compiler"), not(feature = "wgsl-compiler")), all(target_os = "windows", not(feature = "wgsl-compiler")), all(any(target_os = "linux", target_os = "android"), not(feature = "wgsl-compiler"))), not(test))))]
    common => COMMON
);
wgsl_accessor!(glow => GLOW);
wgsl_accessor!(pulse => PULSE);
wgsl_accessor!(electric => ELECTRIC);
wgsl_accessor!(fire => FIRE);
wgsl_accessor!(distort => DISTORT);
wgsl_accessor!(motion => MOTION);
wgsl_accessor!(extras => EXTRAS);
wgsl_accessor!(fill => FILL);
wgsl_accessor!(mip => MIP);
wgsl_accessor!(blur => BLUR);
wgsl_accessor!(firesim => FIRESIM);

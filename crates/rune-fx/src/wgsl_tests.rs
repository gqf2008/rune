//! Parity and split-boundary checks for `rune-fx`'s per-pipeline WGSL accessors.

use crate::pack::KINDS;
use crate::{pipes, wgsl};

#[test]
fn per_pipeline_accessors_match_embedded_wgsl() {
    let expected = [
        ("glow", wgsl::GLOW, wgsl::glow as fn() -> &'static str),
        ("pulse", wgsl::PULSE, wgsl::pulse as fn() -> &'static str),
        ("electric", wgsl::ELECTRIC, wgsl::electric as fn() -> &'static str),
        ("fire", wgsl::FIRE, wgsl::fire as fn() -> &'static str),
        ("distort", wgsl::DISTORT, wgsl::distort as fn() -> &'static str),
        ("motion", wgsl::MOTION, wgsl::motion as fn() -> &'static str),
        ("extras", wgsl::EXTRAS, wgsl::extras as fn() -> &'static str),
        ("fill", wgsl::FILL, wgsl::fill as fn() -> &'static str),
    ];
    assert_eq!(expected.len(), KINDS);
    for (kind, (name, raw, accessor)) in expected.into_iter().enumerate() {
        assert_eq!(pipes::NAMES[kind], name);
        assert_eq!(accessor(), raw, "accessor mismatch for {name}");
        assert_eq!(pipes::source(kind), raw, "pipes::source({kind}) mismatch for {name}");
    }
    assert_eq!(wgsl::clip(), wgsl::CLIP);
    assert_eq!(wgsl::common(), wgsl::COMMON);
    assert_eq!(wgsl::mip(), wgsl::MIP);
    assert_eq!(wgsl::blur(), wgsl::BLUR);
    assert_eq!(wgsl::firesim(), wgsl::FIRESIM);
}

#[test]
fn wgsl_accessors_stay_outlined_without_shared_source_table() {
    let wgsl_src = include_str!("wgsl.rs").replace("\r\n", "\n");
    assert!(wgsl_src.contains("#[cold]\n        #[inline(never)]"));
    assert!(wgsl_src.contains("core::hint::black_box($const_name)"));

    let pipes_src = include_str!("pipes.rs").replace("\r\n", "\n");
    assert!(!pipes_src.contains("const SOURCES:"), "pipes.rs must not hold a shared WGSL table");
    assert!(pipes_src.contains("source: fn() -> &'static str"), "Passes must defer WGSL lookup");
}

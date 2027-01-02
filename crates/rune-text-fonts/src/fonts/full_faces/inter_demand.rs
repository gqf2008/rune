//! Demand-driven trigger for web's full Inter faces (`FILES`).
//!
//! When a web build with `embedded-sans` registers the bundled cut-Inter faces as a fallback
//! (because the app did not supply its own `"Inter"`), full Inter faces are fetched after Frame 1
//! only once a cut-Inter run contains a code point outside `scripts/web-fonts.sh`'s `first`
//! subset (excluding `\t`/`\n`/`\r`), or once shaped text falls through to any other face (another
//! registered font, `.notdef`, or `platform_face`) on a run whose explicit un-suffixed family
//! names `"Inter"`.

#[cfg(any(
    all(target_arch = "wasm32", target_os = "unknown", feature = "embedded-sans"),
    any(test, feature = "test-hooks"),
))]
use std::sync::atomic::{AtomicBool, Ordering};
#[cfg(any(
    all(target_arch = "wasm32", target_os = "unknown", feature = "embedded-sans"),
    any(test, feature = "test-hooks"),
))]
use std::sync::{Arc, Mutex};
#[cfg(any(
    all(target_arch = "wasm32", target_os = "unknown", feature = "embedded-sans"),
    any(test, feature = "test-hooks"),
))]
use std::ops::{ControlFlow, Range};

use crate::fonts::FontState;
use crate::fonts::shaped_runs::ShapedLayoutRuns;

/// Callback invoked when bundled cut-Inter demand latches after the web host is ready to fetch.
#[cfg(any(
    all(target_arch = "wasm32", target_os = "unknown", feature = "embedded-sans"),
    any(test, feature = "test-hooks"),
))]
#[doc(hidden)]
pub type EmbeddedInterFetcher = Arc<dyn Fn() + Send + Sync>;

/// One-shot demand latch and optional post-Frame-1 fetch hook for the bundled cut-Inter faces.
#[cfg(any(
    all(target_arch = "wasm32", target_os = "unknown", feature = "embedded-sans"),
    any(test, feature = "test-hooks"),
))]
pub struct EmbeddedInterDemand {
    requested: AtomicBool,
    fetcher: Mutex<Option<EmbeddedInterFetcher>>,
}

#[cfg(any(
    all(target_arch = "wasm32", target_os = "unknown", feature = "embedded-sans"),
    any(test, feature = "test-hooks"),
))]
impl EmbeddedInterDemand {
    pub const fn new() -> Self {
        Self {
            requested: AtomicBool::new(false),
            fetcher: Mutex::new(None),
        }
    }

    #[inline]
    pub fn is_requested(&self) -> bool {
        self.requested.load(Ordering::Relaxed)
    }

    /// Latches demand once. Returns `true` on the first transition and invokes any installed
    /// fetch hook outside the lock.
    pub fn request(&self) -> bool {
        if self
            .requested
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Relaxed)
            .is_err()
        {
            return false;
        }
        let hook = self.fetcher.lock().unwrap_or_else(|e| e.into_inner()).clone();
        if let Some(hook) = hook {
            hook();
        }
        true
    }

    /// Installs `hook` for late demand, or invokes it immediately outside the lock when demand
    /// already latched during Frame 1.
    pub fn set_fetcher(&self, hook: EmbeddedInterFetcher) {
        let already_requested = {
            let mut slot = self.fetcher.lock().unwrap_or_else(|e| e.into_inner());
            *slot = Some(Arc::clone(&hook));
            self.requested.load(Ordering::Acquire)
        };
        if already_requested {
            hook();
        }
    }
}

/// Process-wide demand latch for the bundled cut-Inter faces on web.
#[cfg(all(target_arch = "wasm32", target_os = "unknown", feature = "embedded-sans"))]
static EMBEDDED_INTER: EmbeddedInterDemand = EmbeddedInterDemand::new();

/// The full faces' files, which a web build serves beside its `app.js`.
#[cfg(all(target_arch = "wasm32", target_os = "unknown", feature = "embedded-sans"))]
#[doc(hidden)]
pub const FILES: &[&str] = &["Inter-Regular.ttf", "Inter-Medium.ttf", "Inter-SemiBold.ttf"];

/// Latches demand for the full Inter faces once shaped text uses cut-Inter or names Inter.
#[cfg(all(target_arch = "wasm32", target_os = "unknown", feature = "embedded-sans"))]
pub fn request_embedded_inter() -> bool {
    EMBEDDED_INTER.request()
}

/// Installs the post-Frame-1 fetch hook invoked when cut-Inter demand latches (or immediately
/// if demand already latched during Frame 1).
#[cfg(all(target_arch = "wasm32", target_os = "unknown", feature = "embedded-sans"))]
#[doc(hidden)]
pub fn set_embedded_inter_fetcher(hook: EmbeddedInterFetcher) {
    EMBEDDED_INTER.set_fetcher(hook);
}

/// Whether shaped text has demanded the full Inter faces.
#[cfg(all(target_arch = "wasm32", target_os = "unknown", feature = "embedded-sans"))]
#[doc(hidden)]
pub fn embedded_inter() -> bool {
    EMBEDDED_INTER.is_requested()
}

/// Process-wide demand latch for the lazy `rune-inter-fallback` cut-Inter split chunk on web.
#[cfg(all(target_arch = "wasm32", target_os = "unknown", feature = "embedded-sans"))]
static CUT_INTER_DEMAND: EmbeddedInterDemand = EmbeddedInterDemand::new();

/// Set once [`install_cut_inter`] initializes the cached cut-Inter blobs from the split chunk.
#[cfg(all(target_arch = "wasm32", target_os = "unknown", feature = "embedded-sans"))]
static CUT_INTER_INSTALLED: AtomicBool = AtomicBool::new(false);

/// Installs the browser loader hook invoked when deferred cut-Inter demand latches (or immediately
/// if demand already latched before the hook was installed).
#[cfg(all(target_arch = "wasm32", target_os = "unknown", feature = "embedded-sans"))]
#[doc(hidden)]
pub fn set_cut_inter_loader(hook: EmbeddedInterFetcher) {
    CUT_INTER_DEMAND.set_fetcher(hook);
}

/// Initializes the bundled cut-Inter `FontBlob`s from inside the `rune-inter-fallback` split
/// chunk and advances the global font epoch so live `TextSystem`s register them on their next sync.
#[cfg(all(target_arch = "wasm32", target_os = "unknown", feature = "embedded-sans"))]
#[doc(hidden)]
#[cold]
#[inline(never)]
pub fn install_cut_inter() {
    let _ = crate::fonts::default_fonts::init_embedded_inter_blobs();
    CUT_INTER_INSTALLED.store(true, Ordering::Release);
    crate::fonts::families::bump_global_font_epoch();
}

impl FontState {
    /// Clears bundled cut-Inter tracking once full or app-supplied `"Inter"` faces replace it.
    #[inline]
    pub(crate) fn clear_embedded_inter(&mut self) {
        self.has_embedded_inter = false;
        self.embedded_inter_pending = false;
    }

    /// Whether the lazy `rune-inter-fallback` split chunk has installed cut-Inter blobs that this
    /// text system has not yet registered.
    #[inline]
    pub(crate) fn cut_inter_behind(&self) -> bool {
        #[cfg(all(target_arch = "wasm32", target_os = "unknown", feature = "embedded-sans"))]
        {
            !self.isolated
                && self.embedded_inter_pending
                && self.has_embedded_inter
                && CUT_INTER_INSTALLED.load(Ordering::Acquire)
        }
        #[cfg(not(all(target_arch = "wasm32", target_os = "unknown", feature = "embedded-sans")))]
        {
            false
        }
    }

    /// Registers cut-Inter blobs installed by the lazy `rune-inter-fallback` split chunk.
    #[inline]
    pub(crate) fn follow_cut_inter(&mut self) -> bool {
        #[cfg(all(target_arch = "wasm32", target_os = "unknown", feature = "embedded-sans"))]
        {
            if !self.cut_inter_behind() {
                return false;
            }
            let Some(blobs) = crate::fonts::default_fonts::ready_embedded_inter_blobs() else {
                return false;
            };
            self.materialize_embedded_inter_from_blobs(blobs)
        }
        #[cfg(not(all(target_arch = "wasm32", target_os = "unknown", feature = "embedded-sans")))]
        {
            false
        }
    }

    /// Registers deferred cut-Inter synchronously (or requests the `rune-inter-fallback` split
    /// chunk) when the configured sans slot explicitly selects `"Inter"` or names no registered
    /// family, keeping mono-only `AppSpec::fonts` apps drawing in Inter on Frame 1 while leaving
    /// apps with their own registered UI sans font untouched.
    #[inline]
    pub fn maybe_materialize_embedded_inter_for_sans_slot(&mut self) -> bool {
        #[cfg(any(
            all(target_arch = "wasm32", target_os = "unknown", feature = "embedded-sans"),
            any(test, feature = "test-hooks"),
        ))]
        {
            if self.embedded_inter_pending
                && self.has_embedded_inter
                && self.css_list_prefers_inter(&self.families.0, true)
            {
                return self.ensure_embedded_inter_or_request();
            }
        }
        false
    }

    /// Test helper simulating arrival of the `rune-inter-fallback` split chunk on a pending
    /// `FontState` after `init_embedded_inter_blobs` has populated the cached handles.
    #[cfg(any(test, feature = "test-hooks"))]
    pub fn materialize_ready_embedded_inter_for_test(&mut self) -> bool {
        let Some(blobs) = crate::fonts::default_fonts::ready_embedded_inter_blobs() else {
            return false;
        };
        self.materialize_embedded_inter_from_blobs(blobs)
    }

    #[cfg(any(
        all(target_arch = "wasm32", target_os = "unknown", feature = "embedded-sans"),
        any(test, feature = "test-hooks"),
    ))]
    #[cold]
    #[inline(never)]
    fn materialize_embedded_inter_from_blobs(
        &mut self,
        blobs: &[crate::fonts::blob::FontBlob; crate::fonts::default_fonts::EMBEDDED_INTER_COUNT],
    ) -> bool {
        if !self.embedded_inter_pending || !self.has_embedded_inter {
            return false;
        }
        let declared = crate::fonts::face_weights::declared_snapshot();
        if let Some(shared) = self.shared_fonts.clone() {
            let state = shared.faces_applied.lock().unwrap_or_else(|e| e.into_inner());
            if state.replaced_inter {
                drop(state);
                self.clear_embedded_inter();
                return false;
            }
            if self
                .family_aliases
                .resolve_id(&self.fonts, crate::fonts::default_fonts::BUNDLED_INTER_FAMILY)
                .is_none()
            {
                let _ = crate::fonts::default_fonts::register_embedded_inter_blobs_into(
                    &mut self.fonts,
                    blobs,
                    declared,
                );
                shared.bump_mutation_epoch();
            }
        } else if self
            .family_aliases
            .resolve_id(&self.fonts, crate::fonts::default_fonts::BUNDLED_INTER_FAMILY)
            .is_none()
        {
            let _ = crate::fonts::default_fonts::register_embedded_inter_blobs_into(
                &mut self.fonts,
                blobs,
                declared,
            );
        }
        self.embedded_inter_pending = false;
        self.fallbacks.clear_color_family_cache();
        self.drop_shaped();
        self.sync_fonts_gauge();
        true
    }

    #[cfg(any(
        all(target_arch = "wasm32", target_os = "unknown", feature = "embedded-sans"),
        any(test, feature = "test-hooks"),
    ))]
    #[cold]
    #[inline(never)]
    fn ensure_embedded_inter_or_request(&mut self) -> bool {
        #[cfg(any(test, feature = "test-hooks"))]
        if let Some(local_cut) = self.local_cut_inter.as_deref() {
            local_cut.request();
            return false;
        }
        #[cfg(all(
            target_arch = "wasm32",
            target_os = "unknown",
            rune_wasm_split,
            feature = "web-inter-split",
        ))]
        {
            if let Some(blobs) = crate::fonts::default_fonts::ready_embedded_inter_blobs() {
                return self.materialize_embedded_inter_from_blobs(blobs);
            }
            #[cfg(feature = "embedded-sans")]
            if !self.isolated {
                CUT_INTER_DEMAND.request();
            }
            false
        }
        #[cfg(not(all(
            target_arch = "wasm32",
            target_os = "unknown",
            rune_wasm_split,
            feature = "web-inter-split",
        )))]
        {
            let blobs = crate::fonts::default_fonts::init_embedded_inter_blobs();
            self.materialize_embedded_inter_from_blobs(blobs)
        }
    }

    #[cfg(any(
        all(target_arch = "wasm32", target_os = "unknown", feature = "embedded-sans"),
        any(test, feature = "test-hooks"),
    ))]
    fn latch_full_inter_demand(&self) {
        #[cfg(any(test, feature = "test-hooks"))]
        if let Some(local) = self.local_embedded_inter.as_deref() {
            local.request();
            return;
        }
        #[cfg(all(target_arch = "wasm32", target_os = "unknown", feature = "embedded-sans"))]
        if !self.isolated {
            request_embedded_inter();
        }
    }

    /// Inspects a freshly shaped `layout`, materializing or requesting deferred cut-Inter on the
    /// first fallback and latching full-Inter demand if any visible cut-Inter run contains a
    /// character outside the `web/first` subset or fell through to any other face while the caller
    /// explicitly named `"Inter"`.
    #[cfg(any(
        all(target_arch = "wasm32", target_os = "unknown", feature = "embedded-sans"),
        any(test, feature = "test-hooks"),
    ))]
    pub fn check_embedded_inter_demand(
        &mut self,
        layout: &impl ShapedLayoutRuns,
        text: &str,
        style: rune_core::tok::TextStyle,
        spans: &[rune_text_types::Span],
        flat_styles: &[rune_text_types::SpanStyle],
    ) {
        if !self.has_embedded_inter {
            return;
        }
        if self.embedded_inter_pending {
            if self.layout_needs_cut_inter(layout, text, style, spans, flat_styles)
                && self.ensure_embedded_inter_or_request()
            {
                // Cut-Inter was just registered synchronously; the caller re-shapes this layout
                // and runs this check again against the registered cut-Inter faces.
                return;
            }
            // While cut-Inter is deferred or its split chunk is still loading, only latch full
            // Inter demand for explicit-Inter runs containing characters outside `web/first`.
            if self.layout_pending_demands_full_inter(layout, text, style, spans, flat_styles) {
                self.latch_full_inter_demand();
            }
            return;
        }
        #[cfg(any(test, feature = "test-hooks"))]
        if let Some(local) = self.local_embedded_inter.as_deref() {
            if !local.is_requested()
                && self.layout_demands_embedded_inter(layout, text, style, spans, flat_styles)
            {
                local.request();
            }
            return;
        }
        #[cfg(all(target_arch = "wasm32", target_os = "unknown", feature = "embedded-sans"))]
        {
            if self.isolated || embedded_inter() {
                return;
            }
            if self.layout_demands_embedded_inter(layout, text, style, spans, flat_styles) {
                request_embedded_inter();
            }
        }
        #[cfg(not(all(target_arch = "wasm32", target_os = "unknown", feature = "embedded-sans")))]
        {
            let _ = (layout, text, style, spans, flat_styles);
        }
    }

    #[cfg(not(any(
        all(target_arch = "wasm32", target_os = "unknown", feature = "embedded-sans"),
        any(test, feature = "test-hooks"),
    )))]
    #[inline]
    pub fn check_embedded_inter_demand(
        &mut self,
        _layout: &impl ShapedLayoutRuns,
        _text: &str,
        _style: rune_core::tok::TextStyle,
        _spans: &[rune_text_types::Span],
        _flat_styles: &[rune_text_types::SpanStyle],
    ) {
    }

    #[cfg(any(
        all(target_arch = "wasm32", target_os = "unknown", feature = "embedded-sans"),
        any(test, feature = "test-hooks"),
    ))]
    fn layout_needs_cut_inter(
        &self,
        layout: &impl ShapedLayoutRuns,
        text: &str,
        style: rune_core::tok::TextStyle,
        spans: &[rune_text_types::Span],
        flat_styles: &[rune_text_types::SpanStyle],
    ) -> bool {
        if text.is_empty() {
            return false;
        }
        let mut needed = false;
        layout.for_each_visible_run(|range, _font_size, _blob, _index| {
            if !range.is_empty()
                && range.start < text.len()
                && self.explicit_family_prefers_inter(range.start, style, spans, flat_styles)
            {
                needed = true;
                return ControlFlow::Break(());
            }
            ControlFlow::Continue(())
        });
        if needed {
            return true;
        }
        #[cfg(all(target_arch = "wasm32", target_os = "unknown", feature = "web-browser"))]
        let is_platform: fn(u64) -> bool = crate::fonts::platform_face::is_blob;
        #[cfg(not(all(target_arch = "wasm32", target_os = "unknown", feature = "web-browser")))]
        let is_platform: fn(u64) -> bool = |_| false;
        layout.for_each_uncovered_range(is_platform, |range| {
            let start = range.start.min(text.len());
            let end = range.end.min(text.len());
            if start < end
                && text.is_char_boundary(start)
                && text.is_char_boundary(end)
                && self.run_can_fall_back_to_inter(start, style, spans, flat_styles)
                && text[start..end]
                    .chars()
                    .any(|c| !matches!(c, '\t' | '\n' | '\r') && is_embedded_inter_first_char(c))
            {
                needed = true;
                return ControlFlow::Break(());
            }
            ControlFlow::Continue(())
        });
        needed
    }

    #[cfg(any(
        all(target_arch = "wasm32", target_os = "unknown", feature = "embedded-sans"),
        any(test, feature = "test-hooks"),
    ))]
    fn layout_pending_demands_full_inter(
        &self,
        layout: &impl ShapedLayoutRuns,
        text: &str,
        style: rune_core::tok::TextStyle,
        spans: &[rune_text_types::Span],
        flat_styles: &[rune_text_types::SpanStyle],
    ) -> bool {
        if text.is_empty() {
            return false;
        }
        let mut demanded = false;
        layout.for_each_visible_run(|range, _font_size, _blob, _index| {
            if !range.is_empty()
                && range.start < text.len()
                && run_needs_full_inter(text, range.clone())
                && self.explicit_family_names_inter(range.start, style, spans, flat_styles)
            {
                demanded = true;
                return ControlFlow::Break(());
            }
            ControlFlow::Continue(())
        });
        demanded
    }

    #[cfg(any(
        all(target_arch = "wasm32", target_os = "unknown", feature = "embedded-sans"),
        any(test, feature = "test-hooks"),
    ))]
    fn css_list_prefers_inter(&self, list: &str, fallback_to_inter: bool) -> bool {
        for entry in crate::fonts::css::FontFamilyName::parse_css_list(list).flatten() {
            let crate::fonts::css::FontFamilyName::Named(name) = entry else {
                continue;
            };
            if name.eq_ignore_ascii_case(crate::fonts::default_fonts::BUNDLED_INTER_FAMILY) {
                return true;
            }
            if self.family_aliases.resolve_id(&self.fonts, &name).is_some() {
                return false;
            }
        }
        fallback_to_inter
    }

    #[cfg(any(
        all(target_arch = "wasm32", target_os = "unknown", feature = "embedded-sans"),
        any(test, feature = "test-hooks"),
    ))]
    fn explicit_family_prefers_inter(
        &self,
        at: usize,
        style: rune_core::tok::TextStyle,
        spans: &[rune_text_types::Span],
        flat_styles: &[rune_text_types::SpanStyle],
    ) -> bool {
        match resolve_run_family(at, style, spans, flat_styles) {
            RunFamily::Sans => self.css_list_prefers_inter(&self.families.0, true),
            RunFamily::Mono => self.css_list_prefers_inter(&self.families.1, false),
            RunFamily::Named(list) => self.css_list_prefers_inter(list, false),
        }
    }

    #[cfg(any(
        all(target_arch = "wasm32", target_os = "unknown", feature = "embedded-sans"),
        any(test, feature = "test-hooks"),
    ))]
    fn run_can_fall_back_to_inter(
        &self,
        at: usize,
        style: rune_core::tok::TextStyle,
        spans: &[rune_text_types::Span],
        flat_styles: &[rune_text_types::SpanStyle],
    ) -> bool {
        match resolve_run_family(at, style, spans, flat_styles) {
            RunFamily::Sans => true,
            RunFamily::Mono => self.slot_names_inter(true),
            RunFamily::Named(list) => css_list_names_inter(list),
        }
    }

    #[cfg(any(
        all(target_arch = "wasm32", target_os = "unknown", feature = "embedded-sans"),
        any(test, feature = "test-hooks"),
    ))]
    fn layout_demands_embedded_inter(
        &self,
        layout: &impl ShapedLayoutRuns,
        text: &str,
        style: rune_core::tok::TextStyle,
        spans: &[rune_text_types::Span],
        flat_styles: &[rune_text_types::SpanStyle],
    ) -> bool {
        if text.is_empty() {
            return false;
        }
        let mut demanded = false;
        layout.for_each_visible_run(|range, _font_size, blob, _index| {
            if crate::fonts::default_fonts::is_embedded_inter_blob_id(blob.id()) {
                if run_needs_full_inter(text, range) {
                    demanded = true;
                    return ControlFlow::Break(());
                }
                return ControlFlow::Continue(());
            }
            // Run resolved to a non-Inter face (another registered font such as bundled
            // IBM Plex Mono, `.notdef`, or web `platform_face`): promote to full Inter
            // whenever the caller's explicit un-suffixed family names `"Inter"`.
            if !range.is_empty()
                && range.start < text.len()
                && self.explicit_family_names_inter(range.start, style, spans, flat_styles)
            {
                demanded = true;
                return ControlFlow::Break(());
            }
            ControlFlow::Continue(())
        });
        demanded
    }

    #[cfg(any(
        all(target_arch = "wasm32", target_os = "unknown", feature = "embedded-sans"),
        any(test, feature = "test-hooks"),
    ))]
    fn slot_names_inter(&self, mono: bool) -> bool {
        if !mono {
            return css_list_names_inter(&self.families.0);
        }
        if css_list_names_inter(&self.families.1) {
            return true;
        }
        !cfg!(all(target_arch = "wasm32", target_os = "unknown", feature = "web-browser"))
            && self.slot_system_mono[1]
            && self.system_mono.as_deref().unwrap_or_default().is_empty()
            && !crate::fonts::css::FontFamilyName::parse_css_list(&self.families.1)
                .flatten()
                .any(|f| matches!(f, crate::fonts::css::FontFamilyName::Named(_)))
            && css_list_names_inter(&self.families.0)
    }

    #[cfg(any(
        all(target_arch = "wasm32", target_os = "unknown", feature = "embedded-sans"),
        any(test, feature = "test-hooks"),
    ))]
    fn explicit_family_names_inter(
        &self,
        at: usize,
        style: rune_core::tok::TextStyle,
        spans: &[rune_text_types::Span],
        flat_styles: &[rune_text_types::SpanStyle],
    ) -> bool {
        match resolve_run_family(at, style, spans, flat_styles) {
            RunFamily::Sans => self.slot_names_inter(false),
            RunFamily::Mono => self.slot_names_inter(true),
            RunFamily::Named(list) => css_list_names_inter(list),
        }
    }
}

#[cfg(any(
    all(target_arch = "wasm32", target_os = "unknown", feature = "embedded-sans"),
    any(test, feature = "test-hooks"),
))]
enum RunFamily<'a> {
    Sans,
    Mono,
    Named(&'a str),
}

#[cfg(any(
    all(target_arch = "wasm32", target_os = "unknown", feature = "embedded-sans"),
    any(test, feature = "test-hooks"),
))]
fn resolve_run_family<'a>(
    at: usize,
    style: rune_core::tok::TextStyle,
    spans: &[rune_text_types::Span],
    flat_styles: &'a [rune_text_types::SpanStyle],
) -> RunFamily<'a> {
    if let Some(span_family) = flat_styles
        .iter()
        .rfind(|s| {
            s.span_family().is_some()
                && (s.start() as usize) <= at
                && at < (s.end() as usize)
        })
        .and_then(rune_text_types::SpanStyle::span_family)
    {
        return match span_family {
            rune_text_types::SpanFamily::Sans => RunFamily::Sans,
            rune_text_types::SpanFamily::Mono | rune_text_types::SpanFamily::SystemMono => {
                RunFamily::Mono
            }
            rune_text_types::SpanFamily::Named(list) => RunFamily::Named(list),
        };
    }
    if spans
        .iter()
        .any(|s| s.mono && s.start < s.end && (s.start as usize) <= at && at < (s.end as usize))
    {
        return RunFamily::Mono;
    }
    match style.family {
        rune_core::tok::Family::Sans => RunFamily::Sans,
        rune_core::tok::Family::Mono | rune_core::tok::Family::SystemMono => RunFamily::Mono,
        rune_core::tok::Family::Named(list) => RunFamily::Named(list),
    }
}

/// Exact inclusive Unicode ranges from `first='...'` in `scripts/web-fonts.sh`, matching the
/// three bundled `assets/web/first/Inter-{Regular,Medium,SemiBold}.ttf` faces (the same three
/// weights shipped in `FILES`, subset with `--layout-features='*'`).
#[cfg(any(
    all(target_arch = "wasm32", target_os = "unknown", feature = "embedded-sans"),
    any(test, feature = "test-hooks"),
))]
const EMBEDDED_INTER_FIRST_RANGES: &[(u32, u32)] = &[
    (0x0020, 0x007E),
    (0x00A0, 0x017F),
    (0x0192, 0x0192),
    (0x0218, 0x021B),
    (0x02C6, 0x02DD),
    (0x0370, 0x03FF),
    (0x0400, 0x045F),
    (0x0490, 0x0491),
    (0x2000, 0x206F),
    (0x20AC, 0x20AC),
    (0x2122, 0x2122),
    (0x2190, 0x2193),
    (0x21A9, 0x21A9),
    (0x21E7, 0x21E7),
    (0x2212, 0x2212),
    (0x2303, 0x2303),
    (0x2318, 0x2318),
    (0x2325, 0x2325),
    (0x232B, 0x232B),
    (0x238B, 0x238B),
    (0x23CE, 0x23CE),
    (0xFFFD, 0xFFFD),
];

#[cfg(any(
    all(target_arch = "wasm32", target_os = "unknown", feature = "embedded-sans"),
    any(test, feature = "test-hooks"),
))]
#[inline]
fn is_embedded_inter_first_char(c: char) -> bool {
    if matches!(c, '\t' | '\n' | '\r') {
        return true;
    }
    let cp = c as u32;
    EMBEDDED_INTER_FIRST_RANGES.iter().any(|&(lo, hi)| (lo..=hi).contains(&cp))
}

#[cfg(any(
    all(target_arch = "wasm32", target_os = "unknown", feature = "embedded-sans"),
    any(test, feature = "test-hooks"),
))]
#[inline]
fn run_needs_full_inter(text: &str, range: Range<usize>) -> bool {
    if range.start == usize::MAX && range.end == 0 {
        return false;
    }
    let Some(slice) = text.get(range) else {
        return true;
    };
    if slice.is_ascii() {
        return !slice.bytes().all(|b| matches!(b, b'\t' | b'\n' | b'\r' | 0x20..=0x7E));
    }
    slice.chars().any(|c| !is_embedded_inter_first_char(c))
}

#[cfg(any(
    all(target_arch = "wasm32", target_os = "unknown", feature = "embedded-sans"),
    any(test, feature = "test-hooks"),
))]
fn css_list_names_inter(list: &str) -> bool {
    list.trim().eq_ignore_ascii_case("Inter")
        || crate::fonts::css::FontFamilyName::parse_css_list(list)
            .flatten()
            .any(|f| matches!(f, crate::fonts::css::FontFamilyName::Named(name) if name.eq_ignore_ascii_case("Inter")))
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::{EMBEDDED_INTER_FIRST_RANGES, is_embedded_inter_first_char, run_needs_full_inter};

    #[test]
    fn embedded_inter_first_ranges_match_web_fonts_script() {
        let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scripts/web-fonts.sh");
        let contents = std::fs::read_to_string(&script)
            .unwrap_or_else(|e| panic!("failed to read {}: {e}", script.display()));
        let spec = contents
            .lines()
            .find_map(|line| line.trim().strip_prefix("first="))
            .map(|raw| raw.trim_matches(|c| c == '\'' || c == '"'))
            .expect("scripts/web-fonts.sh must define first='...'");
        let parsed: Vec<(u32, u32)> = spec
            .split(',')
            .map(|tok| {
                let hex = tok.trim().strip_prefix("U+").expect("U+ prefix");
                match hex.split_once('-') {
                    Some((lo, hi)) => (
                        u32::from_str_radix(lo, 16).expect("lo hex"),
                        u32::from_str_radix(hi, 16).expect("hi hex"),
                    ),
                    None => {
                        let cp = u32::from_str_radix(hex, 16).expect("cp hex");
                        (cp, cp)
                    }
                }
            })
            .collect();
        assert_eq!(parsed.as_slice(), EMBEDDED_INTER_FIRST_RANGES);
    }

    #[test]
    fn run_needs_full_inter_covers_first_subset_and_rejects_outside_chars() {
        let covered = "Hello\n\r\tcafé Ω Привет € → ⌘ \u{FFFD}";
        assert!(!run_needs_full_inter(covered, 0..covered.len()));
        assert!(!run_needs_full_inter(covered, 0..0));
        assert!(!run_needs_full_inter(covered, std::ops::Range { start: usize::MAX, end: 0 }));
        assert!(!run_needs_full_inter("abc", 0..0));
        assert!(run_needs_full_inter("é", 1..1));
        assert!(run_needs_full_inter("abc", 99..99));
        assert!(run_needs_full_inter("abc", 0..99));
        assert!(run_needs_full_inter("a\x0bb", 0..3));
        assert!(run_needs_full_inter("a\x0cb", 0..3));
        assert!(!is_embedded_inter_first_char('\x0b'));
        assert!(!is_embedded_inter_first_char('\x0c'));
        assert!(!is_embedded_inter_first_char('\u{1EBF}'));
        assert!(!is_embedded_inter_first_char('\u{1F00}'));
        assert!(!is_embedded_inter_first_char('\u{0301}'));
        assert!(run_needs_full_inter("e\u{0301}", 0.."e\u{0301}".len()));
        assert!(run_needs_full_inter("Ti\u{1EBF}ng", 0.."Ti\u{1EBF}ng".len()));
    }
}

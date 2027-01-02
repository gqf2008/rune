//! Pure-Rust first-frame timing and post-present deferral policy for the web host.
//!
//! Kept in `platform::web_math` so phase mapping, bounded span recording, and the post-present
//! deferral state machine compile and run in native unit tests off `wasm32`.
#![cfg_attr(not(any(target_arch = "wasm32", test)), allow(dead_code))]

use crate::frame::stage::{FrameStage, StageBoundary};
use crate::machine::Effects;

/// Default number of drawn frames whose phases are emitted as `performance.measure` entries when
/// `globalThis.__runeFrameMeasures` is unset.
pub(crate) const DEFAULT_MEASURE_FRAMES: u32 = 3;

/// Sentinel returned by `trace.js::frameMeasureLimit` when `globalThis.__runeFrameMeasures === true`.
pub(crate) const UNLIMITED_MEASURE_FRAMES: u32 = u32::MAX;

/// Upper bound on completed phase spans retained for a single traced frame so pathological
/// multi-pass frames cannot bloat memory or the browser's User Timing buffer.
pub(crate) const MAX_SPANS_PER_FRAME: usize = 64;

/// Upper bound on simultaneously nested open phase spans inside one traced frame.
const MAX_OPEN_DEPTH: usize = 16;

/// Coarse frame phases surfaced as `performance.measure` entries on web.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum MeasurePhase {
    Poll,
    View,
    Commit,
    Layout,
    Apply,
    PaintBuild,
    CpuPaint,
    GpuEncode,
    Present,
}

impl MeasurePhase {
    /// Maps a [`FrameStage`] to a web User Timing phase, returning `None` for fine-grained or
    /// unmapped stages (such as per-run `Text` or `GlyphAtlas`) so they incur zero clock reads.
    #[inline]
    pub(crate) const fn from_stage(stage: FrameStage, is_cpu: bool) -> Option<Self> {
        match stage {
            FrameStage::Poll => Some(Self::Poll),
            FrameStage::View => Some(Self::View),
            FrameStage::Commit => Some(Self::Commit),
            FrameStage::Layout => Some(Self::Layout),
            FrameStage::Apply => Some(Self::Apply),
            FrameStage::Paint => Some(Self::PaintBuild),
            FrameStage::Encode if is_cpu => Some(Self::CpuPaint),
            FrameStage::Encode => Some(Self::GpuEncode),
            FrameStage::Present => Some(Self::Present),
            _ => None,
        }
    }

    /// Stable `performance.measure` entry name for this phase.
    #[inline]
    pub(crate) const fn measure_name(self) -> &'static str {
        match self {
            Self::Poll => "rune:frame:poll",
            Self::View => "rune:frame:view",
            Self::Commit => "rune:frame:commit",
            Self::Layout => "rune:frame:layout",
            Self::Apply => "rune:frame:apply",
            Self::PaintBuild => "rune:frame:paint-build",
            Self::CpuPaint => "rune:frame:cpu-paint",
            Self::GpuEncode => "rune:frame:gpu-encode",
            Self::Present => "rune:frame:present",
        }
    }
}

/// One completed phase span measured in `performance.now()` milliseconds.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct FrameMeasureSpan {
    pub(crate) name: &'static str,
    pub(crate) start_ms: f64,
    pub(crate) end_ms: f64,
}

/// Bounded per-frame recorder translating [`FrameStage`] boundaries into [`FrameMeasureSpan`]s.
///
/// Spans are buffered in memory and emitted only after the frame finishes so `performance.measure`
/// calls do not perturb the measured phase durations themselves.
#[derive(Debug, Default)]
pub(crate) struct FrameMeasureRecorder {
    active: bool,
    is_cpu: bool,
    open: Vec<(MeasurePhase, f64)>,
    spans: Vec<FrameMeasureSpan>,
}

impl FrameMeasureRecorder {
    /// Creates an empty, inactive recorder without allocating.
    pub(crate) const fn new_const() -> Self {
        Self { active: false, is_cpu: false, open: Vec::new(), spans: Vec::new() }
    }

    /// Starts recording a new frame, clearing any leftover state from an aborted frame.
    pub(crate) fn begin(&mut self, is_cpu: bool) {
        self.active = true;
        self.is_cpu = is_cpu;
        self.open.clear();
        self.spans.clear();
    }

    /// Records one [`FrameStage`] boundary, calling `now_ms` only for mapped coarse phases.
    pub(crate) fn on_stage(
        &mut self,
        stage: FrameStage,
        boundary: StageBoundary,
        now_ms: impl FnOnce() -> f64,
    ) {
        if !self.active {
            return;
        }
        let Some(phase) = MeasurePhase::from_stage(stage, self.is_cpu) else {
            return;
        };
        match boundary {
            StageBoundary::Begin => {
                if self.open.len() >= MAX_OPEN_DEPTH {
                    return;
                }
                let start = now_ms();
                if start.is_finite() && start >= 0.0 {
                    self.open.push((phase, start));
                }
            }
            StageBoundary::End => {
                let Some(pos) = self.open.iter().rposition(|&(p, _)| p == phase) else {
                    return;
                };
                let (_, start_ms) = self.open.remove(pos);
                if self.spans.len() >= MAX_SPANS_PER_FRAME {
                    return;
                }
                let end = now_ms();
                if end.is_finite() && end >= 0.0 {
                    self.spans.push(FrameMeasureSpan {
                        name: phase.measure_name(),
                        start_ms,
                        end_ms: end.max(start_ms),
                    });
                }
            }
        }
    }

    /// Ends recording and returns the completed spans when `drawn` is true, or clears and discards
    /// them when the frame was skipped, covered, or unchanged.
    pub(crate) fn finish(&mut self, drawn: bool) -> Vec<FrameMeasureSpan> {
        self.active = false;
        self.open.clear();
        if drawn {
            std::mem::take(&mut self.spans)
        } else {
            self.spans.clear();
            Vec::new()
        }
    }

    /// Clears and deactivates the recorder without returning spans.
    pub(crate) fn cancel(&mut self) {
        self.active = false;
        self.open.clear();
        self.spans.clear();
    }
}

/// Whether `sync_input` should defer the web accessibility mirror cache scan, font-family DOM sync,
/// and focus-a11y update until after the first frame presents.
///
/// Document mode (`App::web_document()`) stays synchronous so `syncPage`/`dropStatic` observe the
/// mirror immediately, and `focus == true` (user-gesture input) always syncs at once.
#[inline]
pub(crate) const fn should_defer_a11y_sync(presented: bool, document: bool, focus: bool) -> bool {
    !presented && !document && !focus
}

/// Explicit lifecycle for non-visual work deferred past a web canvas's first present.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum DeferState {
    /// Before Frame 0 has presented; flags track which work was skipped during Frame 0.
    BeforePresent { a11y: bool, prewarm: bool },
    /// Frame 0 presented and a post-present task is queued to drain the remaining work.
    Scheduled { a11y: bool, prewarm: bool },
    /// All deferred first-frame work has completed (or none was owed).
    Done,
}

impl Default for DeferState {
    fn default() -> Self {
        Self::BeforePresent {
            a11y: false,
            prewarm: false,
        }
    }
}

/// Inputs driving [`DeferState::step`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum DeferEvent {
    /// Frame 0 skipped the app-mode a11y mirror scan and font-family/focus sync.
    DeferA11y,
    /// Frame 0 skipped GPU custom-shader prewarming.
    DeferPrewarm,
    /// Frame 0 finished presenting.
    Presented,
    /// A user input event arrived; flush deferred a11y sync (without stalling on shader prewarm).
    BeforeInput,
    /// The scheduled post-first-frame task fired.
    TaskDue,
}

/// Effects produced by [`DeferState::step`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum DeferEffect {
    /// Queue the zero-delay post-first-frame wake task.
    ScheduleTask,
    /// Run the deferred a11y mirror scheduling, font-family sync, and focus-a11y sync.
    FlushA11y,
    /// Run deferred GPU custom-shader prewarming.
    FlushPrewarm,
}

impl DeferState {
    /// Advances the post-present deferral state machine.
    pub(crate) fn step(&mut self, event: DeferEvent) -> Effects<DeferEffect> {
        match (*self, event) {
            (Self::BeforePresent { prewarm, .. }, DeferEvent::DeferA11y) => {
                *self = Self::BeforePresent {
                    a11y: true,
                    prewarm,
                };
                Effects::none()
            }
            (Self::BeforePresent { a11y, .. }, DeferEvent::DeferPrewarm) => {
                *self = Self::BeforePresent {
                    a11y,
                    prewarm: true,
                };
                Effects::none()
            }
            (Self::BeforePresent { a11y, prewarm }, DeferEvent::Presented) => {
                if a11y || prewarm {
                    *self = Self::Scheduled { a11y, prewarm };
                    Effects::one(DeferEffect::ScheduleTask)
                } else {
                    *self = Self::Done;
                    Effects::none()
                }
            }
            (Self::Scheduled { a11y: true, prewarm }, DeferEvent::BeforeInput) => {
                *self = if prewarm {
                    Self::Scheduled {
                        a11y: false,
                        prewarm: true,
                    }
                } else {
                    Self::Done
                };
                Effects::one(DeferEffect::FlushA11y)
            }
            (Self::Scheduled { a11y, prewarm }, DeferEvent::TaskDue) => {
                *self = Self::Done;
                match (a11y, prewarm) {
                    (true, true) => Effects::two(DeferEffect::FlushA11y, DeferEffect::FlushPrewarm),
                    (true, false) => Effects::one(DeferEffect::FlushA11y),
                    (false, true) => Effects::one(DeferEffect::FlushPrewarm),
                    (false, false) => Effects::none(),
                }
            }
            _ => Effects::none(),
        }
    }
}

/// Per-canvas first-frame measurement budget and post-present deferral state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct WebFirstFrame {
    /// Remaining drawn frames to measure (`0` = off, [`UNLIMITED_MEASURE_FRAMES`] = every frame).
    remaining_measures: u32,
    /// Zero-based index of the next measured drawn frame (written to `detail.frame`).
    drawn_index: u32,
    /// Deferred non-visual first-frame work lifecycle.
    defer: DeferState,
}

impl Default for WebFirstFrame {
    fn default() -> Self {
        Self::new(DEFAULT_MEASURE_FRAMES)
    }
}

impl WebFirstFrame {
    /// Creates per-canvas first-frame state with `measure_limit` drawn frames to trace.
    #[inline]
    pub(crate) const fn new(measure_limit: u32) -> Self {
        Self {
            remaining_measures: measure_limit,
            drawn_index: 0,
            defer: DeferState::BeforePresent {
                a11y: false,
                prewarm: false,
            },
        }
    }

    /// Whether the upcoming frame should record `performance.measure` spans.
    #[inline]
    pub(crate) const fn wants_measure(&self) -> bool {
        self.remaining_measures > 0
    }

    /// Consumes one measurement slot after a frame finishes. Returns the zero-based frame index
    /// when `drawn` is true and a slot was available; skipped/unchanged frames keep their slot.
    #[inline]
    pub(crate) fn finish_measure(&mut self, drawn: bool) -> Option<u32> {
        if !drawn || self.remaining_measures == 0 {
            return None;
        }
        let idx = self.drawn_index;
        self.drawn_index = self.drawn_index.saturating_add(1);
        if self.remaining_measures != UNLIMITED_MEASURE_FRAMES {
            self.remaining_measures -= 1;
        }
        Some(idx)
    }

    #[inline]
    pub(crate) fn defer_a11y(&mut self) {
        let _ = self.defer.step(DeferEvent::DeferA11y);
    }

    #[inline]
    pub(crate) fn defer_prewarm(&mut self) {
        let _ = self.defer.step(DeferEvent::DeferPrewarm);
    }

    #[inline]
    pub(crate) fn on_presented(&mut self) -> bool {
        self.defer
            .step(DeferEvent::Presented)
            .into_iter()
            .any(|e| e == DeferEffect::ScheduleTask)
    }

    #[inline]
    pub(crate) fn take_a11y_before_input(&mut self) -> bool {
        if !matches!(self.defer, DeferState::Scheduled { a11y: true, .. }) {
            return false;
        }
        self.defer
            .step(DeferEvent::BeforeInput)
            .into_iter()
            .any(|e| e == DeferEffect::FlushA11y)
    }

    #[inline]
    pub(crate) fn on_task_due(&mut self) -> Effects<DeferEffect> {
        self.defer.step(DeferEvent::TaskDue)
    }
}

#[cfg(test)]
#[path = "first_frame_tests.rs"]
mod tests;

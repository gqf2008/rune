//! Web User Timing (`performance.measure`) bridge and post-first-frame deferred work helpers.

use std::cell::RefCell;
use std::time::Duration;

use rune_window::event_loop::EventLoopProxy;
use wasm_bindgen::prelude::*;

use crate::frame::stage::{FrameStage, StageBoundary, StageTapGuard, enter_stage_tap};
use crate::platform::web::{Draw, Running, Wake, after, panic_hook};
use crate::platform::web_math::first_frame::{DeferEffect, FrameMeasureRecorder, WebFirstFrame};

#[wasm_bindgen(module = "/src/platform/web/frame/trace.js")]
extern "C" {
    #[wasm_bindgen(js_name = frameMeasureLimit)]
    fn frame_measure_limit() -> u32;
    #[wasm_bindgen(js_name = perfNow)]
    fn perf_now() -> f64;
    #[wasm_bindgen(js_name = emitFrameMeasure)]
    fn emit_frame_measure(name: &str, start: f64, end: f64, frame: u32) -> bool;
}

thread_local! {
    static RECORDER: RefCell<FrameMeasureRecorder> = const { RefCell::new(FrameMeasureRecorder::new_const()) };
}

fn on_stage_boundary(stage: FrameStage, boundary: StageBoundary) {
    RECORDER.with_borrow_mut(|rec| rec.on_stage(stage, boundary, perf_now));
}

/// Initializes per-canvas first-frame state using `globalThis.__runeFrameMeasures`.
pub(in crate::platform::web) fn new_first_frame() -> WebFirstFrame {
    WebFirstFrame::new(frame_measure_limit())
}

/// RAII guard recording coarse [`FrameStage`] boundaries for one web frame when the canvas still
/// has measurement budget remaining. Zero JS calls or TLS writes when inactive.
#[derive(Default)]
pub(super) struct FrameTraceScope {
    tap: Option<StageTapGuard>,
}

impl FrameTraceScope {
    #[inline]
    pub(super) fn enter(state: &WebFirstFrame, is_cpu: bool) -> Self {
        if !state.wants_measure() {
            return Self { tap: None };
        }
        RECORDER.with_borrow_mut(|rec| rec.begin(is_cpu));
        Self {
            tap: Some(enter_stage_tap(on_stage_boundary)),
        }
    }

    /// Closes the tap and emits buffered `performance.measure` entries when `drawn` is true.
    pub(super) fn finish(&mut self, state: &mut WebFirstFrame, drawn: bool) {
        let Some(tap) = self.tap.take() else {
            return;
        };
        drop(tap);
        let spans = RECORDER.with_borrow_mut(|rec| rec.finish(drawn));
        let Some(frame_idx) = state.finish_measure(drawn) else {
            return;
        };
        for span in spans {
            let _ = emit_frame_measure(span.name, span.start_ms, span.end_ms, frame_idx);
        }
    }
}

impl Drop for FrameTraceScope {
    fn drop(&mut self) {
        if let Some(tap) = self.tap.take() {
            drop(tap);
            RECORDER.try_with(|rec| rec.borrow_mut().cancel()).ok();
        }
    }
}

impl Running {
    /// Schedules a zero-delay browser task to drain non-visual work deferred past Frame 0
    /// (app-mode a11y mirror scan/scheduling, font-family/focus sync, and GPU shader prewarming).
    pub(super) fn schedule_post_first_frame(&mut self, proxy: &EventLoopProxy<Wake>) {
        if !self.first_frame.on_presented() {
            return;
        }
        let proxy = proxy.clone();
        let alive = self.ready_alive.clone();
        after(Duration::ZERO, move || {
            if alive.get() {
                proxy.send_event(Wake::PostFirstFrame).ok();
            }
        });
    }

    /// Flushes deferred app-mode a11y/font-family/focus sync before the first post-present input
    /// is handled, without stalling input on GPU shader prewarming.
    #[inline]
    pub(in crate::platform::web) fn flush_deferred_a11y_before_input(&mut self) {
        if !self.first_frame.take_a11y_before_input() {
            return;
        }
        self.sync_a11y_and_families();
    }

    /// Drains all remaining deferred first-frame work when `Wake::PostFirstFrame` fires.
    pub(in crate::platform::web) fn flush_post_first_frame(&mut self) {
        if panic_hook::is_panicked() || matches!(self.draw, Draw::TerminalFailed) {
            return;
        }
        let effects = self.first_frame.on_task_due();
        let _island = self.panic_target.enter();
        for effect in effects {
            match effect {
                DeferEffect::FlushA11y => self.sync_a11y_and_families(),
                DeferEffect::FlushPrewarm => self.sync_prewarm_shaders(),
                DeferEffect::ScheduleTask => {}
            }
        }
    }
}

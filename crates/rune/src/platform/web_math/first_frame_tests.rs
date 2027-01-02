use std::cell::{Cell, RefCell};

use super::*;
use crate::frame::stage::{StageGuard, enter_stage_tap, mask_outer_scope};
use crate::render::cpu_boot::{self, CpuPainter, Scene, Target};
use crate::{Color, Cx, El, Env, Runtime, col, text};

const INTER: &[u8] = include_bytes!("../../../assets/Inter-Regular.ttf");

#[test]
fn measure_phase_maps_expected_names_and_ignores_fine_grained_stages() {
    assert_eq!(
        MeasurePhase::from_stage(FrameStage::Poll, true).map(MeasurePhase::measure_name),
        Some("rune:frame:poll")
    );
    assert_eq!(
        MeasurePhase::from_stage(FrameStage::View, true).map(MeasurePhase::measure_name),
        Some("rune:frame:view")
    );
    assert_eq!(
        MeasurePhase::from_stage(FrameStage::Commit, true).map(MeasurePhase::measure_name),
        Some("rune:frame:commit")
    );
    assert_eq!(
        MeasurePhase::from_stage(FrameStage::Layout, true).map(MeasurePhase::measure_name),
        Some("rune:frame:layout")
    );
    assert_eq!(
        MeasurePhase::from_stage(FrameStage::Apply, true).map(MeasurePhase::measure_name),
        Some("rune:frame:apply")
    );
    assert_eq!(
        MeasurePhase::from_stage(FrameStage::Paint, true).map(MeasurePhase::measure_name),
        Some("rune:frame:paint-build")
    );
    assert_eq!(
        MeasurePhase::from_stage(FrameStage::Encode, true).map(MeasurePhase::measure_name),
        Some("rune:frame:cpu-paint")
    );
    assert_eq!(
        MeasurePhase::from_stage(FrameStage::Encode, false).map(MeasurePhase::measure_name),
        Some("rune:frame:gpu-encode")
    );
    assert_eq!(
        MeasurePhase::from_stage(FrameStage::Present, true).map(MeasurePhase::measure_name),
        Some("rune:frame:present")
    );
    assert_eq!(MeasurePhase::from_stage(FrameStage::Text, true), None);
    assert_eq!(MeasurePhase::from_stage(FrameStage::GlyphAtlas, true), None);
    assert_eq!(MeasurePhase::from_stage(FrameStage::Redraw, true), None);
}

#[test]
fn recorder_pairs_nested_spans_clamps_end_and_skips_clock_for_unmapped_stages() {
    let mut rec = FrameMeasureRecorder::default();
    let clock_calls = Cell::new(0u32);
    let tick = |v: f64| {
        clock_calls.set(clock_calls.get() + 1);
        v
    };
    rec.begin(true);
    rec.on_stage(FrameStage::Text, StageBoundary::Begin, || tick(1.0));
    rec.on_stage(FrameStage::Text, StageBoundary::End, || tick(2.0));
    assert_eq!(clock_calls.get(), 0, "unmapped stages must not read the clock");

    rec.on_stage(FrameStage::Commit, StageBoundary::Begin, || tick(10.0));
    rec.on_stage(FrameStage::Layout, StageBoundary::Begin, || tick(12.0));
    rec.on_stage(FrameStage::Layout, StageBoundary::End, || tick(11.5)); // backwards clock clamped
    rec.on_stage(FrameStage::Commit, StageBoundary::End, || tick(20.0));
    rec.on_stage(FrameStage::Present, StageBoundary::End, || tick(25.0)); // unmatched end ignored

    let spans = rec.finish(true);
    assert_eq!(
        spans,
        vec![
            FrameMeasureSpan { name: "rune:frame:layout", start_ms: 12.0, end_ms: 12.0 },
            FrameMeasureSpan { name: "rune:frame:commit", start_ms: 10.0, end_ms: 20.0 },
        ]
    );

    // Undrawn frames discard spans cleanly.
    rec.begin(true);
    rec.on_stage(FrameStage::Poll, StageBoundary::Begin, || 1.0);
    rec.on_stage(FrameStage::Poll, StageBoundary::End, || 2.0);
    assert!(rec.finish(false).is_empty());
}

#[test]
fn recorder_bounds_spans_per_frame() {
    let mut rec = FrameMeasureRecorder::default();
    rec.begin(true);
    for i in 0..(MAX_SPANS_PER_FRAME + 10) {
        let t = i as f64;
        rec.on_stage(FrameStage::Poll, StageBoundary::Begin, || t);
        rec.on_stage(FrameStage::Poll, StageBoundary::End, || t + 0.5);
    }
    assert_eq!(rec.finish(true).len(), MAX_SPANS_PER_FRAME);
}

#[test]
fn measure_budget_counts_only_drawn_frames_and_supports_unlimited() {
    let mut ff = WebFirstFrame::new(2);
    assert!(ff.wants_measure());
    assert_eq!(ff.finish_measure(false), None);
    assert!(ff.wants_measure());
    assert_eq!(ff.finish_measure(true), Some(0));
    assert_eq!(ff.finish_measure(true), Some(1));
    assert!(!ff.wants_measure());
    assert_eq!(ff.finish_measure(true), None);

    let mut unlimited = WebFirstFrame::new(UNLIMITED_MEASURE_FRAMES);
    for expected in 0..5 {
        assert!(unlimited.wants_measure());
        assert_eq!(unlimited.finish_measure(true), Some(expected));
    }
    assert!(unlimited.wants_measure());

    let off = WebFirstFrame::new(0);
    assert!(!off.wants_measure());
}

#[test]
fn defer_state_machine_flushes_a11y_before_input_and_prewarm_on_task() {
    assert!(should_defer_a11y_sync(false, false, false));
    assert!(!should_defer_a11y_sync(true, false, false));
    assert!(!should_defer_a11y_sync(false, true, false));
    assert!(!should_defer_a11y_sync(false, false, true));

    let mut ff = WebFirstFrame::default();
    ff.defer_a11y();
    ff.defer_prewarm();
    // Input before first present does not prematurely flush.
    assert!(!ff.take_a11y_before_input());
    assert!(ff.on_presented());
    // Input arriving before the queued task flushes a11y only, leaving prewarm for the task.
    assert!(ff.take_a11y_before_input());
    assert!(!ff.take_a11y_before_input());
    let effects: Vec<_> = ff.on_task_due().into_iter().collect();
    assert_eq!(effects, vec![DeferEffect::FlushPrewarm]);
    assert!(ff.on_task_due().into_iter().next().is_none());

    // When nothing was deferred, no post-present task is scheduled.
    let mut empty = WebFirstFrame::default();
    assert!(!empty.on_presented());
    assert!(empty.on_task_due().into_iter().next().is_none());

    // When no input arrives first, the task flushes both in order.
    let mut both = WebFirstFrame::default();
    both.defer_a11y();
    both.defer_prewarm();
    assert!(both.on_presented());
    let effects: Vec<_> = both.on_task_due().into_iter().collect();
    assert_eq!(effects, vec![DeferEffect::FlushA11y, DeferEffect::FlushPrewarm]);
}

#[test]
fn stage_tap_captures_real_runtime_first_frame_phases_and_respects_masking() {
    thread_local! {
        static REC: RefCell<FrameMeasureRecorder> = RefCell::new(FrameMeasureRecorder::default());
        static NOW: Cell<f64> = const { Cell::new(0.0) };
    }
    fn tap(stage: FrameStage, boundary: StageBoundary) {
        REC.with_borrow_mut(|r| {
            r.on_stage(stage, boundary, || {
                let next = NOW.get() + 1.0;
                NOW.set(next);
                next
            });
        });
    }
    fn view(_: &(), _: &mut Cx<()>) -> El {
        col().size(200.0, 100.0).child(text("Hello first frame"))
    }
    fn poll(_: &mut (), _: f64, _: &mut crate::Tx) -> bool {
        false
    }

    let ts = crate::text::TextSystem::new(&[INTER], ("Inter", "Inter"));
    let mut rt = Runtime::with_text((), view, (200.0, 100.0), Env::new(false, 1.0), ts);
    rt.poll = Some(poll);

    REC.with_borrow_mut(|r| r.begin(true));
    NOW.set(0.0);
    {
        let _tap = enter_stage_tap(tap);
        rt.frame(1.0 / 60.0);
        {
            let _masked = mask_outer_scope();
            let _inner = StageGuard::enter(FrameStage::Present);
        }
        let _encode = StageGuard::enter(FrameStage::Encode);
        let _present = StageGuard::enter(FrameStage::Present);
    }
    let spans = REC.with_borrow_mut(|r| r.finish(true));
    let names: Vec<&str> = spans.iter().map(|s| s.name).collect();
    for expected in [
        "rune:frame:poll",
        "rune:frame:commit",
        "rune:frame:view",
        "rune:frame:layout",
        "rune:frame:apply",
        "rune:frame:paint-build",
        "rune:frame:cpu-paint",
        "rune:frame:present",
    ] {
        assert!(names.contains(&expected), "missing {expected} in {names:?}");
    }
    assert_eq!(
        names.iter().filter(|&&n| n == "rune:frame:present").count(),
        1,
        "masked inner Present must not leak into outer tap: {names:?}"
    );
    assert!(!crate::frame::stage::active(), "tap guard must restore inactive state on drop");
}

#[test]
fn fill_masks_for_skips_unused_native_scale_glyphs_with_identical_boot_pixels() {
    fn view(_: &(), _: &mut Cx<()>) -> El {
        col()
            .size(320.0, 120.0)
            .fill(Color::WHITE)
            .child(text("Cold start glyph rasterization check 0123456789").color(Color::BLACK))
    }
    let make_rt = || {
        let ts = crate::text::TextSystem::new(&[INTER], ("Inter", "Inter"));
        let mut rt = Runtime::with_text((), view, (320.0, 120.0), Env::new(false, 2.0), ts);
        rt.core_mut().set_renderer_kind(crate::RendererKind::Cpu);
        rt.core_mut().text.set_respect_user_font_smoothing(false);
        rt.core_mut().text.set_font_smoothing(crate::FontSmoothing::WindfoilChromium);
        cpu_boot::attach_text(&mut rt.core_mut().text.atlas);
        rt.set_srgb_blend(true);
        rt.frame(1.0 / 60.0);
        rt
    };

    let mut rt_all = make_rt();
    let scaled_all = rt_all.core_mut().paint_at_scale(1.25).expect("1.25x scaled paint");
    let mut painter_all = CpuPainter::new(1);
    let rep_all = painter_all.fill_masks(&mut rt_all.core_mut().text.atlas);

    let mut rt_sel = make_rt();
    let scaled_sel = rt_sel.core_mut().paint_at_scale(1.25).expect("1.25x scaled paint");
    let mut painter_sel = CpuPainter::new(1);
    let rep_sel = painter_sel.fill_masks_for(&mut rt_sel.core_mut().text.atlas, &scaled_sel.instances);

    assert!(rep_sel.masks > 0, "1.25x boot frame must fill its own glyphs (rep_all={rep_all:?}, scaled_insts={})", scaled_sel.instances.len());
    assert!(
        rep_sel.masks < rep_all.masks && rep_sel.texels < rep_all.texels,
        "expected selective fill ({} masks, {} texels) < full fill ({} masks, {} texels)",
        rep_sel.masks,
        rep_sel.texels,
        rep_all.masks,
        rep_all.texels,
    );
    assert!(
        rt_sel.core().text.atlas.has_pending_fills(),
        "unreferenced 2x glyphs must remain queued for GPU FillPass or later native CPU paint"
    );

    let (w, h) = scaled_all.size;
    let mut buf_all = vec![0u8; w as usize * h as usize * 4];
    let mut buf_sel = vec![0u8; w as usize * h as usize * 4];
    let scene_all = Scene::new(&scaled_all.instances, &rt_all.core().text.atlas, &rt_all.core().images, (w, h), rt_all.core().clear_color())
        .srgb_blend(scaled_all.srgb_blend)
        .lcd(false);
    let scene_sel = Scene::new(&scaled_sel.instances, &rt_sel.core().text.atlas, &rt_sel.core().images, (w, h), rt_sel.core().clear_color())
        .srgb_blend(scaled_sel.srgb_blend)
        .lcd(false);
    painter_all.paint(&scene_all, &mut Target::new(&mut buf_all, w, h)).expect("paint all");
    painter_sel.paint(&scene_sel, &mut Target::new(&mut buf_sel, w, h)).expect("paint sel");
    assert_eq!(buf_sel, buf_all, "1.25x boot pixels must match byte-for-byte");

    // Draining the remaining 2x fills afterwards produces identical native 2x pixels.
    let rep_rest = painter_sel.fill_masks(&mut rt_sel.core_mut().text.atlas);
    assert_eq!(rep_sel.masks + rep_rest.masks, rep_all.masks);
    assert!(!rt_sel.core().text.atlas.has_pending_fills());
    let (nw, nh) = (640, 240);
    let mut nbuf_all = vec![0u8; nw as usize * nh as usize * 4];
    let mut nbuf_sel = vec![0u8; nw as usize * nh as usize * 4];
    let nscene_all = Scene::new(&rt_all.core().instances, &rt_all.core().text.atlas, &rt_all.core().images, (nw, nh), rt_all.core().clear_color())
        .srgb_blend(true);
    let nscene_sel = Scene::new(&rt_sel.core().instances, &rt_sel.core().text.atlas, &rt_sel.core().images, (nw, nh), rt_sel.core().clear_color())
        .srgb_blend(true);
    painter_all.paint(&nscene_all, &mut Target::new(&mut nbuf_all, nw, nh)).expect("native all");
    painter_sel.paint(&nscene_sel, &mut Target::new(&mut nbuf_sel, nw, nh)).expect("native sel");
    assert_eq!(nbuf_sel, nbuf_all, "deferred 2x pixels must match byte-for-byte once drained");
}

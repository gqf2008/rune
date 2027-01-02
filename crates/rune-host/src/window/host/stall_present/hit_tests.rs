//! Unit tests for bounded `StallHitStore` retention and timestamp selection across main-thread
//! frame boundaries (slow handlers and slow `view()` builds).

use std::sync::Arc;
use std::time::Duration;

use super::hit::{
    MAX_RETIRED_HIT_AGE, MAX_RETIRED_HIT_HISTORIES, SelectedStallPose, StallHitHistory,
    StallHitStore, StallPresentedPose,
};
use super::snapshot::{CommittedSpatialRow, CommittedSpatialSnapshot};
use crate::frame::present_time::slot::PresentedTimeSlot;
use crate::runtime::paint::spatial::pose::SpatialPoseStamp;
use crate::time::Instant;

fn make_stamp(build_gen: u64) -> SpatialPoseStamp {
    SpatialPoseStamp {
        build_gen,
        hit_geom_gen: build_gen,
        content_hash: build_gen * 17 + 1,
        nodes_len: 2,
        scale_bits: 2.0f32.to_bits(),
    }
}

fn make_history(build_gen: u64, visible_from: Instant, anchor: Instant) -> StallHitHistory {
    let snap = Arc::new(CommittedSpatialSnapshot {
        revision: build_gen,
        scale: 2.0,
        viewport_px: [0.0, 0.0, 400.0, 400.0],
        store_now: 0.0,
        time_scale: 1.0,
        anchor,
        rows: vec![CommittedSpatialRow::IDENTITY, CommittedSpatialRow::IDENTITY],
        quads: Vec::new(),
    });
    StallHitHistory::with_context(make_stamp(build_gen), Vec::new(), visible_from, snap)
}

#[test]
fn retired_history_serves_queued_clicks_older_than_new_frame_and_drops_empty_histories() {
    let base = crate::time::now() + Duration::from_secs(10);
    let media_base = 200.0f64;
    let clock = || (base, media_base);
    let mut store = StallHitStore::default();

    // Common unstalled frame: empty history is dropped with no main-frame present slot requested.
    store.set_active(Some(make_history(1, base, base + Duration::from_millis(16))));
    assert!(!store.needs_main_present_slot());
    assert!(!store.has_any_frames());
    store.retire_active(
        base + Duration::from_millis(16),
        base + Duration::from_millis(32),
        None,
    );
    assert!(store.is_empty());
    assert_eq!(store.retired_len(), 0);

    // Frame F0 (submitted at +0, anchor +16) stalls; worker presents S1 (+33) and S2 (+67).
    let mut f0 = make_history(2, base, base + Duration::from_millis(16));
    let s1_slot = Arc::new(PresentedTimeSlot::default());
    s1_slot.record(media_base + 0.033);
    let s1 = base + Duration::from_millis(33);
    f0.push(StallPresentedPose {
        sample_at: s1,
        fallback_visible_at: s1,
        presented_slot: Some(s1_slot),
    });
    let s2_slot = Arc::new(PresentedTimeSlot::default());
    s2_slot.record(media_base + 0.067);
    let s2 = base + Duration::from_millis(67);
    f0.push(StallPresentedPose {
        sample_at: s2,
        fallback_visible_at: s2,
        presented_slot: Some(s2_slot),
    });
    store.set_active(Some(f0));
    assert!(store.needs_main_present_slot());

    // Frame F1 finishes the slow handler/view at +150 (fallback scanout +166), still pending.
    let f1_slot = Arc::new(PresentedTimeSlot::default());
    let f1_stamp = make_stamp(3);
    store.retire_active(
        base + Duration::from_millis(150),
        base + Duration::from_millis(166),
        Some(Arc::clone(&f1_slot)),
    );
    store.set_active(Some(make_history(
        3,
        base + Duration::from_millis(150),
        base + Duration::from_millis(166),
    )));
    assert_eq!(store.retired_len(), 1);
    assert!(!store.needs_main_present_slot());

    // Click before F0 was even submitted -> no retired match.
    assert_eq!(
        store.select(Some(base - Duration::from_millis(5)), Some(f1_stamp), clock),
        None,
    );
    // Click at +20 (after F0, before S1 scanned out at +33) -> F0's committed base pose.
    assert_eq!(
        store.select(Some(base + Duration::from_millis(20)), Some(f1_stamp), clock),
        Some(SelectedStallPose::RetiredBase(0)),
    );
    // Click at +50 -> S1; click at +120 -> S2; click at +160 (before pending F1 fallback) -> S2.
    assert_eq!(
        store.select(Some(base + Duration::from_millis(50)), Some(f1_stamp), clock),
        Some(SelectedStallPose::RetiredSample(0, s1)),
    );
    assert_eq!(
        store.select(Some(base + Duration::from_millis(120)), Some(f1_stamp), clock),
        Some(SelectedStallPose::RetiredSample(0, s2)),
    );
    assert_eq!(
        store.select(Some(base + Duration::from_millis(160)), Some(f1_stamp), clock),
        Some(SelectedStallPose::RetiredSample(0, s2)),
    );
    // Click at/after F1's pending fallback (+166) -> F1's committed pose (None).
    assert_eq!(
        store.select(Some(base + Duration::from_millis(166)), Some(f1_stamp), clock),
        None,
    );
    // Event without a timestamp never picks a retired history.
    assert_eq!(store.select(None, Some(f1_stamp), clock), None);

    // Once Metal reports F1 actually scanned out at +175, +170 still belongs to S2, +175 to F1.
    f1_slot.record(media_base + 0.175);
    assert_eq!(
        store.select(Some(base + Duration::from_millis(170)), Some(f1_stamp), clock),
        Some(SelectedStallPose::RetiredSample(0, s2)),
    );
    assert_eq!(
        store.select(Some(base + Duration::from_millis(175)), Some(f1_stamp), clock),
        None,
    );
}

#[test]
fn discarded_superseding_frame_keeps_retired_history_until_next_presented_frame() {
    let base = crate::time::now() + Duration::from_secs(10);
    let media_base = 300.0f64;
    let clock = || (base, media_base);
    let mut store = StallHitStore::default();

    let mut f0 = make_history(1, base, base + Duration::from_millis(16));
    let s1 = base + Duration::from_millis(33);
    f0.push(StallPresentedPose {
        sample_at: s1,
        fallback_visible_at: s1,
        presented_slot: None,
    });
    store.set_active(Some(f0));

    let f1_slot = Arc::new(PresentedTimeSlot::default());
    store.retire_active(
        base + Duration::from_millis(100),
        base + Duration::from_millis(116),
        Some(Arc::clone(&f1_slot)),
    );
    // Metal discards F1.
    f1_slot.record(0.0);
    assert!(f1_slot.is_discarded());
    assert!(store.needs_main_present_slot());
    assert_eq!(
        store.select(Some(base + Duration::from_millis(130)), Some(make_stamp(2)), clock),
        Some(SelectedStallPose::RetiredSample(0, s1)),
    );

    // F2 actually presents at +150 with no intervening stall.
    let f2_slot = Arc::new(PresentedTimeSlot::default());
    f2_slot.record(media_base + 0.150);
    store.retire_active(
        base + Duration::from_millis(134),
        base + Duration::from_millis(150),
        Some(f2_slot),
    );
    assert!(!store.needs_main_present_slot());
    assert_eq!(
        store.select(Some(base + Duration::from_millis(145)), Some(make_stamp(3)), clock),
        Some(SelectedStallPose::RetiredSample(0, s1)),
    );
    assert_eq!(
        store.select(Some(base + Duration::from_millis(150)), Some(make_stamp(3)), clock),
        None,
    );
}

#[test]
fn retired_histories_are_bounded_by_count_and_age_and_route_consecutive_stalls() {
    let base = crate::time::now() + Duration::from_secs(10);
    let clock = || (base, 100.0);
    let mut store = StallHitStore::default();

    for i in 0..(MAX_RETIRED_HIT_HISTORIES + 3) {
        let start = base + Duration::from_millis(i as u64 * 100);
        let mut h = make_history(i as u64 + 1, start, start + Duration::from_millis(16));
        let s = start + Duration::from_millis(40);
        h.push(StallPresentedPose {
            sample_at: s,
            fallback_visible_at: s,
            presented_slot: None,
        });
        store.set_active(Some(h));
        store.retire_active(
            start + Duration::from_millis(100),
            start + Duration::from_millis(100),
            None,
        );
    }
    assert_eq!(store.retired_len(), MAX_RETIRED_HIT_HISTORIES);

    // The oldest kept entry is i = 3 ([300, 400)); i = 2 ([200, 300)) was evicted.
    let cur = Some(make_stamp(99));
    assert_eq!(store.select(Some(base + Duration::from_millis(250)), cur, clock), None);
    assert_eq!(
        store.select(Some(base + Duration::from_millis(350)), cur, clock),
        Some(SelectedStallPose::RetiredSample(0, base + Duration::from_millis(340))),
    );
    assert_eq!(
        store.select(Some(base + Duration::from_millis(550)), cur, clock),
        Some(SelectedStallPose::RetiredSample(2, base + Duration::from_millis(540))),
    );

    // Advancing past MAX_RETIRED_HIT_AGE evicts every expired entry.
    store.prune(base + Duration::from_millis(700) + MAX_RETIRED_HIT_AGE);
    assert_eq!(store.retired_len(), 0);
    assert!(store.is_empty());
}

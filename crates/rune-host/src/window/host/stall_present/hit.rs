//! Bounded history of off-thread stall frames presented for recent committed main-thread frames,
//! used to hit-test queued pointer events against the spatial pose that was actually on screen.

#![forbid(unsafe_code)]
#![cfg_attr(
    not(any(
        test,
        all(target_os = "macos", feature = "metal-backend", not(feature = "test-gpu-noop"))
    )),
    allow(dead_code)
)]

use std::collections::VecDeque;
use std::sync::Arc;
use std::time::Duration;

use rune_paint::{Instance, MAX_SPATIAL_NODES, SpatialNode};

use super::MAX_STALL_RECORDS;
use super::snapshot::CommittedSpatialSnapshot;
use crate::frame::present_time::slot::{PresentedTimeSlot, SlotState};
use crate::runtime::RuntimeCore;
use crate::runtime::paint::spatial::pose::{
    SavedSpatialPose, SpatialPoseRowKey, SpatialPoseStamp,
};
use crate::time::Instant;

/// Maximum number of superseded non-empty stall histories kept so queued pointer events from a
/// slow handler or `view()` can still match the pose shown before the new main-thread frame.
pub(crate) const MAX_RETIRED_HIT_HISTORIES: usize = 4;

/// Maximum wall-clock age a superseded stall history stays retained before eviction.
pub(crate) const MAX_RETIRED_HIT_AGE: Duration = Duration::from_secs(2);

/// One stall frame submitted and scheduled by the off-thread worker.
#[derive(Clone, Debug)]
pub(crate) struct StallPresentedPose {
    /// Analytic sample instant passed to [`CommittedSpatialSnapshot::flatten_with_quads_at`].
    pub sample_at: Instant,
    /// Estimated display instant used only while `presented_slot` is absent or still pending.
    pub fallback_visible_at: Instant,
    /// Optional lock-free `MTLDrawable.presentedTime` slot filled when Metal presents or skips it.
    pub presented_slot: Option<Arc<PresentedTimeSlot>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CachedPose {
    None,
    Base,
    Sample(Instant),
}

fn compute_moved_mask(snapshot: &CommittedSpatialSnapshot) -> [u64; 4] {
    let len = snapshot.rows.len().min(MAX_SPATIAL_NODES);
    let mut moved = [false; MAX_SPATIAL_NODES];
    let mut mask = [0u64; 4];
    for sid in 1..len {
        let row = &snapshot.rows[sid];
        let p_idx = usize::from(row.parent).min(sid - 1);
        let is_moved = row.motion.is_some() || row.presence.is_some() || moved[p_idx];
        moved[sid] = is_moved;
        if is_moved {
            mask[sid / 64] |= 1u64 << (sid % 64);
        }
    }
    mask
}

/// Presented stall-frame poses anchored to one committed main-thread [`SpatialPoseStamp`].
///
/// Retained across `revoke_stall_present` (and, bounded, across subsequent main-thread frames via
/// [`StallHitStore`]) when the worker actually drew so pointer events queued during a stall still
/// hit-test against the pose that was on screen when the event arrived.
pub(crate) struct StallHitHistory {
    pub stamp: SpatialPoseStamp,
    row_keys: Vec<SpatialPoseRowKey>,
    moved_mask: [u64; 4],
    /// Submit instant of the committed main-thread frame that armed this history.
    visible_from: Instant,
    snapshot: Arc<CommittedSpatialSnapshot>,
    frames: Vec<StallPresentedPose>,
    nodes_scratch: Vec<SpatialNode>,
    quads_scratch: Vec<Instance>,
    cached_pose: CachedPose,
}

impl StallHitHistory {
    #[cfg(test)]
    pub(crate) fn new(stamp: SpatialPoseStamp, snapshot: Arc<CommittedSpatialSnapshot>) -> Self {
        let visible_from = snapshot.anchor;
        Self::with_context(stamp, Vec::new(), visible_from, snapshot)
    }

    pub(crate) fn with_context(
        stamp: SpatialPoseStamp,
        row_keys: Vec<SpatialPoseRowKey>,
        visible_from: Instant,
        snapshot: Arc<CommittedSpatialSnapshot>,
    ) -> Self {
        let moved_mask = compute_moved_mask(&snapshot);
        Self {
            stamp,
            row_keys,
            moved_mask,
            visible_from,
            snapshot,
            frames: Vec::new(),
            nodes_scratch: Vec::new(),
            quads_scratch: Vec::new(),
            cached_pose: CachedPose::None,
        }
    }

    #[inline]
    pub(crate) fn is_empty(&self) -> bool {
        self.frames.is_empty()
    }

    #[cfg(test)]
    pub(crate) fn len(&self) -> usize {
        self.frames.len()
    }

    /// Appends one presented stall frame, capped at [`MAX_STALL_RECORDS`].
    pub(crate) fn push(&mut self, pose: StallPresentedPose) {
        if self.frames.len() < MAX_STALL_RECORDS {
            self.frames.push(pose);
        }
    }

    /// Picks the `sample_at` of the stall frame visible on screen at `event_time`.
    ///
    /// Returns `None` when no stall frame had been shown yet (so callers keep the committed frame
    /// that armed this history) or when every recorded frame was discarded by Metal. When
    /// `event_time` is `None`, selects the latest non-discarded stall frame.
    pub(crate) fn sample_at_for(
        &self,
        event_time: Option<Instant>,
        mut clock: impl FnMut() -> (Instant, f64),
    ) -> Option<Instant> {
        if self.frames.is_empty() {
            return None;
        }
        let mut cached_clock: Option<(Instant, f64)> = None;
        let mut read_clock = || *cached_clock.get_or_insert_with(&mut clock);

        let Some(at) = event_time else {
            return self.frames.iter().rev().find_map(|frame| {
                let discarded = frame
                    .presented_slot
                    .as_ref()
                    .is_some_and(|slot| slot.read_with(&mut read_clock) == SlotState::Discarded);
                (!discarded).then_some(frame.sample_at)
            });
        };

        let mut best: Option<(Instant, Instant)> = None;
        for frame in &self.frames {
            let visible_at = match &frame.presented_slot {
                Some(slot) => match slot.read_with(&mut read_clock) {
                    SlotState::Presented(t) => t,
                    SlotState::Discarded => continue,
                    SlotState::Pending => frame.fallback_visible_at,
                },
                None => frame.fallback_visible_at,
            };
            if visible_at <= at && best.is_none_or(|(best_vis, _)| visible_at >= best_vis) {
                best = Some((visible_at, frame.sample_at));
            }
        }
        best.map(|(_, sample_at)| sample_at)
    }

    /// Flattens (with a 1-entry cache) either `sample_at` or this history's committed baseline
    /// (`None`) and temporarily applies it to `rt`, matching by [`SpatialPoseRowKey`] when a newer
    /// main-thread frame has changed `rt`'s [`SpatialPoseStamp`].
    fn apply_pose_to(
        &mut self,
        rt: &mut RuntimeCore,
        sample_at: Option<Instant>,
    ) -> Option<SavedSpatialPose> {
        let same_stamp = rt.spatial_pose_stamp() == Some(self.stamp);
        if !same_stamp && self.row_keys.is_empty() {
            return None;
        }
        match sample_at {
            Some(at) => {
                if self.cached_pose != CachedPose::Sample(at) {
                    self.snapshot.flatten_with_quads_at(
                        at,
                        &mut self.nodes_scratch,
                        &mut self.quads_scratch,
                    )?;
                    self.cached_pose = CachedPose::Sample(at);
                }
            }
            None => {
                if same_stamp {
                    return None;
                }
                if self.cached_pose != CachedPose::Base {
                    self.nodes_scratch.clear();
                    self.nodes_scratch
                        .extend(self.snapshot.rows.iter().map(|r| r.base_node));
                    self.cached_pose = CachedPose::Base;
                }
            }
        }
        if same_stamp {
            rt.apply_temp_spatial_pose(self.stamp, &self.nodes_scratch)
        } else {
            rt.apply_temp_spatial_pose_by_key(
                self.stamp.scale_bits,
                &self.row_keys,
                self.moved_mask,
                &self.nodes_scratch,
            )
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SupersededAt {
    At(Instant),
    Discarded,
}

struct RetiredStallHitHistory {
    history: StallHitHistory,
    superseded_fallback_at: Instant,
    superseded_slot: Option<Arc<PresentedTimeSlot>>,
    retired_at: Instant,
}

impl RetiredStallHitHistory {
    fn superseded_at(&self, clock: &mut impl FnMut() -> (Instant, f64)) -> SupersededAt {
        match &self.superseded_slot {
            Some(slot) => match slot.read_with(clock) {
                SlotState::Presented(t) => SupersededAt::At(t),
                SlotState::Discarded => SupersededAt::Discarded,
                SlotState::Pending => SupersededAt::At(self.superseded_fallback_at),
            },
            None => SupersededAt::At(self.superseded_fallback_at),
        }
    }
}

/// Which retained or active pose covers an input event's arrival timestamp.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SelectedStallPose {
    /// Event arrived while retired history `index`'s original committed frame was still on screen
    /// (before its first off-thread stall frame scanned out).
    RetiredBase(usize),
    /// Event arrived while retired history `index`'s stall frame sampled at `Instant` was shown.
    RetiredSample(usize, Instant),
    /// Event arrived before the active history's first stall frame scanned out, while `rt` has
    /// already stepped to a newer stamp without presenting yet.
    ActiveBase,
    /// Event arrived while the active history's stall frame sampled at `Instant` was shown.
    ActiveSample(Instant),
}

/// Owns the active lease's [`StallHitHistory`] plus a bounded ring of recently superseded
/// non-empty histories for queued events from stalls inside handlers or `view()`.
#[derive(Default)]
pub(crate) struct StallHitStore {
    active: Option<StallHitHistory>,
    retired: VecDeque<RetiredStallHitHistory>,
}

impl StallHitStore {
    #[inline]
    pub(crate) fn is_empty(&self) -> bool {
        self.active.is_none() && self.retired.is_empty()
    }

    #[inline]
    pub(crate) fn has_active(&self) -> bool {
        self.active.is_some()
    }

    /// True when at least one presented stall frame is stored in `active` or `retired`.
    #[inline]
    pub(crate) fn has_any_frames(&self) -> bool {
        !self.retired.is_empty() || self.active.as_ref().is_some_and(|h| !h.is_empty())
    }

    /// True when the next main-thread drawable should record its `MTLDrawable.presentedTime` so
    /// queued stall events can be compared against the instant the new frame actually scanned out.
    #[inline]
    pub(crate) fn needs_main_present_slot(&self) -> bool {
        self.active.as_ref().is_some_and(|h| !h.is_empty())
            || self.retired.back().is_some_and(|r| {
                r.superseded_slot
                    .as_deref()
                    .is_some_and(PresentedTimeSlot::is_discarded)
            })
    }

    #[cfg(test)]
    pub(crate) fn retired_len(&self) -> usize {
        self.retired.len()
    }

    #[inline]
    pub(crate) fn set_active(&mut self, history: Option<StallHitHistory>) {
        self.active = history;
    }

    #[inline]
    pub(crate) fn push_active(&mut self, pose: StallPresentedPose) {
        if let Some(history) = self.active.as_mut() {
            history.push(pose);
        }
    }

    /// Drops an unused `active` snapshot immediately on the common unstalled revoke path.
    #[inline]
    pub(crate) fn drop_empty_active(&mut self) {
        if self.active.as_ref().is_some_and(StallHitHistory::is_empty) {
            self.active = None;
        }
    }

    pub(crate) fn clear(&mut self) {
        self.active = None;
        self.retired.clear();
    }

    /// Evicts retired histories at or past [`MAX_RETIRED_HIT_AGE`].
    pub(crate) fn prune(&mut self, now: Instant) {
        while self
            .retired
            .front()
            .is_some_and(|r| now.saturating_duration_since(r.retired_at) >= MAX_RETIRED_HIT_AGE)
        {
            self.retired.pop_front();
        }
    }

    /// Retires the current `active` history when a new main-thread frame finishes presenting.
    ///
    /// Empty histories are dropped without allocating; non-empty histories stay in a bounded ring
    /// until `superseded_slot` (or `superseded_fallback_at`) and [`MAX_RETIRED_HIT_AGE`] expire.
    pub(crate) fn retire_active(
        &mut self,
        submitted: Instant,
        superseded_fallback_at: Instant,
        superseded_slot: Option<Arc<PresentedTimeSlot>>,
    ) {
        self.prune(submitted);
        let prev = self.active.take().filter(|h| !h.is_empty());
        if prev.is_none()
            && let Some(last) = self.retired.back_mut()
            && last
                .superseded_slot
                .as_deref()
                .is_some_and(PresentedTimeSlot::is_discarded)
        {
            last.superseded_fallback_at = superseded_fallback_at;
            last.superseded_slot = superseded_slot;
            return;
        }
        if let Some(history) = prev {
            self.retired.push_back(RetiredStallHitHistory {
                history,
                superseded_fallback_at,
                superseded_slot,
                retired_at: submitted,
            });
            while self.retired.len() > MAX_RETIRED_HIT_HISTORIES {
                self.retired.pop_front();
            }
        }
    }

    /// Selects the retired or active stall pose visible at `event_time`.
    pub(crate) fn select(
        &self,
        event_time: Option<Instant>,
        cur_stamp: Option<SpatialPoseStamp>,
        mut clock: impl FnMut() -> (Instant, f64),
    ) -> Option<SelectedStallPose> {
        let mut cached_clock: Option<(Instant, f64)> = None;
        let mut read_clock = || *cached_clock.get_or_insert_with(&mut clock);

        if let Some(at) = event_time {
            for idx in (0..self.retired.len()).rev() {
                let entry = &self.retired[idx];
                let before_superseded = match entry.superseded_at(&mut read_clock) {
                    SupersededAt::At(t) => at < t,
                    SupersededAt::Discarded => true,
                };
                if !before_superseded {
                    break;
                }
                if at < entry.history.visible_from {
                    continue;
                }
                return Some(match entry.history.sample_at_for(Some(at), &mut read_clock) {
                    Some(sample_at) => SelectedStallPose::RetiredSample(idx, sample_at),
                    None => SelectedStallPose::RetiredBase(idx),
                });
            }
        }

        let active = self.active.as_ref()?;
        if active.is_empty() {
            return None;
        }
        if let Some(sample_at) = active.sample_at_for(event_time, &mut read_clock) {
            return Some(SelectedStallPose::ActiveSample(sample_at));
        }
        if cur_stamp != Some(active.stamp)
            && event_time.is_some_and(|at| at >= active.visible_from)
        {
            return Some(SelectedStallPose::ActiveBase);
        }
        None
    }

    /// Prunes expired retired histories and temporarily applies the pose shown at `event_time`.
    pub(crate) fn apply_to(
        &mut self,
        rt: &mut RuntimeCore,
        event_time: Option<Instant>,
        now: Instant,
        clock: impl FnMut() -> (Instant, f64),
    ) -> Option<SavedSpatialPose> {
        self.prune(now);
        let selected = self.select(event_time, rt.spatial_pose_stamp(), clock)?;
        match selected {
            SelectedStallPose::RetiredBase(idx) => self.retired[idx].history.apply_pose_to(rt, None),
            SelectedStallPose::RetiredSample(idx, at) => {
                self.retired[idx].history.apply_pose_to(rt, Some(at))
            }
            SelectedStallPose::ActiveBase => self.active.as_mut()?.apply_pose_to(rt, None),
            SelectedStallPose::ActiveSample(at) => {
                self.active.as_mut()?.apply_pose_to(rt, Some(at))
            }
        }
    }
}

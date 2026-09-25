//! The buffer's side of live row attribution
//! ([`crate::speaker_engine::live_rows`]).
//!
//! When it is active, the attributor is the only automatic writer of a row's
//! speaker. The grid keeps running because turn membership and caption
//! boundaries read its local timeline, but every grid writer that would put
//! its own answer on a row returns early (see `grid_row_writers_retired`).
//! Two writers fighting over one row is exactly the "names keep changing"
//! symptom this replaces.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

use super::{LiveTranscriptBuffer, LiveTranscriptSegment};

/// First speaker the attributor gives a row.
pub(crate) const LOCAL_ROW_ATTRIBUTION: &str = "local_row_attribution";
/// The attributor changed a speaker it had already shown — an automatic
/// correction the reader may notice, so the frontend marks it.
pub(crate) const LOCAL_ROW_RELABEL: &str = "local_row_relabel";

/// One committed final, as the attributor needs it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct RowCommit {
    pub id: String,
    pub start_ms: i64,
    pub end_ms: i64,
    pub turn_key: Option<String>,
}

/// A row's current owner as the buffer holds it, for reconciling the
/// attributor with corrections made elsewhere.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct RowOwner {
    pub id: String,
    pub speaker_id: Option<String>,
    /// A reader's correction (any `manual…` reason) or a source-locked row.
    pub locked: bool,
}

/// What [`LiveTranscriptBuffer::apply_row_attribution`] changed.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct RowAttributionApply {
    /// Rows whose speaker changed.
    pub changed: usize,
    /// Of those, rows that already showed a different speaker.
    pub relabeled: usize,
}

/// How Stop asks the attributor for its final pass; returns whether the pass
/// completed before the deadline.
pub(crate) type RowAttributionStop = Box<dyn Fn(std::time::Duration) -> bool + Send + Sync>;

/// Session state the buffer keeps for the attributor.
#[derive(Default)]
pub(crate) struct RowAttributionHook {
    active: AtomicBool,
    finished: AtomicBool,
    commits: Mutex<Vec<RowCommit>>,
    stop: Mutex<Option<RowAttributionStop>>,
}

/// A row the pass may never change: the reader decided it, or a source lock
/// protects it.
pub(crate) fn row_is_locked(row: &LiveTranscriptSegment) -> bool {
    row.source_attribution_locked
        || row
            .speaker_update_reason
            .as_deref()
            .is_some_and(|reason| reason.starts_with("manual"))
}

impl LiveTranscriptBuffer {
    /// Make the live attributor the owner of automatic row speakers for this
    /// session. Only meaningful with local-first attribution.
    pub(crate) fn enable_row_attribution(&self) {
        self.row_attribution.active.store(true, Ordering::Release);
    }

    pub(crate) fn row_attribution_active(&self) -> bool {
        self.row_attribution.active.load(Ordering::Acquire)
    }

    /// The grid still builds its local timeline, but none of its writers may
    /// put a speaker on a row while the attributor owns them.
    pub(crate) fn grid_row_writers_retired(&self) -> bool {
        self.local_first() && self.row_attribution_active()
    }

    /// The attributor's final pass completed, so the saved transcript already
    /// carries its answer and the post-stop re-derivation has nothing to add.
    pub(crate) fn row_attribution_finished(&self) -> bool {
        self.row_attribution.finished.load(Ordering::Acquire)
    }

    pub(crate) fn mark_row_attribution_finished(&self) {
        self.row_attribution.finished.store(true, Ordering::Release);
    }

    /// Register how Stop asks the attributor for its final pass. The callback
    /// returns whether the pass completed before the deadline.
    pub(crate) fn set_row_attribution_stop(&self, stop: RowAttributionStop) {
        *self
            .row_attribution
            .stop
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = Some(stop);
    }

    /// Run the attributor's final pass. `true` when it completed, or when no
    /// attributor is attached to this session.
    pub(crate) fn finish_row_attribution(&self, timeout: std::time::Duration) -> bool {
        let stop = self
            .row_attribution
            .stop
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take();
        match stop {
            Some(stop) => stop(timeout),
            None => true,
        }
    }

    pub(super) fn queue_row_attribution_commit(&self, row: &LiveTranscriptSegment) {
        if !self.grid_row_writers_retired() {
            return;
        }
        self.row_attribution
            .commits
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push(RowCommit {
                id: row.id.clone(),
                start_ms: row.start_ms,
                end_ms: row.end_ms,
                turn_key: row.turn_key.as_deref().map(str::to_owned),
            });
    }

    /// The speaker the attributor currently shows on the newest earlier row of
    /// this row's turn, if any.
    pub(super) fn row_attribution_turn_speaker(
        &self,
        row: &LiveTranscriptSegment,
    ) -> Option<String> {
        let turn = row.turn_key.as_deref()?;
        self.segments
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .rev()
            .filter(|other| other.id != row.id && other.turn_key.as_deref() == Some(turn))
            .find_map(|other| {
                let automatic = other
                    .speaker_update_reason
                    .as_deref()
                    .is_some_and(|reason| {
                        reason == LOCAL_ROW_ATTRIBUTION || reason == LOCAL_ROW_RELABEL
                    });
                automatic.then(|| other.speaker_id.clone()).flatten()
            })
    }

    pub(crate) fn take_row_attribution_commits(&self) -> Vec<RowCommit> {
        std::mem::take(
            &mut *self
                .row_attribution
                .commits
                .lock()
                .unwrap_or_else(|e| e.into_inner()),
        )
    }

    /// Every row's current owner, oldest first.
    pub(crate) fn row_owners(&self) -> Vec<RowOwner> {
        self.segments
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .map(|row| RowOwner {
                id: row.id.clone(),
                speaker_id: row.speaker_id.clone(),
                locked: row_is_locked(row),
            })
            .collect()
    }

    /// Put the attributor's answer on rows. Corrected and source-locked rows
    /// are skipped however the pass decided, so a correction that lands
    /// between a pass and its apply still wins.
    pub(crate) fn apply_row_attribution(
        &self,
        changes: &[(String, Option<String>)],
    ) -> RowAttributionApply {
        let mut applied = RowAttributionApply::default();
        if changes.is_empty() || !self.grid_row_writers_retired() {
            return applied;
        }
        let Some(_transition) = self.begin_speaker_state_transition() else {
            return applied;
        };
        let now = self.next_live_update_ms();
        let Some(mut segments) = self.segments_write() else {
            return applied;
        };
        for (id, speaker) in changes {
            let Some(row) = segments.iter_mut().find(|row| row.id == *id) else {
                continue;
            };
            if row_is_locked(row) || row.speaker_id == *speaker {
                continue;
            }
            let relabel = row.speaker_id.is_some();
            if !Self::advance_automatic_row_speaker_revision(row) {
                continue;
            }
            row.speaker_id.clone_from(speaker);
            row.speaker_updated_at = Some(now);
            row.speaker_update_reason = Some(
                if relabel {
                    LOCAL_ROW_RELABEL
                } else {
                    LOCAL_ROW_ATTRIBUTION
                }
                .to_string(),
            );
            applied.changed += 1;
            if relabel {
                applied.relabeled += 1;
            }
        }
        applied
    }

    /// The voice library as the attributor's pass sees it.
    pub(crate) fn row_attribution_library(
        &self,
    ) -> crate::speaker_engine::live_rows::engine_ops::LiveRowLibrary {
        self.engine.live_row_library()
    }

    pub(crate) fn speaker_exists(&self, cluster_id: &str) -> bool {
        self.engine.contains_cluster(cluster_id)
    }

    /// A new anonymous speaker for the attributor.
    pub(crate) fn create_row_attribution_speaker(&self) -> Option<String> {
        let _transition = self.begin_speaker_state_transition()?;
        self.engine.create_live_row_cluster()
    }

    /// Record the voice the attributor judged a speaker's rows by.
    pub(crate) fn record_row_attribution_evidence(
        &self,
        cluster_id: &str,
        centroid: &[f32],
        observations: u32,
    ) {
        self.engine
            .set_live_row_evidence(cluster_id, centroid, observations);
    }

    /// Name or unname an automatic speaker from the library.
    pub(crate) fn name_row_attribution_speaker(
        &self,
        cluster_id: &str,
        profile: Option<&str>,
    ) -> bool {
        let Some(_transition) = self.begin_speaker_state_transition() else {
            return false;
        };
        self.engine.set_live_row_name(cluster_id, profile)
    }

    /// Fold one automatic speaker into another and move its rows, in one
    /// speaker-state transition so no reader sees the engine merged while the
    /// rows still point at the old speaker.
    pub(crate) fn absorb_row_attribution_speaker(&self, from: &str, into: &str) -> bool {
        let Some(_transition) = self.begin_speaker_state_transition() else {
            return false;
        };
        match self.engine.absorb_live_row_cluster(from, into) {
            Some(effect) => {
                self.apply_merge_effects(&[effect]);
                true
            }
            None => false,
        }
    }

    /// Speaker for an in-flight caption. While the attributor owns rows a
    /// caption carries no speaker of its own: the grid's instantaneous guess
    /// would flash one name on the tail and another on the committed row.
    pub(crate) fn partial_speaker_at(&self, start_ms: i64, end_ms: i64) -> Option<String> {
        if self.grid_row_writers_retired() {
            return None;
        }
        self.local_speaker_at(start_ms, end_ms)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn buffer_with_rows() -> (LiveTranscriptBuffer, Vec<String>) {
        let b = LiveTranscriptBuffer::new("m".into());
        b.set_local_first(true);
        b.enable_row_attribution();
        let mut ids = Vec::new();
        for (s, e) in [(0, 2_000), (2_000, 4_000), (4_000, 6_000)] {
            let (row, _) = b.push_final_segment(s, e, format!("turn {s}"), None, None, None);
            ids.push(row.id);
        }
        (b, ids)
    }

    #[test]
    fn committed_rows_reach_the_attributor_without_a_grid_speaker() {
        let (b, ids) = buffer_with_rows();
        let commits = b.take_row_attribution_commits();
        assert_eq!(
            commits.iter().map(|c| c.id.clone()).collect::<Vec<_>>(),
            ids
        );
        assert!(commits.iter().all(|c| c.turn_key.is_some()));
        assert!(b.take_row_attribution_commits().is_empty());
        assert!(b.row_owners().iter().all(|o| o.speaker_id.is_none()));
    }

    #[test]
    fn apply_writes_first_answers_and_marks_later_changes_as_relabels() {
        let (b, ids) = buffer_with_rows();
        let first = b.apply_row_attribution(&[
            (ids[0].clone(), Some("A".into())),
            (ids[1].clone(), Some("B".into())),
        ]);
        assert_eq!(
            first,
            RowAttributionApply {
                changed: 2,
                relabeled: 0
            }
        );
        let again = b.apply_row_attribution(&[(ids[0].clone(), Some("A".into()))]);
        assert_eq!(again.changed, 0);
        let moved = b.apply_row_attribution(&[(ids[1].clone(), Some("A".into()))]);
        assert_eq!(
            moved,
            RowAttributionApply {
                changed: 1,
                relabeled: 1
            }
        );
        let rows = b.snapshot_segments();
        assert_eq!(rows[1].speaker_id.as_deref(), Some("A"));
        assert_eq!(
            rows[1].speaker_update_reason.as_deref(),
            Some(LOCAL_ROW_RELABEL)
        );
        assert_eq!(
            rows[0].speaker_update_reason.as_deref(),
            Some(LOCAL_ROW_ATTRIBUTION)
        );
    }

    #[test]
    fn a_reader_correction_is_never_overwritten() {
        let (b, ids) = buffer_with_rows();
        b.apply_row_attribution(&[(ids[0].clone(), Some("A".into()))]);
        assert!(b.assign_segment_speaker(&ids[0], "M", "manual_reassign"));
        let applied = b.apply_row_attribution(&[(ids[0].clone(), Some("A".into()))]);
        assert_eq!(applied.changed, 0);
        assert_eq!(b.snapshot_segments()[0].speaker_id.as_deref(), Some("M"));
        let owners = b.row_owners();
        assert!(owners[0].locked);
        assert!(!owners[1].locked);
    }

    #[test]
    fn a_row_continuing_a_named_turn_shows_that_speaker_at_commit() {
        let b = LiveTranscriptBuffer::new("m".into());
        b.set_local_first(true);
        b.enable_row_attribution();
        let (first, _) = b.push_final_segment(0, 900, "one".into(), None, None, None);
        assert_eq!(
            first.speaker_id, None,
            "a new turn waits for the attributor"
        );
        b.apply_row_attribution(&[(first.id.clone(), Some("A".into()))]);
        let (second, _) = b.push_final_segment(900, 1_800, "two".into(), None, None, None);
        assert_eq!(second.turn_key, first.turn_key);
        assert_eq!(second.speaker_id.as_deref(), Some("A"));
        assert_eq!(
            b.snapshot_segments()[1].speaker_update_reason.as_deref(),
            Some(LOCAL_ROW_ATTRIBUTION)
        );
        // A reader's correction is theirs, not an automatic answer to spread.
        assert!(b.assign_segment_speaker(&first.id, "M", "manual_reassign"));
        assert!(b.assign_segment_speaker(&second.id, "M", "manual_reassign"));
        let (third, _) = b.push_final_segment(1_800, 2_600, "three".into(), None, None, None);
        assert_eq!(third.turn_key, first.turn_key);
        assert_eq!(third.speaker_id, None);
    }

    #[test]
    fn nothing_is_queued_or_written_when_the_attributor_is_off() {
        let b = LiveTranscriptBuffer::new("m".into());
        b.set_local_first(true);
        let (row, _) = b.push_final_segment(0, 2_000, "x".into(), None, None, None);
        assert!(b.take_row_attribution_commits().is_empty());
        let applied = b.apply_row_attribution(&[(row.id, Some("A".into()))]);
        assert_eq!(applied.changed, 0);
    }

    #[test]
    fn the_stop_callback_runs_once() {
        let b = LiveTranscriptBuffer::new("m".into());
        assert!(b.finish_row_attribution(std::time::Duration::from_millis(1)));
        let calls = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let seen = calls.clone();
        b.set_row_attribution_stop(Box::new(move |_| {
            seen.fetch_add(1, Ordering::SeqCst);
            false
        }));
        assert!(!b.finish_row_attribution(std::time::Duration::from_millis(1)));
        assert!(b.finish_row_attribution(std::time::Duration::from_millis(1)));
        assert_eq!(calls.load(Ordering::SeqCst), 1);
    }
}

//! The buffer's side of live row attribution
//! ([`crate::speaker_engine::live_rows`]).
//!
//! When it is active, the attributor is the only automatic writer of a row's
//! speaker. The grid keeps running because turn membership and caption
//! boundaries read its local timeline, but every grid writer that would put
//! its own answer on a row returns early (see `grid_row_writers_retired`).
//! Two writers fighting over one row is exactly the "names keep changing"
//! symptom this replaces.

use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

use super::{LiveTranscriptBuffer, LiveTranscriptSegment};

/// First speaker the attributor gives a row.
pub(crate) const LOCAL_ROW_ATTRIBUTION: &str = "local_row_attribution";
/// The attributor changed a speaker it had already shown — an automatic
/// correction the reader may notice, so the frontend marks it.
pub(crate) const LOCAL_ROW_RELABEL: &str = "local_row_relabel";
/// The attributor found two of its speakers were one person and moved the
/// rows of one onto the other. Automatic, local, and a correction the reader
/// may notice — the name says all three for the code that classifies reasons.
pub(crate) const LOCAL_ROW_MERGE: &str = "local_row_merge";

/// Whether a reason is one of the attributor's own automatic writes.
pub(crate) fn is_row_attribution_reason(reason: Option<&str>) -> bool {
    matches!(
        reason,
        Some(LOCAL_ROW_ATTRIBUTION | LOCAL_ROW_RELABEL | LOCAL_ROW_MERGE)
    )
}

/// How far back a new row looks for the earlier rows of its turn. A turn's
/// rows are the newest ones; this only bounds the scan.
const TURN_LOOKBACK_ROWS: usize = 256;

/// One committed final, as the attributor needs it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct RowCommit {
    pub id: String,
    pub start_ms: i64,
    pub end_ms: i64,
    pub turn_key: Option<String>,
    /// The speaker the row already shows: the turn's speaker it continues.
    pub speaker_id: Option<String>,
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

/// What Stop's request for the attributor's final pass came back with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum FinalPass {
    /// It did not land while Stop waited, or no attributor could run it.
    Missed,
    /// It landed and decided every row of the meeting, however long (LUM-0328).
    Whole,
}

/// How Stop asks the attributor for its final pass.
pub(crate) type RowAttributionStop = Box<dyn Fn(std::time::Duration) -> FinalPass + Send + Sync>;

/// Session state the buffer keeps for the attributor.
#[derive(Default)]
pub(crate) struct RowAttributionHook {
    active: AtomicBool,
    finished: AtomicBool,
    /// Stop has asked for the final pass; an attributor still loading its
    /// model must not take over after that.
    stopping: AtomicBool,
    commits: Mutex<Vec<RowCommit>>,
    stop: Mutex<Option<RowAttributionStop>>,
    /// Anonymous speakers under the speaker floor whose voice the attributor's final pass found
    /// clearly their own (LUM-0326); kept at Stop.
    quiet_speakers: Mutex<HashSet<String>>,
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
    #[cfg(test)]
    pub(crate) fn enable_row_attribution(&self) {
        self.row_attribution.active.store(true, Ordering::Release);
    }

    pub(crate) fn row_attribution_active(&self) -> bool {
        self.row_attribution.active.load(Ordering::Acquire)
    }

    /// Hand automatic row speakers back to the grid writers: the attributor
    /// stopped unexpectedly, and a meeting with no writer at all would leave
    /// every later row unnamed.
    pub(crate) fn disable_row_attribution(&self) {
        self.row_attribution.active.store(false, Ordering::Release);
    }

    /// The grid still builds its local timeline, but none of its writers may
    /// put a speaker on a row while the attributor owns them.
    pub(crate) fn grid_row_writers_retired(&self) -> bool {
        self.local_first() && self.row_attribution_active()
    }

    /// The attributor's final pass decided every row of the meeting while Stop
    /// waited, and no row arrived after it, so the saved transcript already
    /// carries its answer and the post-stop re-derivation has nothing to add.
    pub(crate) fn row_attribution_finished(&self) -> bool {
        self.row_attribution.finished.load(Ordering::Acquire)
            && self
                .row_attribution
                .commits
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .is_empty()
    }

    /// Hand row speakers to a running attributor: register how Stop asks for
    /// its final pass, retire the grid writers, and give the attributor every
    /// row already committed — with the speaker each shows — so its final pass
    /// decides the whole meeting, not only what came after it loaded. Refused
    /// once Stop has begun, so an attributor that finished loading too late
    /// never takes over a meeting that is already ending.
    pub(crate) fn install_row_attribution(&self, stop: RowAttributionStop) -> bool {
        {
            let mut slot = self
                .row_attribution
                .stop
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            if self.row_attribution.stopping.load(Ordering::Acquire) {
                return false;
            }
            *slot = Some(stop);
            self.row_attribution.active.store(true, Ordering::Release);
        }
        // Rows are read after the switch, and never under the queue's lock (the
        // commit path queues while holding the segments lock). A row committed
        // in between is both queued and read here; it is adopted once, in
        // commit order, ahead of anything newer.
        let adopted: Vec<RowCommit> = self
            .segments
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .map(|row| RowCommit {
                id: row.id.clone(),
                start_ms: row.start_ms,
                end_ms: row.end_ms,
                turn_key: row.turn_key.as_deref().map(str::to_owned),
                speaker_id: row.speaker_id.clone(),
            })
            .collect();
        if !adopted.is_empty() {
            let ids: std::collections::HashSet<String> =
                adopted.iter().map(|c| c.id.clone()).collect();
            let mut queue = self
                .row_attribution
                .commits
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            let newer: Vec<RowCommit> = std::mem::take(&mut *queue)
                .into_iter()
                .filter(|c| !ids.contains(&c.id))
                .collect();
            *queue = adopted;
            queue.extend(newer);
        }
        true
    }

    /// Stop has asked for the final pass (whether or not an attributor ran).
    pub(crate) fn row_attribution_stopping(&self) -> bool {
        self.row_attribution.stopping.load(Ordering::Acquire)
    }

    /// Register how Stop asks the attributor for its final pass. The callback
    /// returns whether the pass completed before the deadline.
    #[cfg(test)]
    pub(crate) fn set_row_attribution_stop(&self, stop: RowAttributionStop) {
        *self
            .row_attribution
            .stop
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = Some(stop);
    }

    /// Run the attributor's final pass. `true` when it landed, or when no
    /// attributor is attached to this session: the acoustic drain is then
    /// complete. A pass that landed decided the whole meeting and marks the
    /// session finished, which is what lets Stop skip the post-stop pass.
    /// Decided here, on the thread that is waiting, never by the attributor:
    /// a final pass that finishes after Stop gave up must not count.
    pub(crate) fn finish_row_attribution(&self, timeout: std::time::Duration) -> bool {
        let stop = {
            let mut slot = self
                .row_attribution
                .stop
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            self.row_attribution.stopping.store(true, Ordering::Release);
            slot.take()
        };
        match stop {
            Some(stop) => match stop(timeout) {
                FinalPass::Whole => {
                    self.row_attribution.finished.store(true, Ordering::Release);
                    true
                }
                FinalPass::Missed => false,
            },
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
                speaker_id: row.speaker_id.clone(),
            });
    }

    /// The speaker the attributor currently shows on the newest earlier row of
    /// this row's turn, if that row carries the attributor's own answer. A
    /// reader's correction on it is theirs, not an answer to spread, and an
    /// older row's speaker is not what the turn shows now.
    pub(super) fn row_attribution_turn_speaker(
        &self,
        row: &LiveTranscriptSegment,
    ) -> Option<String> {
        let turn = row.turn_key.as_deref()?;
        let segments = self.segments.read().unwrap_or_else(|e| e.into_inner());
        let newest = segments
            .iter()
            .rev()
            .take(TURN_LOOKBACK_ROWS)
            .find(|other| other.id != row.id && other.turn_key.as_deref() == Some(turn))?;
        is_row_attribution_reason(newest.speaker_update_reason.as_deref())
            .then(|| newest.speaker_id.clone())
            .flatten()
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
    #[cfg(test)]
    pub(crate) fn row_owners(&self) -> Vec<RowOwner> {
        self.row_owners_since(None).0
    }

    /// The owners of rows whose speaker changed after `after` (a
    /// `speaker_updated_at` value), oldest first, and the newest such value
    /// seen. Every speaker writer stamps that field from one forward-only
    /// clock, so a caller that passes back the returned value sees each change
    /// once without copying every row of a long meeting every second.
    pub(crate) fn row_owners_since(&self, after: Option<i64>) -> (Vec<RowOwner>, Option<i64>) {
        let segments = self.segments.read().unwrap_or_else(|e| e.into_inner());
        // A first read sees every row; after it, only rows stamped later. The
        // floor matters when no row has changed speaker yet.
        let mut newest = Some(after.unwrap_or(i64::MIN));
        let owners = segments
            .iter()
            .filter(|row| match (after, row.speaker_updated_at) {
                (None, _) => true,
                (Some(after), Some(at)) => at > after,
                (Some(_), None) => false,
            })
            .map(|row| {
                newest = newest.max(row.speaker_updated_at);
                RowOwner {
                    id: row.id.clone(),
                    speaker_id: row.speaker_id.clone(),
                    locked: row_is_locked(row),
                }
            })
            .collect();
        (owners, newest)
    }

    /// Speakers a reader named, with the library profile each was linked to.
    pub(crate) fn row_attribution_manual_ids(
        &self,
    ) -> std::collections::HashMap<String, Option<String>> {
        self.engine.live_row_manual_ids()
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

    /// The anonymous speakers under the floor that the attributor's latest pass found to have a
    /// voice of their own (LUM-0326). Only the final pass names any; every other pass clears them.
    pub(crate) fn set_row_attribution_quiet_speakers(&self, ids: &[String]) {
        *self
            .row_attribution
            .quiet_speakers
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = ids.iter().cloned().collect();
    }

    /// Whether the attributor's final pass found `cluster_id` to be a quiet speaker with a voice
    /// of its own (LUM-0326).
    pub(crate) fn is_row_attribution_quiet_speaker(&self, cluster_id: &str) -> bool {
        self.row_attribution
            .quiet_speakers
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .contains(cluster_id)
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
    /// rows still point at the old speaker. Refused while any row a reader
    /// decided shows `from`: the merge would move that row and undo them.
    pub(crate) fn absorb_row_attribution_speaker(&self, from: &str, into: &str) -> bool {
        let Some(_transition) = self.begin_speaker_state_transition() else {
            return false;
        };
        let decided_by_reader = self
            .segments
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .any(|row| row.speaker_id.as_deref() == Some(from) && row_is_locked(row));
        if decided_by_reader {
            return false;
        }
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

    /// A speaker the attributor created and gave its voice, shown on `rows`.
    fn attributor_speaker_on(b: &LiveTranscriptBuffer, rows: &[String]) -> String {
        let sid = b
            .create_row_attribution_speaker()
            .expect("attributor speaker");
        b.record_row_attribution_evidence(&sid, &[1.0, 0.0, 0.0, 0.0], 2);
        let changes: Vec<_> = rows
            .iter()
            .map(|id| (id.clone(), Some(sid.clone())))
            .collect();
        assert_eq!(b.apply_row_attribution(&changes).changed, rows.len());
        sid
    }

    fn roster_source(b: &LiveTranscriptBuffer, sid: &str) -> String {
        b.snapshot_speakers_for_ui()
            .into_iter()
            .find(|speaker| speaker.id == sid)
            .map(|speaker| speaker.match_source)
            .expect("speaker on the roster")
    }

    #[test]
    fn a_speaker_the_attributor_founded_is_numbered_at_once() {
        // LUM-0299: the attributor founds a speaker from two seconds of voiced audio or two
        // agreeing rows, and the live view waits for two agreeing passes. The roster's grid
        // budget (5 s across three finals, or 8 s at once) then held that person under
        // "Unknown speaker" for about ten more seconds.
        let b = LiveTranscriptBuffer::new("m".into());
        b.set_local_first(true);
        b.enable_row_attribution();
        let (row, _) = b.push_final_segment(0, 2_400, "hello there".into(), None, None, None);
        let sid = attributor_speaker_on(&b, &[row.id]);
        assert_eq!(roster_source(&b, &sid), "unknown");
    }

    #[test]
    fn the_settle_watermark_does_not_hold_back_attributor_lines() {
        // The watermark waits out the grid's next two contexts, which may still rewrite a
        // grid line's owner; no grid writer touches a line the attributor wrote.
        let b = LiveTranscriptBuffer::new("m".into());
        b.set_local_first(true);
        b.activate_audio_clock_contexts();
        assert!(b.claim_local_context_end(8_000));
        b.enable_row_attribution();
        let (row, _) = b.push_final_segment(4_000, 8_000, "just now".into(), None, None, None);
        let sid = attributor_speaker_on(&b, &[row.id]);
        assert_eq!(roster_source(&b, &sid), "unknown");
    }

    #[test]
    fn a_new_speakers_recent_lines_count_when_the_roster_is_full() {
        // With more anonymous speakers than the roster shows, speakers compete on the speech
        // counted for them. A new speaker whose lines all sit inside the grid's settle window
        // must not count as having said nothing and drop off the roster.
        let b = LiveTranscriptBuffer::new("m".into());
        b.set_local_first(true);
        b.activate_audio_clock_contexts();
        assert!(b.claim_local_context_end(16_000));
        b.enable_row_attribution();
        let (old, _) = b.push_final_segment(0, 1_000, "earlier".into(), None, None, None);
        let (a, _) = b.push_final_segment(9_000, 12_000, "new voice".into(), None, None, None);
        let (c, _) = b.push_final_segment(12_000, 15_000, "still new".into(), None, None, None);
        let earlier = attributor_speaker_on(&b, &[old.id]);
        let newer = attributor_speaker_on(&b, &[a.id, c.id]);
        let shown: Vec<String> = b
            .snapshot_speakers_for_ui_limited(1)
            .into_iter()
            .map(|speaker| speaker.id)
            .collect();
        assert_eq!(shown, vec![newer], "not {earlier}");
    }

    #[test]
    fn a_grid_hypothesis_still_earns_its_number() {
        // Only the attributor's own speakers skip the budget: the same short line owned by a
        // grid hypothesis stays provisional, as before.
        let b = LiveTranscriptBuffer::new("m".into());
        b.set_local_first(true);
        let (row, _) = b.push_final_segment(0, 2_400, "hello there".into(), None, None, None);
        let sid = b
            .assign_turn_acoustically(&[1.0, 0.0, 0.0, 0.0])
            .expect("grid hypothesis");
        assert!(b.assign_segment_speaker(&row.id, &sid, "local_first"));
        assert_eq!(roster_source(&b, &sid), "provisional");
    }

    #[test]
    fn two_short_attributor_fragments_wait_for_more_speech() {
        // Two sub-second lines that merely agree have said nothing yet: numbered, or saved as a
        // participant, they would invent one. They wait until the speaker has the attributor's
        // founding amount of speech, and are then numbered at once.
        let b = LiveTranscriptBuffer::new("m".into());
        b.set_local_first(true);
        b.enable_row_attribution();
        let (first, _) = b.push_final_segment(0, 400, "yeah".into(), None, None, None);
        let (second, _) = b.push_final_segment(3_000, 3_400, "right".into(), None, None, None);
        let sid = attributor_speaker_on(&b, &[first.id, second.id]);
        assert_eq!(roster_source(&b, &sid), "provisional");
        let saved = crate::db::transcript_document::transcript_json_from_live_buffer_with_budget(
            &b, "test", 20,
        )
        .unwrap()
        .expect("a document");
        let speaker = saved.speakers.iter().find(|s| s.id == sid).expect("saved");
        assert_eq!(
            speaker.match_source, "provisional",
            "not saved as a participant"
        );

        let (longer, _) =
            b.push_final_segment(5_000, 7_000, "and one more".into(), None, None, None);
        // The line continues the speaker's turn, so it shows their speaker at commit.
        assert_eq!(longer.speaker_id.as_deref(), Some(sid.as_str()));
        assert_eq!(roster_source(&b, &sid), "unknown");
    }

    #[test]
    fn a_numbered_attributor_speaker_keeps_its_number_when_a_line_is_moved_onto_it() {
        // Once shown, a number is not taken away: a reader moving a line onto the speaker writes a
        // reason the attributor did not, but the speaker was already promoted.
        let b = LiveTranscriptBuffer::new("m".into());
        b.set_local_first(true);
        b.enable_row_attribution();
        let (row, _) = b.push_final_segment(0, 2_400, "hello there".into(), None, None, None);
        let (moved, _) = b.push_final_segment(3_000, 3_600, "and this".into(), None, None, None);
        let sid = attributor_speaker_on(&b, &[row.id]);
        assert_eq!(roster_source(&b, &sid), "unknown");
        assert!(b.assign_segment_speaker(&moved.id, &sid, "manual_sentence_assign"));
        assert_eq!(roster_source(&b, &sid), "unknown");
        let saved = crate::db::transcript_document::transcript_json_from_live_buffer_with_budget(
            &b, "test", 20,
        )
        .unwrap()
        .expect("a document");
        let speaker = saved.speakers.iter().find(|s| s.id == sid).expect("saved");
        assert_eq!(speaker.match_source, "unknown", "saved as a participant");
    }

    /// `seconds` of committed lines, ten seconds each from `from_ms`, every one shown by one
    /// attributor speaker: the long meeting a new speaker joins.
    fn long_meeting(b: &LiveTranscriptBuffer, from_ms: i64, seconds: i64) -> String {
        let rows: Vec<String> = (0..seconds / 10)
            .map(|i| {
                let start = from_ms + i * 10_000;
                b.push_final_segment(start, start + 10_000, format!("talk {i}"), None, None, None)
                    .0
                    .id
            })
            .collect();
        attributor_speaker_on(b, &rows)
    }

    /// Show `rows` under `sid` as the attributor would. A row committed inside a turn that
    /// already shows `sid` shows it from commit, so only the outcome is checked.
    fn show(b: &LiveTranscriptBuffer, sid: &str, rows: &[&str]) {
        let changes: Vec<_> = rows
            .iter()
            .map(|id| ((*id).to_owned(), Some(sid.to_owned())))
            .collect();
        b.apply_row_attribution(&changes);
        let owners = b.row_owners();
        for id in rows {
            let owner = owners.iter().find(|o| o.id == *id).expect("row");
            assert_eq!(owner.speaker_id.as_deref(), Some(sid));
        }
    }

    fn line(b: &LiveTranscriptBuffer, start_ms: i64, end_ms: i64) -> String {
        b.push_final_segment(
            start_ms,
            end_ms,
            format!("line {start_ms}"),
            None,
            None,
            None,
        )
        .0
        .id
    }

    #[test]
    fn a_new_speaker_in_a_long_meeting_waits_for_the_growing_floor() {
        // LUM-0318: 400 s of lines make the floor 3% of 408 s, about 12 s. A newcomer with 8 s
        // (two 4 s lines) is not numbered yet; at 14 s they are.
        let b = LiveTranscriptBuffer::new("m".into());
        b.set_local_first(true);
        b.enable_row_attribution();
        let host = long_meeting(&b, 0, 400);
        let first = line(&b, 400_000, 404_000);
        let second = line(&b, 404_000, 408_000);
        let newcomer = attributor_speaker_on(&b, &[first]);
        show(&b, &newcomer, &[&second]);
        assert_eq!(roster_source(&b, &host), "unknown");
        assert_eq!(roster_source(&b, &newcomer), "provisional");

        let third = line(&b, 410_000, 416_000);
        show(&b, &newcomer, &[&third]);
        assert_eq!(roster_source(&b, &newcomer), "unknown");
    }

    #[test]
    fn the_growing_floor_stops_at_twenty_seconds() {
        // 3% of 1000 s would be 30 s; no speaker needs more than 20 s.
        let b = LiveTranscriptBuffer::new("m".into());
        b.set_local_first(true);
        b.enable_row_attribution();
        long_meeting(&b, 0, 980);
        let lines: Vec<String> = (0..2)
            .map(|i| line(&b, 980_000 + i * 10_000, 990_000 + i * 10_000))
            .collect();
        let newcomer = attributor_speaker_on(&b, &[lines[0].clone()]);
        assert_eq!(roster_source(&b, &newcomer), "provisional");
        show(&b, &newcomer, &[&lines[1]]);
        assert_eq!(roster_source(&b, &newcomer), "unknown");
    }

    #[test]
    fn a_long_line_or_an_unlike_voice_no_longer_numbers_an_attributor_fragment() {
        // The grid's routes numbered a 9 s line at once (8 s unbroken), and a voice unlike every
        // other with no minimum. In a long meeting the floor (about 12 s here) decides alone.
        let b = LiveTranscriptBuffer::new("m".into());
        b.set_local_first(true);
        b.enable_row_attribution();
        long_meeting(&b, 0, 400);
        let long_line = line(&b, 400_000, 409_000);
        let newcomer = b
            .create_row_attribution_speaker()
            .expect("attributor speaker");
        b.record_row_attribution_evidence(&newcomer, &[0.0, 1.0, 0.0, 0.0], 3);
        show(&b, &newcomer, &[&long_line]);
        assert!(b.cluster_is_acoustically_distinct(
            &newcomer,
            &b.snapshot_speakers_for_ui()
                .into_iter()
                .map(|speaker| speaker.id)
                .collect::<Vec<_>>()
        ));
        assert_eq!(roster_source(&b, &newcomer), "provisional");
    }

    #[test]
    fn three_short_lines_or_two_five_second_lines_no_longer_number_an_attributor_fragment() {
        // The grid's routes numbered more than 5 s across three separate lines, and two separate
        // lines of 5 s each. In a long meeting (417 s of lines, a floor of about 12.5 s) neither
        // numbers a speaker the attributor founded.
        let b = LiveTranscriptBuffer::new("m".into());
        b.set_local_first(true);
        b.enable_row_attribution();
        long_meeting(&b, 0, 400);
        let short: Vec<String> = [400_000, 404_000, 408_000]
            .into_iter()
            .map(|start| line(&b, start, start + 2_000))
            .collect();
        let five: Vec<String> = [412_000, 420_000]
            .into_iter()
            .map(|start| line(&b, start, start + 5_500))
            .collect();
        let three_lines = b
            .create_row_attribution_speaker()
            .expect("attributor speaker");
        b.record_row_attribution_evidence(&three_lines, &[1.0, 0.0, 0.0, 0.0], 3);
        show(
            &b,
            &three_lines,
            &short.iter().map(String::as_str).collect::<Vec<_>>(),
        );
        let two_lines = b
            .create_row_attribution_speaker()
            .expect("attributor speaker");
        b.record_row_attribution_evidence(&two_lines, &[1.0, 0.0, 0.0, 0.0], 2);
        show(
            &b,
            &two_lines,
            &five.iter().map(String::as_str).collect::<Vec<_>>(),
        );
        assert_eq!(roster_source(&b, &three_lines), "provisional");
        assert_eq!(roster_source(&b, &two_lines), "provisional");
    }

    #[test]
    fn a_lone_voice_among_unowned_lines_waits_for_the_floor() {
        // Lines nobody owns yet count toward the meeting's line time, and being the only voice
        // with a speaker is no shortcut: 6 s among 406 s of lines stays "Unknown speaker".
        let b = LiveTranscriptBuffer::new("m".into());
        b.set_local_first(true);
        b.enable_row_attribution();
        for i in 0..40 {
            line(&b, i * 10_000, i * 10_000 + 10_000);
        }
        let own = line(&b, 400_000, 406_000);
        let lone = attributor_speaker_on(&b, &[own]);
        assert_eq!(roster_source(&b, &lone), "provisional");
    }

    #[test]
    fn a_speaker_that_held_the_floor_while_named_keeps_its_place_when_the_name_goes() {
        // Named by the library early (5 s against a 2 s floor), then the name is withdrawn when the
        // floor is about 18 s: still numbered while the meeting runs, judged afresh at Stop.
        let b = LiveTranscriptBuffer::new("m".into());
        b.set_local_first(true);
        b.enable_row_attribution();
        b.load_profile_names(vec![("vp-a".into(), "Synthetic A".into())]);
        let early = line(&b, 0, 5_000);
        let named = attributor_speaker_on(&b, &[early]);
        assert!(b.name_row_attribution_speaker(&named, Some("vp-a")));
        assert_eq!(roster_source(&b, &named), "voice_library");
        long_meeting(&b, 10_000, 600);
        // It has just spoken again when the name goes, so it is not resting (LUM-0329).
        let again = line(&b, 610_000, 612_000);
        show(&b, &named, &[&again]);
        assert!(b.name_row_attribution_speaker(&named, None));
        assert_eq!(roster_source(&b, &named), "unknown");

        assert!(b.drain_embedding_pipeline(std::time::Duration::from_millis(50)));
        assert_eq!(roster_source(&b, &named), "provisional");
        assert!(b.speakers_changed_at_stop());
    }

    #[test]
    fn a_named_speaker_that_never_held_the_floor_gets_no_place_when_the_name_goes() {
        // Named late with 10 s against a floor of about 12 s: the name kept it on the roster, but
        // it never held the floor, so once the name goes the floor decides while recording.
        let b = LiveTranscriptBuffer::new("m".into());
        b.set_local_first(true);
        b.enable_row_attribution();
        b.load_profile_names(vec![("vp-a".into(), "Synthetic A".into())]);
        long_meeting(&b, 0, 400);
        let late = line(&b, 400_000, 410_000);
        let named = attributor_speaker_on(&b, &[late]);
        assert!(b.name_row_attribution_speaker(&named, Some("vp-a")));
        assert_eq!(roster_source(&b, &named), "voice_library");
        assert!(b.name_row_attribution_speaker(&named, None));
        assert_eq!(roster_source(&b, &named), "provisional");
    }

    #[test]
    fn a_speaker_numbered_early_rests_when_it_is_under_the_floor_and_silent() {
        // LUM-0329. Early on the floor is 2 s, so a 3 s speaker is numbered. The floor then
        // rises past it. While it has had a line in the last two minutes it stays; at two
        // minutes without one it is not shown; its next line shows it again at once, although
        // it still holds less than the floor.
        let b = LiveTranscriptBuffer::new("m".into());
        b.set_local_first(true);
        b.enable_row_attribution();
        let early = line(&b, 0, 3_000);
        let brief = attributor_speaker_on(&b, &[early]);
        assert_eq!(roster_source(&b, &brief), "unknown");

        // Somebody else talks. The floor is 3% of the line time, soon more than the 3 s the
        // brief speaker holds. One millisecond short of two minutes since its line ended:
        let host = long_meeting(&b, 10_000, 110);
        let more = line(&b, 120_000, 122_999);
        show(&b, &host, &[&more]);
        assert_eq!(
            roster_source(&b, &brief),
            "unknown",
            "under the floor, not yet silent for two minutes"
        );

        // Two minutes to the millisecond.
        let tick = line(&b, 122_999, 123_000);
        show(&b, &host, &[&tick]);
        assert_eq!(
            roster_source(&b, &brief),
            "resting",
            "under the floor and silent for two minutes"
        );
        assert_eq!(roster_source(&b, &host), "unknown");

        // It speaks: one second more, still under the floor of about 3.5 s.
        let back = line(&b, 124_000, 125_000);
        show(&b, &brief, &[&back]);
        assert_eq!(
            roster_source(&b, &brief),
            "unknown",
            "shown again with its next line"
        );
        assert!(!b.speakers_changed_at_stop());
    }

    #[test]
    fn a_speaker_that_holds_the_floor_is_shown_however_long_it_is_silent() {
        // LUM-0329 hides fragments, not people who have stopped talking. The first speaker
        // holds 60 s, far over the floor, and then says nothing for ten minutes.
        let b = LiveTranscriptBuffer::new("m".into());
        b.set_local_first(true);
        b.enable_row_attribution();
        let first = long_meeting(&b, 0, 60);
        let second = long_meeting(&b, 60_000, 600);
        assert_eq!(roster_source(&b, &first), "unknown");
        assert_eq!(roster_source(&b, &second), "unknown");
    }

    #[test]
    fn a_speaker_somebody_named_or_corrected_does_not_rest() {
        // LUM-0329 is about speakers nobody has vouched for. One the library named, and one a
        // reader moved a line onto, stay on the list under the floor and silent.
        let b = LiveTranscriptBuffer::new("m".into());
        b.set_local_first(true);
        b.enable_row_attribution();
        b.load_profile_names(vec![("vp-a".into(), "Synthetic A".into())]);
        let named_line = line(&b, 0, 3_000);
        let named = attributor_speaker_on(&b, &[named_line]);
        assert!(b.name_row_attribution_speaker(&named, Some("vp-a")));
        let touched_line = line(&b, 4_000, 7_000);
        let touched = attributor_speaker_on(&b, &[touched_line]);
        assert_eq!(roster_source(&b, &touched), "unknown");
        let plain_line = line(&b, 9_000, 12_000);
        let plain = attributor_speaker_on(&b, &[plain_line]);
        assert_eq!(roster_source(&b, &plain), "unknown");
        let moved = line(&b, 13_000, 14_000);
        assert!(b.assign_segment_speaker(&moved, &touched, "manual_sentence_assign"));

        long_meeting(&b, 20_000, 400);
        assert_eq!(roster_source(&b, &named), "voice_library");
        assert_eq!(roster_source(&b, &touched), "unknown");
        assert_eq!(
            roster_source(&b, &plain),
            "resting",
            "the one nobody vouched for rests"
        );
    }

    #[test]
    fn at_stop_a_quiet_speaker_the_final_pass_reported_is_kept() {
        // LUM-0326: two speakers with 12 s each against a floor of about 12.7 s (3% of 424 s).
        // While the meeting runs the floor decides; at Stop the one the attributor's final pass
        // reported as a quiet speaker with a voice of its own is kept, the other is not.
        let b = LiveTranscriptBuffer::new("m".into());
        b.set_local_first(true);
        b.enable_row_attribution();
        let host = long_meeting(&b, 0, 400);
        let speaker = |from_ms: i64| {
            let rows: Vec<String> = (0..3)
                .map(|i| line(&b, from_ms + i * 4_000, from_ms + i * 4_000 + 4_000))
                .collect();
            let sid = attributor_speaker_on(&b, &rows[..1]);
            show(&b, &sid, &[&rows[1], &rows[2]]);
            sid
        };
        let quiet = speaker(400_000);
        let other = speaker(412_000);
        b.set_row_attribution_quiet_speakers(std::slice::from_ref(&quiet));
        assert_eq!(
            roster_source(&b, &quiet),
            "provisional",
            "the floor decides while recording"
        );
        assert_eq!(roster_source(&b, &other), "provisional");

        assert!(b.drain_embedding_pipeline(std::time::Duration::from_millis(50)));
        assert_eq!(roster_source(&b, &quiet), "unknown", "kept at Stop");
        assert_eq!(
            roster_source(&b, &other),
            "provisional",
            "not reported, not kept"
        );
        assert_eq!(roster_source(&b, &host), "unknown");
        assert!(
            b.speakers_changed_at_stop(),
            "the open views have not shown it yet"
        );
    }

    #[test]
    fn at_stop_a_quiet_speaker_numbered_while_recording_keeps_its_number() {
        // Numbered early, while the floor was 2 s, under the whole meeting's floor at Stop,
        // and it spoke again in the last two minutes: reported as a quiet speaker, it keeps
        // its number, and the open views already show it.
        let b = LiveTranscriptBuffer::new("m".into());
        b.set_local_first(true);
        b.enable_row_attribution();
        let early = line(&b, 0, 3_000);
        let brief = attributor_speaker_on(&b, &[early]);
        assert_eq!(roster_source(&b, &brief), "unknown");
        long_meeting(&b, 10_000, 400);
        let again = line(&b, 410_000, 411_000);
        show(&b, &brief, &[&again]);
        assert_eq!(roster_source(&b, &brief), "unknown");
        b.set_row_attribution_quiet_speakers(std::slice::from_ref(&brief));

        assert!(b.drain_embedding_pipeline(std::time::Duration::from_millis(50)));
        assert_eq!(roster_source(&b, &brief), "unknown");
        assert!(!b.speakers_changed_at_stop());
    }

    #[test]
    fn at_stop_a_quiet_speaker_that_was_resting_is_shown_again() {
        // LUM-0329, LUM-0326. The same speaker without the late line: it was resting when the
        // meeting stopped, so the views were not showing it. Reported as a quiet speaker, it
        // is kept, and the open views are told to read the speakers again.
        let b = LiveTranscriptBuffer::new("m".into());
        b.set_local_first(true);
        b.enable_row_attribution();
        let early = line(&b, 0, 3_000);
        let brief = attributor_speaker_on(&b, &[early]);
        assert_eq!(roster_source(&b, &brief), "unknown");
        long_meeting(&b, 10_000, 400);
        assert_eq!(roster_source(&b, &brief), "resting");
        b.set_row_attribution_quiet_speakers(std::slice::from_ref(&brief));

        assert!(b.drain_embedding_pipeline(std::time::Duration::from_millis(50)));
        assert_eq!(roster_source(&b, &brief), "unknown");
        assert!(b.speakers_changed_at_stop());
    }

    #[test]
    fn at_stop_a_speaker_under_the_whole_meetings_floor_is_saved_as_unknown() {
        // The same brief speaker, judged afresh once the meeting has finished: 3 s against a
        // floor of about 12 s. Saved as "Unknown speaker", with its line still pointing at it
        // (LUM-0146); the host, a speaker a reader moved a line onto, and a speaker the library
        // named keep theirs.
        let b = LiveTranscriptBuffer::new("m".into());
        b.set_local_first(true);
        b.enable_row_attribution();
        // The views read the speakers after every change, so each speaker is judged as it
        // appears, while the meeting is still short.
        let early = line(&b, 0, 3_000);
        let brief = attributor_speaker_on(&b, std::slice::from_ref(&early));
        assert_eq!(roster_source(&b, &brief), "unknown");
        let touched_line = line(&b, 4_000, 7_000);
        let touched = attributor_speaker_on(&b, &[touched_line]);
        assert_eq!(roster_source(&b, &touched), "unknown");
        let host = long_meeting(&b, 10_000, 400);
        let moved = line(&b, 420_000, 421_000);
        assert!(b.assign_segment_speaker(&moved, &touched, "manual_sentence_assign"));
        b.load_profile_names(vec![("vp-a".into(), "Synthetic A".into())]);
        let named_line = line(&b, 425_000, 428_000);
        let named = attributor_speaker_on(&b, &[named_line]);
        assert!(b.name_row_attribution_speaker(&named, Some("vp-a")));
        // The brief speaker says one more second, so it is on the list when the meeting stops.
        let last = line(&b, 428_000, 429_000);
        show(&b, &brief, &[&last]);
        assert_eq!(roster_source(&b, &brief), "unknown");
        assert_eq!(roster_source(&b, &touched), "unknown");

        assert!(b.drain_embedding_pipeline(std::time::Duration::from_millis(50)));
        assert_eq!(roster_source(&b, &brief), "provisional");
        assert_eq!(roster_source(&b, &touched), "unknown");
        assert_eq!(roster_source(&b, &host), "unknown");
        assert_eq!(roster_source(&b, &named), "voice_library");
        assert!(b.speakers_changed_at_stop());

        let saved = crate::db::transcript_document::transcript_json_from_live_buffer_with_budget(
            &b, "test", 20,
        )
        .unwrap()
        .expect("a document");
        let speaker = saved
            .speakers
            .iter()
            .find(|s| s.id == brief)
            .expect("saved");
        assert_eq!(speaker.match_source, "provisional");
        let row = saved.segments.iter().find(|r| r.id == early).expect("line");
        assert_eq!(row.speaker_id.as_deref(), Some(brief.as_str()));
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
    fn a_turn_inherits_only_its_newest_rows_automatic_speaker() {
        let b = LiveTranscriptBuffer::new("m".into());
        b.set_local_first(true);
        b.enable_row_attribution();
        let (first, _) = b.push_final_segment(0, 900, "one".into(), None, None, None);
        b.apply_row_attribution(&[(first.id.clone(), Some("A".into()))]);
        let (second, _) = b.push_final_segment(900, 1_800, "two".into(), None, None, None);
        assert_eq!(second.speaker_id.as_deref(), Some("A"));
        // The reader moved the newest row to M. The next row of the turn does
        // not reach past that correction for the older automatic speaker.
        assert!(b.assign_segment_speaker(&second.id, "M", "manual_reassign"));
        let (third, _) = b.push_final_segment(1_800, 2_600, "three".into(), None, None, None);
        assert_eq!(third.turn_key, first.turn_key);
        assert_eq!(third.speaker_id, None);
        let commits = b.take_row_attribution_commits();
        assert_eq!(commits[1].speaker_id.as_deref(), Some("A"));
        assert_eq!(commits[2].speaker_id, None);
    }

    #[test]
    fn stop_counts_the_final_pass_only_if_it_landed_and_nothing_came_after() {
        let b = LiveTranscriptBuffer::new("m".into());
        b.set_local_first(true);
        assert!(b.install_row_attribution(Box::new(|_| FinalPass::Missed)));
        assert!(!b.finish_row_attribution(std::time::Duration::from_millis(1)));
        assert!(
            !b.row_attribution_finished(),
            "a pass Stop gave up on does not count"
        );

        let b = LiveTranscriptBuffer::new("m".into());
        b.set_local_first(true);
        assert!(b.install_row_attribution(Box::new(|_| FinalPass::Whole)));
        assert!(b.finish_row_attribution(std::time::Duration::from_millis(1)));
        assert!(b.row_attribution_finished());
        // A final committed after the final pass reached no attributor, so the
        // post-stop pass must still run.
        b.push_final_segment(0, 900, "late".into(), None, None, None);
        assert!(!b.row_attribution_finished());
    }

    #[test]
    fn rows_committed_before_the_attributor_took_over_are_adopted() {
        let b = LiveTranscriptBuffer::new("m".into());
        b.set_local_first(true);
        let (early, _) = b.push_final_segment(0, 900, "before".into(), None, None, None);
        assert!(
            b.take_row_attribution_commits().is_empty(),
            "the grid owned it then"
        );
        assert!(b.install_row_attribution(Box::new(|_| FinalPass::Whole)));
        let (late, _) = b.push_final_segment(900, 1_800, "after".into(), None, None, None);
        let commits = b.take_row_attribution_commits();
        assert_eq!(
            commits.iter().map(|c| c.id.as_str()).collect::<Vec<_>>(),
            vec![early.id.as_str(), late.id.as_str()],
            "every row reaches the attributor, oldest first, once"
        );
    }

    #[test]
    fn an_attributor_ready_after_stop_began_never_takes_over() {
        let b = LiveTranscriptBuffer::new("m".into());
        b.set_local_first(true);
        assert!(b.finish_row_attribution(std::time::Duration::from_millis(1)));
        assert!(b.row_attribution_stopping());
        assert!(!b.install_row_attribution(Box::new(|_| FinalPass::Whole)));
        assert!(!b.grid_row_writers_retired());
    }

    #[test]
    fn an_automatic_merge_never_moves_a_row_a_reader_decided() {
        let b = LiveTranscriptBuffer::new("m".into());
        b.set_local_first(true);
        b.enable_row_attribution();
        let a = b.create_row_attribution_speaker().unwrap();
        let s2 = b.create_row_attribution_speaker().unwrap();
        let (row, _) = b.push_final_segment(0, 900, "one".into(), None, None, None);
        assert!(b.assign_segment_speaker(&row.id, &s2, "manual_reassign"));
        assert!(!b.absorb_row_attribution_speaker(&s2, &a));
        let rows = b.snapshot_segments();
        assert_eq!(rows[0].speaker_id.as_deref(), Some(s2.as_str()));
        assert_eq!(
            rows[0].speaker_update_reason.as_deref(),
            Some("manual_reassign")
        );
        // Control: with no reader's row on it, the merge goes ahead.
        let s3 = b.create_row_attribution_speaker().unwrap();
        assert!(b.absorb_row_attribution_speaker(&s3, &a));
    }

    #[test]
    fn owners_can_be_read_as_changes_since_the_last_read() {
        let (b, ids) = buffer_with_rows();
        let (all, newest) = b.row_owners_since(None);
        assert_eq!(all.len(), 3);
        let (none, same) = b.row_owners_since(newest);
        assert!(none.is_empty());
        assert_eq!(same, newest);
        b.apply_row_attribution(&[(ids[1].clone(), Some("A".into()))]);
        let (changed, _) = b.row_owners_since(newest);
        assert_eq!(changed.len(), 1);
        assert_eq!(changed[0].id, ids[1]);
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
            FinalPass::Missed
        }));
        assert!(!b.finish_row_attribution(std::time::Duration::from_millis(1)));
        assert!(b.finish_row_attribution(std::time::Duration::from_millis(1)));
        assert_eq!(calls.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn a_stop_whose_drain_gave_up_does_not_save_a_speaker_as_resting() {
        // `ipc/recording.rs` saves what it has when `drain_embedding_pipeline` returns false.
        // With a worker attached that path never marks the meeting finished, so the save
        // reads the snapshot the views read while recording.
        let b = LiveTranscriptBuffer::new("m".into());
        b.set_local_first(true);
        b.enable_row_attribution();
        let early = line(&b, 0, 3_000);
        let brief = attributor_speaker_on(&b, &[early]);
        assert_eq!(roster_source(&b, &brief), "unknown");
        long_meeting(&b, 10_000, 400);
        assert_eq!(roster_source(&b, &brief), "resting");

        // No drain: the meeting was never marked finished.
        let saved = crate::db::transcript_document::transcript_json_from_live_buffer_with_budget(
            &b, "test", 20,
        )
        .unwrap()
        .expect("a document");
        let speaker = saved
            .speakers
            .iter()
            .find(|s| s.id == brief)
            .expect("saved");
        assert_eq!(
            speaker.match_source, "unknown",
            "saved as before LUM-0329; `resting` is a live-view state"
        );
    }

    #[test]
    fn over_the_cap_a_resting_speaker_keeps_its_place_ahead_of_one_never_numbered() {
        let b = LiveTranscriptBuffer::new("m".into());
        b.set_local_first(true);
        b.enable_row_attribution();
        let early = line(&b, 0, 3_000);
        let brief = attributor_speaker_on(&b, &[early]);
        assert_eq!(roster_source(&b, &brief), "unknown");
        let host = long_meeting(&b, 10_000, 400);
        // Two short lines late, 2 s against a floor of about 12 s: never numbered.
        let first = line(&b, 410_000, 411_000);
        let second = line(&b, 412_000, 413_000);
        let fragment = attributor_speaker_on(&b, &[first]);
        show(&b, &fragment, &[&second]);
        assert_eq!(roster_source(&b, &brief), "resting");
        assert_eq!(roster_source(&b, &fragment), "provisional");

        let listed: Vec<String> = b
            .snapshot_speakers_for_ui_limited(2)
            .into_iter()
            .map(|speaker| speaker.id)
            .collect();
        assert!(listed.contains(&host));
        assert!(
            listed.contains(&brief),
            "the views hold a resting speaker's place only while the list carries it"
        );
    }

    #[test]
    fn at_stop_a_resting_speaker_that_is_not_kept_is_hidden_for_good_and_the_views_are_told() {
        let b = LiveTranscriptBuffer::new("m".into());
        b.set_local_first(true);
        b.enable_row_attribution();
        let early = line(&b, 0, 3_000);
        let brief = attributor_speaker_on(&b, &[early]);
        assert_eq!(roster_source(&b, &brief), "unknown");
        long_meeting(&b, 10_000, 400);
        assert_eq!(roster_source(&b, &brief), "resting");

        assert!(b.drain_embedding_pipeline(std::time::Duration::from_millis(50)));
        assert_eq!(
            roster_source(&b, &brief),
            "provisional",
            "nothing rests after Stop"
        );
        let saved = crate::db::transcript_document::transcript_json_from_live_buffer_with_budget(
            &b, "test", 20,
        )
        .unwrap()
        .expect("a document");
        assert!(saved.speakers.iter().all(|s| s.match_source != "resting"));
        assert!(
            b.speakers_changed_at_stop(),
            "the views hold its place in the numbering until they read again"
        );
    }

    #[test]
    fn a_speaker_that_never_had_a_number_is_not_marked_resting() {
        let b = LiveTranscriptBuffer::new("m".into());
        b.set_local_first(true);
        b.enable_row_attribution();
        let host = long_meeting(&b, 0, 400);
        let late = line(&b, 400_000, 403_000);
        let fragment = attributor_speaker_on(&b, &[late]);
        assert_eq!(roster_source(&b, &fragment), "provisional");
        let more: Vec<String> = (0..13)
            .map(|i| line(&b, 410_000 + i * 10_000, 420_000 + i * 10_000))
            .collect();
        show(
            &b,
            &host,
            &more.iter().map(String::as_str).collect::<Vec<_>>(),
        );
        assert_eq!(roster_source(&b, &host), "unknown");
        assert_eq!(
            roster_source(&b, &fragment),
            "provisional",
            "under the floor and silent for two minutes, but it never had a number"
        );
    }

    #[test]
    fn at_stop_the_save_alone_tells_the_views_a_resting_speaker_is_hidden_for_good() {
        // `ipc/recording.rs` drains, saves, then asks `speakers_changed_at_stop`. No view has
        // to read the list in between, so the read for saving must leave the mark itself.
        let b = LiveTranscriptBuffer::new("m".into());
        b.set_local_first(true);
        b.enable_row_attribution();
        let early = line(&b, 0, 3_000);
        let brief = attributor_speaker_on(&b, &[early]);
        assert_eq!(roster_source(&b, &brief), "unknown");
        long_meeting(&b, 10_000, 400);
        assert_eq!(roster_source(&b, &brief), "resting");

        assert!(b.drain_embedding_pipeline(std::time::Duration::from_millis(50)));
        assert!(
            !b.speakers_changed_at_stop(),
            "nothing has read the finished list yet"
        );
        let saved = crate::db::transcript_document::transcript_json_from_live_buffer_with_budget(
            &b, "test", 20,
        )
        .unwrap()
        .expect("a document");
        let speaker = saved
            .speakers
            .iter()
            .find(|s| s.id == brief)
            .expect("saved");
        assert_eq!(speaker.match_source, "provisional");
        assert!(
            b.speakers_changed_at_stop(),
            "the read for saving is the only one Stop is sure to make"
        );
    }

    #[test]
    fn a_silent_speaker_whose_library_name_is_withdrawn_rests_at_once() {
        // Named early with 5 s against a 2 s floor, then silent for ten minutes. While it is
        // named it does not rest. When the name goes it is small, silent and once numbered.
        let b = LiveTranscriptBuffer::new("m".into());
        b.set_local_first(true);
        b.enable_row_attribution();
        b.load_profile_names(vec![("vp-a".into(), "Synthetic A".into())]);
        let early = line(&b, 0, 5_000);
        let named = attributor_speaker_on(&b, &[early]);
        assert!(b.name_row_attribution_speaker(&named, Some("vp-a")));
        assert_eq!(roster_source(&b, &named), "voice_library");
        long_meeting(&b, 10_000, 600);
        assert_eq!(
            roster_source(&b, &named),
            "voice_library",
            "a named speaker does not rest"
        );

        assert!(b.name_row_attribution_speaker(&named, None));
        assert_eq!(roster_source(&b, &named), "resting");
    }

    #[test]
    fn the_views_are_told_when_a_speaker_starts_or_stops_resting() {
        // LUM-0329. A rest begins when two minutes run out, on nobody's line, and while one
        // person talks on in one turn nothing sends a speaker event: the recording loop asks
        // this every ten seconds and sends one when the answer is yes.
        let b = LiveTranscriptBuffer::new("m".into());
        b.set_local_first(true);
        b.enable_row_attribution();
        let early = line(&b, 0, 3_000);
        let brief = attributor_speaker_on(&b, &[early]);
        assert_eq!(roster_source(&b, &brief), "unknown");
        assert!(!b.resting_speakers_changed(), "nobody rests yet");

        long_meeting(&b, 10_000, 400);
        assert_eq!(roster_source(&b, &brief), "resting");
        assert!(b.resting_speakers_changed(), "it began to rest");
        assert!(!b.resting_speakers_changed(), "told once");

        // Its next line shows it again, and the views are told that too.
        let back = line(&b, 411_000, 412_000);
        show(&b, &brief, &[&back]);
        assert_eq!(roster_source(&b, &brief), "unknown");
        assert!(b.resting_speakers_changed(), "it is back");
        assert!(!b.resting_speakers_changed());
    }

    #[test]
    fn resting_never_makes_a_speaker_wait_longer_for_its_first_number() {
        // LUM-0329, acceptance criterion 3. Twenty minutes: a host, three people who each say
        // six seconds at the start and a second or three now and then after it, a fragment of
        // two seconds at minute six that never holds the floor, and a newcomer from minute
        // twelve. After every line the list is read as the views read it and as it is saved,
        // which is the same list without the rule. The rule may only turn a speaker that
        // already had a number into a resting one: every speaker gets its first number on the
        // same line either way, and one that never had a number is left as it was.
        let b = LiveTranscriptBuffer::new("m".into());
        b.set_local_first(true);
        b.enable_row_attribution();
        let mut seed = 0x2545_f491_u64;
        let mut draw = |below: u64| {
            seed = seed
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            ((seed >> 33) % below) as i64
        };
        let mut speakers: [Option<String>; 6] = Default::default();
        let mut first_shown: [std::collections::HashMap<String, i64>; 2] = Default::default();
        let mut rested: HashSet<String> = HashSet::new();
        let opening = [0, 1, 0, 2, 0, 3, 0, 1, 0, 2, 0, 3];
        let mut said = 0;
        let mut now = 0_i64;
        while now < 1_200_000 {
            let (who, length) = match opening.get(said) {
                Some(0) => (0, 5_000),
                Some(&small) => (small, 3_000),
                None if now >= 360_000 && speakers[5].is_none() => (5, 2_000),
                None => match draw(100) {
                    0..=3 => (1, 1_000 + draw(2_000)),
                    4..=7 => (2, 1_000 + draw(2_000)),
                    8..=11 => (3, 1_000 + draw(2_000)),
                    12..=31 if now >= 720_000 => (4, 3_000 + draw(3_000)),
                    _ => (0, 5_000 + draw(5_000)),
                },
            };
            said += 1;
            let row = line(&b, now, now + length);
            match &speakers[who] {
                Some(sid) => show(&b, sid, &[&row]),
                None => speakers[who] = Some(attributor_speaker_on(&b, &[row])),
            }
            now += length + 1_000;

            let viewed = b.snapshot_speakers_for_ui();
            let saved = b.snapshot_speakers_for_saving(usize::MAX);
            assert_eq!(viewed.len(), saved.len());
            for (view, save) in viewed.iter().zip(&saved) {
                assert_eq!(view.id, save.id);
                let shown = [&view.match_source, &save.match_source]
                    .map(|source| !crate::db::speaker_source_is_hidden(source));
                for (firsts, shown) in first_shown.iter_mut().zip(shown) {
                    if shown {
                        firsts.entry(view.id.clone()).or_insert(now);
                    }
                }
                if view.match_source != save.match_source {
                    assert_eq!(view.match_source, "resting", "at {now} ms");
                    assert!(shown[1], "only a speaker the list would show rests");
                    assert!(
                        first_shown[0].contains_key(&view.id),
                        "a resting speaker had its number before, at {now} ms"
                    );
                    rested.insert(view.id.clone());
                }
            }
        }
        assert_eq!(first_shown[0], first_shown[1]);
        // The meeting has what the rule is about: five speakers who all got a number, the
        // newcomer among them, small speakers that rested on the way, and a fragment that
        // never had one.
        assert_eq!(first_shown[0].len(), 5, "{first_shown:?}");
        let fragment = speakers[5].as_ref().expect("the fragment spoke");
        assert!(!first_shown[0].contains_key(fragment));
        let newcomer = speakers[4].as_ref().expect("the newcomer spoke");
        assert!(first_shown[0][newcomer] > 720_000);
        assert!(!rested.contains(newcomer), "the newcomer keeps talking");
        assert!(rested.len() >= 2, "small speakers rested: {rested:?}");
    }
}

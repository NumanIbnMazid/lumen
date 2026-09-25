//! The live row attributor's thread: one per recording session.
//!
//! Every tick it collects the finals the buffer committed, groups them into
//! units by transcript turn, embeds units whose audio is available (from the
//! capture tap, which keeps two minutes), and about once a second runs a pass
//! and puts the answer on the rows. Stop asks for one last pass over every
//! unit before the transcript is saved, so the saved speakers are the ones the
//! reader last saw.
//!
//! It has its own embedder so the grid worker, which still builds the turn
//! timeline, is never blocked behind a pass.

use std::collections::HashMap;
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::{Arc, Weak};
use std::time::Duration;

use super::LiveRowAttributor;
use crate::live_transcript_buffer::{LiveTranscriptBuffer, RowCommit};
use crate::speaker_engine::embedder::{self, SpeakerEmbedder};
use crate::speaker_engine::row_attribution::{self, LibraryEvidence, Opts};
use crate::speaker_engine::turn_audio::TurnAudioTap;

/// How often the thread looks for new finals and audio.
const TICK: Duration = Duration::from_millis(200);
/// Least audio-clock time between passes.
pub(crate) const PASS_INTERVAL_MS: i64 = 1_000;
/// A unit's audio must be in the tap before it is observed; a unit whose
/// start has already left the tap is observed from what remains.
const TAP_GRACE_MS: i64 = 50;

enum Message {
    Finish(mpsc::Sender<bool>),
}

/// Turn-key grouping and observation bookkeeping around the attributor.
pub(crate) struct Session {
    pub attributor: LiveRowAttributor,
    unit_by_turn: HashMap<String, usize>,
    last_unit: Option<usize>,
    /// The unit end each observation was computed for.
    observed_end: HashMap<usize, i64>,
    last_pass_ms: Option<i64>,
}

impl Default for Session {
    fn default() -> Self {
        Self {
            attributor: LiveRowAttributor::new(Opts::default()),
            unit_by_turn: HashMap::new(),
            last_unit: None,
            observed_end: HashMap::new(),
            last_pass_ms: None,
        }
    }
}

impl Session {
    /// Put a committed final into its unit: rows sharing a turn key share a
    /// unit, which is the turn the reader sees. A new unit closes the one
    /// before it, so its rows may show their verdict.
    pub(crate) fn commit(&mut self, commit: &RowCommit, committed_ms: i64) {
        let cap = turn_unit_cap_ms();
        let a = &mut self.attributor;
        let open = commit
            .turn_key
            .as_ref()
            .and_then(|t| self.unit_by_turn.get(t))
            .copied()
            .filter(|&unit| commit.end_ms - a.units()[unit].start_ms <= cap);
        let unit = match open {
            Some(unit) => {
                a.extend_unit(unit, commit.end_ms);
                unit
            }
            None => {
                if let Some(previous) = self.last_unit {
                    a.close_unit(previous);
                }
                let unit = a.push_unit(commit.start_ms, commit.end_ms);
                if let Some(turn) = &commit.turn_key {
                    self.unit_by_turn.insert(turn.clone(), unit);
                }
                self.last_unit = Some(unit);
                unit
            }
        };
        a.commit_row(
            &commit.id,
            commit.start_ms,
            commit.end_ms,
            vec![(unit, (commit.end_ms - commit.start_ms).max(1))],
            committed_ms,
        );
    }

    /// Observe every unit whose span changed since it was last observed and
    /// whose audio has arrived. `final_pass` observes whatever audio exists.
    pub(crate) fn observe(
        &mut self,
        audio: impl Fn(i64, i64) -> Option<Vec<f32>>,
        stream_end_ms: i64,
        embedder: &SpeakerEmbedder,
        final_pass: bool,
    ) -> usize {
        let mut observed = 0;
        for unit in 0..self.attributor.units().len() {
            let (start, end, has) = {
                let u = &self.attributor.units()[unit];
                (u.start_ms, u.end_ms, u.observation.is_some())
            };
            if has && self.observed_end.get(&unit) == Some(&end) {
                continue;
            }
            if !final_pass && end > stream_end_ms - TAP_GRACE_MS {
                continue;
            }
            let Some(samples) = audio(start, end) else {
                // Never retried once evicted: the tap keeps only recent audio.
                self.observed_end.insert(unit, end);
                continue;
            };
            let observation =
                row_attribution::observe_row_samples(&samples, embedder, self.attributor.opts());
            self.attributor.observe_unit(unit, observation);
            self.observed_end.insert(unit, end);
            observed += 1;
        }
        observed
    }

    /// Bring reader decisions made elsewhere into the attributor: a corrected
    /// row is locked to its new owner, and an id a reader merged away follows
    /// its rows to the survivor.
    pub(crate) fn sync_corrections(
        &mut self,
        owners: &[crate::live_transcript_buffer::RowOwner],
        exists: impl Fn(&str) -> bool,
    ) {
        let mut renames: Vec<(String, String)> = Vec::new();
        for owner in owners {
            let Some(row) = self.attributor.row(&owner.id) else {
                continue;
            };
            if owner.locked {
                if row.locked.as_ref() != Some(&owner.speaker_id) {
                    self.attributor
                        .lock_row(&owner.id, owner.speaker_id.clone());
                }
                continue;
            }
            if let (Some(shown), Some(now)) = (row.display.displayed.as_ref(), &owner.speaker_id) {
                if shown != now && !exists(shown) {
                    renames.push((shown.clone(), now.clone()));
                }
            }
        }
        renames.sort();
        renames.dedup_by(|a, b| a.0 == b.0);
        for (from, to) in renames {
            self.attributor.rename_id(&from, &to);
        }
    }

    pub(crate) fn due(&self, now_ms: i64) -> bool {
        self.last_pass_ms
            .is_none_or(|last| now_ms.saturating_sub(last) >= PASS_INTERVAL_MS)
    }

    pub(crate) fn mark_pass(&mut self, now_ms: i64) {
        self.last_pass_ms = Some(now_ms);
    }
}

/// Whether new recordings use the live row attributor. On unless
/// `LUMEN_LIVE_ROW_ATTRIBUTION` is `0`/`off`/`false` — the switch for comparing
/// against, or rolling back to, the grid writers without a rebuild.
pub(crate) fn enabled() -> bool {
    !matches!(
        std::env::var("LUMEN_LIVE_ROW_ATTRIBUTION").as_deref(),
        Ok("0" | "off" | "false")
    )
}

/// Longest span one unit may grow to. A turn longer than this is judged in
/// consecutive pieces, so a hand-off the turn ledger did not split cannot put
/// one name on both people's words.
pub(crate) const TURN_UNIT_CAP_MS: i64 = 8_000;

fn turn_unit_cap_ms() -> i64 {
    std::env::var("LUMEN_LIVE_ROWS_TURN_CAP_MS")
        .ok()
        .and_then(|v| v.parse().ok())
        .filter(|v: &i64| *v > 0)
        .unwrap_or(TURN_UNIT_CAP_MS)
}

/// Handle Stop uses to request the final pass.
struct FinishHandle {
    tx: mpsc::Sender<Message>,
}

impl FinishHandle {
    fn finish(&self, timeout: Duration) -> bool {
        let (done_tx, done_rx) = mpsc::channel();
        if self.tx.send(Message::Finish(done_tx)).is_err() {
            return false;
        }
        done_rx.recv_timeout(timeout).unwrap_or(false)
    }
}

/// Start the attributor for a recording and make it the owner of row
/// speakers. Returns false (leaving the grid writers in charge) when the
/// embedding model is unavailable.
pub(crate) fn spawn(buffer: &Arc<LiveTranscriptBuffer>, tap: Arc<TurnAudioTap>) -> bool {
    let embedder = match embedder::ensure_embedding_model_available()
        .and_then(|path| SpeakerEmbedder::load(&path))
    {
        Ok(embedder) => embedder,
        Err(error) => {
            log::warn!("[live-rows] attributor unavailable, grid attribution continues: {error}");
            return false;
        }
    };
    spawn_with_embedder(buffer, tap, embedder);
    true
}

pub(crate) fn spawn_with_embedder(
    buffer: &Arc<LiveTranscriptBuffer>,
    tap: Arc<TurnAudioTap>,
    embedder: SpeakerEmbedder,
) {
    let (tx, rx) = mpsc::channel::<Message>();
    buffer.enable_row_attribution();
    let handle = FinishHandle { tx };
    buffer.set_row_attribution_stop(Box::new(move |timeout| handle.finish(timeout)));
    let weak = Arc::downgrade(buffer);
    let spawned = std::thread::Builder::new()
        .name("lumen-live-rows".into())
        .spawn(move || run(weak, tap, embedder, rx));
    if let Err(error) = spawned {
        log::warn!("[live-rows] could not start the attributor thread: {error}");
    }
}

fn run(
    buffer: Weak<LiveTranscriptBuffer>,
    tap: Arc<TurnAudioTap>,
    embedder: SpeakerEmbedder,
    rx: mpsc::Receiver<Message>,
) {
    let mut session = Session::default();
    loop {
        let finish = match rx.recv_timeout(TICK) {
            Ok(Message::Finish(done)) => Some(done),
            Err(RecvTimeoutError::Timeout) => None,
            Err(RecvTimeoutError::Disconnected) => return,
        };
        let Some(buf) = buffer.upgrade() else {
            if let Some(done) = finish {
                let _ = done.send(false);
            }
            return;
        };
        let final_pass = finish.is_some();
        let completed = tick(&mut session, &buf, &tap, &embedder, final_pass);
        if let Some(done) = finish {
            if completed {
                buf.mark_row_attribution_finished();
            }
            let _ = done.send(completed);
            return;
        }
    }
}

/// One tick. Returns whether a pass ran and was applied.
fn tick(
    session: &mut Session,
    buffer: &LiveTranscriptBuffer,
    tap: &TurnAudioTap,
    embedder: &SpeakerEmbedder,
    final_pass: bool,
) -> bool {
    let now_ms = tap.stream_end_ms();
    for commit in buffer.take_row_attribution_commits() {
        session.commit(&commit, now_ms);
    }
    if session.attributor.rows().is_empty() {
        return final_pass;
    }
    if !final_pass && !session.due(now_ms) {
        return false;
    }
    let rate = tap.sample_rate();
    session.observe(
        |start, end| {
            tap.extract_range_ms(start, end)
                .map(|pcm| crate::audio::resample_to_16k(&pcm, rate))
        },
        now_ms,
        embedder,
        final_pass,
    );
    session.sync_corrections(&buffer.row_owners(), |id| buffer.speaker_exists(id));
    let library = buffer.row_attribution_library();
    let evidence = LibraryEvidence {
        profiles: &library.profiles,
        negatives: &library.negatives,
    };
    let mint = || {
        buffer.create_row_attribution_speaker().unwrap_or_else(|| {
            log::warn!("[live-rows] speaker cap reached; row stays unattributed");
            String::new()
        })
    };
    let outcome = if final_pass {
        session.attributor.finish(evidence, &[], &|| false, mint)
    } else {
        session
            .attributor
            .pass(now_ms, evidence, &[], &|| false, mint)
    };
    session.mark_pass(now_ms);
    let outcome = match outcome {
        Ok(outcome) => outcome,
        Err(refused) => {
            log::warn!("[live-rows] pass refused: {}", refused.0);
            return false;
        }
    };
    publish(buffer, &outcome);
    true
}

/// Put one pass's outcome into the engine and on the rows, then tell the UI.
fn publish(buffer: &LiveTranscriptBuffer, outcome: &super::PassOutcome) {
    let mut merged = false;
    for (from, into) in &outcome.absorbed {
        merged |= buffer.absorb_row_attribution_speaker(from, into);
    }
    let mut renamed = false;
    for (id, profile) in &outcome.names {
        renamed |= buffer.name_row_attribution_speaker(id, profile.as_deref());
    }
    for (id, centroid, count) in &outcome.evidence {
        buffer.record_row_attribution_evidence(id, centroid, *count);
    }
    let changes: Vec<(String, Option<String>)> = outcome
        .changed_rows
        .iter()
        .filter(|(_, speaker)| {
            speaker
                .as_deref()
                .is_none_or(|id| !id.is_empty() && buffer.speaker_exists(id))
        })
        .cloned()
        .collect();
    let applied = buffer.apply_row_attribution(&changes);
    if applied.changed > 0 || renamed || merged || !outcome.minted.is_empty() {
        super::super::embedding_worker::emit_speaker_updated(buffer);
    }
    if applied.relabeled > 0 || merged {
        super::super::embedding_worker::emit_speaker_heal(buffer);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn commit(id: &str, start: i64, end: i64, turn: &str) -> RowCommit {
        RowCommit {
            id: id.into(),
            start_ms: start,
            end_ms: end,
            turn_key: Some(turn.into()),
        }
    }

    #[test]
    fn rows_of_one_turn_share_a_unit_and_a_new_turn_closes_it() {
        let mut s = Session::default();
        s.commit(&commit("a", 0, 800, "t1"), 900);
        s.commit(&commit("b", 800, 1_400, "t1"), 1_500);
        assert_eq!(s.attributor.units().len(), 1);
        assert_eq!(s.attributor.units()[0].end_ms, 1_400);
        assert!(!s.attributor.units()[0].closed);
        s.commit(&commit("c", 1_500, 3_000, "t2"), 3_100);
        assert_eq!(s.attributor.units().len(), 2);
        assert!(s.attributor.units()[0].closed);
        assert_eq!(s.attributor.row("b").unwrap().units, vec![(0, 600)]);
    }

    #[test]
    fn corrections_lock_rows_and_merged_ids_follow_their_rows() {
        use crate::live_transcript_buffer::RowOwner;
        use crate::speaker_engine::row_attribution::{Reason, RowVerdict};
        let mut s = Session::default();
        s.commit(&commit("a", 0, 2_000, "t1"), 2_000);
        s.commit(&commit("b", 2_000, 4_000, "t2"), 4_000);
        let verdict = |cluster| RowVerdict {
            id: String::new(),
            cluster: Some(cluster),
            speaker: None,
            score: 0.0,
            reason: Reason::Founded,
            rejected_profile_ids: Vec::new(),
            refused_clusters: Vec::new(),
        };
        let mut ids = vec!["Y".to_string(), "X".to_string()].into_iter();
        s.attributor
            .settle(10_000, false, 0, &[verdict(0), verdict(1)], || {
                ids.next().unwrap()
            });
        assert_eq!(
            s.attributor.row("b").unwrap().display.displayed.as_deref(),
            Some("X")
        );
        // A reader corrected row a to M, and merged X away into Z.
        let owners = vec![
            RowOwner {
                id: "a".into(),
                speaker_id: Some("M".into()),
                locked: true,
            },
            RowOwner {
                id: "b".into(),
                speaker_id: Some("Z".into()),
                locked: false,
            },
        ];
        s.sync_corrections(&owners, |id| id != "X");
        let a = s.attributor.row("a").unwrap();
        assert_eq!(a.locked, Some(Some("M".into())));
        assert_eq!(a.display.displayed.as_deref(), Some("M"));
        assert_eq!(
            s.attributor.row("b").unwrap().display.displayed.as_deref(),
            Some("Z")
        );
    }

    #[test]
    fn passes_are_rate_limited_by_the_audio_clock() {
        let mut s = Session::default();
        assert!(s.due(0));
        s.mark_pass(10_000);
        assert!(!s.due(10_500));
        assert!(s.due(11_000));
    }
}

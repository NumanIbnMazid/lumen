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
//! timeline, is never blocked behind a pass. The model is loaded on this
//! thread, never on the recording-start path.

use std::collections::HashMap;
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::{Arc, Mutex, Weak};
use std::time::{Duration, Instant};

use super::{LiveRowAttributor, PassOutcome};
use crate::live_transcript_buffer::{FinalPass, LiveTranscriptBuffer, RowCommit, RowOwner};
use crate::speaker_engine::embedder::{self, SpeakerEmbedder};
use crate::speaker_engine::row_attribution::{self, LibraryEvidence, Opts};
use crate::speaker_engine::segmentation::{self, PyannoteSegmenter, SegmentedTurn};
use crate::speaker_engine::turn_audio::TurnAudioTap;

/// How often the thread looks for new finals and audio.
const TICK: Duration = Duration::from_millis(200);
/// Least audio-clock time between passes.
pub(crate) const PASS_INTERVAL_MS: i64 = 1_000;
/// A live pass observes a unit only once its audio is in the tap. The final
/// pass observes whatever of it the tap still holds.
const TAP_GRACE_MS: i64 = 50;
/// A live pass slower than this makes the next pass re-cluster fewer units;
/// one well under it lets the window grow back. Passes run about once a second,
/// so this keeps the attributor near a tenth of one core: a full 700-unit pass
/// takes about 78 ms in a release build but seconds in a debug build.
const PASS_BUDGET: Duration = Duration::from_millis(120);
/// The live window never shrinks below this many units.
const MIN_WINDOW_UNITS: usize = 120;
/// A thread waiting for the speaker model to be fetched looks this often, and
/// gives up (leaving the grid in charge) after the download's own timeout.
const MODEL_POLL: Duration = Duration::from_millis(500);
const MODEL_WAIT: Duration = Duration::from_secs(600);

enum Message {
    Finish(FinalRequest),
}

/// Stop's request for the final pass.
struct FinalRequest {
    /// Told whether the final pass was put on the rows while Stop still
    /// waited, and whether it covered the whole meeting.
    done: mpsc::Sender<FinalPass>,
    /// True while Stop waits. The final pass is published only while holding
    /// this lock with the flag still set, and Stop clears it under the lock
    /// when it gives up — so an answer that arrives late is dropped instead of
    /// landing on a transcript that is already being saved.
    waiting: Arc<Mutex<bool>>,
}

/// Turn-key grouping and observation bookkeeping around the attributor.
pub(crate) struct Session {
    pub attributor: LiveRowAttributor,
    unit_by_turn: HashMap<String, usize>,
    last_unit: Option<usize>,
    /// The unit end each observation was computed for.
    observed_end: HashMap<usize, i64>,
    last_pass_ms: Option<i64>,
    /// Newest row speaker change already brought in from the buffer.
    synced_until: Option<i64>,
    turn_cap_ms: i64,
    /// Units the next live pass may re-cluster, adapted to how long passes take.
    window_cap: usize,
    /// Speaker turns the segmentation model found in each window of audio already
    /// read, keyed by the window's sample span, so each window is read once
    /// (LUM-0303).
    segmented: HashMap<(usize, usize), Vec<SegmentedTurn>>,
}

impl Default for Session {
    fn default() -> Self {
        Self {
            attributor: LiveRowAttributor::new(Opts::default()),
            unit_by_turn: HashMap::new(),
            last_unit: None,
            observed_end: HashMap::new(),
            last_pass_ms: None,
            synced_until: None,
            turn_cap_ms: turn_unit_cap_ms(),
            window_cap: super::MAX_WINDOW_UNITS,
            segmented: HashMap::new(),
        }
    }
}

impl Session {
    /// Pairs of units the segmentation model heard as two different people inside
    /// one window of audio (LUM-0303).
    ///
    /// Two voices the speaker model rates as alike as one person's two halves can
    /// only be kept apart by evidence of a change of voice where they meet. The
    /// saved pass has always used it; the live attributor was given none, so two
    /// look-alike voices could stay one speaker to the end.
    ///
    /// `segment` reads one window `[start, end)` of 16 kHz samples, or returns
    /// `None` when that audio is not in hand; such a window is simply asked again
    /// on a later pass. A live pass reads only up to the last hop boundary, so the
    /// newest, still-growing window is read once per hop, not once per pass; the
    /// final pass reads everything heard.
    pub(crate) fn local_separations(
        &mut self,
        heard_samples: usize,
        final_pass: bool,
        mut segment: impl FnMut(usize, usize) -> Option<Vec<SegmentedTurn>>,
    ) -> Vec<(usize, usize)> {
        let samples = if final_pass {
            heard_samples
        } else {
            heard_samples - heard_samples % row_attribution::LOCAL_SEPARATION_HOP_SAMPLES
        };
        let rows: Vec<row_attribution::AttributionRow> = self
            .attributor
            .units()
            .iter()
            .enumerate()
            .map(|(index, unit)| row_attribution::AttributionRow {
                id: index.to_string(),
                start_ms: unit.start_ms,
                end_ms: unit.end_ms,
                locked_speaker: None,
            })
            .collect();
        let cache = &mut self.segmented;
        let found = row_attribution::local_separations(
            &rows,
            samples,
            |start, end| {
                if let Some(turns) = cache.get(&(start, end)) {
                    return Ok(turns.clone());
                }
                let Some(turns) = segment(start, end) else {
                    return Ok(Vec::new());
                };
                cache.insert((start, end), turns.clone());
                Ok(turns)
            },
            &|| false,
        );
        found.unwrap_or_else(|error| {
            log::debug!("[live-rows] no local separations this pass: {error}");
            Vec::new()
        })
    }

    /// Put a committed final into its unit: rows sharing a turn key share a
    /// unit, which is the turn the reader sees. A new unit closes the one
    /// before it, so its rows may show their verdict. A final that grew an
    /// existing row (a word continued across two finals) re-commits that row.
    pub(crate) fn commit(&mut self, commit: &RowCommit, committed_ms: i64) {
        let cap = self.turn_cap_ms;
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
            commit.speaker_id.clone(),
        );
    }

    /// Observe every unit whose span changed since it was last observed and
    /// whose audio has arrived. `audio` returns whatever part of a span the
    /// tap still holds; the final pass takes that even for a span that ends a
    /// little past the last sample streamed, because the last final at Stop
    /// routinely does.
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
                // Nothing of it is left in the tap, and nothing will return.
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
    /// row is locked to its new owner, a row that is no longer a correction is
    /// released, and an id a reader merged away follows its rows to the
    /// survivor.
    pub(crate) fn sync_corrections(&mut self, owners: &[RowOwner], exists: impl Fn(&str) -> bool) {
        let mut renames: Vec<(String, String)> = Vec::new();
        for owner in owners {
            let Some(row) = self.attributor.row(&owner.id) else {
                continue;
            };
            if owner.locked {
                if row.locked.as_ref() != Some(&owner.speaker_id) {
                    // A correction confirms a voice when it keeps the row's
                    // speaker (a rename) or re-points it from a speaker that
                    // no longer exists (a merge). Moving it away from a
                    // speaker who still exists is a split, which must not
                    // pull that speaker's other lines along.
                    let shown = row.display.displayed.clone();
                    let merged_away = shown.as_deref().is_some_and(|id| !exists(id));
                    let votes = shown == owner.speaker_id || merged_away;
                    if let (true, Some(from), Some(to)) =
                        (merged_away, shown.as_ref(), owner.speaker_id.as_ref())
                    {
                        renames.push((from.clone(), to.clone()));
                    }
                    self.attributor
                        .lock_row(&owner.id, owner.speaker_id.clone(), votes);
                }
                continue;
            }
            if row.locked.is_some() {
                self.attributor
                    .unlock_row(&owner.id, owner.speaker_id.clone());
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

    /// Shrink the live window after a slow pass, grow it back after fast ones.
    pub(crate) fn adapt_window(&mut self, took: Duration) {
        let cap = self.window_cap;
        self.window_cap = if took > PASS_BUDGET {
            (cap * 3 / 4).max(MIN_WINDOW_UNITS)
        } else if took < PASS_BUDGET / 3 {
            (cap + cap / 4).clamp(MIN_WINDOW_UNITS, super::MAX_WINDOW_UNITS)
        } else {
            cap
        };
        self.attributor.set_window_cap(self.window_cap);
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
/// one name on both people's words. `LUMEN_LIVE_ROWS_TURN_CAP_MS` overrides it
/// for measurement; it is read once per session.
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
    fn finish(&self, timeout: Duration) -> FinalPass {
        let (done, done_rx) = mpsc::channel();
        let waiting = Arc::new(Mutex::new(true));
        let request = FinalRequest {
            done,
            waiting: Arc::clone(&waiting),
        };
        if self.tx.send(Message::Finish(request)).is_err() {
            return FinalPass::Missed;
        }
        if let Ok(result) = done_rx.recv_timeout(timeout) {
            return result;
        }
        // Give up. If the attributor is publishing right now this waits for
        // those few in-memory writes and reports them; otherwise its answer,
        // whenever it comes, is dropped.
        *waiting.lock().unwrap_or_else(|e| e.into_inner()) = false;
        done_rx.try_recv().unwrap_or(FinalPass::Missed)
    }
}

/// Start the attributor for a recording. It loads the speaker model on its
/// own thread and takes over row speakers only once it has it; until then,
/// and for good if it cannot, the grid writers stay in charge. Returns whether
/// the thread started.
pub(crate) fn spawn(buffer: &Arc<LiveTranscriptBuffer>, tap: Arc<TurnAudioTap>) -> bool {
    let (tx, rx) = mpsc::channel::<Message>();
    let weak = Arc::downgrade(buffer);
    let handle = FinishHandle { tx };
    start_thread(move || run(weak, tap, None, rx, Some(handle)))
}

/// Start the attributor with a model already loaded (the headless harnesses).
/// Row speakers are handed over before this returns, so no final committed
/// after it reaches the grid writers.
#[cfg(test)]
pub(crate) fn spawn_with_embedder(
    buffer: &Arc<LiveTranscriptBuffer>,
    tap: Arc<TurnAudioTap>,
    embedder: SpeakerEmbedder,
) -> bool {
    let (tx, rx) = mpsc::channel::<Message>();
    let weak = Arc::downgrade(buffer);
    if !start_thread(move || run(weak, tap, Some(embedder), rx, None)) {
        return false;
    }
    let handle = FinishHandle { tx };
    buffer.install_row_attribution(Box::new(move |timeout| handle.finish(timeout)))
}

fn start_thread(body: impl FnOnce() + Send + 'static) -> bool {
    match std::thread::Builder::new()
        .name("lumen-live-rows".into())
        .spawn(body)
    {
        Ok(_) => true,
        Err(error) => {
            log::warn!("[live-rows] could not start the attributor thread: {error}");
            false
        }
    }
}

/// Gives row speakers back to the grid writers if the thread dies: a meeting
/// with no automatic writer at all would leave every later row unnamed. The
/// Stop callback then finds the thread gone and reports the final pass as not
/// run, so the post-stop pass still decides the saved copy.
struct HandBackOnPanic(Weak<LiveTranscriptBuffer>);

impl Drop for HandBackOnPanic {
    fn drop(&mut self) {
        if std::thread::panicking() {
            if let Some(buffer) = self.0.upgrade() {
                buffer.disable_row_attribution();
            }
            log::error!("[live-rows] attributor stopped unexpectedly; the grid names rows again");
        }
    }
}

/// The speaker model, once the grid worker has it on disk. Waiting for that
/// file rather than fetching it here keeps a first run to one download.
fn load_model(buffer: &Weak<LiveTranscriptBuffer>) -> Option<SpeakerEmbedder> {
    let deadline = Instant::now() + MODEL_WAIT;
    loop {
        {
            let buf = buffer.upgrade()?;
            if buf.row_attribution_stopping() {
                return None;
            }
        }
        if embedder::embedding_model_path().is_some_and(|path| path.is_file()) {
            return match embedder::ensure_embedding_model_available()
                .and_then(|path| SpeakerEmbedder::load(&path))
            {
                Ok(embedder) => Some(embedder),
                Err(error) => {
                    log::warn!(
                        "[live-rows] attributor unavailable, grid attribution continues: {error}"
                    );
                    None
                }
            };
        }
        if Instant::now() >= deadline {
            log::warn!("[live-rows] speaker model never arrived; grid attribution continues");
            return None;
        }
        std::thread::sleep(MODEL_POLL);
    }
}

/// The segmentation model, once the grid worker has put it on disk. Without it
/// the attributor clusters on voices alone, as it did before (LUM-0303).
fn load_segmenter() -> Option<PyannoteSegmenter> {
    let path = segmentation::segmentation_model_path().filter(|path| path.is_file())?;
    match PyannoteSegmenter::load(&path) {
        Ok(segmenter) => Some(segmenter),
        Err(error) => {
            log::warn!("[live-rows] no local speaker-change evidence this session: {error}");
            None
        }
    }
}

fn run(
    buffer: Weak<LiveTranscriptBuffer>,
    tap: Arc<TurnAudioTap>,
    embedder: Option<SpeakerEmbedder>,
    rx: mpsc::Receiver<Message>,
    install: Option<FinishHandle>,
) {
    let _hand_back = HandBackOnPanic(buffer.clone());
    let Some(embedder) = embedder.or_else(|| load_model(&buffer)) else {
        return;
    };
    let segmenter = load_segmenter();
    if let Some(handle) = install {
        let Some(buf) = buffer.upgrade() else {
            return;
        };
        if !buf.install_row_attribution(Box::new(move |timeout| handle.finish(timeout))) {
            return;
        }
        log::info!("[live-rows] live row attribution active");
    }
    let mut session = Session::default();
    loop {
        let request = match rx.recv_timeout(TICK) {
            Ok(Message::Finish(request)) => Some(request),
            Err(RecvTimeoutError::Timeout) => None,
            Err(RecvTimeoutError::Disconnected) => return,
        };
        let Some(buf) = buffer.upgrade() else {
            if let Some(request) = request {
                let _ = request.done.send(FinalPass::Missed);
            }
            return;
        };
        let Some(request) = request else {
            if let Tick::Pass(outcome) = tick(
                &mut session,
                &buf,
                &tap,
                &embedder,
                segmenter.as_ref(),
                false,
            ) {
                publish(&buf, &outcome);
            }
            continue;
        };
        let result = match tick(
            &mut session,
            &buf,
            &tap,
            &embedder,
            segmenter.as_ref(),
            true,
        ) {
            Tick::Idle => FinalPass::Whole,
            Tick::Refused => FinalPass::Missed,
            Tick::Pass(outcome) => {
                let waiting = request.waiting.lock().unwrap_or_else(|e| e.into_inner());
                if !*waiting {
                    return;
                }
                publish(&buf, &outcome);
                // Rows before a bounded window kept what they showed; the
                // whole-meeting pass after Stop still has something to add.
                let result = if session.attributor.last_pass_covered_all() {
                    FinalPass::Whole
                } else {
                    FinalPass::Partial
                };
                let _ = request.done.send(result);
                return;
            }
        };
        let _ = request.done.send(result);
        return;
    }
}

/// What one tick produced.
enum Tick {
    /// No pass was due, or there is nothing to decide.
    Idle,
    /// The pass could not run; nothing changed.
    Refused,
    /// A pass ran; its outcome is not on the rows yet.
    Pass(PassOutcome),
}

fn tick(
    session: &mut Session,
    buffer: &LiveTranscriptBuffer,
    tap: &TurnAudioTap,
    embedder: &SpeakerEmbedder,
    segmenter: Option<&PyannoteSegmenter>,
    final_pass: bool,
) -> Tick {
    let now_ms = tap.stream_end_ms();
    for commit in buffer.take_row_attribution_commits() {
        session.commit(&commit, now_ms);
    }
    if session.attributor.rows().is_empty() {
        return Tick::Idle;
    }
    if !final_pass && !session.due(now_ms) {
        return Tick::Idle;
    }
    let rate = tap.sample_rate();
    session.observe(
        |start, end| {
            tap.extract_available_ms(start, end)
                .map(|pcm| crate::audio::resample_to_16k(&pcm, rate))
        },
        now_ms,
        embedder,
        final_pass,
    );
    let (owners, newest) = buffer.row_owners_since(session.synced_until);
    session.synced_until = newest;
    session.sync_corrections(&owners, |id| buffer.speaker_exists(id));
    session
        .attributor
        .forget_missing_ids(|id| buffer.speaker_exists(id));
    session
        .attributor
        .set_manual_ids(buffer.row_attribution_manual_ids());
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
    let started = Instant::now();
    let separations = match segmenter {
        Some(segmenter) => {
            let heard_ms = session
                .attributor
                .units()
                .iter()
                .map(|unit| unit.end_ms)
                .max()
                .unwrap_or(0);
            let heard = usize::try_from(heard_ms.max(0))
                .unwrap_or(0)
                .saturating_mul(row_attribution::SAMPLE_RATE)
                / 1000;
            session.local_separations(heard, final_pass, |start, end| {
                let to_ms = |sample: usize| {
                    i64::try_from(sample.saturating_mul(1000) / row_attribution::SAMPLE_RATE)
                        .unwrap_or(i64::MAX)
                };
                let pcm = crate::audio::resample_to_16k(
                    &tap.extract_available_ms(to_ms(start), to_ms(end))?,
                    rate,
                );
                // The model's turns are offsets into the window, so a window the tap
                // holds only part of would place them wrongly: ask again later.
                if pcm.len() + row_attribution::SAMPLE_RATE / 100 < end - start {
                    return None;
                }
                Some(
                    segmenter
                        .speaker_turn_spans_with_origin(&pcm)
                        .unwrap_or_default(),
                )
            })
        }
        None => Vec::new(),
    };
    let outcome = if final_pass {
        session
            .attributor
            .finish(evidence, &separations, &|| false, mint)
    } else {
        session
            .attributor
            .pass(now_ms, evidence, &separations, &|| false, mint)
    };
    if !final_pass {
        session.adapt_window(started.elapsed());
    }
    session.mark_pass(now_ms);
    match outcome {
        Ok(outcome) => Tick::Pass(outcome),
        Err(refused) => {
            log::warn!("[live-rows] pass refused: {}", refused.0);
            Tick::Refused
        }
    }
}

/// Put one pass's outcome into the engine and on the rows, then tell the UI.
fn publish(buffer: &LiveTranscriptBuffer, outcome: &PassOutcome) {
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
            speaker_id: None,
        }
    }

    /// One window as the segmentation model hears it: the first local voice over
    /// `[0, split)` and the second over `[split, end)`, in samples from the window's start.
    fn two_voices(split: usize, end: usize) -> Vec<SegmentedTurn> {
        let turn = |start: usize, end: usize, voice: u8| SegmentedTurn {
            turn: crate::speaker_engine::segmentation::SpeakerTurn {
                start,
                end,
                embed_start: start,
                embed_end: end,
                embed_crossed_speaker: false,
            },
            origin: crate::speaker_engine::segmentation::TurnOrigin {
                window: 0,
                local_speaker: voice,
            },
        };
        vec![turn(0, split, 1), turn(split, end, 2)]
    }

    /// Two units back to back, three seconds each: six seconds heard.
    fn two_units() -> Session {
        let mut s = Session::default();
        s.attributor.push_unit(0, 3_000);
        s.attributor.push_unit(3_000, 6_000);
        s
    }

    const SIX_SECONDS: usize = 96_000;

    #[test]
    fn a_change_of_voice_inside_a_window_keeps_two_units_apart() {
        // LUM-0303: the only thing that can keep two look-alike voices apart is hearing
        // the voice change where they meet. The saved pass had it; the live one did not.
        let mut s = two_units();
        let pairs = s.local_separations(SIX_SECONDS, true, |start, end| {
            Some(two_voices(48_000 - start, end - start))
        });
        assert_eq!(pairs, vec![(0, 1)]);
    }

    #[test]
    fn each_window_is_read_once() {
        let mut s = two_units();
        let mut reads = Vec::new();
        for _ in 0..3 {
            s.local_separations(SIX_SECONDS, true, |start, end| {
                reads.push((start, end));
                Some(two_voices(48_000 - start, end - start))
            });
        }
        assert_eq!(reads, vec![(0, SIX_SECONDS)]);
    }

    #[test]
    fn a_live_pass_reads_only_up_to_the_last_hop_boundary() {
        // Six seconds heard, five-second hops: a live pass reads the first five seconds,
        // so the window still growing is not read again at every pass.
        let hop = row_attribution::LOCAL_SEPARATION_HOP_SAMPLES;
        let mut s = two_units();
        let mut reads = Vec::new();
        let pairs = s.local_separations(SIX_SECONDS, false, |start, end| {
            reads.push((start, end));
            Some(two_voices(48_000 - start, end - start))
        });
        assert_eq!(reads, vec![(0, hop)]);
        assert_eq!(pairs, vec![(0, 1)]);
        // The final pass reads everything heard.
        s.local_separations(SIX_SECONDS, true, |start, end| {
            reads.push((start, end));
            Some(two_voices(48_000 - start, end - start))
        });
        assert_eq!(reads.last(), Some(&(0, SIX_SECONDS)));
    }

    #[test]
    fn a_window_whose_audio_is_not_in_hand_is_asked_again() {
        let mut s = two_units();
        let mut reads = 0;
        let first = s.local_separations(SIX_SECONDS, true, |_, _| {
            reads += 1;
            None
        });
        assert!(first.is_empty());
        let second = s.local_separations(SIX_SECONDS, true, |start, end| {
            reads += 1;
            Some(two_voices(48_000 - start, end - start))
        });
        assert_eq!(second, vec![(0, 1)]);
        assert_eq!(reads, 2);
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
        // One pass shows the rows, so the test is about corrections alone.
        s.attributor
            .set_display_rules(super::super::stable_ids::DisplayRules {
                first_passes: 1,
                ..Default::default()
            });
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
    fn a_row_continuing_a_named_turn_starts_out_showing_that_speaker() {
        let mut s = Session::default();
        let mut c = commit("a", 0, 900, "t1");
        c.speaker_id = Some("S1".into());
        s.commit(&c, 900);
        assert_eq!(
            s.attributor.row("a").unwrap().display.displayed.as_deref(),
            Some("S1")
        );
    }

    /// A stand-in attributor thread: answers one final-pass request after
    /// `delay`, publishing only if Stop is still waiting, as `run` does.
    fn fake_attributor(delay: Duration) -> (FinishHandle, std::thread::JoinHandle<bool>) {
        let (tx, rx) = mpsc::channel::<Message>();
        let thread = std::thread::spawn(move || {
            let Ok(Message::Finish(request)) = rx.recv() else {
                return false;
            };
            std::thread::sleep(delay);
            let waiting = request.waiting.lock().unwrap();
            if !*waiting {
                return false;
            }
            let _ = request.done.send(FinalPass::Whole);
            true
        });
        (FinishHandle { tx }, thread)
    }

    #[test]
    fn a_final_pass_in_time_counts() {
        let (handle, thread) = fake_attributor(Duration::from_millis(1));
        assert_eq!(handle.finish(Duration::from_secs(5)), FinalPass::Whole);
        assert!(thread.join().unwrap(), "it published");
    }

    #[test]
    fn a_final_pass_after_stop_gave_up_is_dropped_not_published() {
        let (handle, thread) = fake_attributor(Duration::from_millis(300));
        assert_eq!(handle.finish(Duration::from_millis(20)), FinalPass::Missed);
        assert!(
            !thread.join().unwrap(),
            "a late answer must not reach the rows"
        );
    }

    #[test]
    fn a_dead_attributor_reports_no_final_pass() {
        let (tx, rx) = mpsc::channel::<Message>();
        drop(rx);
        assert_eq!(
            FinishHandle { tx }.finish(Duration::from_millis(10)),
            FinalPass::Missed
        );
    }

    #[test]
    fn a_crashed_attributor_hands_rows_back_to_the_grid() {
        let buffer = Arc::new(LiveTranscriptBuffer::new("m".into()));
        buffer.set_local_first(true);
        assert!(buffer.install_row_attribution(Box::new(|_| FinalPass::Whole)));
        assert!(buffer.grid_row_writers_retired());
        let weak = Arc::downgrade(&buffer);
        let crashed = std::thread::spawn(move || {
            let _hand_back = HandBackOnPanic(weak);
            panic!("simulated attributor crash");
        })
        .join();
        assert!(crashed.is_err());
        assert!(!buffer.grid_row_writers_retired());
    }

    #[test]
    fn slow_passes_shrink_the_live_window_and_fast_ones_grow_it_back() {
        let mut s = Session::default();
        assert_eq!(s.window_cap, super::super::MAX_WINDOW_UNITS);
        s.adapt_window(PASS_BUDGET * 3);
        assert_eq!(s.window_cap, super::super::MAX_WINDOW_UNITS * 3 / 4);
        for _ in 0..40 {
            s.adapt_window(Duration::from_secs(3));
        }
        assert_eq!(s.window_cap, MIN_WINDOW_UNITS, "never below the floor");
        s.adapt_window(PASS_BUDGET);
        assert_eq!(s.window_cap, MIN_WINDOW_UNITS, "a pass near budget holds");
        for _ in 0..40 {
            s.adapt_window(Duration::from_millis(1));
        }
        assert_eq!(s.window_cap, super::super::MAX_WINDOW_UNITS);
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

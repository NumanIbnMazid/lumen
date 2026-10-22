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

use super::stop_capture;
use super::{LiveRowAttributor, PassOutcome, PassRefused, Unit};
use crate::live_transcript_buffer::{FinalPass, LiveTranscriptBuffer, RowCommit, RowOwner};
use crate::speaker_engine::embedder::{self, SpeakerEmbedder};
use crate::speaker_engine::row_attribution::{self, LibraryEvidence, LocalEvidence, Opts};
use crate::speaker_engine::segmentation::{self, ContextReading, PyannoteSegmenter};
use crate::speaker_engine::turn_audio::TurnAudioTap;

/// How often the thread looks for new finals and audio.
const TICK: Duration = Duration::from_millis(200);
/// Least audio-clock time between passes.
pub(crate) const PASS_INTERVAL_MS: i64 = 1_000;
/// A live pass observes a unit only once its audio is in the tap. The final
/// pass observes whatever of it the tap still holds.
const TAP_GRACE_MS: i64 = 50;
/// A live pass whose clustering is slower than this makes the next pass
/// re-cluster fewer units; one well under it lets the window grow back. Passes
/// run about once a second, so this keeps the attributor near a tenth of one
/// core: a full 700-unit pass takes about 78 ms in a release build but seconds
/// in a debug build.
const PASS_BUDGET: Duration = Duration::from_millis(120);
/// The live window never shrinks below this many units. Every pass of a meeting that has
/// outgrown one pass is this size too (LUM-0330), so a slow machine and a fast one take passes
/// of the same size once both are past that point (a slow one gets there sooner). The two
/// figures must stay one.
const MIN_WINDOW_UNITS: usize = 120;
const _: () = assert!(MIN_WINDOW_UNITS == crate::speaker_engine::row_attribution::RECENT_UNITS);
/// How often the development-only capture samples what the lines show (LUM-0333).
const LIVE_SAMPLE_EVERY_MS: i64 = 60_000;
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

/// Reads one window `[start, end)` of 16 kHz samples for the segmentation model:
/// `None` when that audio is not in hand, else the model's reading or its error
/// (LUM-0303, LUM-0311). See [`read_local_evidence`].
pub(crate) type ReadWindow<'a> =
    dyn FnMut(usize, usize) -> Option<Result<ContextReading, String>> + 'a;

/// Windows of audio the segmentation model has already read, keyed by their sample
/// span, so each window is read once (LUM-0303).
#[derive(Default)]
pub(crate) struct WindowCache {
    readings: HashMap<(usize, usize), ContextReading>,
    /// The model has failed on a window this session (logged once).
    failed: bool,
}

/// Audio a pass counts as heard: up to the newest unit's end, but never past what the
/// tap has streamed. The vendor's last final at Stop routinely ends a few ms after it,
/// and a window reaching past the stream is never in hand.
pub(crate) fn heard_samples(units: &[Unit], stream_end_ms: i64) -> usize {
    let heard_ms = units
        .iter()
        .map(|unit| unit.end_ms)
        .max()
        .unwrap_or(0)
        .min(stream_end_ms);
    usize::try_from(heard_ms.max(0))
        .unwrap_or(0)
        .saturating_mul(row_attribution::SAMPLE_RATE)
        / 1000
}

/// What the segmentation model heard in the windows of audio under the units, read the
/// way every live pass reads them: pairs of units heard as two different people inside
/// one window (LUM-0303), and each unit's speech heard as one voice and as two
/// (LUM-0311), by unit index. The replay evaluator reads them through this too, so its
/// passes see the evidence a meeting would, when the meeting would.
///
/// Two voices the speaker model rates as alike as one person's two halves can
/// only be kept apart by evidence of a change of voice where they meet. The
/// saved pass has always used it; the live attributor was given none, so two
/// look-alike voices could stay one speaker to the end.
///
/// `segment` reads one window `[start, end)` of 16 kHz samples: `None` when
/// that audio is not in hand, and the window is asked again on a later pass;
/// otherwise the model's reading, or its error, which is logged once and counts
/// as nothing heard. A live pass reads only up to the last hop boundary, so the
/// newest, still-growing window is read once per hop, not once per pass; the
/// final pass reads everything heard. A unit past the audio read has no voices yet.
pub(crate) fn read_local_evidence(
    units: &[Unit],
    heard_samples: usize,
    final_pass: bool,
    windows: &mut WindowCache,
    mut segment: impl FnMut(usize, usize) -> Option<Result<ContextReading, String>>,
) -> LocalEvidence {
    let samples = if final_pass {
        heard_samples
    } else {
        heard_samples - heard_samples % row_attribution::LOCAL_SEPARATION_HOP_SAMPLES
    };
    // A live pass re-clusters at most its largest window of the newest units,
    // so what is heard is read between those. Leaving older units out keeps
    // each live pass's scan the size of a window, however long the meeting
    // runs. A pass can also take a few earlier lines of each speaker
    // (LUM-0330): what was heard between those and their neighbours was read
    // while they were among the newest, and the attributor remembers which
    // speakers were heard apart there. The pass at Stop decides every unit
    // (LUM-0328), so it reads them all: the windows of an hour-long meeting
    // were read while it ran and come from the cache.
    let first = if final_pass {
        0
    } else {
        units.len().saturating_sub(super::MAX_WINDOW_UNITS)
    };
    let rows: Vec<row_attribution::AttributionRow> = units[first..]
        .iter()
        .enumerate()
        .map(|(index, unit)| row_attribution::AttributionRow {
            id: (first + index).to_string(),
            start_ms: unit.start_ms,
            end_ms: unit.end_ms,
            locked_speaker: None,
        })
        .collect();
    let cache = &mut windows.readings;
    let failed = &mut windows.failed;
    let found = row_attribution::local_evidence(
        &rows,
        samples,
        |start, end| {
            if let Some(reading) = cache.get(&(start, end)) {
                return Ok(reading.clone());
            }
            let reading = match segment(start, end) {
                None => return Ok(ContextReading::default()),
                Some(Ok(reading)) => reading,
                Some(Err(error)) => {
                    if !*failed {
                        log::warn!(
                            "[live-rows] the speaker-change model failed on a window of audio: {error}"
                        );
                        *failed = true;
                    }
                    ContextReading::default()
                }
            };
            cache.insert((start, end), reading.clone());
            Ok(reading)
        },
        &|| false,
    );
    match found {
        Ok(found) => LocalEvidence {
            separations: found
                .separations
                .into_iter()
                .map(|(a, b)| (first + a, first + b))
                .collect(),
            agreements: found
                .agreements
                .into_iter()
                .map(|(a, b)| (first + a, first + b))
                .collect(),
            voices: std::iter::repeat_n(Default::default(), first)
                .chain(found.voices)
                .collect(),
        },
        Err(error) => {
            log::debug!("[live-rows] no local evidence this pass: {error}");
            LocalEvidence::default()
        }
    }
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
    /// Windows of audio the segmentation model has already read (LUM-0303).
    windows: WindowCache,
    /// Where to write what the pass at Stop was given: `None` unless this is a development
    /// build on a live replay's disposable root with the capture switched on (LUM-0333).
    stop_capture_path: Option<std::path::PathBuf>,
    /// What the pass at Stop was given and reported, until the thread writes it.
    stop_capture: Option<(stop_capture::Before, PassOutcome, Duration)>,
    /// What the lines showed about once a minute while the meeting ran, for the same capture.
    live_samples: Vec<stop_capture::LiveSample>,
    /// The audio-clock time the next sample is due.
    next_live_sample_ms: i64,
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
            windows: WindowCache::default(),
            // Set by `run`, where a recording really starts: building a session must not
            // touch the capture an earlier recording left (a test builds many).
            stop_capture_path: None,
            stop_capture: None,
            live_samples: Vec::new(),
            next_live_sample_ms: 0,
        }
    }
}

impl Session {
    /// What the segmentation model heard under the units so far. See
    /// [`read_local_evidence`].
    pub(crate) fn local_evidence(
        &mut self,
        heard_samples: usize,
        final_pass: bool,
        segment: impl FnMut(usize, usize) -> Option<Result<ContextReading, String>>,
    ) -> LocalEvidence {
        read_local_evidence(
            self.attributor.units(),
            heard_samples,
            final_pass,
            &mut self.windows,
            segment,
        )
    }

    #[cfg(test)]
    fn local_separations(
        &mut self,
        heard_samples: usize,
        final_pass: bool,
        segment: impl FnMut(usize, usize) -> Option<Result<ContextReading, String>>,
    ) -> Vec<(usize, usize)> {
        self.local_evidence(heard_samples, final_pass, segment)
            .separations
    }

    /// One pass over the units, or the final one at Stop, with the voice changes
    /// `segment` hears in the audio so far (LUM-0303). Without a segmenter the
    /// pass clusters on voices alone. Audio counts as heard as [`heard_samples`] says.
    /// `cancelled` stops the pass with nothing changed: the pass at Stop on a long
    /// meeting is several passes, and nobody is waiting for it once Stop has given up.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn attribute(
        &mut self,
        now_ms: i64,
        stream_end_ms: i64,
        final_pass: bool,
        library: LibraryEvidence<'_>,
        segment: Option<&mut ReadWindow>,
        cancelled: &dyn Fn() -> bool,
        mint: impl FnMut() -> String,
    ) -> Result<PassOutcome, PassRefused> {
        let evidence = match segment {
            Some(segment) => {
                let heard = heard_samples(self.attributor.units(), stream_end_ms);
                self.local_evidence(heard, final_pass, segment)
            }
            None => LocalEvidence::default(),
        };
        let before = (final_pass && self.stop_capture_path.is_some()).then(|| {
            stop_capture::Before::take(
                &self.attributor,
                stream_end_ms,
                self.window_cap,
                &self.observed_end,
                library,
                &evidence,
            )
        });
        // The window caps only the clustering, so only the clustering is timed
        // against the pass budget: reading audio for the separations costs the
        // same at any window size, and charging it would shrink the window for
        // nothing.
        let started = Instant::now();
        let outcome = if final_pass {
            self.attributor.finish(
                library,
                &evidence.separations,
                &evidence.agreements,
                &evidence.voices,
                cancelled,
                mint,
            )
        } else {
            self.attributor.pass(
                now_ms,
                library,
                &evidence.separations,
                &evidence.agreements,
                &evidence.voices,
                cancelled,
                mint,
            )
        };
        if !final_pass {
            let took = started.elapsed();
            if self.stop_capture_path.is_some()
                && outcome.is_ok()
                && now_ms >= self.next_live_sample_ms
            {
                self.live_samples.push(stop_capture::LiveSample::take(
                    &self.attributor,
                    now_ms,
                    self.window_cap,
                    took,
                ));
                self.next_live_sample_ms = now_ms + LIVE_SAMPLE_EVERY_MS;
            }
            self.adapt_window(took);
        }
        if let (Some(before), Ok(outcome)) = (before, &outcome) {
            self.stop_capture = Some((before, outcome.clone(), started.elapsed()));
        }
        outcome
    }

    /// Write what the pass at Stop was given and put on the lines, when the development-only
    /// capture is on (LUM-0333). The thread calls it once Stop has its answer, so the capture
    /// costs Stop nothing.
    fn write_stop_capture(&mut self) {
        let (Some(path), Some((before, outcome, took))) =
            (self.stop_capture_path.as_ref(), self.stop_capture.take())
        else {
            return;
        };
        let mut capture = before.capture(&self.attributor, &outcome, took);
        capture.live = std::mem::take(&mut self.live_samples);
        stop_capture::write(path, &capture);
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
        Ok(segmenter) => {
            log::info!("[live-rows] local speaker-change evidence on");
            Some(segmenter)
        }
        Err(error) => {
            log::warn!("[live-rows] no local speaker-change evidence this session: {error}");
            None
        }
    }
}

/// One window of the tap's audio as 16 kHz samples: `[start, end)` counted in
/// 16 kHz samples on the tap's clock, whatever rate the tap holds. `None` unless
/// the tap holds all of it (within 10 ms): the segmentation model's turns are
/// offsets into the window, so a window missing its start or its end would place
/// them wrongly. Such a window is asked again on a later pass.
fn window_audio_16k(tap: &TurnAudioTap, start: usize, end: usize) -> Option<Vec<f32>> {
    let to_ms = |sample: usize| {
        i64::try_from(sample.saturating_mul(1000) / row_attribution::SAMPLE_RATE)
            .unwrap_or(i64::MAX)
    };
    let pcm = crate::audio::resample_to_16k(
        &tap.extract_available_ms(to_ms(start), to_ms(end))?,
        tap.sample_rate(),
    );
    (pcm.len() + row_attribution::SAMPLE_RATE / 100 >= end.saturating_sub(start)).then_some(pcm)
}

fn run(
    buffer: Weak<LiveTranscriptBuffer>,
    tap: Arc<TurnAudioTap>,
    embedder: Option<SpeakerEmbedder>,
    rx: mpsc::Receiver<Message>,
    install: Option<FinishHandle>,
) {
    let _hand_back = HandBackOnPanic(buffer.clone());
    // First of all, so that a recording whose engine never starts still leaves no capture of
    // an earlier one behind.
    let stop_capture_path = stop_capture::for_new_recording();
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
    let mut session = Session {
        stop_capture_path,
        ..Session::default()
    };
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
                &|| false,
            ) {
                publish(&buf, &outcome);
            }
            continue;
        };
        // Once Stop has given up waiting, the pass has nobody to answer to.
        let gave_up = || !*request.waiting.lock().unwrap_or_else(|e| e.into_inner());
        let result = match tick(
            &mut session,
            &buf,
            &tap,
            &embedder,
            segmenter.as_ref(),
            true,
            &gave_up,
        ) {
            Tick::Idle => FinalPass::Whole,
            Tick::Refused => FinalPass::Missed,
            Tick::Pass(outcome) => {
                let waiting = request.waiting.lock().unwrap_or_else(|e| e.into_inner());
                if !*waiting {
                    return;
                }
                publish(&buf, &outcome);
                // The pass at Stop decides every row of the meeting (LUM-0328).
                let _ = request.done.send(FinalPass::Whole);
                drop(waiting);
                session.write_stop_capture();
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
    cancelled: &dyn Fn() -> bool,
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
    let mut segment = segmenter.map(|segmenter| {
        move |start: usize, end: usize| {
            window_audio_16k(tap, start, end).map(|pcm| segmenter.read_context(&pcm))
        }
    });
    let outcome = session.attribute(
        now_ms,
        tap.stream_end_ms(),
        final_pass,
        evidence,
        segment.as_mut().map(|segment| segment as &mut ReadWindow),
        cancelled,
        mint,
    );
    session.mark_pass(now_ms);
    match outcome {
        Ok(outcome) => Tick::Pass(outcome),
        Err(refused) if refused.0 == "cancelled" => {
            log::info!("[live-rows] the pass at Stop was stopped: Stop had given up waiting");
            Tick::Refused
        }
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
    buffer.set_row_attribution_quiet_speakers(&outcome.quiet_speakers);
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
    use crate::speaker_engine::row_attribution::VoiceCounts;
    use crate::speaker_engine::segmentation::SegmentedTurn;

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
    fn two_voices(split: usize, end: usize) -> ContextReading {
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
        ContextReading {
            turns: vec![turn(0, split, 1), turn(split, end, 2)],
            voices: Vec::new(),
        }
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
    fn a_change_of_voice_inside_a_window_is_found() {
        // LUM-0303: the only thing that can keep two look-alike voices apart is hearing
        // the voice change where they meet. The saved pass had it; the live one did not.
        let mut s = two_units();
        let pairs = s.local_separations(SIX_SECONDS, true, |start, end| {
            voices_change_at(3_000)(start, end)
        });
        assert_eq!(pairs, vec![(0, 1)]);
    }

    #[test]
    fn a_window_that_hears_one_voice_reads_its_units_as_one_speaker() {
        // LUM-0320: the same-speaker readings reach the attributor beside the separations.
        let mut s = two_units();
        let evidence = s.local_evidence(SIX_SECONDS, true, |start, end| {
            Some(Ok(two_voices(end - start, end - start)))
        });
        assert_eq!(evidence.separations, Vec::<(usize, usize)>::new());
        assert_eq!(evidence.agreements, vec![(0, 1)]);
    }

    #[test]
    fn each_window_is_read_once() {
        let mut s = two_units();
        let mut reads = Vec::new();
        for _ in 0..3 {
            s.local_separations(SIX_SECONDS, true, |start, end| {
                reads.push((start, end));
                voices_change_at(3_000)(start, end)
            });
        }
        // The window from 5 s holds only the second unit and is read for its voices.
        let hop = row_attribution::LOCAL_SEPARATION_HOP_SAMPLES;
        assert_eq!(reads, vec![(0, SIX_SECONDS), (hop, SIX_SECONDS)]);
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
            voices_change_at(3_000)(start, end)
        });
        assert_eq!(reads, vec![(0, hop)]);
        assert_eq!(pairs, vec![(0, 1)]);
        // The final pass reads everything heard.
        s.local_separations(SIX_SECONDS, true, |start, end| {
            reads.push((start, end));
            voices_change_at(3_000)(start, end)
        });
        assert_eq!(reads[1..], [(0, SIX_SECONDS), (hop, SIX_SECONDS)]);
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
            voices_change_at(3_000)(start, end)
        });
        assert_eq!(second, vec![(0, 1)]);
        // Both windows, each asked once on each pass.
        assert_eq!(reads, 4);
    }

    #[test]
    fn each_unit_gets_the_voices_heard_under_it() {
        // LUM-0311: one voice throughout, except two voices from 2 s to 3 s, in
        // whichever window is asked; the window from 5 s counts the last second again.
        let mut s = two_units();
        let evidence = s.local_evidence(SIX_SECONDS, true, |start, end| {
            let at =
                |ms: usize| (ms * row_attribution::SAMPLE_RATE / 1000).clamp(start, end) - start;
            let run = |a: usize, b: usize, mask: u8| segmentation::StrictMaskRun {
                start: a,
                end: b,
                mask,
            };
            Some(Ok(ContextReading {
                turns: Vec::new(),
                voices: vec![
                    run(0, at(2_000), 0b001),
                    run(at(2_000), at(3_000), 0b011),
                    run(at(3_000), end - start, 0b001),
                ],
            }))
        });
        assert_eq!(
            evidence.voices,
            vec![
                VoiceCounts {
                    one: 32_000,
                    two: 16_000
                },
                VoiceCounts {
                    one: 48_000 + 16_000,
                    two: 0
                },
            ]
        );
    }

    /// A voice `cosine_to_first` of the way to the first one, as the speaker model
    /// would hear it: 0.62 is a look-alike it would take for the same person, clearly above
    /// the founding floors so these tests do not hinge on their exact values.
    fn voice(cosine_to_first: f32) -> Vec<f32> {
        let mut v = vec![0.0; 256];
        v[0] = cosine_to_first;
        v[1] = (1.0 - cosine_to_first * cosine_to_first).sqrt();
        v
    }

    /// Four lines of three seconds, one a second after another, each its own turn:
    /// a and b in one voice, c and d in a look-alike.
    fn look_alike_lines() -> Session {
        let mut s = Session::default();
        for (i, id) in ["a", "b", "c", "d"].into_iter().enumerate() {
            let start = i as i64 * 4_000;
            s.commit(&commit(id, start, start + 3_000, id), start + 3_100);
        }
        for (unit, cosine) in [1.0, 1.0, 0.62, 0.62].into_iter().enumerate() {
            s.attributor.observe_unit(
                unit,
                Some(row_attribution::RowObservation {
                    embedding: voice(cosine),
                    voiced: 48_000,
                }),
            );
        }
        s
    }

    fn no_library() -> LibraryEvidence<'static> {
        LibraryEvidence {
            profiles: &[],
            negatives: &[],
        }
    }

    fn minter() -> impl FnMut() -> String {
        let mut minted = 0;
        move || {
            minted += 1;
            format!("S{minted}")
        }
    }

    fn shown(s: &Session, id: &str) -> Option<String> {
        s.attributor
            .row(id)
            .and_then(|row| row.display.displayed.clone())
    }

    #[test]
    fn a_leftover_line_joins_its_group_in_the_final_pass_only() {
        // LUM-0313: a short reply that misses its brief speaker's other short lines one by
        // one, but matches their group decisively, is left unnamed while the meeting runs
        // and joins that group in the final pass.
        let [founded, g1, g2, reply] = row_attribution::leftover_tests::reply_case();
        let lines: [(&str, i64, i64, &Vec<f32>); 7] = [
            ("f0", 0, 3_000, &founded),
            ("f1", 4_000, 7_000, &founded),
            ("g1", 8_000, 9_000, &g1),
            ("f2", 10_000, 13_000, &founded),
            ("g2", 14_000, 15_000, &g2),
            ("r", 16_000, 17_000, &reply),
            ("f3", 18_000, 21_000, &founded),
        ];
        let session = || {
            let mut s = Session::default();
            for (unit, (id, start, end, voice)) in lines.iter().enumerate() {
                s.commit(&commit(id, *start, *end, id), *end + 100);
                s.attributor.observe_unit(
                    unit,
                    Some(row_attribution::RowObservation {
                        embedding: (*voice).clone(),
                        voiced: (*end - *start) as usize * 16,
                    }),
                );
            }
            s
        };

        let mut live = session();
        for now in [22_000, 23_000, 24_000] {
            live.attribute(now, 22_000, false, no_library(), None, &|| false, minter())
                .unwrap();
        }
        assert!(shown(&live, "g1").is_some());
        assert_eq!(shown(&live, "g1"), shown(&live, "g2"));
        assert_eq!(
            shown(&live, "r"),
            None,
            "the meeting still running leaves it unnamed"
        );

        let mut done = session();
        done.attribute(
            22_000,
            22_000,
            true,
            no_library(),
            None,
            &|| false,
            minter(),
        )
        .unwrap();
        assert!(shown(&done, "g1").is_some());
        assert_eq!(
            shown(&done, "r"),
            shown(&done, "g1"),
            "the final pass joins it"
        );
    }

    /// The segmentation model hearing the first voice until `change_ms` and the
    /// second after it, in whichever window it is asked about.
    fn voices_change_at(
        change_ms: usize,
    ) -> impl FnMut(usize, usize) -> Option<Result<ContextReading, String>> {
        move |start, end| {
            let split = (change_ms * row_attribution::SAMPLE_RATE / 1000).clamp(start, end) - start;
            Some(Ok(two_voices(split, end - start)))
        }
    }

    #[test]
    fn look_alike_voices_stay_two_speakers_when_the_change_between_them_is_heard() {
        // LUM-0303: the speaker model takes the two voices for one person, so only
        // the voice change the segmentation model hears where b hands over to c
        // keeps them apart — and only if it reaches the pass.
        let mut s = look_alike_lines();
        let mut change = voices_change_at(7_500);
        s.attribute(
            20_000,
            20_000,
            true,
            no_library(),
            Some(&mut change),
            &|| false,
            minter(),
        )
        .unwrap();
        assert!(shown(&s, "a").is_some());
        assert_eq!(shown(&s, "a"), shown(&s, "b"));
        assert_eq!(shown(&s, "c"), shown(&s, "d"));
        assert_ne!(shown(&s, "a"), shown(&s, "c"));

        // Without the segmentation model, or when it hears one voice throughout,
        // the look-alikes are one speaker.
        let mut s = look_alike_lines();
        s.attribute(
            20_000,
            20_000,
            true,
            no_library(),
            None,
            &|| false,
            minter(),
        )
        .unwrap();
        assert!(shown(&s, "a").is_some());
        assert_eq!(shown(&s, "a"), shown(&s, "c"));
        let mut s = look_alike_lines();
        let mut one_voice = voices_change_at(60_000);
        s.attribute(
            20_000,
            20_000,
            true,
            no_library(),
            Some(&mut one_voice),
            &|| false,
            minter(),
        )
        .unwrap();
        assert_eq!(shown(&s, "a"), shown(&s, "c"));
    }

    /// A place for a capture that is one test's own.
    fn capture_file(test: &str) -> std::path::PathBuf {
        let dir =
            std::env::temp_dir().join(format!("lumen-stop-capture-{}-{test}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("capture dir");
        dir.join(stop_capture::FILE_NAME)
    }

    #[test]
    fn a_session_with_nowhere_to_write_keeps_nothing_of_the_pass_at_stop() {
        // LUM-0333: without a place to write, the pass at Stop leaves nothing behind to write.
        // A session is built with nowhere to write, whatever the environment says: only `run`,
        // where a recording starts, gives it a place and removes an earlier capture from it.
        let mut s = look_alike_lines();
        assert!(s.stop_capture_path.is_none());
        s.attribute(
            20_000,
            20_000,
            true,
            no_library(),
            None,
            &|| false,
            minter(),
        )
        .unwrap();
        assert!(s.stop_capture.is_none());
        s.write_stop_capture();
    }

    #[test]
    fn only_the_pass_at_stop_is_captured() {
        let mut s = look_alike_lines();
        s.stop_capture_path = Some(std::env::temp_dir().join(format!(
            "lumen-stop-capture-{}-never-written",
            std::process::id()
        )));
        s.attribute(
            20_000,
            20_000,
            false,
            no_library(),
            None,
            &|| false,
            minter(),
        )
        .unwrap();
        assert!(s.stop_capture.is_none());
        // A live pass leaves a sample of what the lines show, at most one a minute.
        assert_eq!(s.live_samples.len(), 1);
        assert_eq!(s.live_samples[0].at_ms, 20_000);
        assert_eq!(
            s.live_samples[0].window_units,
            crate::speaker_engine::live_rows::MAX_WINDOW_UNITS
        );
        // The meeting fits one pass, so the pass took every unit there is.
        assert_eq!(s.live_samples[0].pass_units, s.attributor.units().len());
        let on_lines: i64 = s.live_samples[0].shown.iter().map(|(_, ms)| ms).sum();
        assert_eq!(on_lines + s.live_samples[0].nobody_ms, 12_000);
        for now in [21_000, 79_999] {
            s.attribute(now, 20_000, false, no_library(), None, &|| false, minter())
                .unwrap();
        }
        assert_eq!(s.live_samples.len(), 1);
        s.attribute(
            80_000,
            20_000,
            false,
            no_library(),
            None,
            &|| false,
            minter(),
        )
        .unwrap();
        assert_eq!(s.live_samples.len(), 2);
        // Without a place to write, nothing is sampled.
        let mut off = look_alike_lines();
        off.stop_capture_path = None;
        off.attribute(
            20_000,
            20_000,
            false,
            no_library(),
            None,
            &|| false,
            minter(),
        )
        .unwrap();
        assert!(off.live_samples.is_empty());
    }

    #[test]
    fn the_pass_at_stop_can_be_repeated_from_its_capture() {
        // LUM-0333. Two look-alike voices that only the heard change of voice keeps apart
        // (LUM-0303), so a capture that lost the speaker-change evidence repeats as one
        // speaker. A live pass first puts every line under one speaker, and the reader names
        // that speaker, so the capture also has to carry what the lines showed.
        let path = capture_file("repeat");
        let mut s = look_alike_lines();
        s.stop_capture_path = Some(path.clone());
        let mut mint = minter();
        for now in [20_000, 21_000, 22_000] {
            s.attribute(now, 20_000, false, no_library(), None, &|| false, &mut mint)
                .unwrap();
        }
        let live = shown(&s, "a").expect("a live speaker");
        assert_eq!(shown(&s, "c"), Some(live.clone()));
        s.attributor
            .set_manual_ids(HashMap::from([(live.clone(), None)]));
        let mut change = voices_change_at(7_500);
        s.attribute(
            23_000,
            20_000,
            true,
            no_library(),
            Some(&mut change),
            &|| false,
            &mut mint,
        )
        .unwrap();
        assert_ne!(shown(&s, "a"), shown(&s, "c"));
        s.write_stop_capture();

        let capture = stop_capture::StopCapture::read(&path);
        assert_eq!(capture.stream_end_ms, 20_000);
        // The live passes before Stop ran within a minute, so they left one sample: the first
        // pass, with all four lines counted, under a speaker or under nobody.
        assert_eq!(capture.live.len(), 1);
        assert_eq!(capture.live[0].at_ms, 20_000);
        let on_lines: i64 = capture.live[0].shown.iter().map(|(_, ms)| ms).sum();
        assert_eq!(on_lines + capture.live[0].nobody_ms, 12_000);
        assert_eq!(capture.units.len(), 4);
        assert!(capture.units.iter().all(|unit| unit.voice.is_some()));
        // The last unit was still open when Stop asked.
        assert_eq!(
            capture
                .units
                .iter()
                .map(|unit| unit.closed)
                .collect::<Vec<_>>(),
            [true, true, true, false]
        );
        assert!(!capture.separations.is_empty());
        assert!(capture
            .rows
            .iter()
            .all(|row| row.shown_before.as_deref() == Some(live.as_str())));
        assert_eq!(capture.rows[0].committed_ms, 3_100);
        assert!(capture.named_by_reader.contains_key(&live));
        let after = |capture: &stop_capture::StopCapture| -> Vec<Option<String>> {
            capture
                .rows
                .iter()
                .map(|row| row.shown_after.clone())
                .collect()
        };
        assert_eq!(
            after(&capture),
            ["a", "b", "c", "d"].map(|id| shown(&s, id))
        );

        // The pass again, from the file alone: the same lines under the same speakers.
        let mut again = capture.attributor(Opts::default());
        let evidence = capture.local_evidence();
        again
            .finish(
                no_library(),
                &evidence.separations,
                &evidence.agreements,
                &evidence.voices,
                &|| false,
                &mut mint,
            )
            .unwrap();
        let repeated: Vec<Option<String>> = again
            .rows()
            .iter()
            .map(|row| row.display.displayed.clone())
            .collect();
        assert_eq!(
            repeated[0],
            Some(live),
            "the reader's speaker keeps a and b"
        );
        assert_eq!(repeated[0], repeated[1]);
        assert_eq!(repeated[2], repeated[3]);
        assert_ne!(repeated[0], repeated[2]);
        // The same grouping as the app's pass; the second speaker is new in both, so its id
        // is whatever each run minted.
        assert_eq!(after(&capture)[0], repeated[0]);
        let _ = std::fs::remove_dir_all(path.parent().expect("capture dir"));
    }

    /// One window with each `(start, end, local voice)` turn, in samples from its start.
    fn turns_of(spans: &[(usize, usize, u8)]) -> ContextReading {
        let mut reading = two_voices(0, 0);
        reading.turns = spans
            .iter()
            .map(|&(start, end, voice)| {
                let mut turn = two_voices(end, end).turns.remove(0);
                turn.turn.start = start;
                turn.turn.embed_start = start;
                turn.origin.local_speaker = voice;
                turn
            })
            .collect();
        reading
    }

    #[test]
    fn the_final_pass_lets_same_speaker_readings_outvote_a_lone_call() {
        // LUM-0320: one person's six lines alternate between two neighbourhoods. The window from
        // 5 s hears the middle line as a second voice; every other window hears one voice. The
        // app's own final pass must hand the same-speaker readings on, or that call splits them.
        let mut s = Session::default();
        for (i, id) in ["a", "b", "c", "d", "e", "f"].into_iter().enumerate() {
            let start = i as i64 * 4_000;
            s.commit(&commit(id, start, start + 3_000, id), start + 3_100);
        }
        for unit in 0..6 {
            s.attributor.observe_unit(
                unit,
                Some(row_attribution::RowObservation {
                    embedding: voice(if unit % 2 == 0 { 1.0 } else { 0.9 }),
                    voiced: 48_000,
                }),
            );
        }
        let mut read = |start: usize, end: usize| {
            Some(Ok(if start == 80_000 {
                turns_of(&[
                    (0, 40_000, 1),
                    (40_000, 104_000, 2),
                    (104_000, end - start, 1),
                ])
            } else {
                turns_of(&[(0, end - start, 1)])
            }))
        };
        s.attribute(
            24_000,
            24_000,
            true,
            no_library(),
            Some(&mut read),
            &|| false,
            minter(),
        )
        .unwrap();
        assert!(shown(&s, "a").is_some());
        for id in ["b", "c", "d", "e", "f"] {
            assert_eq!(shown(&s, id), shown(&s, "a"), "line {id}");
        }
    }

    #[test]
    fn a_live_pass_lets_enough_same_speaker_readings_outvote_a_lone_call() {
        // LUM-0322: one person's sixteen lines alternate between two neighbourhoods. The window
        // from 5 s hears one line as a second voice; every other window hears one voice, so the
        // neighbourhoods' adjacent lines are heard as one speaker more than ten times. The app's
        // own live pass must hand the readings on, or that call splits them while it runs.
        let mut s = Session::default();
        s.attributor
            .set_display_rules(super::super::stable_ids::DisplayRules {
                first_passes: 1,
                ..Default::default()
            });
        let ids: Vec<String> = (0..16).map(|i| format!("l{i}")).collect();
        for (i, id) in ids.iter().enumerate() {
            let start = i as i64 * 4_000;
            s.commit(&commit(id, start, start + 3_000, id), start + 3_100);
        }
        for unit in 0..16 {
            s.attributor.observe_unit(
                unit,
                Some(row_attribution::RowObservation {
                    embedding: voice(if unit % 2 == 0 { 1.0 } else { 0.9 }),
                    voiced: 48_000,
                }),
            );
        }
        let mut read = |start: usize, end: usize| {
            Some(Ok(if start == 80_000 {
                turns_of(&[
                    (0, 40_000, 1),
                    (40_000, 104_000, 2),
                    (104_000, end - start, 1),
                ])
            } else {
                turns_of(&[(0, end - start, 1)])
            }))
        };
        s.attribute(
            68_000,
            68_000,
            false,
            no_library(),
            Some(&mut read),
            &|| false,
            minter(),
        )
        .unwrap();
        assert!(shown(&s, "l0").is_some());
        for id in &ids {
            assert_eq!(shown(&s, id), shown(&s, "l0"), "line {id}");
        }
    }

    #[test]
    fn the_final_pass_reads_audio_to_the_newest_line_end_but_not_past_the_stream() {
        // The last line ends at 15 s. Heard runs to its end, not its start (12 s)...
        let mut s = look_alike_lines();
        let mut reads = Vec::new();
        let mut record = |start: usize, end: usize| {
            reads.push((start, end));
            Some(Ok(ContextReading::default()))
        };
        s.attribute(
            20_000,
            20_000,
            true,
            no_library(),
            Some(&mut record),
            &|| false,
            minter(),
        )
        .unwrap();
        assert_eq!(reads.last(), Some(&(160_000, 240_000)));
        // ...but a last final that ends past the audio streamed (here 100 ms) is cut
        // at the stream, so the last windows are still in hand.
        let mut s = look_alike_lines();
        let mut reads = Vec::new();
        let mut record = |start: usize, end: usize| {
            reads.push((start, end));
            Some(Ok(ContextReading::default()))
        };
        s.attribute(
            20_000,
            14_900,
            true,
            no_library(),
            Some(&mut record),
            &|| false,
            minter(),
        )
        .unwrap();
        assert_eq!(reads.last(), Some(&(160_000, 238_400)));
    }

    #[test]
    fn a_slow_window_reader_does_not_shrink_the_live_window() {
        // Reading audio for the separations costs the same at any window size,
        // so its time must not count against the clustering's budget.
        let mut s = look_alike_lines();
        let mut slow = |start: usize, end: usize| {
            std::thread::sleep(PASS_BUDGET + Duration::from_millis(30));
            voices_change_at(7_500)(start, end)
        };
        s.attribute(
            20_000,
            20_000,
            false,
            no_library(),
            Some(&mut slow),
            &|| false,
            minter(),
        )
        .unwrap();
        assert_eq!(s.window_cap, super::super::MAX_WINDOW_UNITS);
    }

    #[test]
    fn a_slow_clustering_pass_shrinks_the_live_window() {
        // The other half of the budget: the clustering itself is timed. A live pass
        // whose clustering (here, minting a speaker) runs over the budget makes the
        // next pass re-cluster fewer units.
        let mut s = look_alike_lines();
        let slow_mint = || {
            std::thread::sleep(PASS_BUDGET + Duration::from_millis(30));
            "S1".to_string()
        };
        s.attribute(
            20_000,
            20_000,
            false,
            no_library(),
            None,
            &|| false,
            slow_mint,
        )
        .unwrap();
        assert!(s.window_cap < super::super::MAX_WINDOW_UNITS);
    }

    #[test]
    fn a_window_that_fails_in_the_model_is_not_asked_again() {
        let mut s = two_units();
        let mut reads = 0;
        for _ in 0..2 {
            let pairs = s.local_separations(SIX_SECONDS, true, |_, _| {
                reads += 1;
                Some(Err("model failed".into()))
            });
            assert!(pairs.is_empty());
        }
        // Both windows, each asked once.
        assert_eq!(reads, 2);
        assert!(s.windows.failed);
    }

    /// A meeting fifty units longer than the largest live window: a unit every 3 s, 2.5 s long.
    fn longer_than_the_window(older: usize) -> (Session, usize) {
        let mut s = Session::default();
        for i in 0..older + super::super::MAX_WINDOW_UNITS {
            let start = i as i64 * 3_000;
            s.attributor.push_unit(start, start + 2_500);
        }
        let heard = (older + super::super::MAX_WINDOW_UNITS) * 3 * row_attribution::SAMPLE_RATE;
        (s, heard)
    }

    #[test]
    fn the_pass_at_stop_reads_every_unit() {
        // LUM-0328: the pass at Stop decides the whole meeting, so it is told what the
        // segmentation model heard under every unit, not only the newest window's.
        let older = 50;
        let (mut s, heard) = longer_than_the_window(older);
        let evidence = s.local_evidence(heard, true, |start, end| {
            let mut reading = two_voices((end - start) / 2, end - start);
            reading.voices = vec![segmentation::StrictMaskRun {
                start: 0,
                end: end - start,
                mask: 0b001,
            }];
            Some(Ok(reading))
        });
        assert_eq!(
            evidence.voices.len(),
            older + super::super::MAX_WINDOW_UNITS
        );
        assert!(evidence.voices.iter().all(|v| v.one > 0));
        assert!(evidence
            .separations
            .iter()
            .any(|&(a, b)| a < older && b < older));
        assert!(evidence
            .agreements
            .iter()
            .any(|&(a, b)| a < older && b < older));
    }

    #[test]
    fn a_pass_at_stop_that_stop_gave_up_on_is_refused() {
        // LUM-0328: the pass at Stop on a long meeting is several passes. Once Stop has given
        // up waiting it is told to stop, and comes back refused with nothing to publish.
        let (mut s, _) = longer_than_the_window(50);
        let refused = s
            .attribute(0, 0, true, no_library(), None, &|| true, minter())
            .map(|_| ())
            .expect_err("a stopped pass is refused");
        assert_eq!(refused.0, "cancelled");
    }

    #[test]
    fn only_the_newest_units_a_live_pass_can_use_are_scanned() {
        // Units older than the largest live window are never paired while the meeting runs:
        // their audio is not read, and pairs keep the units' own indices.
        let older = 50;
        let (mut s, heard) = longer_than_the_window(older);
        let first_kept_ms = older as i64 * 3_000;
        let mut earliest = usize::MAX;
        let evidence = s.local_evidence(heard, false, |start, end| {
            earliest = earliest.min(start);
            let mut reading = two_voices((end - start) / 2, end - start);
            reading.voices = vec![segmentation::StrictMaskRun {
                start: 0,
                end: end - start,
                mask: 0b001,
            }];
            Some(Ok(reading))
        });
        let pairs = evidence.separations;
        // Counts come back for every unit; the ones the scan left out heard nothing.
        assert_eq!(
            evidence.voices.len(),
            older + super::super::MAX_WINDOW_UNITS
        );
        assert!(evidence.voices[..older].iter().all(|v| v.one + v.two == 0));
        assert!(evidence.voices[older..].iter().all(|v| v.one > 0));
        let first_kept =
            usize::try_from(first_kept_ms).unwrap() * row_attribution::SAMPLE_RATE / 1000;
        assert!(earliest + 2 * row_attribution::LOCAL_SEPARATION_HOP_SAMPLES > first_kept);
        assert!(pairs.iter().all(|&(a, b)| a >= older && b >= older));
        assert!(!pairs.is_empty());
        assert!(evidence
            .agreements
            .iter()
            .all(|&(a, b)| a >= older && b >= older));
        assert!(!evidence.agreements.is_empty());
    }

    /// A tap at the capture rate holding `seconds` of audio, every sample the
    /// millisecond it was captured in, keeping the newest `keep_secs`.
    fn tap_counting_ms(seconds: usize, keep_secs: u32) -> TurnAudioTap {
        let rate = crate::audio::mixer::MIXED_RATE as usize;
        let tap = TurnAudioTap::new(rate as u32, keep_secs);
        let samples: Vec<i16> = (0..rate * seconds)
            .map(|i| i16::try_from(i * 1000 / rate).unwrap())
            .collect();
        tap.push(&samples);
        tap
    }

    #[test]
    fn a_window_is_read_from_its_own_place_at_16_khz() {
        let tap = tap_counting_ms(20, 120);
        let start = row_attribution::LOCAL_SEPARATION_HOP_SAMPLES;
        let end = start + 2 * row_attribution::LOCAL_SEPARATION_HOP_SAMPLES;
        let pcm = window_audio_16k(&tap, start, end).expect("the tap holds the whole window");
        assert_eq!(pcm.len(), end - start);
        // The window starts at 5 s; its sample k was captured k/16 ms later.
        for k in [0usize, 1, 15, 16, 80_000, 159_999] {
            let captured_ms = (pcm[k] * 32_768.0).round() as usize;
            assert_eq!(captured_ms, 5_000 + k / 16, "sample {k}");
        }
    }

    #[test]
    fn a_window_the_tap_does_not_hold_whole_is_not_read() {
        // Ten seconds kept of fifteen captured: the first five are gone.
        let tap = tap_counting_ms(15, 10);
        assert!(
            window_audio_16k(&tap, 0, 160_000).is_none(),
            "start evicted"
        );
        assert!(window_audio_16k(&tap, 80_000, 240_000).is_some());
        // Eight seconds captured: a window to ten is not in hand yet.
        let tap = tap_counting_ms(8, 120);
        assert!(
            window_audio_16k(&tap, 0, 160_000).is_none(),
            "end not captured"
        );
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

    #[test]
    fn a_pass_hands_the_buffer_its_quiet_speakers() {
        // LUM-0326: the final pass's quiet speakers reach the buffer, and a later pass that
        // reports none clears them.
        let buffer = LiveTranscriptBuffer::new("m".into());
        let outcome = PassOutcome {
            quiet_speakers: vec!["S9".to_string()],
            ..PassOutcome::default()
        };
        publish(&buffer, &outcome);
        assert!(buffer.is_row_attribution_quiet_speaker("S9"));
        publish(&buffer, &PassOutcome::default());
        assert!(!buffer.is_row_attribution_quiet_speaker("S9"));
    }
}

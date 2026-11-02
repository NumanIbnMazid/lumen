//! In-memory transcript for live capture (brief 0015 phase 1).
//! Segments and speakers are flushed to SQLite once when recording finalizes.
//!
//! Speaker identity is owned by [`crate::speaker_engine::SpeakerEngine`]
//! (brief 0024); this buffer owns transcript segments and translates engine
//! merge effects into segment reassignment. Everything speaker-related here
//! is a thin delegate.

mod late_boundary;
mod provider_revision;
mod row_attribution;
mod source_identity;
pub(crate) use provider_revision::ProviderSpeakerSpan;
pub(crate) use row_attribution::{FinalPass, RowCommit, RowOwner, LOCAL_ROW_MERGE};
pub(crate) use source_identity::{AcousticSourceReceipt, SourceCorrectionLane};

use std::{
    collections::{HashMap, HashSet, VecDeque},
    hash::{DefaultHasher, Hash, Hasher},
    sync::{
        atomic::{AtomicBool, AtomicI64, AtomicU64, Ordering},
        Arc, Mutex, OnceLock, RwLock, RwLockWriteGuard,
    },
    time::Duration,
};

use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[cfg(test)]
pub(crate) mod boundary_commit_allocations {
    use std::{
        alloc::{GlobalAlloc, Layout, System},
        cell::Cell,
    };

    pub(super) struct CountingSystem;

    thread_local! {
        static TRACKING: Cell<bool> = const { Cell::new(false) };
        static ALLOCATIONS: Cell<usize> = const { Cell::new(0) };
        static DEALLOCATIONS: Cell<usize> = const { Cell::new(0) };
        static LIVE_BYTES: Cell<usize> = const { Cell::new(0) };
        static PEAK_LIVE_BYTES: Cell<usize> = const { Cell::new(0) };
    }

    fn record_allocation(bytes: usize) {
        if TRACKING.try_with(Cell::get).unwrap_or(false) {
            let _ = ALLOCATIONS.try_with(|count| count.set(count.get().saturating_add(1)));
            let _ = LIVE_BYTES.try_with(|live| {
                let next = live.get().saturating_add(bytes);
                live.set(next);
                let _ = PEAK_LIVE_BYTES.try_with(|peak| peak.set(peak.get().max(next)));
            });
        }
    }

    fn record_deallocation(bytes: usize) {
        if TRACKING.try_with(Cell::get).unwrap_or(false) {
            let _ = DEALLOCATIONS.try_with(|count| count.set(count.get().saturating_add(1)));
            let _ = LIVE_BYTES.try_with(|live| live.set(live.get().saturating_sub(bytes)));
        }
    }

    unsafe impl GlobalAlloc for CountingSystem {
        unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
            let allocation = unsafe { System.alloc(layout) };
            record_allocation(layout.size());
            allocation
        }

        unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
            let allocation = unsafe { System.alloc_zeroed(layout) };
            record_allocation(layout.size());
            allocation
        }

        unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
            record_deallocation(layout.size());
            unsafe { System.dealloc(ptr, layout) };
        }

        unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
            let allocation = unsafe { System.realloc(ptr, layout, new_size) };
            record_deallocation(layout.size());
            record_allocation(new_size);
            allocation
        }
    }

    #[derive(Debug, Clone, Copy)]
    pub(crate) struct AllocationMetrics {
        pub(crate) allocations: usize,
        pub(crate) deallocations: usize,
        pub(crate) peak_live_bytes: usize,
    }

    fn reset() {
        ALLOCATIONS.with(|count| count.set(0));
        DEALLOCATIONS.with(|count| count.set(0));
        LIVE_BYTES.with(|bytes| bytes.set(0));
        PEAK_LIVE_BYTES.with(|bytes| bytes.set(0));
    }

    fn metrics() -> AllocationMetrics {
        AllocationMetrics {
            allocations: ALLOCATIONS.with(Cell::get),
            deallocations: DEALLOCATIONS.with(Cell::get),
            peak_live_bytes: PEAK_LIVE_BYTES.with(Cell::get),
        }
    }

    pub(crate) fn measure<T>(run: impl FnOnce() -> T) -> (T, usize) {
        reset();
        TRACKING.with(|tracking| tracking.set(true));
        let result = run();
        TRACKING.with(|tracking| tracking.set(false));
        let allocations = ALLOCATIONS.with(Cell::get);
        (result, allocations)
    }

    pub(crate) fn measure_detailed<T>(run: impl FnOnce() -> T) -> (T, AllocationMetrics) {
        reset();
        TRACKING.with(|tracking| tracking.set(true));
        let result = run();
        TRACKING.with(|tracking| tracking.set(false));
        (result, metrics())
    }

    pub(crate) fn measure_detailed_with_live_baseline<T>(
        live_baseline: usize,
        run: impl FnOnce() -> T,
    ) -> (T, AllocationMetrics) {
        reset();
        LIVE_BYTES.with(|bytes| bytes.set(live_baseline));
        PEAK_LIVE_BYTES.with(|bytes| bytes.set(live_baseline));
        TRACKING.with(|tracking| tracking.set(true));
        let result = run();
        TRACKING.with(|tracking| tracking.set(false));
        (result, metrics())
    }

    pub(crate) fn count() -> usize {
        ALLOCATIONS.with(Cell::get)
    }

    pub(crate) fn counts() -> (usize, usize) {
        (ALLOCATIONS.with(Cell::get), DEALLOCATIONS.with(Cell::get))
    }
}

#[cfg(test)]
#[global_allocator]
static BOUNDARY_COMMIT_TEST_ALLOCATOR: boundary_commit_allocations::CountingSystem =
    boundary_commit_allocations::CountingSystem;

#[cfg(test)]
pub(crate) mod boundary_planner_test_metrics {
    use std::cell::Cell;

    #[derive(Debug, Clone, Copy, Default)]
    pub(crate) struct PlannerMetrics {
        pub(crate) span_visits: usize,
        pub(crate) row_lock_allocations: usize,
        pub(crate) row_lock_deallocations: usize,
        pub(crate) timeline_lock_allocations: usize,
        pub(crate) timeline_lock_deallocations: usize,
        pub(crate) engine_lock_allocations: usize,
        pub(crate) engine_lock_deallocations: usize,
    }

    thread_local! {
        static TRACKING: Cell<bool> = const { Cell::new(false) };
        static METRICS: Cell<PlannerMetrics> = const { Cell::new(PlannerMetrics {
            span_visits: 0,
            row_lock_allocations: 0,
            row_lock_deallocations: 0,
            timeline_lock_allocations: 0,
            timeline_lock_deallocations: 0,
            engine_lock_allocations: 0,
            engine_lock_deallocations: 0,
        }) };
    }

    pub(crate) fn measure<T>(run: impl FnOnce() -> T) -> (T, PlannerMetrics) {
        METRICS.with(|metrics| metrics.set(PlannerMetrics::default()));
        TRACKING.with(|tracking| tracking.set(true));
        let result = run();
        TRACKING.with(|tracking| tracking.set(false));
        (result, METRICS.with(Cell::get))
    }

    pub(crate) fn record_span_visit() {
        if TRACKING.with(Cell::get) {
            METRICS.with(|metrics| {
                let mut value = metrics.get();
                value.span_visits = value.span_visits.saturating_add(1);
                metrics.set(value);
            });
        }
    }

    pub(crate) fn record_row_lock(before: (usize, usize)) {
        if !TRACKING.with(Cell::get) {
            return;
        }
        let after = super::boundary_commit_allocations::counts();
        METRICS.with(|metrics| {
            let mut value = metrics.get();
            value.row_lock_allocations = value
                .row_lock_allocations
                .saturating_add(after.0.saturating_sub(before.0));
            value.row_lock_deallocations = value
                .row_lock_deallocations
                .saturating_add(after.1.saturating_sub(before.1));
            metrics.set(value);
        });
    }

    pub(crate) fn record_timeline_lock(before: (usize, usize)) {
        if !TRACKING.with(Cell::get) {
            return;
        }
        let after = super::boundary_commit_allocations::counts();
        METRICS.with(|metrics| {
            let mut value = metrics.get();
            value.timeline_lock_allocations = value
                .timeline_lock_allocations
                .saturating_add(after.0.saturating_sub(before.0));
            value.timeline_lock_deallocations = value
                .timeline_lock_deallocations
                .saturating_add(after.1.saturating_sub(before.1));
            metrics.set(value);
        });
    }

    pub(crate) fn record_engine_lock(before: (usize, usize)) {
        if !TRACKING.with(Cell::get) {
            return;
        }
        let after = super::boundary_commit_allocations::counts();
        METRICS.with(|metrics| {
            let mut value = metrics.get();
            value.engine_lock_allocations = value
                .engine_lock_allocations
                .saturating_add(after.0.saturating_sub(before.0));
            value.engine_lock_deallocations = value
                .engine_lock_deallocations
                .saturating_add(after.1.saturating_sub(before.1));
            metrics.set(value);
        });
    }
}

use crate::db::{
    now_ms, RangeOwnerRestriction, SpeakerRow, TranscriptLexicalEvidenceJson, TranscriptSegmentRow,
};
use crate::speaker_engine::turn_audio::TurnAudioTap;
use crate::speaker_engine::{
    BoundaryAcousticCandidate, BoundaryCommitError as EngineBoundaryCommitError,
    BoundaryEmbeddingInput, BoundaryEngineCommitOutput, BoundaryEnginePlan, BoundaryPlanError,
    ClusterRowEvidence, FixedBoundaryEmbedding, FixedBoundaryKey, MergeEffect, PrintsOutcome,
    RecognitionOutcome, RecognitionSource, SpeakerEngine, MAX_ENGINE_KEY_BYTES, MAX_PENDING_VOICES,
    MAX_SESSION_CLUSTERS,
};

const MAX_SEGMENTS_IN_MEMORY: usize = 50_000;
/// How far back an exactly repeated final is recognised as a replay (LUM-0198).
/// A reconnect resends the frames it just sent, so this only has to span a
/// socket's own retry window.
const DUPLICATE_FINAL_LOOKBACK_ROWS: usize = 32;
const MAX_LEXICAL_EVIDENCE_UNITS_PER_SEGMENT: usize = 512;
const MAX_LEXICAL_EVIDENCE_TEXT_CHARS: usize = 128;

/// Warn threshold for the commit-time arrival-lag gauge (LUM-0090). Matches the
/// embedding worker's 2 s caption-lag warn floor so both hops report on the same
/// scale: if arrival-lag warns but the worker stays quiet, the delay is upstream
/// (vendor/relay/uplink); if both warn together, the engine adds backlog on top.
const ARRIVAL_LAG_WARN_MS: i64 = 2_000;
const MAX_STREAM_DEGRADATION_SIGNALS: usize = 16;

/// Provider-neutral stream coverage evidence. These fields describe whether
/// audio reached a terminal transcript boundary; they are not ASR accuracy.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub struct TranscriptStreamEvidence {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sent_audio_ms: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider_final_audio_ms: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider_total_audio_ms: Option<i64>,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub dropped_audio_ms: i64,
    pub completion_state: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub completion_barrier: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub degradation_signals: Vec<String>,
    /// LUM-0090 link 2 — deepest captured-but-not-yet-sent uplink backlog seen
    /// this session. `sent_audio_ms` is the *drain* clock, so this is the only
    /// field that reveals audio the user spoke which never reached the vendor
    /// in time. Absent means no uplink reported one (older client, batch path,
    /// or a route with no ring) — which is not the same as zero.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub uplink_backlog_peak_ms: Option<i64>,
    /// LUM-0090 links 2+3 — worst true speech-end → committed-line delay
    /// observed this session, measured on the capture clock rather than the
    /// drain clock. This is the number the user experiences.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub final_arrival_peak_ms: Option<i64>,
    /// Wall time the uplink spent blocked inside the socket send. A large value
    /// beside a small backlog means the vendor is applying backpressure; a small
    /// value beside a large backlog means the consumer is not iterating.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub uplink_send_blocked_ms: Option<i64>,
    /// LUM-0090 link 2, **wire side**. Audio the vendor socket actually
    /// accepted, counted after the flush that carried it returned Ok.
    ///
    /// `sent_audio_ms` above is the *tap* clock: it advances when a chunk leaves
    /// the ring, before it is written. On its own it cannot separate the two
    /// stall signatures — "the send loop never read from the ring" and "the send
    /// loop read from the ring and the socket refused the bytes" — which is why
    /// the 2026-07-28 root cause stayed unmeasured. `sent_audio_ms −
    /// uplink_wire_audio_ms` is exactly the audio taken from the ring and not
    /// delivered.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub uplink_wire_audio_ms: Option<i64>,
    /// Raw PCM bytes accepted by the vendor socket, same accounting point.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub uplink_wire_bytes: Option<i64>,
    /// Uncensored commit-latency distribution for this session, in ms, over
    /// **every** committed final — not only those above the 2 s warn floor.
    ///
    /// The log gauge is gated at `ARRIVAL_LAG_WARN_MS`, so no median could ever
    /// be computed from it: a run whose true median is 400 ms and a run whose
    /// true median is 1,900 ms produce byte-identical logs. These fields are the
    /// distribution itself, persisted, so "how late were captions" stops being a
    /// screen-sampling exercise.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub final_arrival_p50_ms: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub final_arrival_p90_ms: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub final_arrival_p99_ms: Option<i64>,
    /// Sample count behind the percentiles above. Percentiles from a handful of
    /// finals are not a distribution; publishing `n` beside them is what stops
    /// the next reader repeating this project's thin-sample mistakes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub final_arrival_samples: Option<i64>,
    /// Median uplink share of the same samples. Beside `final_arrival_p50_ms`
    /// this says which link owned the typical delay, not just the worst one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub uplink_backlog_p50_ms: Option<i64>,
    /// **The socket-vs-runtime discriminator** (LUM-0166). Cumulative wall time,
    /// over send-loop iterations that had audio waiting, spent *inside* the
    /// socket write versus runnable-but-not-scheduled.
    ///
    /// The two surviving candidate causes of the ~1/5-realtime uplink tap are
    /// socket backpressure and head-of-line blocking on the shared
    /// **current-thread** tokio runtime (`soniox.rs:158-164` builds it;
    /// `receive_loop` is spawned onto the same one at `:416` and commits finals
    /// synchronously). They are indistinguishable in every field above —
    /// including the tap-vs-wire pair, which separates "never read from the
    /// ring" from "read but not transmitted" but says nothing about *why* the
    /// loop was not running. This pair is what separates them:
    ///
    /// * `stall_blocked_ms` ≫ `stall_starved_ms` ⇒ **SOCKET** backpressure;
    /// * `stall_starved_ms` ≫ `stall_blocked_ms` ⇒ **RUNTIME** head-of-line.
    ///
    /// The same verdict already exists as a log line (`soniox.rs:698-714`), but
    /// it is gated at a 2 s per-iteration threshold behind a 5 s rate limiter
    /// and lands in a 7-file rotating log. This project has already been burned
    /// once by reading a distribution off a log gate — the retracted
    /// "median 5.0 s, n=6" was a property of a 2 s gate, not of the system — so
    /// these accumulate on **every** iteration that had a backlog, ungated, and
    /// are excluded only when the ring was empty (an idle wait is neither
    /// blocked nor starved).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub uplink_stall_blocked_ms: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub uplink_stall_starved_ms: Option<i64>,
    /// Worst single backlogged iteration, wall ms. Peak beside the totals so one
    /// long freeze cannot hide inside a large denominator.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub uplink_stall_peak_ms: Option<i64>,
    /// Number of backlogged iterations behind the two totals. Published for the
    /// same reason as `final_arrival_samples`: a ratio without its `n` is how
    /// this project's thin-sample mistakes have repeatedly happened.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub uplink_stall_iterations: Option<i64>,
}

/// Upper bound on retained latency samples. A 37-minute meeting commits ~1,000
/// finals, so this holds several meetings' worth; beyond it the reservoir keeps
/// the most recent samples rather than growing without limit.
const MAX_LATENCY_SAMPLES: usize = 20_000;

/// One commit-latency observation, uncensored.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CommitLatencySample {
    /// capture → committed line, i.e. uplink backlog + vendor finalization.
    pub end_to_end_ms: i64,
    /// The uplink share of the above, or `None` when no uplink reported one.
    pub uplink_backlog_ms: Option<i64>,
}

/// Percentiles over the retained samples. Reported with `samples` so a thin
/// sample can never be mistaken for a distribution.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CommitLatencyDistribution {
    pub samples: usize,
    pub p50_ms: i64,
    pub p90_ms: i64,
    pub p99_ms: i64,
    pub max_ms: i64,
    pub uplink_p50_ms: i64,
}

/// Nearest-rank percentile on an already-sorted slice. Deliberately not
/// interpolated: these are latencies the user actually experienced, so every
/// reported value is an observed one.
fn nearest_rank(sorted: &[i64], percentile: f64) -> i64 {
    if sorted.is_empty() {
        return 0;
    }
    let rank = (percentile * sorted.len() as f64).ceil() as usize;
    sorted[rank.clamp(1, sorted.len()) - 1]
}

fn is_zero(value: &i64) -> bool {
    *value == 0
}

/// The rolling local-window path gave a row its **first** speaker.
///
/// Not a correction, so the frontend must not mark it as one: the row said
/// "Identifying…" a moment ago and now says a name, which is the pipeline
/// working rather than changing its mind.
pub(crate) const LOCAL_FIRST_WINDOW: &str = "local_first_window";

/// The rolling local-window path **changed** the speaker on a row that already
/// showed one.
///
/// This is the reader's experience of a name silently swapping under words they
/// have already read, and `AUTO_HEAL_REASONS` in `apps/desktop/src/lib/transcript.ts`
/// carries it so the "auto-corrected" marker appears. Kept distinct from
/// [`LOCAL_FIRST_WINDOW`] deliberately: marking every first attribution would
/// put a correction badge on ordinary attribution and teach the reader to
/// ignore it.
pub(crate) const LOCAL_FIRST_RELABEL: &str = "local_first_relabel";

/// The stop-time acoustic replay named a row the live rolling window never
/// covered.
///
/// Same "first attribution, not a correction" status as [`LOCAL_FIRST_WINDOW`]
/// -- both apply only to a row that had no speaker yet.
pub(crate) const FINALIZE_LOCAL_TIMELINE_REASON: &str = "finalize_local_timeline";

/// Stamped on a row whose speaker was withdrawn because the acoustic evidence
/// that named it did not survive the stop-time pass. Its own reason so the
/// reader-facing "auto-corrected" logic and any later reader can tell it apart
/// from a row that was never named at all.
pub(crate) const RECLUSTER_EVIDENCE_WITHDRAWN: &str = "recluster_evidence_withdrawn";

/// Measurement-only tag for [`LocalRangeEvidence`], so the harness can tell an
/// ambiguous row from a thinly-covered one. The counts alone cannot, and the
/// two have different fixes.
#[cfg(test)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LocalRangeEvidenceKind {
    Unique,
    Ambiguous,
    SweepContradiction,
    None,
}

/// What [`LiveTranscriptBuffer::reconcile_local_timeline_against_final_centroids`]
/// did, so the caller can re-run attribution over exactly what moved.
#[derive(Debug, Default, Clone, Copy)]
pub struct ReclusterOutcome {
    /// Spans moved to another cluster, plus spans demoted to unresolved.
    pub spans_changed: usize,
    /// Rows whose name was withdrawn because its evidence was demoted.
    pub rows_cleared: usize,
    /// The time range the changes touched, or `None` if nothing changed.
    pub changed_extent: Option<(i64, i64)>,
}

/// LUM-0232: a row the local acoustic timeline had no opinion about at all
/// (`LocalRangeEvidence::None`) inherited its owner from another span in the
/// SAME vendor epoch that the vendor's own diarization labelled identically,
/// and that local acoustics separately attributed with confidence.
///
/// This is a bridge across an acoustic gap, never a name: nothing here reads,
/// stores, or displays the vendor's raw label (LUM-0055), only the relational
/// fact "same token, same epoch, so the same mouth produced both spans". Like
/// [`LOCAL_FIRST_WINDOW`], this only ever fires on a row with no existing
/// speaker, so it is a first attribution, never a correction.
pub(crate) const VENDOR_EPOCH_BRIDGE: &str = "vendor_epoch_bridge";

/// Does a segment `[row_start, row_end)` fall inside the span `[start, end)`?
///
/// One definition, used by every range operation, because the two that existed
/// disagreed with nothing and agreed with each other on the wrong answer. A
/// transcript row's span is half-open: a segment that ends exactly where the
/// span begins belongs to the row above, and one that begins exactly where the
/// span ends belongs to the row below. Speech is contiguous, so with a closed
/// range those two segments matched on essentially every row.
///
/// A zero-length segment is kept when it starts inside the span, so a
/// degenerate row is not silently unreachable by a correction.
fn overlaps_half_open(row_start: i64, row_end: i64, start: i64, end: i64) -> bool {
    if row_start == row_end {
        return row_start >= start && row_start < end;
    }
    row_end > start && row_start < end
}

fn push_stream_signal(signals: &mut Vec<String>, signal: &str) {
    let signal = signal.trim();
    if signal.is_empty() || signals.iter().any(|existing| existing == signal) {
        return;
    }
    signals.push(signal.to_string());
    signals.sort_unstable();
    signals.truncate(MAX_STREAM_DEGRADATION_SIGNALS);
}

impl Default for TranscriptStreamEvidence {
    fn default() -> Self {
        Self {
            sent_audio_ms: None,
            provider_final_audio_ms: None,
            provider_total_audio_ms: None,
            dropped_audio_ms: 0,
            completion_state: "unknown".to_string(),
            completion_barrier: None,
            degradation_signals: Vec::new(),
            uplink_backlog_peak_ms: None,
            final_arrival_peak_ms: None,
            uplink_send_blocked_ms: None,
            uplink_wire_audio_ms: None,
            uplink_wire_bytes: None,
            final_arrival_p50_ms: None,
            final_arrival_p90_ms: None,
            final_arrival_p99_ms: None,
            final_arrival_samples: None,
            uplink_backlog_p50_ms: None,
            uplink_stall_blocked_ms: None,
            uplink_stall_starved_ms: None,
            uplink_stall_peak_ms: None,
            uplink_stall_iterations: None,
        }
    }
}

#[derive(Clone)]
struct LiveTranscriptSegment {
    id: String,
    start_ms: i64,
    end_ms: i64,
    text: Arc<str>,
    language: Option<Arc<str>>,
    confidence: Option<f64>,
    lexical_evidence: Vec<TranscriptLexicalEvidenceJson>,
    turn_epoch: VendorEpoch,
    provider_turn: Option<ScopedProviderTurn>,
    speaker_id: Option<String>,
    turn_key: Option<Arc<str>>,
    presentation: Option<crate::db::transcript_document::TranscriptPresentationJson>,
    turn_assignment_reason: TurnAssignmentReason,
    speaker_updated_at: Option<i64>,
    speaker_update_reason: Option<String>,
    /// Checked attribution revision used by the sealed boundary coordinator.
    speaker_revision: u64,
    source_attribution_locked: bool,
    /// A provider corrected this row after its original embedding was queued.
    provider_revision_applied: bool,
    created_at: i64,
}

/// Shortest final worth embedding acoustically — 1.2 s, matching the embedder's
/// `MIN_EMBED_SAMPLES` (sub-second turns carry too little speaker signal).
const MIN_EMBED_TURN_MS: i64 = 1_200;

/// What acoustic work (if any) a newly committed final should trigger.
///
/// LUM-0163: this was previously an inline `if local_first && !audio_clock … {}
/// else if duration >= MIN_EMBED_TURN_MS {}` chain. Putting the audio-clock
/// guard on the *first* arm of an if/else-if chain does not suppress the final's
/// wake-up — it falls through into the vendor arm — so every final ≥ 1.2 s was
/// still enqueuing an off-grid context while the clock was running, which is the
/// exact opposite of what that guard was added (in `21347f4`) to do. The rule is
/// extracted here so it is stated once and can be asserted directly; the old
/// regression test used a 40 ms final, which never reached the vendor arm and so
/// could not observe the fall-through.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum FinalAcousticWakeup {
    /// Nothing: the audio-clock scheduler owns context scheduling for this
    /// session, or the turn is too short for the vendor path to embed.
    None,
    /// Local-first *without* the audio-clock scheduler attached (headless and
    /// legacy callers): the final itself is the only wake-up available.
    LocalContextAtFinalEnd,
    /// Vendor mode: hand this specific turn to the embedder for late binding.
    VendorTurnJob,
}

/// Decide the wake-up for one committed final. Pure so the exclusivity rule is
/// testable without an embedding worker, an audio tap, or a live recording.
fn final_acoustic_wakeup(
    local_first: bool,
    audio_clock_contexts_active: bool,
    duration_ms: i64,
) -> FinalAcousticWakeup {
    if local_first {
        // The audio clock exclusively owns local contexts once attached. A
        // vendor final must not add an off-grid, overlapping context on top of
        // the cadence grid, and must not phase-shift the grid either.
        if audio_clock_contexts_active {
            FinalAcousticWakeup::None
        } else {
            FinalAcousticWakeup::LocalContextAtFinalEnd
        }
    } else if duration_ms >= MIN_EMBED_TURN_MS {
        FinalAcousticWakeup::VendorTurnJob
    } else {
        FinalAcousticWakeup::None
    }
}

/// Recommended cadence and span between local-first acoustic contexts. The
/// worker derives each context's trailing span from this session-frozen value,
/// so the 4 s default does not blur either side of an 8 s speaker handoff. The
/// captured 20-reader audio-clock gate resolves 20/20 at 4 s; 2 s resolved
/// 18/20 while increasing work, so 4 s remains the measured high-card default.
/// It is the signed dashboard default, not a hidden tuning value; the compiled
/// value protects offline/older clients.
pub const DEFAULT_LOCAL_CONTEXT_ADVANCE_MS: i64 = 4_000;

/// Operator-configurable quality range. Below two seconds the on-device
/// segmenter repeatedly processes almost identical audio; above eight seconds a
/// brief speaker can be absent from both neighbouring contexts. These are
/// product-quality guardrails, not an arbitrary UI restriction.
pub const MIN_LOCAL_CONTEXT_ADVANCE_MS: i64 = 2_000;
pub const MAX_LOCAL_CONTEXT_ADVANCE_MS: i64 = 8_000;

/// Maximum silence between an unassigned stop-time fragment and a resolved
/// neighbour before it is safe to inherit that neighbour's speaker. This is
/// deliberately narrower than a normal conversational pause: it only heals
/// vendor tail tokens that land after the acoustic worker has drained.
const FINALIZE_ADJACENCY_GAP_MS: i64 = 750;

/// Only heal a genuinely tiny stop-tail/start-head run. Without this duration
/// cap, contiguous word finals could chain an old speaker across an entire new
/// turn simply because every adjacent token has zero gap.
///
/// 2.0 s (widened from 1.2 s, LUM-0244): measured on the 2026-08-27 live AMI
/// vendor captures, every run in the 1.2–2.0 s band with the same resolved
/// speaker on both sides healed *correctly* against word-level truth (4/4
/// runs, 10 rows, Speechmatics; ElevenLabs added none), and nothing beyond
/// 2.0 s was healable at all. The two refusal guards below — the acoustic
/// timeline naming a different voice, or the vendor withholding the exact
/// claim — are unchanged, so this only ever names more of the rows the
/// evidence already agreed on.
const FINALIZE_MAX_UNATTRIBUTED_RUN_MS: i64 = 2_000;

/// Longest unattributed run that is too short to be anyone's turn — a word
/// sliver, not an utterance (LUM-0245).
///
/// The gap allowance below is duration-scaled because the risk is, and the old
/// uniform rule was wrong in both directions. Measured over six field
/// recordings, asking how often a row sandwiched between the SAME resolved
/// speaker really is that speaker:
///
/// | row length | neighbours <= 750 ms | 0.75-2 s | 2-5 s |
/// | --- | ---: | ---: | ---: |
/// | < 150 ms | 98.7% | **95.7%** | 90.9% |
/// | 250 ms - 1 s | 97.7% | **81.0%** | 74.4% |
///
/// The 250 ms - 1 s band is where somebody else's "Yeah" lives — exactly the
/// case LUM-0193 recorded, where a widened rule dissolved a quiet participant
/// into whoever they interrupted. Below 150 ms nothing is a turn at all: it is
/// a piece of a word, and a word does not change speaker halfway through.
const MAX_WORD_SLIVER_RUN_MS: i64 = 150;

/// How much of a transcript row the winning acoustic cluster must actually
/// cover before a commit-time `local_first_window` claim may put a name on it,
/// as numerator/denominator so the check stays integer math on the commit path.
///
/// Half the row, which is the bar stop-time repair
/// ([`LiveTranscriptBuffer::unambiguous_local_speaker_at`]) has always applied.
/// The live path had no bar at all until LUM-0267.
const MIN_LOCAL_WINDOW_COVERAGE_NUM: i64 = 1;
const MIN_LOCAL_WINDOW_COVERAGE_DEN: i64 = 2;

/// The same bar for the rolling sweep
/// ([`LiveTranscriptBuffer::attribute_segments_to_local_speakers_in_range`]),
/// set lower — a third of the row rather than half.
///
/// Lower on purpose, and this is the one place the two arms of
/// `local_first_window` should differ. The commit path decides while the
/// embedder is still behind the words, so a row's uncovered remainder is very
/// likely audio nobody has looked at yet, and half is the least it can ask
/// for. The sweep runs *because* a window covering this region finished
/// embedding, so an uncovered remainder there is much more often real silence —
/// a pause inside a sentence, which no speaker should be penalised for. A row
/// with two long pauses in it cannot reach half however clearly one person owns
/// it (`a_better_supported_challenger_still_takes_a_row_that_is_mostly_pause`).
///
/// A third is still a bar, and it is the one that matters: the measurement
/// found this sweep naming a 6 500 ms row from a single 1 569 ms span — 24% of
/// itself — which is not a pause-shaped row, it is a row nobody had listened
/// to. Between a quarter and a third is exactly where those two cases separate.
const MIN_SWEEP_COVERAGE_NUM: i64 = 1;
const MIN_SWEEP_COVERAGE_DEN: i64 = 3;

/// How much better the end-of-meeting nearest centroid must be than the cluster
/// a span currently sits on before
/// [`LiveTranscriptBuffer::reconcile_local_timeline_against_final_centroids`]
/// will move it.
///
/// Cosines between a voice embedding and two different people's centroids
/// routinely sit within a few hundredths of each other; a margin below that is
/// noise, and moving a span on noise trades one arbitrary answer for another
/// while rewriting a name somebody has already read. 0.10 is a clear
/// preference, not a photo finish, and it sits well inside the 0.30 gap between
/// this codebase's distinctness bar and its ordinary match bar.
const MIN_RECLUSTER_COSINE_MARGIN: f32 = 0.10;

/// How much of a row a set of already-clipped spans covers, counting audio
/// once however many spans cover it.
///
/// The acoustic timeline can hold two spans of one cluster over the same
/// audio — the rolling window writes one and the bounded boundary planner
/// writes its own after re-analysing the region — and adding them up says a
/// 1 200 ms row was covered for 1 772 ms. Every coverage rule in this file
/// compares against the row's own length, so an inflated numerator does not
/// merely round oddly: it silently disables the rule on exactly the lane where
/// two writers are active.
///
/// Sorts in place; the caller owns the vector and does not reuse the order.
fn union_ms(spans: &mut [(i64, i64)]) -> i64 {
    spans.sort_unstable();
    let mut total = 0i64;
    let mut open: Option<(i64, i64)> = None;
    for &(start, end) in spans.iter() {
        match open {
            // Touching counts as joined: two spans meeting exactly at 8 000 ms
            // are one stretch of speech, not two with a zero-length gap.
            Some((open_start, open_end)) if start <= open_end => {
                open = Some((open_start, open_end.max(end)));
            }
            Some((open_start, open_end)) => {
                total = total.saturating_add(open_end.saturating_sub(open_start));
                open = Some((start, end));
            }
            None => open = Some((start, end)),
        }
    }
    if let Some((open_start, open_end)) = open {
        total = total.saturating_add(open_end.saturating_sub(open_start));
    }
    total
}

/// Gap allowance for a run under [`MAX_WORD_SLIVER_RUN_MS`]. Held to the same
/// bound as the run cap, and still 95.7% correct at that distance — better than
/// nothing, and close to what the shipped 750 ms rule achieves at 98.7%. The
/// acoustic refusal guard below is unchanged and still overrules this whenever
/// the timeline names a different voice.
const FINALIZE_SLIVER_ADJACENCY_GAP_MS: i64 = 2_000;

/// A provider label may help split short local acoustic fragments only after
/// it has independently overlapped one durable local speaker for a meaningful
/// amount of finalized speech. A single token/acknowledgement is not an anchor.
const MIN_PROVIDER_CORRELATION_ANCHOR_MS: i64 = 2_000;
const MIN_PROVIDER_CORRELATION_ANCHOR_FINALS: usize = 3;

/// Minimum unique attributed speech before an anonymous acoustic hypothesis
/// with several transcript observations becomes durable.
const MIN_CONFIRMED_LOCAL_SPEECH_MS: i64 = 5_000;
/// Wide provider finals can give a mixed-boundary hypothesis 5–7 s of text in
/// one or two rows. Three finals distinguish a short genuine public-fixture
/// speaker from sparse phantoms without treating word-level fragmentation
/// alone as sufficient evidence.
const MIN_CONFIRMED_LOCAL_FINALS: usize = 3;
/// A clean sustained turn can establish a participant without waiting for a
/// provider to split it. This preserves the 15-reader × 8 s acceptance gate.
const MIN_SUSTAINED_LOCAL_SPEECH_MS: i64 = 8_000;
/// Speech a speaker the live row attributor founded needs before it is numbered
/// (LUM-0299): the attributor's own founding amount, two seconds
/// ([`crate::speaker_engine::row_attribution::MIN_VOICED_SAMPLES_TO_FOUND`]).
/// That bar counts voiced audio in one row; this counts line time across all of
/// the speaker's lines, a looser measure of the same amount. The attributor's
/// bars have already decided the speaker exists, so the grid's budget above only
/// kept a person it had found under "Unknown speaker" for ten seconds more; but a
/// group corroborated from two sub-second fragments that merely agree has said
/// nothing yet, and numbering it — or saving it as a participant — would invent
/// one (LUM-0154).
const MIN_ATTRIBUTOR_SPEECH_MS: i64 = crate::speaker_engine::row_attribution::SPEAKER_FLOOR_MIN_MS;
/// Line time an anonymous speaker the attributor founded needs before it is numbered, in a
/// meeting whose lines cover `meeting_line_ms` (LUM-0318). The calculation is shared with the
/// small-group join at Stop (LUM-0324).
fn attributor_speech_floor_ms(meeting_line_ms: i64) -> i64 {
    crate::speaker_engine::row_attribution::speaker_floor_ms(meeting_line_ms)
}
/// How long an anonymous speaker the attributor founded may go without a line, while it holds
/// less than the floor as it stands, before the live views stop showing it (LUM-0329).
///
/// A speaker is numbered on the floor of the moment, which is 2 to 9 seconds in a meeting's
/// first minutes. Until Stop it then kept its number however long the meeting ran, so a long
/// meeting of four showed nine to seventeen speakers, most of them fragments of the four.
/// Two minutes was measured against one and five on long public meetings: one hides no more,
/// five leaves about half a speaker more on screen.
const ATTRIBUTOR_REST_MS: i64 = 120_000;
/// A local owner can still be rewritten by the next two rolling contexts.
/// Only older spans contribute to live numbering; stop-time drain removes the
/// delay after all queued correction evidence has completed.
const LOCAL_SPEAKER_SETTLE_CADENCES: i64 = 2;

/// Cap on the local speaker timeline (LUM-0073a1). One entry per embedded
/// single-speaker sub-turn; a 2-hour meeting at ~1 turn/1.5s is well under this,
/// and the oldest entries are pruned first (attribution only queries recent
/// finals, which sit at the tail).
const LOCAL_TIMELINE_CAP: usize = 8_192;
/// Turn membership is retained only for the live attribution horizon. This
/// matches the local acoustic timeline cap and prevents a long-running meeting
/// from turning reconnect/provider bookkeeping into unbounded state.
const LIVE_TURN_LEDGER_CAP: usize = LOCAL_TIMELINE_CAP;

/// One locally-derived single-speaker segment: an absolute meeting time span and
/// the LOCAL acoustic cluster that owns it (LUM-0073a1). Built by the embedding
/// worker from pyannote-seg sub-turns so text finals can be attributed to the
/// local speaker timeline (Track A) instead of the vendor's diarization label.
///
/// `cluster_id` is always a real cluster id (a UUID from
/// [`crate::speaker_engine`]). A span the embedder and segmenter agree carries
/// speech, but that named nobody, is never stored here — see
/// [`UnresolvedLocalSpan`].
#[derive(Clone)]
struct LocalSpeakerSegment {
    start_ms: i64,
    end_ms: i64,
    cluster_id: String,
}

/// The embedding that decided one local timeline span, kept for the length of
/// the session so the span can be judged again at the end (LUM-0267).
///
/// A span is assigned to whichever cluster centroid it was nearest **at the
/// moment it was embedded**, and early in a session those centroids are barely
/// estimated: the first is one observation, the second is one observation
/// against one, and a stretch of a new voice can land on an established
/// neighbour's centroid and stay there for the rest of the meeting. Nothing
/// downstream can recover from that — every attribution rule reads the
/// timeline, and the timeline is what is wrong. It was the last thing left in
/// the live measurement: rows whose wrong cluster covered 85–100% of them.
///
/// Kept in its own store rather than on [`LocalSpeakerSegment`] deliberately.
/// That type is cloned on the boundary planner's hot path and its owned bytes
/// are asserted there
/// (`max_boundary_planner_truthfully_bounds_span_visits_owned_bytes_and_read_lock_allocations`);
/// hanging a kilobyte of `f32` off it would put ~8 MB into a budget that exists
/// to stay small, to serve a pass that runs once, at the end, and never reads a
/// single one of those bytes on that path.
#[derive(Debug, Clone)]
struct RetainedSpanEmbedding {
    start_ms: i64,
    end_ms: i64,
    embedding: Arc<[f32]>,
}

/// A span the embedder and segmenter agree carries speech, but that neither
/// matched an existing voice nor could originate a new one — recorded by
/// [`LiveTranscriptBuffer::record_unresolved_local_speaker_segment`] so the
/// fact that someone spoke here is not silently lost the way it was before
/// this type existed (`record_local_speaker_segment` no-ops on an empty
/// `cluster_id`, so a reader query landing on unresolved speech used to be
/// indistinguishable from one landing on silence).
///
/// Deliberately its own store — [`LiveTranscriptBuffer::unresolved_local_spans`]
/// — and never an entry in [`LiveTranscriptBuffer::local_timeline`]. An
/// earlier version used a sentinel `cluster_id` in `local_timeline` instead,
/// and every present and future reader that scans that timeline for an owner
/// had to remember to skip it: two independent reviews each found a different
/// read site that did not (LUM-0206 review, 2026-08-12) — `local_timeline`'s
/// own writer (this buffer) had already claimed both known readers were safe
/// when a third, unfiltered one was quietly writing the sentinel into a
/// transcript row's `speaker_id`. Keeping unresolved evidence out of
/// `local_timeline` entirely makes that omission structurally impossible
/// instead of a filter every reader must remember: nothing that selects an
/// owner from `local_timeline` can ever see one, because none are ever
/// written there. Nothing yet surfaces this evidence to the display layer
/// (LUM-0206 U4, owner-gated).
#[derive(Clone, Copy)]
struct UnresolvedLocalSpan {
    start_ms: i64,
    end_ms: i64,
}

struct RevisionedWriteGuard<'a, T> {
    value: RwLockWriteGuard<'a, T>,
    revision: &'a AtomicU64,
    next_revision: u64,
    publish_revision: bool,
}

impl<T> std::ops::Deref for RevisionedWriteGuard<'_, T> {
    type Target = T;

    fn deref(&self) -> &Self::Target {
        &self.value
    }
}

impl<T> std::ops::DerefMut for RevisionedWriteGuard<'_, T> {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.value
    }
}

impl<T> Drop for RevisionedWriteGuard<'_, T> {
    fn drop(&mut self) {
        if self.publish_revision {
            self.revision.store(self.next_revision, Ordering::Release);
        }
    }
}

impl<T> RevisionedWriteGuard<'_, T> {
    fn mark_mutated(&mut self) {
        self.publish_revision = true;
    }
}

pub(crate) struct SpeakerStateTransition<'a> {
    epoch: &'a AtomicU64,
    next_even: u64,
}

impl Drop for SpeakerStateTransition<'_> {
    fn drop(&mut self) {
        self.epoch.store(self.next_even, Ordering::Release);
    }
}

/// One provider socket's timestamp namespace. Provider times restart at zero
/// after reconnect; `audio_origin_ms` anchors them to the meeting drain clock.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VendorEpoch {
    pub vendor: String,
    pub sequence: u64,
    pub audio_origin_ms: i64,
}

/// Confidence attached to a provider-supplied speaker-change position.
///
/// This is deliberately identity-free: Soniox may tell the local acoustic
/// engine where a change probably happened, but never who either voice is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BoundaryStability {
    Provisional,
    Final,
}

pub(crate) trait BoundaryCancellation: Send + Sync {
    fn cancelled(&self) -> bool;
}

impl BoundaryCancellation for AtomicBool {
    fn cancelled(&self) -> bool {
        self.load(Ordering::Acquire)
    }
}

#[derive(Clone)]
pub(crate) struct BoundaryPlanCancellation {
    owner: std::sync::Weak<LiveTranscriptBuffer>,
    generation: Arc<AtomicU64>,
    expected_generation: u64,
}

impl BoundaryPlanCancellation {
    pub(crate) fn upgrade_current(&self) -> Option<Arc<LiveTranscriptBuffer>> {
        if self.cancelled() {
            return None;
        }
        let owner = self.owner.upgrade()?;
        (!self.cancelled()).then_some(owner)
    }
}

impl BoundaryCancellation for BoundaryPlanCancellation {
    fn cancelled(&self) -> bool {
        self.owner.strong_count() == 0
            || self.generation.load(Ordering::Acquire) != self.expected_generation
    }
}

const SONIOX_BOUNDARY_RECORD_CAP: usize = 8;
const SONIOX_BOUNDARY_TTL_MS: i64 = 12_000;
const SONIOX_BOUNDARY_MAX_LEAD_MS: i64 = 250;
const SONIOX_BOUNDARY_CONFIRM_TOLERANCE_MS: i64 = 100;
const SONIOX_BOUNDARY_CONFIRM_HORIZON_MS: i64 = 2_000;
pub(crate) const MAX_SONIOX_BOUNDARY_ROW_DELTAS: usize = 64;
const MAX_SONIOX_BOUNDARY_PLANNER_BYTES: usize = 8 * 1024 * 1024;
const MAX_SONIOX_BOUNDARY_PLANNER_VISITS: usize = 800_000;
const MAX_SONIOX_BOUNDARY_COUNTER: u64 = 2_000_000;

#[cfg(test)]
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub(crate) struct SonioxBoundaryPipelineSnapshot {
    pub(crate) candidate_recorded: u64,
    pub(crate) candidate_confirmed: u64,
    pub(crate) candidate_expired: u64,
    pub(crate) admission_rejected_rate: u64,
    pub(crate) admitted: u64,
    pub(crate) admitted_deferred: u64,
    pub(crate) deferred_expired: u64,
    pub(crate) queue_offered: u64,
    pub(crate) queue_accepted: u64,
    pub(crate) queue_dropped: u64,
    pub(crate) jobs_consumed_current: u64,
    pub(crate) jobs_consumed_stale: u64,
    pub(crate) inference_entered: u64,
    pub(crate) inference_with_embeddings: u64,
    pub(crate) inference_empty: u64,
    pub(crate) inference_error: u64,
    pub(crate) plans_offered: u64,
    pub(crate) plans_accepted: u64,
    pub(crate) plans_rejected: u64,
    pub(crate) plans_completed: u64,
    pub(crate) plans_failed: u64,
    pub(crate) commits_attempted: u64,
    pub(crate) commits_succeeded: u64,
    pub(crate) commit_stale_retries: u64,
    pub(crate) commits_rejected: u64,
    pub(crate) committed_row_swaps: u64,
}

#[cfg(test)]
impl SonioxBoundaryPipelineSnapshot {
    fn checked_sum(values: &[u64]) -> Option<u64> {
        values
            .iter()
            .try_fold(0_u64, |sum, value| sum.checked_add(*value))
    }

    pub(crate) fn valid(&self) -> bool {
        let values = [
            self.candidate_recorded,
            self.candidate_confirmed,
            self.candidate_expired,
            self.admission_rejected_rate,
            self.admitted,
            self.admitted_deferred,
            self.deferred_expired,
            self.queue_offered,
            self.queue_accepted,
            self.queue_dropped,
            self.jobs_consumed_current,
            self.jobs_consumed_stale,
            self.inference_entered,
            self.inference_with_embeddings,
            self.inference_empty,
            self.inference_error,
            self.plans_offered,
            self.plans_accepted,
            self.plans_rejected,
            self.plans_completed,
            self.plans_failed,
            self.commits_attempted,
            self.commits_succeeded,
            self.commit_stale_retries,
            self.commits_rejected,
            self.committed_row_swaps,
        ];
        if values
            .iter()
            .any(|value| *value > MAX_SONIOX_BOUNDARY_COUNTER)
        {
            return false;
        }
        let Some(candidate_closed) =
            Self::checked_sum(&[self.candidate_confirmed, self.candidate_expired])
        else {
            return false;
        };
        let Some(queue_classified) = Self::checked_sum(&[self.queue_accepted, self.queue_dropped])
        else {
            return false;
        };
        let Some(jobs_consumed) =
            Self::checked_sum(&[self.jobs_consumed_current, self.jobs_consumed_stale])
        else {
            return false;
        };
        let Some(inference_classified) = Self::checked_sum(&[
            self.inference_with_embeddings,
            self.inference_empty,
            self.inference_error,
        ]) else {
            return false;
        };
        let Some(plan_offer_sources) =
            Self::checked_sum(&[self.inference_with_embeddings, self.commit_stale_retries])
        else {
            return false;
        };
        let Some(plans_classified) = Self::checked_sum(&[self.plans_accepted, self.plans_rejected])
        else {
            return false;
        };
        let Some(plan_results) = Self::checked_sum(&[self.plans_completed, self.plans_failed])
        else {
            return false;
        };
        let Some(commits_classified) = Self::checked_sum(&[
            self.commits_succeeded,
            self.commit_stale_retries,
            self.commits_rejected,
        ]) else {
            return false;
        };
        let Some(max_row_swaps) = self
            .commits_succeeded
            .checked_mul(MAX_SONIOX_BOUNDARY_ROW_DELTAS as u64)
        else {
            return false;
        };
        candidate_closed <= self.candidate_recorded
            && self.admitted_deferred <= self.admitted
            && self.deferred_expired <= self.admitted_deferred
            && self.queue_offered <= self.admitted
            && self.queue_offered == queue_classified
            && jobs_consumed <= self.queue_accepted
            && self.inference_entered <= self.jobs_consumed_current
            && inference_classified <= self.inference_entered
            && self.plans_offered <= plan_offer_sources
            && self.plans_offered == plans_classified
            && plan_results <= self.plans_accepted
            && self.commits_attempted <= self.plans_completed
            && self.commits_attempted == commits_classified
            && self.committed_row_swaps <= max_row_swaps
    }

    pub(crate) fn terminally_accounted(&self) -> bool {
        self.valid()
            && Self::checked_sum(&[self.candidate_confirmed, self.candidate_expired])
                == Some(self.candidate_recorded)
            && Self::checked_sum(&[self.queue_offered, self.deferred_expired])
                == Some(self.admitted)
            && Self::checked_sum(&[self.jobs_consumed_current, self.jobs_consumed_stale])
                == Some(self.queue_accepted)
            && self.inference_entered == self.jobs_consumed_current
            && Self::checked_sum(&[
                self.inference_with_embeddings,
                self.inference_empty,
                self.inference_error,
            ]) == Some(self.inference_entered)
            && Self::checked_sum(&[self.plans_completed, self.plans_failed])
                == Some(self.plans_accepted)
            && self.commits_attempted == self.plans_completed
    }

    pub(crate) fn from_json_value(value: &serde_json::Value) -> Option<Self> {
        let snapshot = serde_json::from_value::<Self>(value.clone()).ok()?;
        snapshot.valid().then_some(snapshot)
    }

    #[cfg(test)]
    pub(crate) fn checked_delta_from(self, before: Self) -> Option<Self> {
        Some(Self {
            candidate_recorded: self
                .candidate_recorded
                .checked_sub(before.candidate_recorded)?,
            candidate_confirmed: self
                .candidate_confirmed
                .checked_sub(before.candidate_confirmed)?,
            candidate_expired: self
                .candidate_expired
                .checked_sub(before.candidate_expired)?,
            admission_rejected_rate: self
                .admission_rejected_rate
                .checked_sub(before.admission_rejected_rate)?,
            admitted: self.admitted.checked_sub(before.admitted)?,
            admitted_deferred: self
                .admitted_deferred
                .checked_sub(before.admitted_deferred)?,
            deferred_expired: self.deferred_expired.checked_sub(before.deferred_expired)?,
            queue_offered: self.queue_offered.checked_sub(before.queue_offered)?,
            queue_accepted: self.queue_accepted.checked_sub(before.queue_accepted)?,
            queue_dropped: self.queue_dropped.checked_sub(before.queue_dropped)?,
            jobs_consumed_current: self
                .jobs_consumed_current
                .checked_sub(before.jobs_consumed_current)?,
            jobs_consumed_stale: self
                .jobs_consumed_stale
                .checked_sub(before.jobs_consumed_stale)?,
            inference_entered: self
                .inference_entered
                .checked_sub(before.inference_entered)?,
            inference_with_embeddings: self
                .inference_with_embeddings
                .checked_sub(before.inference_with_embeddings)?,
            inference_empty: self.inference_empty.checked_sub(before.inference_empty)?,
            inference_error: self.inference_error.checked_sub(before.inference_error)?,
            plans_offered: self.plans_offered.checked_sub(before.plans_offered)?,
            plans_accepted: self.plans_accepted.checked_sub(before.plans_accepted)?,
            plans_rejected: self.plans_rejected.checked_sub(before.plans_rejected)?,
            plans_completed: self.plans_completed.checked_sub(before.plans_completed)?,
            plans_failed: self.plans_failed.checked_sub(before.plans_failed)?,
            commits_attempted: self
                .commits_attempted
                .checked_sub(before.commits_attempted)?,
            commits_succeeded: self
                .commits_succeeded
                .checked_sub(before.commits_succeeded)?,
            commit_stale_retries: self
                .commit_stale_retries
                .checked_sub(before.commit_stale_retries)?,
            commits_rejected: self.commits_rejected.checked_sub(before.commits_rejected)?,
            committed_row_swaps: self
                .committed_row_swaps
                .checked_sub(before.committed_row_swaps)?,
        })
    }
}

#[derive(Clone, Copy)]
pub(crate) enum SonioxBoundaryPipelineCounter {
    CandidateRecorded,
    CandidateConfirmed,
    CandidateExpired,
    AdmissionRejectedRate,
    Admitted,
    AdmittedDeferred,
    DeferredExpired,
    QueueOffered,
    QueueAccepted,
    QueueDropped,
    JobsConsumedCurrent,
    JobsConsumedStale,
    InferenceEntered,
    InferenceWithEmbeddings,
    InferenceEmpty,
    InferenceError,
    PlansOffered,
    PlansAccepted,
    PlansRejected,
    PlansCompleted,
    PlansFailed,
    CommitsAttempted,
    CommitsSucceeded,
    CommitStaleRetries,
    CommitsRejected,
    CommittedRowSwaps,
}

#[derive(Default)]
struct SonioxBoundaryPipelineCounts {
    candidate_recorded: AtomicU64,
    candidate_confirmed: AtomicU64,
    candidate_expired: AtomicU64,
    admission_rejected_rate: AtomicU64,
    admitted: AtomicU64,
    admitted_deferred: AtomicU64,
    deferred_expired: AtomicU64,
    queue_offered: AtomicU64,
    queue_accepted: AtomicU64,
    queue_dropped: AtomicU64,
    jobs_consumed_current: AtomicU64,
    jobs_consumed_stale: AtomicU64,
    inference_entered: AtomicU64,
    inference_with_embeddings: AtomicU64,
    inference_empty: AtomicU64,
    inference_error: AtomicU64,
    plans_offered: AtomicU64,
    plans_accepted: AtomicU64,
    plans_rejected: AtomicU64,
    plans_completed: AtomicU64,
    plans_failed: AtomicU64,
    commits_attempted: AtomicU64,
    commits_succeeded: AtomicU64,
    commit_stale_retries: AtomicU64,
    commits_rejected: AtomicU64,
    committed_row_swaps: AtomicU64,
}

impl SonioxBoundaryPipelineCounts {
    fn increment(counter: &AtomicU64, amount: u64) {
        let _ = counter.fetch_update(Ordering::Relaxed, Ordering::Relaxed, |value| {
            Some(
                value
                    .saturating_add(amount)
                    .min(MAX_SONIOX_BOUNDARY_COUNTER),
            )
        });
    }

    fn record(&self, counter: SonioxBoundaryPipelineCounter, amount: u64) {
        let target = match counter {
            SonioxBoundaryPipelineCounter::CandidateRecorded => &self.candidate_recorded,
            SonioxBoundaryPipelineCounter::CandidateConfirmed => &self.candidate_confirmed,
            SonioxBoundaryPipelineCounter::CandidateExpired => &self.candidate_expired,
            SonioxBoundaryPipelineCounter::AdmissionRejectedRate => &self.admission_rejected_rate,
            SonioxBoundaryPipelineCounter::Admitted => &self.admitted,
            SonioxBoundaryPipelineCounter::AdmittedDeferred => &self.admitted_deferred,
            SonioxBoundaryPipelineCounter::DeferredExpired => &self.deferred_expired,
            SonioxBoundaryPipelineCounter::QueueOffered => &self.queue_offered,
            SonioxBoundaryPipelineCounter::QueueAccepted => &self.queue_accepted,
            SonioxBoundaryPipelineCounter::QueueDropped => &self.queue_dropped,
            SonioxBoundaryPipelineCounter::JobsConsumedCurrent => &self.jobs_consumed_current,
            SonioxBoundaryPipelineCounter::JobsConsumedStale => &self.jobs_consumed_stale,
            SonioxBoundaryPipelineCounter::InferenceEntered => &self.inference_entered,
            SonioxBoundaryPipelineCounter::InferenceWithEmbeddings => {
                &self.inference_with_embeddings
            }
            SonioxBoundaryPipelineCounter::InferenceEmpty => &self.inference_empty,
            SonioxBoundaryPipelineCounter::InferenceError => &self.inference_error,
            SonioxBoundaryPipelineCounter::PlansOffered => &self.plans_offered,
            SonioxBoundaryPipelineCounter::PlansAccepted => &self.plans_accepted,
            SonioxBoundaryPipelineCounter::PlansRejected => &self.plans_rejected,
            SonioxBoundaryPipelineCounter::PlansCompleted => &self.plans_completed,
            SonioxBoundaryPipelineCounter::PlansFailed => &self.plans_failed,
            SonioxBoundaryPipelineCounter::CommitsAttempted => &self.commits_attempted,
            SonioxBoundaryPipelineCounter::CommitsSucceeded => &self.commits_succeeded,
            SonioxBoundaryPipelineCounter::CommitStaleRetries => &self.commit_stale_retries,
            SonioxBoundaryPipelineCounter::CommitsRejected => &self.commits_rejected,
            SonioxBoundaryPipelineCounter::CommittedRowSwaps => &self.committed_row_swaps,
        };
        Self::increment(target, amount);
    }

    #[cfg(test)]
    fn snapshot(&self) -> SonioxBoundaryPipelineSnapshot {
        let load = |counter: &AtomicU64| counter.load(Ordering::Relaxed);
        SonioxBoundaryPipelineSnapshot {
            candidate_recorded: load(&self.candidate_recorded),
            candidate_confirmed: load(&self.candidate_confirmed),
            candidate_expired: load(&self.candidate_expired),
            admission_rejected_rate: load(&self.admission_rejected_rate),
            admitted: load(&self.admitted),
            admitted_deferred: load(&self.admitted_deferred),
            deferred_expired: load(&self.deferred_expired),
            queue_offered: load(&self.queue_offered),
            queue_accepted: load(&self.queue_accepted),
            queue_dropped: load(&self.queue_dropped),
            jobs_consumed_current: load(&self.jobs_consumed_current),
            jobs_consumed_stale: load(&self.jobs_consumed_stale),
            inference_entered: load(&self.inference_entered),
            inference_with_embeddings: load(&self.inference_with_embeddings),
            inference_empty: load(&self.inference_empty),
            inference_error: load(&self.inference_error),
            plans_offered: load(&self.plans_offered),
            plans_accepted: load(&self.plans_accepted),
            plans_rejected: load(&self.plans_rejected),
            plans_completed: load(&self.plans_completed),
            plans_failed: load(&self.plans_failed),
            commits_attempted: load(&self.commits_attempted),
            commits_succeeded: load(&self.commits_succeeded),
            commit_stale_retries: load(&self.commit_stale_retries),
            commits_rejected: load(&self.commits_rejected),
            committed_row_swaps: load(&self.committed_row_swaps),
        }
    }
}

#[derive(Clone, Copy)]
struct BoundaryPlannerReservation {
    input_bytes: usize,
    engine_bytes: usize,
    snapshot_bytes: usize,
    assembly_bytes: usize,
    total_bytes: usize,
}

impl BoundaryPlannerReservation {
    fn max_for(
        input_count: usize,
        request_and_retry_bytes: usize,
    ) -> Result<Self, SonioxBoundaryCommitError> {
        if !(1..=2).contains(&input_count) {
            return Err(SonioxBoundaryCommitError::Invalid);
        }
        let checked_product = |left: usize, right: usize| {
            left.checked_mul(right)
                .ok_or(SonioxBoundaryCommitError::Capacity)
        };
        let checked_sum = |parts: &[usize]| {
            parts.iter().try_fold(0usize, |sum, part| {
                sum.checked_add(*part)
                    .ok_or(SonioxBoundaryCommitError::Capacity)
            })
        };

        let input_bytes = request_and_retry_bytes;

        // Engine projection plus its current simulation clone, pending-voice
        // projection/simulation/plan owners, and both fixed operation/result
        // envelopes. The operation allowance covers six bounded 64-byte keys,
        // one 256-float embedding, and container/UUID transients per input.
        let engine_projection_bytes = checked_sum(&[
            std::mem::size_of::<crate::speaker_engine::BoundaryEngineProjection>(),
            checked_product(
                MAX_SESSION_CLUSTERS,
                std::mem::size_of::<BoundaryAcousticCandidate>(),
            )?,
            checked_product(
                MAX_PENDING_VOICES,
                std::mem::size_of::<FixedBoundaryEmbedding>(),
            )?,
            checked_product(2, std::mem::size_of::<BoundaryEmbeddingInput>())?,
            checked_product(
                2,
                std::mem::size_of::<(FixedBoundaryKey, FixedBoundaryEmbedding, u32)>(),
            )?,
            checked_product(2, std::mem::size_of::<crate::speaker_engine::Cluster>())?,
        ])?;
        let engine_plan_bytes = checked_sum(&[
            checked_product(MAX_PENDING_VOICES, std::mem::size_of::<Vec<f32>>())?,
            checked_product(MAX_PENDING_VOICES, 256 * std::mem::size_of::<f32>())?,
            checked_product(
                2,
                6 * MAX_ENGINE_KEY_BYTES + 256 * std::mem::size_of::<f32>(),
            )?,
            checked_product(2, std::mem::size_of::<Option<FixedBoundaryKey>>())?,
            std::mem::size_of::<BoundaryEnginePlan>(),
        ])?;
        let engine_bytes = checked_sum(&[
            engine_projection_bytes,
            engine_plan_bytes,
            crate::speaker_engine::MAX_BOUNDARY_LIBRARY_SCRATCH_BYTES,
        ])?;

        let snapshot_bytes = checked_sum(&[
            checked_product(
                MAX_SONIOX_BOUNDARY_ROW_DELTAS,
                std::mem::size_of::<BoundaryRowProjection>(),
            )?,
            checked_product(
                LOCAL_TIMELINE_CAP,
                std::mem::size_of::<BoundarySpanProjection>(),
            )?,
        ])?;

        // Assembly owns the fixed deltas and both the span projection and the
        // replacement timeline concurrently. The final allowance covers exact
        // bounded strings plus Vec/VecDeque block slack and test/helper channel
        // transients that the allocator oracle observes on the planner thread.
        let row_string_bytes = checked_product(
            MAX_SONIOX_BOUNDARY_ROW_DELTAS,
            3 * MAX_ENGINE_KEY_BYTES + LOCAL_FIRST_RELABEL.len().max(LOCAL_FIRST_WINDOW.len()),
        )?;
        let assembly_bytes = checked_sum(&[
            std::mem::size_of::<[Option<BoundaryRowDelta>; MAX_SONIOX_BOUNDARY_ROW_DELTAS]>(),
            row_string_bytes,
            checked_product(
                LOCAL_TIMELINE_CAP,
                std::mem::size_of::<LocalSpeakerSegment>(),
            )?,
            checked_product(LOCAL_TIMELINE_CAP, MAX_ENGINE_KEY_BYTES)?,
            std::mem::size_of::<SonioxBoundaryApplyPlan>(),
        ])?;
        let total_bytes =
            checked_sum(&[input_bytes, engine_bytes, snapshot_bytes, assembly_bytes])?;
        Ok(Self {
            input_bytes,
            engine_bytes,
            snapshot_bytes,
            assembly_bytes,
            total_bytes,
        })
    }
}

#[derive(Clone, Copy)]
pub(crate) struct PlannerBudget {
    reservation: BoundaryPlannerReservation,
    claimed_bytes: usize,
}

impl PlannerBudget {
    pub(crate) fn for_inputs(
        input_count: usize,
        limit: usize,
        request_and_retry_bytes: usize,
    ) -> Result<Self, SonioxBoundaryCommitError> {
        let reservation =
            BoundaryPlannerReservation::max_for(input_count, request_and_retry_bytes)?;
        if reservation.total_bytes > limit {
            return Err(SonioxBoundaryCommitError::Capacity);
        }
        Ok(Self {
            reservation,
            claimed_bytes: 0,
        })
    }

    fn claim(&mut self, bytes: usize) -> Result<(), SonioxBoundaryCommitError> {
        self.claimed_bytes = self
            .claimed_bytes
            .checked_add(bytes)
            .filter(|claimed| *claimed <= self.reservation.total_bytes)
            .ok_or(SonioxBoundaryCommitError::Capacity)?;
        Ok(())
    }

    pub(crate) fn claim_inputs(&mut self) -> Result<(), SonioxBoundaryCommitError> {
        self.claim(self.reservation.input_bytes)
    }

    fn claim_engine(&mut self) -> Result<(), SonioxBoundaryCommitError> {
        self.claim(self.reservation.engine_bytes)
    }

    fn claim_snapshots(&mut self) -> Result<(), SonioxBoundaryCommitError> {
        self.claim(self.reservation.snapshot_bytes)
    }

    fn claim_assembly(&mut self) -> Result<(), SonioxBoundaryCommitError> {
        self.claim(self.reservation.assembly_bytes)
    }

    fn reserved_bytes(&self) -> usize {
        self.reservation.total_bytes
    }
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct SonioxBoundaryInference {
    pub(crate) start_ms: i64,
    pub(crate) end_ms: i64,
    pub(crate) embedding: FixedBoundaryEmbedding,
    pub(crate) padded: bool,
}

#[derive(Debug)]
struct BoundaryRowProjection {
    index: usize,
    id: FixedBoundaryKey,
    start_ms: i64,
    end_ms: i64,
    speaker_id: Option<FixedBoundaryKey>,
    speaker_revision: u64,
}

#[derive(Debug, Clone, Copy)]
struct BoundarySpanProjection {
    start_ms: i64,
    end_ms: i64,
    cluster_id: FixedBoundaryKey,
}

/// Which side of one row's relabel decision a single acoustic span speaks for.
///
/// Only two clusters can ever matter to that decision — the challenger asking
/// for the row, and the name already on it — so a span is one of three things
/// and never needs a per-cluster map.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RelabelSpanRole {
    /// This span belongs to the cluster asking to take the row.
    Challenger,
    /// This span belongs to the speaker whose name the row already shows.
    Incumbent,
    /// Somebody else. Still counted, because a third cluster covering the row
    /// end to end is what makes a single-window repair ambiguous.
    Other,
}

/// What one cluster's runs add up to inside one row. See [`RowRelabelEvidence`].
#[derive(Debug, Clone, Copy)]
struct RelabelSideEvidence {
    /// Runs of this cluster that overlap the row at all, sweeping ones
    /// included — this is the count the two-observation hysteresis reads.
    windows: usize,
    /// Union of this cluster's runs clipped to the row, by high-water mark.
    /// Exact while `in_start_order` holds, a floor otherwise.
    union_ms: i64,
    /// High-water mark for `union_ms`.
    reach_ms: i64,
    /// Sum of this cluster's clipped runs with no de-duplication: a ceiling on
    /// the union, used for the incumbent when start order cannot be relied on.
    clipped_sum_ms: i64,
    /// Start of the previous run seen for this side, for the order check.
    last_start_ms: i64,
    /// Whether this side's runs arrived in non-decreasing start order.
    in_start_order: bool,
    /// Some run of this cluster covers the row end to end.
    full_cover: bool,
    /// Some run of this cluster overlaps the row without sweeping past both of
    /// its ends — an observation *about this row* rather than its neighbourhood.
    observed_inside: bool,
}

impl RelabelSideEvidence {
    const fn new() -> Self {
        Self {
            windows: 0,
            union_ms: 0,
            reach_ms: i64::MIN,
            clipped_sum_ms: 0,
            last_start_ms: i64::MIN,
            in_start_order: true,
            full_cover: false,
            observed_inside: false,
        }
    }
}

/// **The one rule that decides whether a row's visible speaker may be replaced.**
///
/// Two live writers relabel rows, and until LUM-0223 they carried two separate
/// implementations of this rule:
///
/// 1. [`LiveTranscriptBuffer::attribute_segments_to_local_speakers_in_range`],
///    the rolling local window, which carried every guard added for the owner's
///    reported row;
/// 2. the bounded boundary planner
///    ([`LiveTranscriptBuffer::plan_boundary_row_deltas`]), reached from the
///    embedding worker for every `WorkerInput::BoundaryPlan` — and *not*
///    reachable from the replay harness at all, so it carried none of them.
///
/// Both stamp the same [`LOCAL_FIRST_RELABEL`] reason, so the database cannot
/// tell them apart after the fact and neither can a replay. The owner reported
/// the same defect four times while three rounds of fixes landed on writer 1
/// only. This type exists so there is nothing left to diverge: each writer
/// accumulates the same evidence over its own view of the acoustic timeline and
/// asks [`Self::may_replace_visible_speaker`] the same question.
///
/// # Inside the planner's contract
///
/// Fixed size, `Copy`, no allocation, no sorting, no per-cluster map, and a
/// constant number of integer updates per span — the planner's contract
/// (`sealed_boundary_commit_is_zero_allocation_and_fixed_operation_bounded`,
/// `max_boundary_planner_truthfully_bounds_span_visits_owned_bytes_and_read_lock_allocations`)
/// forbids all three, and it is the reason the duplication existed in the first
/// place. Writer 1's `Vec` sort is gone with it.
///
/// # Union coverage without sorting, and which way it errs
///
/// Coverage is the union of a cluster's runs clipped to the row, never its
/// widest single run: two adjacent contexts each holding half of a long row are
/// one continuous observation, and reading only the wider half undercounts it.
/// A union is normally computed by sorting the intervals. A running high-water
/// mark computes it *exactly* when spans arrive in non-decreasing start order,
/// and otherwise **undercounts** — never overcounts, because each span
/// contributes only the part above the mark and those parts are disjoint.
///
/// Non-decreasing start order is NOT guaranteed, established by reading both
/// producers rather than assumed:
///
/// - `embedding_worker::flush_spans` sorts by start *within one job* before
///   calling [`LiveTranscriptBuffer::record_local_speaker_segment`], which says
///   nothing about the boundary between two jobs;
/// - the planner's own projection appends this job's inferred spans *after* a
///   snapshot of the whole existing timeline
///   (`assemble_soniox_boundary_plan`), and a boundary inference describes a cut
///   that has already happened — so the last entry is routinely the earliest.
///
/// So order is measured per side, and when it does not hold the two sides are
/// read differently:
///
/// - the challenger keeps the high-water union, which is then a **floor**;
/// - the incumbent switches to the sum of its clipped runs capped at the row
///   length, which is a **ceiling** (it double-counts any overlap between the
///   incumbent's own runs).
///
/// Both errors push the same way: the challenger looks no bigger than it is and
/// the incumbent no smaller, `challenger >= incumbent` fails, and the rewrite is
/// refused. **When this rule cannot be sure, it leaves the name the reader is
/// already looking at alone.** That is the direction that costs least: a missed
/// correction leaves a row as first attributed, while a wrong rewrite moves
/// somebody's words under another person's name while somebody is reading them,
/// which is the defect being fixed. It also cannot invent or rename a speaker —
/// this rule only ever refuses.
#[derive(Debug, Clone, Copy)]
struct RowRelabelEvidence {
    row_start_ms: i64,
    row_end_ms: i64,
    /// Whether the row already shows a name. A row with no speaker is a first
    /// attribution, not a correction, and this rule never blocks one.
    has_incumbent: bool,
    challenger: RelabelSideEvidence,
    incumbent: RelabelSideEvidence,
    /// Any cluster other than the challenger covers the row end to end.
    competing_full_cover: bool,
}

impl RowRelabelEvidence {
    fn for_row(row_start_ms: i64, row_end_ms: i64, has_incumbent: bool) -> Self {
        Self {
            row_start_ms,
            row_end_ms,
            has_incumbent,
            challenger: RelabelSideEvidence::new(),
            incumbent: RelabelSideEvidence::new(),
            competing_full_cover: false,
        }
    }

    /// Fold one acoustic run into the evidence. Called once per span by each
    /// writer, in whatever order that writer holds its timeline.
    fn observe(&mut self, span_start_ms: i64, span_end_ms: i64, role: RelabelSpanRole) {
        let full_cover = span_start_ms <= self.row_start_ms && span_end_ms >= self.row_end_ms;
        if role != RelabelSpanRole::Challenger && full_cover {
            self.competing_full_cover = true;
        }
        let start_ms = span_start_ms.max(self.row_start_ms);
        let end_ms = span_end_ms.min(self.row_end_ms);
        // A run reaching a full embeddable turn past BOTH ends of the row was
        // decided by speech this row does not contain (LUM-0193): evidence
        // about the neighbourhood, not about this row.
        let sweeps_across = self.row_start_ms.saturating_sub(span_start_ms) >= MIN_EMBED_TURN_MS
            && span_end_ms.saturating_sub(self.row_end_ms) >= MIN_EMBED_TURN_MS;
        let side = match role {
            RelabelSpanRole::Challenger => &mut self.challenger,
            RelabelSpanRole::Incumbent => &mut self.incumbent,
            RelabelSpanRole::Other => return,
        };
        if end_ms <= start_ms {
            return;
        }
        side.windows = side.windows.saturating_add(1);
        side.clipped_sum_ms = side.clipped_sum_ms.saturating_add(end_ms - start_ms);
        side.union_ms = side
            .union_ms
            .saturating_add((end_ms - start_ms.max(side.reach_ms)).max(0));
        side.reach_ms = side.reach_ms.max(end_ms);
        side.in_start_order &= span_start_ms >= side.last_start_ms;
        side.last_start_ms = span_start_ms;
        side.full_cover |= full_cover;
        side.observed_inside |= !sweeps_across;
    }

    /// A floor on how much of the row the challenger holds.
    fn challenger_covered_ms(&self) -> i64 {
        self.challenger.union_ms
    }

    /// A ceiling on how much of the row the incumbent holds — exact when its
    /// runs arrived in start order, the capped sum otherwise.
    fn incumbent_covered_ms(&self) -> i64 {
        if self.incumbent.in_start_order {
            self.incumbent.union_ms
        } else {
            self.incumbent
                .clipped_sum_ms
                .min(self.row_end_ms.saturating_sub(self.row_start_ms))
        }
    }

    /// May the challenger take this row?
    ///
    /// Three refusals, in order, each of which only ever *declines* a rewrite:
    ///
    /// 1. **The visible name is still observed and the challenger is not.** The
    ///    name on the row is not stale if the engine heard that very speaker
    ///    inside this row's own span. Repeating a coarse run does not make it
    ///    specific, so hysteresis cannot answer this one: the merged run recurs
    ///    every context while a two-second interjection is heard once.
    /// 2. **The challenger holds less of the row than the incumbent.** Measured
    ///    against the incumbent, not against the row's length: a row that is
    ///    mostly pause would otherwise freeze a name resting on 900 ms of bleed
    ///    against a challenger with 1 800 ms of real speech. Not-less rather
    ///    than strictly-greater, because equal coverage is not evidence either
    ///    way and rule 3 is what decides there.
    /// 3. **One observation is not enough to change a name already rendered**,
    ///    unless it is the unambiguous single-context repair: the challenger
    ///    covers the row end to end, nobody else does, and the incumbent was
    ///    never heard inside the row. Without that escape a short final just
    ///    after a non-overlapping 4 s context handoff would keep the previous
    ///    speaker's name forever.
    fn may_replace_visible_speaker(&self) -> bool {
        if !self.has_incumbent {
            return true;
        }
        if self.incumbent.observed_inside && !self.challenger.observed_inside {
            return false;
        }
        if self.challenger_covered_ms() < self.incumbent_covered_ms() {
            return false;
        }
        let safe_single_context_repair = self.challenger.full_cover
            && !self.competing_full_cover
            && !self.incumbent.observed_inside;
        if self.challenger.windows < 2 && !safe_single_context_repair {
            return false;
        }
        true
    }
}

#[derive(Debug)]
struct BoundaryRowDelta {
    index: usize,
    id: String,
    start_ms: i64,
    end_ms: i64,
    expected_speaker_id: Option<String>,
    expected_speaker_revision: u64,
    replacement_speaker_id: Option<String>,
    replacement_updated_at: Option<i64>,
    replacement_reason: Option<String>,
}

pub(crate) struct SonioxBoundaryApplyPlan {
    job: crate::speaker_engine::embedding_worker::LocalBoundaryJob,
    attempt: u8,
    expected_segments_epoch: u64,
    expected_timeline_epoch: u64,
    expected_transition_epoch: u64,
    engine_plan: BoundaryEnginePlan,
    replacement_timeline: VecDeque<LocalSpeakerSegment>,
    row_deltas: [Option<BoundaryRowDelta>; MAX_SONIOX_BOUNDARY_ROW_DELTAS],
    row_delta_count: usize,
    notify_updated: bool,
    notify_heal: bool,
    pub(crate) planner_bytes: usize,
    pub(crate) primitive_visits: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SonioxBoundaryCommitError {
    Stale,
    Stopped,
    Invalid,
    TooManyRows,
    Capacity,
}

pub(crate) struct SonioxBoundaryCommitReceipt {
    pub(crate) notify_updated: bool,
    pub(crate) notify_heal: bool,
    pub(crate) operation_count: usize,
    pub(crate) row_swaps: usize,
    pub(crate) attempt: u8,
    #[cfg(test)]
    allocation_marks: [usize; 6],
    #[cfg(test)]
    engine_allocation_marks: [usize; 6],
}

struct BoundaryRowGarbage {
    _speaker_id: Option<String>,
    _speaker_update_reason: Option<String>,
}

struct SonioxBoundaryCommitGarbage {
    _engine: BoundaryEngineCommitOutput,
    _timeline: VecDeque<LocalSpeakerSegment>,
    _rows: [Option<BoundaryRowGarbage>; MAX_SONIOX_BOUNDARY_ROW_DELTAS],
}

#[cfg(test)]
struct AtomicCommitPause {
    /// The buffer whose commit should pause. The slot is process-wide, so without this another
    /// test's commit, running in the same test process, could take the pause and wait on its
    /// channels inside that test's measured window (LUM-0327).
    meeting_id: String,
    after_operation: usize,
    entered: std::sync::mpsc::Sender<()>,
    release: std::sync::mpsc::Receiver<()>,
}

#[cfg(test)]
static ATOMIC_COMMIT_PAUSE: Mutex<Option<AtomicCommitPause>> = Mutex::new(None);

#[cfg(test)]
fn pause_atomic_commit_for_test(meeting_id: &str, after_operation: usize) {
    let pause = {
        let mut slot = ATOMIC_COMMIT_PAUSE
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        if slot.as_ref().is_some_and(|pause| {
            pause.after_operation == after_operation && pause.meeting_id == meeting_id
        }) {
            slot.take()
        } else {
            None
        }
    };
    if let Some(pause) = pause {
        let _ = pause.entered.send(());
        let _ = pause.release.recv();
    }
}

#[cfg(not(test))]
fn pause_atomic_commit_for_test(_meeting_id: &str, _after_operation: usize) {}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SonioxBoundaryRecordState {
    Candidate { first_seen_at_ms: i64 },
    Admitted { dispatched: bool },
}

#[derive(Clone, Debug)]
struct SonioxBoundaryRecord {
    observation_sequence: u64,
    cut_ms: i64,
    stability: BoundaryStability,
    expires_at_ms: i64,
    state: SonioxBoundaryRecordState,
}

#[derive(Default)]
struct SonioxBoundaryState {
    active_epoch: Option<u64>,
    generation: u64,
    admission_open: bool,
    greatest_sequence: u64,
    greatest_cut_ms: i64,
    last_admitted_cut_ms: Option<i64>,
    records: VecDeque<SonioxBoundaryRecord>,
    accepted_total: u64,
    pending_high_water: usize,
    native_call_in_flight: bool,
}

#[cfg(test)]
pub(crate) struct SonioxBoundaryDebugSnapshot {
    pub current_records: usize,
    pub pending_high_water: usize,
    pub accepted_total: u64,
}

/// Provider diarization is boundary evidence, not participant identity. The
/// same raw label may be recycled after reconnect, so it is never stored
/// without its vendor epoch.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct ScopedProviderTurn {
    vendor: Arc<str>,
    epoch_sequence: u64,
    opaque_token: Arc<str>,
}

/// The five facts `LiveTranscriptBuffer::local_first_window_claim_withheld`
/// reads from a row, abstracted so the sweep-site snapshot
/// (`attribute_segments_to_local_speakers_in_range`, LUM-0232 review B-6)
/// can collect only these instead of cloning a full [`LiveTranscriptSegment`]
/// -- never `text` or `lexical_evidence` (up to
/// [`MAX_LEXICAL_EVIDENCE_UNITS_PER_SEGMENT`] units per row), which is where
/// the real cost of that clone was.
trait TokenHistoryRow {
    fn turn_key(&self) -> Option<&str>;
    fn turn_epoch_sequence(&self) -> u64;
    fn provider_turn(&self) -> Option<&ScopedProviderTurn>;
    fn turn_assignment_reason(&self) -> TurnAssignmentReason;
    fn speaker_id(&self) -> Option<&str>;
    fn start_ms(&self) -> i64;
    fn end_ms(&self) -> i64;
}

impl TokenHistoryRow for LiveTranscriptSegment {
    fn turn_key(&self) -> Option<&str> {
        self.turn_key.as_deref()
    }
    fn turn_epoch_sequence(&self) -> u64 {
        self.turn_epoch.sequence
    }
    fn provider_turn(&self) -> Option<&ScopedProviderTurn> {
        self.provider_turn.as_ref()
    }
    fn turn_assignment_reason(&self) -> TurnAssignmentReason {
        self.turn_assignment_reason
    }
    fn speaker_id(&self) -> Option<&str> {
        self.speaker_id.as_deref()
    }
    fn start_ms(&self) -> i64 {
        self.start_ms
    }
    fn end_ms(&self) -> i64 {
        self.end_ms
    }
}

/// The lean projection [`TokenHistoryRow`] documents -- what
/// `attribute_segments_to_local_speakers_in_range` snapshots instead of a
/// full [`LiveTranscriptSegment`] (review B-6).
#[derive(Clone)]
struct TokenHistoryFact {
    turn_key: Option<Arc<str>>,
    turn_epoch_sequence: u64,
    provider_turn: Option<ScopedProviderTurn>,
    turn_assignment_reason: TurnAssignmentReason,
    speaker_id: Option<String>,
    start_ms: i64,
    end_ms: i64,
}

impl TokenHistoryFact {
    fn from_segment(row: &LiveTranscriptSegment) -> Self {
        Self {
            turn_key: row.turn_key.clone(),
            turn_epoch_sequence: row.turn_epoch.sequence,
            provider_turn: row.provider_turn.clone(),
            turn_assignment_reason: row.turn_assignment_reason,
            speaker_id: row.speaker_id.clone(),
            start_ms: row.start_ms,
            end_ms: row.end_ms,
        }
    }
}

impl TokenHistoryRow for TokenHistoryFact {
    fn turn_key(&self) -> Option<&str> {
        self.turn_key.as_deref()
    }
    fn turn_epoch_sequence(&self) -> u64 {
        self.turn_epoch_sequence
    }
    fn provider_turn(&self) -> Option<&ScopedProviderTurn> {
        self.provider_turn.as_ref()
    }
    fn turn_assignment_reason(&self) -> TurnAssignmentReason {
        self.turn_assignment_reason
    }
    fn speaker_id(&self) -> Option<&str> {
        self.speaker_id.as_deref()
    }
    fn start_ms(&self) -> i64 {
        self.start_ms
    }
    fn end_ms(&self) -> i64 {
        self.end_ms
    }
}

/// Truthful acoustic evidence for the complete text interval being bound.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LocalRangeEvidence {
    None,
    Unique(String),
    Ambiguous,
    SweepContradiction,
}

impl LocalRangeEvidence {
    pub fn candidate_id(&self) -> Option<&str> {
        match self {
            Self::Unique(candidate) => Some(candidate),
            _ => None,
        }
    }

    pub fn candidate_result(&self) -> &'static str {
        match self {
            Self::Unique(_) => "supported",
            Self::Ambiguous => "ambiguous",
            Self::SweepContradiction => "rejected",
            Self::None => "unavailable",
        }
    }
}

/// Bounded provenance for immutable turn membership. The mutable display
/// owner keeps its separate `speaker_update_reason` history.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TurnAssignmentReason {
    Unresolved,
    ProviderBoundary,
    ProviderAcousticAgreement,
    LocalStrictCoverage,
    StableMembership,
}

impl TurnAssignmentReason {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Unresolved => "unresolved",
            Self::ProviderBoundary => "provider_boundary",
            Self::ProviderAcousticAgreement => "provider_acoustic_agreement",
            Self::LocalStrictCoverage => "local_strict_coverage",
            Self::StableMembership => "stable_turn_membership",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TurnBinding {
    pub turn_key: Option<String>,
    pub assignment_reason: TurnAssignmentReason,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TurnEvidence {
    pub epoch: VendorEpoch,
    pub provider_token: Option<String>,
    pub local_evidence: LocalRangeEvidence,
    /// This final resumes a word the previous final left unfinished.
    ///
    /// Always `false` today, from every adapter. Soniox briefly answered this
    /// truthfully (LUM-0227, `SonioxFlushReason` and `WordSeam` in
    /// `soniox.rs`), gated on *why* the previous segment boundary closed. A
    /// live session then proved the merge below unsound: it rewrites an
    /// already-committed row's text in place, which
    /// `assert_no_committed_row_was_rewritten`
    /// (`transcription/live_vendor_session.rs`) forbids regardless of how
    /// correct the rejoin itself is. The fix was to stop Soniox from ever
    /// creating the split it was repairing — `soniox.rs`'s duration-cap flush
    /// is now cut at the last provable word boundary inside the accumulation
    /// (`SegmentAccum::last_word_boundary_index`, LUM-0244, against the
    /// whitespace convention a live session measured) — so Soniox now always
    /// passes `false` here too, and the field is unreachable-as-true from
    /// that path (see
    /// `soniox::the_deferral_ceiling_never_lets_soniox_signal_a_word_continuation`).
    ///
    /// The field and the merge branch below are kept rather than deleted:
    /// every current caller already passes `false` unconditionally, including
    /// two inside `speaker_engine/`, which this change does not touch. Delete
    /// both together only when removing every such call site is in scope.
    ///
    /// See [`Self::push_final_segment_with_turn_evidence`] below for what a
    /// `true` value does: the incoming final is merged onto the previous row
    /// with no separator instead of becoming a new row.
    pub continues_previous_word: bool,
}

/// Why a membership is being allocated: whether it becomes the epoch's active
/// turn, and whether the thing allocating it is a committed final rather than a
/// partial. Two booleans in a row read badly at the call site and pushed
/// `allocate` past clippy's argument limit; naming them removes both problems.
struct AllocationIntent {
    activate: bool,
    from_final: bool,
}

/// What the caller knows about the speech being reserved, beyond its span.
///
/// Same reason as [`AllocationIntent`]: two bare booleans in a row read badly at
/// the call site and push `reserve` past clippy's argument limit.
struct ReservationContext {
    /// May this reservation fall back to an unresolved key rather than refusing?
    /// True for committed finals, false for partial hypotheses.
    allow_unresolved: bool,
    /// Where the incoming local owner's still-open speech run began, when it
    /// opened at least one embedding window before this span. Compared against
    /// the active membership's own start, because a run that begins *inside*
    /// the membership is a merged run, not evidence the owner held the floor.
    /// See [`LiveTranscriptBuffer::local_owner_run_open_at`].
    owner_run_open_since_ms: Option<i64>,
    /// See [`LiveTranscriptBuffer::another_voice_heard_before`].
    another_voice_heard_before: bool,
    /// The one voice the acoustic timeline heard inside this span when it could
    /// not name the span outright — `None` when it heard nobody, or more than
    /// one. See [`LiveTranscriptBuffer::sole_voice_heard_in`].
    sole_voice_heard: Option<String>,
    /// Whether the acoustic timeline had been analysed as far as this span's
    /// end when the reservation was taken (LUM-0265).
    ///
    /// `sole_voice_heard: None` means "heard nobody", which is true both of a
    /// span the timeline finished and found empty and of a span it has not
    /// reached. Only the first is evidence. This field is what lets the reuse
    /// rule tell them apart. See
    /// [`LiveTranscriptBuffer::local_timeline_has_reached`].
    timeline_reached_span_end: bool,
}

#[derive(Clone, PartialEq)]
struct TurnMembership {
    key: Arc<str>,
    epoch_sequence: u64,
    provider_turn: Option<ScopedProviderTurn>,
    local_owner: Option<Arc<str>>,
    start_ms: i64,
    end_ms: i64,
    closed: bool,
    /// Has a committed final already joined this membership?
    ///
    /// This is the one fact that separates "a partial is finalizing" from "new
    /// speech arrived under the same vendor label", and without it the ledger
    /// cannot tell them apart. See the mixed case in `reserve`'s
    /// `acoustic_compatible`.
    has_committed_final: bool,
}

#[derive(Clone, PartialEq)]
struct LiveTurnLedger {
    next_epoch_sequence: u64,
    evidence_salt: u64,
    memberships: VecDeque<TurnMembership>,
    active_by_epoch: HashMap<u64, Arc<str>>,
    boundary_replays: VecDeque<late_boundary::ReplayReceipt>,
}

impl Default for LiveTurnLedger {
    fn default() -> Self {
        let uuid = Uuid::new_v4().as_u128();
        Self {
            next_epoch_sequence: 0,
            evidence_salt: (uuid as u64) ^ ((uuid >> 64) as u64),
            memberships: VecDeque::new(),
            active_by_epoch: HashMap::new(),
            boundary_replays: VecDeque::new(),
        }
    }
}

impl LiveTurnLedger {
    fn opaque_evidence_token(&self, namespace: &str, epoch_sequence: u64, value: &str) -> String {
        let mut hasher = DefaultHasher::new();
        self.evidence_salt.hash(&mut hasher);
        namespace.hash(&mut hasher);
        epoch_sequence.hash(&mut hasher);
        value.hash(&mut hasher);
        format!("{namespace}-{:016x}", hasher.finish())
    }

    fn scoped_provider_turn(
        &self,
        epoch: &VendorEpoch,
        provider_label: Option<&str>,
    ) -> Option<ScopedProviderTurn> {
        let label = LiveTranscriptBuffer::validated_provider_label(epoch, provider_label)?;
        Some(ScopedProviderTurn {
            vendor: Arc::from(epoch.vendor.as_str()),
            epoch_sequence: epoch.sequence,
            opaque_token: Arc::from(self.opaque_evidence_token("provider", epoch.sequence, label)),
        })
    }

    fn close_active(&mut self, epoch_sequence: u64) {
        let Some(key) = self.active_by_epoch.remove(&epoch_sequence) else {
            return;
        };
        if let Some(turn) =
            self.memberships.iter_mut().rev().find(|turn| {
                turn.epoch_sequence == epoch_sequence && turn.key.as_ref() == key.as_ref()
            })
        {
            turn.closed = true;
        }
    }

    fn close_before(&mut self, epoch_sequence: u64, cut_ms: i64) {
        let closes_active = self
            .active(epoch_sequence)
            .is_some_and(|turn| turn.start_ms < cut_ms);
        if closes_active {
            self.close_active(epoch_sequence);
        }
        for membership in self.memberships.iter_mut().filter(|membership| {
            membership.epoch_sequence == epoch_sequence && membership.start_ms < cut_ms
        }) {
            membership.closed = true;
        }
    }

    fn active(&self, epoch_sequence: u64) -> Option<&TurnMembership> {
        let key = self.active_by_epoch.get(&epoch_sequence)?;
        self.memberships.iter().rev().find(|turn| {
            !turn.closed
                && turn.epoch_sequence == epoch_sequence
                && turn.key.as_ref() == key.as_ref()
        })
    }

    fn allocate(
        &mut self,
        epoch: &VendorEpoch,
        provider_turn: Option<ScopedProviderTurn>,
        local_owner: Option<&str>,
        start_ms: i64,
        end_ms: i64,
        intent: AllocationIntent,
    ) -> TurnBinding {
        let AllocationIntent {
            activate,
            from_final,
        } = intent;
        let assignment_reason = match (provider_turn.is_some(), local_owner.is_some()) {
            (true, true) => TurnAssignmentReason::ProviderAcousticAgreement,
            (true, false) => TurnAssignmentReason::ProviderBoundary,
            (false, true) => TurnAssignmentReason::LocalStrictCoverage,
            (false, false) => TurnAssignmentReason::Unresolved,
        };
        let key: Arc<str> = Arc::from(format!("turn-{}", Uuid::new_v4().simple()));
        self.memberships.push_back(TurnMembership {
            key: Arc::clone(&key),
            epoch_sequence: epoch.sequence,
            provider_turn,
            local_owner: local_owner.map(Arc::from),
            start_ms,
            end_ms,
            closed: !activate,
            has_committed_final: from_final,
        });
        if activate {
            self.active_by_epoch
                .insert(epoch.sequence, Arc::clone(&key));
        }
        while self.memberships.len() > LIVE_TURN_LEDGER_CAP {
            if let Some(evicted) = self.memberships.pop_front() {
                if self
                    .active_by_epoch
                    .get(&evicted.epoch_sequence)
                    .is_some_and(|active| active.as_ref() == evicted.key.as_ref())
                {
                    self.active_by_epoch.remove(&evicted.epoch_sequence);
                }
            }
        }
        TurnBinding {
            turn_key: Some(key.to_string()),
            assignment_reason,
        }
    }

    fn reserve(
        &mut self,
        epoch: &VendorEpoch,
        provider_turn: Option<ScopedProviderTurn>,
        local_evidence: &LocalRangeEvidence,
        start_ms: i64,
        end_ms: i64,
        context: ReservationContext,
    ) -> TurnBinding {
        let ReservationContext {
            allow_unresolved,
            owner_run_open_since_ms,
            another_voice_heard_before,
            sole_voice_heard,
            timeline_reached_span_end,
        } = context;
        let local_owner = match local_evidence {
            LocalRangeEvidence::Unique(owner) => Some(owner.as_str()),
            LocalRangeEvidence::Ambiguous | LocalRangeEvidence::SweepContradiction => {
                self.close_active(epoch.sequence);
                if !allow_unresolved {
                    return TurnBinding {
                        turn_key: None,
                        assignment_reason: TurnAssignmentReason::Unresolved,
                    };
                }
                None
            }
            LocalRangeEvidence::None => None,
        };
        // A partial that names nobody may never *open* a turn — a live caption
        // guessing at membership is the reflow this ledger exists to prevent.
        // It may still be allowed to stay inside the turn already running, which
        // is decided against `can_reuse` below rather than here: on a vendor
        // that labels its speech, a partial arriving without a label is not
        // evidence the labelled turn continues, and must still come back
        // keyless instead of allocating a fresh membership.
        let unnamed_partial = !allow_unresolved && provider_turn.is_none() && local_owner.is_none();

        let active = self.active(epoch.sequence).cloned();
        let can_reuse = active.as_ref().is_some_and(|active| {
            let provider_compatible = match (&provider_turn, &active.provider_turn) {
                (Some(incoming), Some(current)) => incoming == current,
                (None, None) => true,
                // A provider may omit a label on tokens inside an already
                // labelled run; acoustic agreement is sufficient continuity.
                (None, Some(_)) => local_owner.is_some(),
                (Some(_), None) => false,
            };
            let acoustic_compatible = match (local_owner, active.local_owner.as_deref()) {
                (Some(incoming), Some(current)) => incoming == current,
                (None, None) => true,
                // A provider-scoped turn can bridge a momentary local
                // acoustic gap without changing membership. A local-only
                // stream (ElevenLabs) has no such boundary authority: losing
                // or gaining an owner is an honestly unknown interruption and
                // must close the active key rather than folding A/unknown/A.
                // Gaining an owner the open turn never had is two different
                // situations, and the ledger could not tell them apart until
                // `has_committed_final` existed:
                //
                //   * the membership holds only partials of this same speech,
                //     now finalizing — attribution simply caught up, and
                //     splitting here tears a partial from its own final. That
                //     is reflow, worse than the defect, and it is exactly what
                //     `cross_vendor_acceptance_soniox_raw_tokens_keep_aba_and_reconnect_truth`
                //     catches. Reuse.
                //
                //   * the membership already accepted a committed final whose
                //     owner was never resolved, and this is new speech with a
                //     known and different owner. The vendor's label did not
                //     change, but the room did. Split.
                //
                // Without this, a vendor label that does not change at a speaker
                // boundary produced 19.2 s and 25.4 s rows on a slice with 23
                // speaker changes, and one row wearing one cluster is read as
                // four separate defects.
                //
                // Which of the two it is stopped being a guess once the
                // ledger was told when the incoming owner's speech actually
                // began (`owner_was_already_speaking`). If that owner was
                // already talking a full embedding window before this final
                // started, nobody took the floor here — the embedding merely
                // landed late, which is the ordinary opening of every turn on
                // this engine. Splitting there cut one sentence into two rows
                // at the exact moment attribution arrived, reported by the
                // owner as "So the first half of a sentence that keeps going" / "of items to get
                // to…" on consecutive rows. It is not the `has_committed_final`
                // case above, because by then a final *has* committed under
                // this membership with no owner at all.
                (Some(_), None) => {
                    // The run must reach back to the membership's own start.
                    // Merely starting before this final is not enough: when
                    // pyannote merges a short alternation into one run - the
                    // LUM-0192 failure the relabel guard in this same file
                    // exists to defend against - the incoming owner's run
                    // reaches back over the PREVIOUS speaker's speech, and a
                    // bare "started earlier" test passes for the wrong reason.
                    // Independent review demonstrated that gluing two people
                    // into one row under one name, which is worse than the
                    // split this escape removes.
                    // AND the membership must be short enough to BE attribution
                    // lag. This is the discriminator the reach-back test alone
                    // does not have, and independent review proved it needed
                    // one: a merged run that swallows the previous speaker
                    // reaches back to the membership's start exactly as a
                    // genuine continuation does, so `opened_at <=
                    // active.start_ms` is true in both. Acoustically the two are
                    // indistinguishable — the merge is precisely the engine
                    // failing to hear the boundary — so the separator cannot be
                    // acoustic.
                    //
                    // It is temporal. Attribution lag is bounded by the context
                    // cadence: a turn's opening words commit before the window
                    // covering them has run, and the next window is one cadence
                    // away. A membership that has been accumulating committed
                    // finals for longer than that is not waiting for attribution
                    // — it is somebody's turn, and a newly-named different owner
                    // arriving after it is the room changing.
                    //
                    // Erring toward splitting is deliberate. A split sentence is
                    // cosmetic and self-corrects as the reader reads; two people
                    // folded into one row under one name cannot be corrected at
                    // all, because nothing in the product ever splits a turn key
                    // once assigned and the relabel writers only ever refuse.
                    (owner_run_open_since_ms.is_some_and(|opened_at| {
                        opened_at <= active.start_ms
                            // Measured from the INCOMING final back to the
                            // membership's start, never from the membership's own
                            // extent: a live partial pushes `end_ms` to the wall
                            // clock, so a bound on `end_ms - start_ms` is
                            // unreachable in production and this escape would stop
                            // firing the moment a partial lands between two finals
                            // - the LUM-0207 split returning invisibly on exactly
                            // the path it was added to fix.
                            && start_ms.saturating_sub(active.start_ms)
                                <= DEFAULT_LOCAL_CONTEXT_ADVANCE_MS
                    }) && !another_voice_heard_before)
                        || (!active.has_committed_final
                            && provider_turn.is_some()
                            && active.provider_turn.is_some())
                }
                // Losing an owner is ordinary attribution lag inside one
                // person's speech. Splitting on it unconditionally is LUM-0207.
                //
                // Until this arm learned to ask, the only continuity authority
                // it had was the provider token — and that made the rule a
                // different rule on every vendor. ElevenLabs emits no token at
                // all (elevenlabs.rs:1442), so the whole arm was unreachable
                // there and *every* lapse split the row; worse, the split then
                // moved the membership's start forward, so the owner's next
                // final could no longer reach back to it either and the same
                // person's speech came apart a second time. Soniox and
                // Speechmatics had the opposite failure: their token routinely
                // does NOT change across a short handoff, so a matching token
                // filed the incoming speaker's first thin final under the
                // outgoing speaker's name.
                //
                // The acoustic timeline answers both, and answers them the same
                // way on every vendor. `sole_voice_heard` is the one voice heard
                // inside this span when the coverage was too thin to name the
                // span outright:
                //
                //   * that voice is the membership's owner — nobody else was in
                //     the room here. The same person is still talking, whatever
                //     the vendor did or did not label. Reuse.
                //   * that voice is somebody else — we positively heard the
                //     floor change. An unchanged vendor label does not outrank
                //     hearing a different person. Split.
                //   * nobody was heard at all — and this is where LUM-0265
                //     lived, because "nobody was heard" is two different facts
                //     wearing one answer:
                //
                //       - the timeline COVERED this span and heard nobody: a
                //         genuine hole, no acoustic opinion either way. Fall
                //         back to the provider token exactly as before, which
                //         is what keeps
                //         `cross_vendor_acceptance_unknown_breaks_local_only_membership_and_late_heal_is_owner_only`
                //         splitting A/unknown/A on a local-only stream.
                //
                //       - the timeline has NOT REACHED this span: the embedding
                //         is late, which is the normal state of the live edge.
                //         Falling back to the provider token here is what filed
                //         an incoming speaker's first words under the outgoing
                //         speaker's name, because the handoff Soniox and
                //         Speechmatics decline to label is precisely the one
                //         where the token does not move
                //         (soniox.rs:`an_unlabelled_handoff_still_opens_a_row`).
                //         Absence of evidence was being spent as evidence of
                //         absence.
                //
                //     So the fallback is now conditioned on the timeline having
                //     actually got here. This errs toward splitting, which is
                //     the same trade this file makes two arms above and for the
                //     same reason: a split sentence is cosmetic and self-
                //     corrects as the reader reads, while two people folded
                //     into one row under one name cannot be corrected at all —
                //     nothing in the product splits a turn key once assigned.
                //
                // Note the arm is only consulted when the incoming evidence was
                // `None`. `Ambiguous` and `SweepContradiction` have already
                // closed the active membership above, so "sole voice" can never
                // be a coin-flip between two people.
                (None, Some(current)) => match sole_voice_heard.as_deref() {
                    Some(heard) => heard == current,
                    None => {
                        timeline_reached_span_end
                            && provider_turn.is_some()
                            && active.provider_turn.is_some()
                    }
                },
            };
            provider_compatible && acoustic_compatible
        });

        // The unnamed partial, resolved: it may ride an existing turn, never
        // start one. Deciding it here rather than before `can_reuse` is the
        // whole point — the acoustic timeline can say "the only voice in this
        // stretch is the one already holding the turn", and on a vendor with no
        // diarization that is the only thing that can say it.
        if unnamed_partial && !can_reuse {
            return TurnBinding {
                turn_key: None,
                assignment_reason: TurnAssignmentReason::Unresolved,
            };
        }

        // Speechmatics can deliver one mixed final in chronological order
        // after already emitting a narrowed partial for its incoming tail. The
        // outgoing final therefore precedes the active partial on the audio
        // clock. It needs its own completed key, but must not close or replace
        // the future partial reservation before the matching incoming final is
        // processed a few instructions later.
        if allow_unresolved
            && !can_reuse
            && active
                .as_ref()
                .is_some_and(|current| end_ms <= current.start_ms)
        {
            return self.allocate(
                epoch,
                provider_turn,
                local_owner,
                start_ms,
                end_ms,
                AllocationIntent {
                    activate: false,
                    from_final: allow_unresolved,
                },
            );
        }

        if can_reuse {
            let key = self.active_by_epoch.get(&epoch.sequence).cloned().unwrap();
            if let Some(active) = self.memberships.iter_mut().rev().find(|turn| {
                turn.epoch_sequence == epoch.sequence && turn.key.as_ref() == key.as_ref()
            }) {
                active.start_ms = active.start_ms.min(start_ms);
                active.end_ms = active.end_ms.max(end_ms);
                if active.local_owner.is_none() {
                    active.local_owner = local_owner.map(Arc::from);
                }
                active.has_committed_final |= allow_unresolved;
            }
            return TurnBinding {
                turn_key: Some(key.to_string()),
                assignment_reason: TurnAssignmentReason::StableMembership,
            };
        }

        self.close_active(epoch.sequence);
        self.allocate(
            epoch,
            provider_turn,
            local_owner,
            start_ms,
            end_ms,
            AllocationIntent {
                activate: true,
                from_final: allow_unresolved,
            },
        )
    }
}

/// Live-capture transcript held in RAM until recording stop finalizes.
pub struct LiveTranscriptBuffer {
    source_session_id: Uuid,
    provider_revision_sources: Mutex<provider_revision::ProviderRevisionSources>,
    meeting_id: String,
    ordered_emitter: OnceLock<crate::transcription::live_common::SessionEmitter>,
    engine: SpeakerEngine,
    segments: RwLock<VecDeque<LiveTranscriptSegment>>,
    segments_content_epoch: AtomicU64,
    live_update_clock_ms: AtomicI64,
    /// Membership allocator. Only a lossless boundary receipt may rekey a final.
    /// When nested, lock before `segments`.
    turn_ledger: RwLock<LiveTurnLedger>,
    stream_evidence: RwLock<TranscriptStreamEvidence>,
    /// Optional handle to the acoustic embedding worker (LUM-0055). When
    /// attached, every sufficiently long final is enqueued for embedding.
    embedding_jobs: RwLock<Option<crate::speaker_engine::embedding_worker::EmbeddingJobSender>>,
    /// One lifecycle/apply guard for Soniox position hints. Retirement and a
    /// completed inference's whole mutation batch are mutually ordered here.
    soniox_boundaries: Mutex<SonioxBoundaryState>,
    /// Manual stop linearizes here without waiting for an already-entered
    /// boundary apply guard. The worker checks it between native calls and
    /// before apply, allowing the priority tail to be queued immediately.
    soniox_boundary_stop_pending: AtomicBool,
    soniox_boundary_plan_generation: Arc<AtomicU64>,
    soniox_boundary_pipeline: SonioxBoundaryPipelineCounts,
    #[cfg(test)]
    boundary_event_attempts: AtomicU64,
    /// Rows on which the **rolling local-window writer**
    /// ([`Self::attribute_segments_to_local_speakers_in_range`]) replaced a
    /// speaker name a reader could already see.
    ///
    /// Both relabel writers stamp the same [`LOCAL_FIRST_RELABEL`] reason, so a
    /// finished transcript cannot say which one moved a row. Counting the two
    /// separately is the only way an offline replay can show it reached the
    /// second writer at all rather than exercising the first one twice. Test
    /// builds only; production carries neither the field nor the increment.
    #[cfg(test)]
    local_window_writer_relabels: AtomicU64,
    /// Rows on which the **bounded boundary planner's writer**
    /// ([`Self::plan_boundary_row_deltas`], applied in
    /// [`Self::commit_soniox_boundary_plan`]) replaced a visible speaker name.
    /// The counterpart of [`Self::local_window_writer_relabels`]; see there.
    #[cfg(test)]
    boundary_writer_relabels: AtomicU64,
    /// Narrow cancellation/mutation gate. A boundary apply holds this only for
    /// one bounded in-memory mutation at a time; stop uses it to make the
    /// cancellation store mutually ordered with the next mutation without
    /// waiting behind the full post-native apply batch.
    soniox_boundary_mutation_gate: Mutex<()>,
    /// Acoustic engine liveness telemetry (LUM-0073c), written by the embedding
    /// worker thread and read by the diagnostic IPC.
    acoustic_status: Arc<crate::speaker_engine::embedding_worker::AcousticEngineStatus>,
    /// Tap stream clock shared with vendor STT timestamps. Attached in the live
    /// recording path and used at final-commit time to measure LUM-0090 arrival
    /// lag before the embedding worker sees the turn.
    turn_tap: RwLock<Option<Arc<TurnAudioTap>>>,
    /// Locally-derived speaker timeline (LUM-0073a1): time span -> local cluster,
    /// one per embedded sub-turn. The foundation for local-first attribution.
    /// Every entry names a real cluster — see [`UnresolvedLocalSpan`] for why
    /// unresolved evidence is deliberately not stored here.
    local_timeline: RwLock<VecDeque<LocalSpeakerSegment>>,
    /// Session-lifetime embeddings for the spans in `local_timeline`, for the
    /// stop-time re-clustering pass. See [`RetainedSpanEmbedding`].
    local_span_embeddings: RwLock<VecDeque<RetainedSpanEmbedding>>,
    /// Which channel carried each moment of this recording (LUM-0277), when a
    /// mixer is producing one. `None` for replays and tests that feed the
    /// buffer directly, and every read is written to cope with that.
    channel_provenance: RwLock<Option<Arc<crate::audio::ChannelProvenance>>>,
    /// Per cluster, how many spans arrived on each channel.
    ///
    /// A cluster is not a channel — a person can be on either, and on a real
    /// call the far end is several people sharing one. But a cluster whose
    /// every observation arrived on the microphone is the device owner, and
    /// one whose every observation arrived on system audio is not, and that is
    /// enough to refuse a claim that would put a row from one on the other.
    cluster_channel_tally: RwLock<HashMap<String, (u32, u32)>>,
    local_timeline_content_epoch: AtomicU64,
    /// Spans that carried speech nobody could be named for — see
    /// [`UnresolvedLocalSpan`] and [`Self::record_unresolved_local_speaker_segment`].
    /// Bounded the same way as `local_timeline`, for the same reason (LUM-0073a1).
    unresolved_local_spans: RwLock<VecDeque<UnresolvedLocalSpan>>,
    /// Even when quiescent, odd while an ordinary engine -> row/timeline
    /// causal mutation is between its component writes.
    speaker_state_transition_epoch: AtomicU64,
    /// When true (managed `speaker_identity_source = "local"`, LUM-0073a2), the
    /// worker re-points each text final onto the local speaker timeline instead
    /// of the vendor's diarization label. Default off = legacy vendor labels.
    local_first: AtomicBool,
    /// End timestamp of the latest local-first rolling context claimed for
    /// acoustic work. Text finals are still retained when they are coalesced.
    last_local_context_end_ms: AtomicI64,
    /// The seed's own end (LUM-0192 cause 3), recorded once and never again:
    /// set by `claim_local_context_end` only when the very first successful
    /// claim on this frontier lands exactly on
    /// `EARLY_FIRST_CONTEXT_MS.min(local_context_advance_ms)` and that value
    /// is strictly less than the cadence (a genuine seed — at the 2 s
    /// operator minimum the two coincide and there is no distinct seed to
    /// record). `i64::MIN` otherwise. Read by the worker so the first
    /// on-grid context can start exactly where the seed's own window ended
    /// instead of re-deriving `[0, cadence)` from scratch — the two windows
    /// tile instead of the second nesting the first (review finding 1 on
    /// commit `530516dc`: nesting embedded, and taught, the session's opening span
    /// twice, which is exactly the "opening 2 s mints a phantom cluster"
    /// risk the seed's own doc names).
    local_context_seed_end_ms: AtomicI64,
    /// The live audio-clock scheduler owns context wake-ups once it has been
    /// attached. Vendor finals must not also claim a context end: a late first
    /// final at (for example) 40 ms shifts the cadence to 40/2040/4040 and
    /// defeats the exact audio boundaries the scheduler was introduced to
    /// preserve. Headless legacy callers without the scheduler retain the
    /// final-trigger fallback below.
    audio_clock_contexts_active: AtomicBool,
    /// Set only after the stop-time acoustic barrier completes. Live speaker
    /// promotion uses a correction watermark; the durable snapshot can use all
    /// final ownership once no later local context can rewrite it.
    acoustic_finalized: AtomicBool,
    /// Once the meeting finished, a speaker was saved differently from how it read while
    /// recording: one numbered during the meeting saved as "Unknown speaker" for holding less
    /// than the whole meeting's floor (LUM-0318), or a quiet speaker the floor hid kept as a
    /// speaker (LUM-0326). Stop then tells the views to read the speakers again.
    speakers_changed_at_stop: AtomicBool,
    /// The speakers the live views were last told are resting (LUM-0329; see
    /// [`Self::resting_speakers_changed`]).
    resting_last_told: Mutex<std::collections::BTreeSet<String>>,
    /// Session-frozen advance between rolling acoustic contexts, resolved from
    /// signed managed config at recording start. Freezing it avoids a dashboard
    /// edit changing evidence scheduling in the middle of a meeting.
    local_context_advance_ms: i64,
    /// Live depth of the STT uplink ring — audio that has been captured but not
    /// yet handed to the vendor socket (LUM-0090 link 2). Reported by whichever
    /// send loop owns the ring. `-1` means "no uplink has reported", which must
    /// stay distinguishable from a genuine zero backlog.
    uplink_backlog_ms: AtomicI64,
    /// Every commit-latency observation this session, **uncensored**. The log
    /// gauge only fires above `ARRIVAL_LAG_WARN_MS`, so it can report a peak but
    /// never a median; this reservoir is what makes a real distribution possible
    /// (LUM-0090 / LUM-0157). Bounded by `MAX_LATENCY_SAMPLES`.
    latency_samples: RwLock<VecDeque<CommitLatencySample>>,
    /// Cluster ids [`Self::attribute_turn_with_cannot_link`] minted or matched
    /// on a genuine `Some(false)` verdict — see
    /// [`Self::record_cannot_link_corroboration`] and
    /// [`Self::cluster_is_acoustically_distinct`]. Bounded by construction: only
    /// ever grows through session-capped cluster creation
    /// (`MAX_AUTOMATIC_SESSION_CLUSTERS`), never independently.
    cannot_link_corroborated: RwLock<HashSet<String>>,
    /// Cluster ids [`Self::snapshot_speakers_for_ui_limited`] has, on some
    /// earlier call, genuinely resolved to a non-`"provisional"` verdict
    /// (evidence-confirmed or acoustically distinct — see
    /// [`Self::mark_cluster_promoted`], never inserted for the grandfather
    /// check itself). `match_source` is not a stored property of a cluster;
    /// it is recomputed from scratch on every snapshot, and
    /// [`Self::cluster_is_acoustically_distinct`] compares against the FULL
    /// current cluster roster, which only grows through a meeting — so a
    /// later, unrelated cluster landing in the acoustic gray zone could flip
    /// an already-promoted cluster's distinctness verdict with no change to
    /// its own evidence, un-naming a row already on screen. This set makes
    /// that verdict monotonic: a name may still be CORRECTED (rename,
    /// voice-library recognition, consolidation) but never WITHDRAWN to
    /// Unknown speaker. Bounded the same way as `cannot_link_corroborated`:
    /// only ever grows through session-capped cluster creation, never
    /// independently, and is dropped with the buffer at meeting end.
    promoted_clusters: RwLock<HashSet<String>>,
    /// Live row attribution (`speaker_engine::live_rows`): when active, the
    /// only automatic writer of row speakers in local-first mode.
    row_attribution: row_attribution::RowAttributionHook,
}

impl LiveTranscriptBuffer {
    /// Compiled-default constructor — tests only; the live path resolves both
    /// signed acoustic settings and calls [`Self::with_settings`].
    #[cfg(test)]
    pub fn new(meeting_id: String) -> Self {
        Self::with_settings(
            meeting_id,
            crate::speaker_engine::gates::MIN_ACOUSTIC_COSINE_FOR_MATCH,
            DEFAULT_LOCAL_CONTEXT_ADVANCE_MS,
        )
    }

    /// Construct with the session's acoustic match threshold and rolling
    /// context cadence. The cadence comes from the signed managed config and is
    /// clamped here as a defence-in-depth boundary for older/bad control planes.
    pub fn with_settings(
        meeting_id: String,
        match_threshold: f32,
        local_context_advance_ms: i64,
    ) -> Self {
        Self {
            engine: SpeakerEngine::with_threshold(meeting_id.clone(), match_threshold),
            meeting_id,
            ordered_emitter: OnceLock::new(),
            segments: RwLock::new(VecDeque::with_capacity(MAX_SEGMENTS_IN_MEMORY)),
            segments_content_epoch: AtomicU64::new(0),
            live_update_clock_ms: AtomicI64::new(0),
            turn_ledger: RwLock::new(LiveTurnLedger::default()),
            stream_evidence: RwLock::new(TranscriptStreamEvidence::default()),
            embedding_jobs: RwLock::new(None),
            soniox_boundaries: Mutex::new(SonioxBoundaryState::default()),
            soniox_boundary_stop_pending: AtomicBool::new(false),
            soniox_boundary_plan_generation: Arc::new(AtomicU64::new(0)),
            soniox_boundary_pipeline: SonioxBoundaryPipelineCounts::default(),
            #[cfg(test)]
            boundary_event_attempts: AtomicU64::new(0),
            #[cfg(test)]
            local_window_writer_relabels: AtomicU64::new(0),
            #[cfg(test)]
            boundary_writer_relabels: AtomicU64::new(0),
            // macOS initializes mutex storage on its first lock. Prepare it
            // before live work, keeping later bounded commits allocation-free.
            soniox_boundary_mutation_gate: {
                let gate = Mutex::new(());
                drop(gate.lock().unwrap_or_else(|error| error.into_inner()));
                gate
            },
            acoustic_status: Arc::new(
                crate::speaker_engine::embedding_worker::AcousticEngineStatus::default(),
            ),
            turn_tap: RwLock::new(None),
            local_timeline: RwLock::new(VecDeque::with_capacity(LOCAL_TIMELINE_CAP)),
            local_span_embeddings: RwLock::new(VecDeque::new()),
            channel_provenance: RwLock::new(None),
            cluster_channel_tally: RwLock::new(HashMap::new()),
            local_timeline_content_epoch: AtomicU64::new(0),
            source_session_id: Uuid::new_v4(),
            provider_revision_sources: Mutex::new(Default::default()),
            unresolved_local_spans: RwLock::new(VecDeque::with_capacity(LOCAL_TIMELINE_CAP)),
            speaker_state_transition_epoch: AtomicU64::new(0),
            local_first: AtomicBool::new(false),
            last_local_context_end_ms: AtomicI64::new(i64::MIN),
            local_context_seed_end_ms: AtomicI64::new(i64::MIN),
            audio_clock_contexts_active: AtomicBool::new(false),
            acoustic_finalized: AtomicBool::new(false),
            speakers_changed_at_stop: AtomicBool::new(false),
            resting_last_told: Mutex::new(std::collections::BTreeSet::new()),
            local_context_advance_ms: local_context_advance_ms
                .clamp(MIN_LOCAL_CONTEXT_ADVANCE_MS, MAX_LOCAL_CONTEXT_ADVANCE_MS),
            uplink_backlog_ms: AtomicI64::new(-1),
            latency_samples: RwLock::new(VecDeque::new()),
            cannot_link_corroborated: RwLock::new(HashSet::new()),
            promoted_clusters: RwLock::new(HashSet::new()),
            row_attribution: row_attribution::RowAttributionHook::default(),
        }
    }

    fn segments_write(&self) -> Option<RevisionedWriteGuard<'_, VecDeque<LiveTranscriptSegment>>> {
        let value = self
            .segments
            .write()
            .unwrap_or_else(|error| error.into_inner());
        let next_revision = self
            .segments_content_epoch
            .load(Ordering::Acquire)
            .checked_add(1)?;
        Some(RevisionedWriteGuard {
            value,
            revision: &self.segments_content_epoch,
            next_revision,
            publish_revision: true,
        })
    }

    fn timeline_write(&self) -> Option<RevisionedWriteGuard<'_, VecDeque<LocalSpeakerSegment>>> {
        let value = self
            .local_timeline
            .write()
            .unwrap_or_else(|error| error.into_inner());
        let next_revision = self
            .local_timeline_content_epoch
            .load(Ordering::Acquire)
            .checked_add(1)?;
        Some(RevisionedWriteGuard {
            value,
            revision: &self.local_timeline_content_epoch,
            next_revision,
            publish_revision: true,
        })
    }

    fn segments_commit_write(
        &self,
        expected_revision: u64,
    ) -> Option<RevisionedWriteGuard<'_, VecDeque<LiveTranscriptSegment>>> {
        let value = self
            .segments
            .write()
            .unwrap_or_else(|error| error.into_inner());
        let current = self.segments_content_epoch.load(Ordering::Acquire);
        if current != expected_revision {
            return None;
        }
        Some(RevisionedWriteGuard {
            value,
            revision: &self.segments_content_epoch,
            next_revision: current.checked_add(1)?,
            publish_revision: false,
        })
    }

    fn timeline_commit_write(
        &self,
        expected_revision: u64,
    ) -> Option<RevisionedWriteGuard<'_, VecDeque<LocalSpeakerSegment>>> {
        let value = self
            .local_timeline
            .write()
            .unwrap_or_else(|error| error.into_inner());
        let current = self.local_timeline_content_epoch.load(Ordering::Acquire);
        if current != expected_revision {
            return None;
        }
        Some(RevisionedWriteGuard {
            value,
            revision: &self.local_timeline_content_epoch,
            next_revision: current.checked_add(1)?,
            publish_revision: false,
        })
    }

    fn advance_automatic_row_speaker_revision(row: &mut LiveTranscriptSegment) -> bool {
        !row.source_attribution_locked && Self::advance_row_speaker_revision(row)
    }

    fn advance_row_speaker_revision(row: &mut LiveTranscriptSegment) -> bool {
        let Some(next) = row.speaker_revision.checked_add(1) else {
            return false;
        };
        row.speaker_revision = next;
        true
    }

    pub(crate) fn begin_speaker_state_transition(&self) -> Option<SpeakerStateTransition<'_>> {
        loop {
            let observed = self.speaker_state_transition_epoch.load(Ordering::Acquire);
            if observed == u64::MAX || observed > u64::MAX - 2 {
                return None;
            }
            if observed & 1 == 1 {
                std::thread::yield_now();
                continue;
            }
            let odd = observed.checked_add(1)?;
            let next_even = odd.checked_add(1)?;
            if self
                .speaker_state_transition_epoch
                .compare_exchange(observed, odd, Ordering::AcqRel, Ordering::Acquire)
                .is_ok()
            {
                return Some(SpeakerStateTransition {
                    epoch: &self.speaker_state_transition_epoch,
                    next_even,
                });
            }
        }
    }

    pub(crate) fn ordered_emitter(&self) -> &crate::transcription::live_common::SessionEmitter {
        self.ordered_emitter.get_or_init(|| {
            let emitter = crate::transcription::live_common::SessionEmitter::new(&self.meeting_id);
            emitter.advance_boundary_advisory_generation(
                self.soniox_boundary_plan_generation.load(Ordering::Acquire),
            );
            emitter
        })
    }

    fn advance_boundary_advisory_generation(&self, generation: u64) {
        if let Some(emitter) = self.ordered_emitter.get() {
            emitter.advance_boundary_advisory_generation(generation);
        }
    }

    pub(crate) fn boundary_plan_cancellation(
        self: &Arc<Self>,
        expected_generation: u64,
    ) -> BoundaryPlanCancellation {
        BoundaryPlanCancellation {
            owner: Arc::downgrade(self),
            generation: Arc::clone(&self.soniox_boundary_plan_generation),
            expected_generation,
        }
    }

    /// Attach the stream clock used by the STT uplink. The audio ring feeds this
    /// tap exactly when samples are drained to the vendor, so
    /// `tap.stream_end_ms() - final.end_ms` at commit is the worker-independent
    /// final-arrival lag (LUM-0090).
    pub fn attach_turn_tap(&self, tap: Arc<TurnAudioTap>) {
        *self.turn_tap.write().unwrap_or_else(|e| e.into_inner()) = Some(tap);
    }

    /// Open a provider socket epoch anchored to the same drain-fed audio clock
    /// used by the STT uplink. Read the tap before taking the ledger lock: the
    /// canonical nested order is ledger -> segments -> local timeline.
    pub fn begin_vendor_epoch(&self, vendor: &str) -> VendorEpoch {
        let vendor = vendor.trim().to_ascii_lowercase();
        let audio_origin_ms = self
            .turn_tap
            .read()
            .unwrap_or_else(|error| error.into_inner())
            .as_ref()
            .map(|tap| tap.stream_end_ms().max(0))
            .unwrap_or(0);
        let mut ledger = self
            .turn_ledger
            .write()
            .unwrap_or_else(|error| error.into_inner());
        let Some(sequence) = ledger
            .next_epoch_sequence
            .checked_add(1)
            .filter(|sequence| *sequence < u64::MAX)
        else {
            ledger.next_epoch_sequence = u64::MAX;
            drop(ledger);
            if vendor == "soniox" {
                self.request_soniox_boundary_stop();
            }
            return VendorEpoch {
                vendor,
                sequence: u64::MAX,
                audio_origin_ms,
            };
        };
        ledger.next_epoch_sequence = sequence;
        VendorEpoch {
            vendor,
            sequence,
            audio_origin_ms,
        }
    }

    /// Convert a socket-relative provider clock to the meeting drain clock.
    pub fn normalize_provider_ms(&self, epoch: &VendorEpoch, provider_ms: i64) -> i64 {
        epoch.audio_origin_ms.saturating_add(provider_ms.max(0))
    }

    /// Activate the Soniox boundary lane for exactly one live socket. A
    /// reconnect is a new timestamp/sequence namespace even when Soniox
    /// recycles the same opaque diarization labels.
    pub fn activate_soniox_boundary_epoch(&self, epoch: &VendorEpoch) -> bool {
        if epoch.vendor != "soniox" || epoch.sequence == u64::MAX {
            return false;
        }
        let mut state = self
            .soniox_boundaries
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        if state.admission_open && state.active_epoch == Some(epoch.sequence) {
            return true;
        }
        let Some(next_generation) = state.generation.checked_add(1) else {
            state.admission_open = false;
            state.active_epoch = None;
            self.record_soniox_boundary_lifecycle_closure(&state.records);
            state.records.clear();
            self.soniox_boundary_plan_generation
                .store(u64::MAX, Ordering::Release);
            return false;
        };
        state.generation = next_generation;
        self.soniox_boundary_plan_generation
            .store(next_generation, Ordering::Release);
        state.active_epoch = Some(epoch.sequence);
        state.admission_open = true;
        state.greatest_sequence = 0;
        state.greatest_cut_ms = 0;
        state.last_admitted_cut_ms = None;
        self.record_soniox_boundary_lifecycle_closure(&state.records);
        state.records.clear();
        let _mutation_gate = self
            .soniox_boundary_mutation_gate
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        self.soniox_boundary_stop_pending
            .store(false, Ordering::Release);
        let generation = state.generation;
        drop(_mutation_gate);
        drop(state);
        self.advance_boundary_advisory_generation(generation);
        true
    }

    /// Retire only a terminal socket. Transcript endpoints and speaker
    /// switches close turns, not the socket-scoped acoustic-hint lifecycle.
    pub fn retire_soniox_boundary_epoch(&self, epoch: &VendorEpoch) {
        if epoch.vendor != "soniox" {
            return;
        }
        let mut state = self
            .soniox_boundaries
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        let mut retired_generation = None;
        if state.active_epoch == Some(epoch.sequence) {
            state.admission_open = false;
            state.active_epoch = None;
            if let Some(next_generation) = state.generation.checked_add(1) {
                state.generation = next_generation;
                self.soniox_boundary_plan_generation
                    .store(next_generation, Ordering::Release);
                retired_generation = Some(next_generation);
            } else {
                self.soniox_boundary_plan_generation
                    .store(u64::MAX, Ordering::Release);
            }
            self.record_soniox_boundary_lifecycle_closure(&state.records);
            state.records.clear();
        }
        drop(state);
        if let Some(generation) = retired_generation {
            self.advance_boundary_advisory_generation(generation);
        }
    }

    #[cfg(test)]
    pub fn is_soniox_boundary_epoch_active(&self, epoch: &VendorEpoch) -> bool {
        let state = self
            .soniox_boundaries
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        epoch.vendor == "soniox"
            && state.admission_open
            && state.active_epoch == Some(epoch.sequence)
    }

    #[cfg(test)]
    pub(crate) fn active_soniox_boundary_generation(&self, epoch: &VendorEpoch) -> Option<u64> {
        let state = self
            .soniox_boundaries
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        (epoch.vendor == "soniox"
            && state.admission_open
            && state.active_epoch == Some(epoch.sequence))
        .then_some(state.generation)
    }

    fn soniox_boundary_audio_clock_ms(&self) -> Option<i64> {
        self.turn_tap
            .read()
            .unwrap_or_else(|error| error.into_inner())
            .as_ref()
            .map(|tap| tap.stream_end_ms().max(0))
    }

    pub(crate) fn turn_tap_stream_end_for_boundary_planner(&self) -> Option<i64> {
        self.soniox_boundary_audio_clock_ms()
    }

    pub(crate) fn valid_soniox_boundary_time(cut_ms: i64, clock_ms: i64) -> bool {
        let Some(maximum) = clock_ms.checked_add(SONIOX_BOUNDARY_MAX_LEAD_MS) else {
            return false;
        };
        let minimum = clock_ms
            .checked_sub(SONIOX_BOUNDARY_TTL_MS)
            .unwrap_or(i64::MIN);
        cut_ms > 0 && cut_ms >= minimum && cut_ms <= maximum
    }

    fn soniox_boundary_span_ms(&self) -> i64 {
        self.local_context_advance_ms.max(2_400).clamp(2_400, 8_000)
    }

    fn soniox_boundary_job(
        &self,
        epoch_sequence: u64,
        generation: u64,
        observation_sequence: u64,
        cut_ms: i64,
    ) -> Option<crate::speaker_engine::embedding_worker::LocalBoundaryJob> {
        let span_ms = self.soniox_boundary_span_ms();
        let left_ms = span_ms / 2;
        let right_ms = span_ms.saturating_sub(left_ms);
        let start_ms = cut_ms.checked_sub(left_ms).unwrap_or(0).max(0);
        let end_ms = cut_ms.checked_add(right_ms)?;
        (end_ms > start_ms).then_some(crate::speaker_engine::embedding_worker::LocalBoundaryJob {
            boundary_epoch: epoch_sequence,
            generation,
            observation_sequence,
            start_ms,
            cut_ms,
            end_ms,
        })
    }

    pub(crate) fn record_soniox_boundary_pipeline(
        &self,
        counter: SonioxBoundaryPipelineCounter,
        amount: u64,
    ) {
        self.soniox_boundary_pipeline.record(counter, amount);
    }

    #[cfg(test)]
    pub(crate) fn soniox_boundary_pipeline_snapshot(&self) -> SonioxBoundaryPipelineSnapshot {
        self.soniox_boundary_pipeline.snapshot()
    }

    #[cfg(test)]
    pub(crate) fn soniox_boundary_pipeline_snapshot_for_test(
        &self,
    ) -> SonioxBoundaryPipelineSnapshot {
        self.soniox_boundary_pipeline_snapshot()
    }

    fn record_soniox_boundary_lifecycle_closure(&self, records: &VecDeque<SonioxBoundaryRecord>) {
        let mut candidate_expired = 0_u64;
        let mut deferred_expired = 0_u64;
        for record in records {
            match record.state {
                SonioxBoundaryRecordState::Candidate { .. } => {
                    candidate_expired = candidate_expired.saturating_add(1);
                }
                SonioxBoundaryRecordState::Admitted { dispatched: false } => {
                    deferred_expired = deferred_expired.saturating_add(1);
                }
                SonioxBoundaryRecordState::Admitted { dispatched: true } => {}
            }
        }
        self.record_soniox_boundary_pipeline(
            SonioxBoundaryPipelineCounter::CandidateExpired,
            candidate_expired,
        );
        self.record_soniox_boundary_pipeline(
            SonioxBoundaryPipelineCounter::DeferredExpired,
            deferred_expired,
        );
    }

    fn sweep_soniox_boundary_records(&self, state: &mut SonioxBoundaryState, now_ms: i64) {
        let mut candidate_expired = 0_u64;
        let mut deferred_expired = 0_u64;
        state.records.retain(|record| {
            let retained = record.expires_at_ms >= now_ms;
            if !retained {
                match record.state {
                    SonioxBoundaryRecordState::Candidate { .. } => {
                        candidate_expired = candidate_expired.saturating_add(1);
                    }
                    SonioxBoundaryRecordState::Admitted { dispatched: false } => {
                        deferred_expired = deferred_expired.saturating_add(1);
                    }
                    SonioxBoundaryRecordState::Admitted { dispatched: true } => {}
                }
            }
            retained
        });
        self.record_soniox_boundary_pipeline(
            SonioxBoundaryPipelineCounter::CandidateExpired,
            candidate_expired,
        );
        self.record_soniox_boundary_pipeline(
            SonioxBoundaryPipelineCounter::DeferredExpired,
            deferred_expired,
        );
    }

    fn enqueue_soniox_boundary_jobs(
        &self,
        jobs: Vec<crate::speaker_engine::embedding_worker::LocalBoundaryJob>,
    ) -> usize {
        if jobs.is_empty() {
            return 0;
        }
        let offered = u64::try_from(jobs.len()).unwrap_or(u64::MAX);
        self.record_soniox_boundary_pipeline(SonioxBoundaryPipelineCounter::QueueOffered, offered);
        if self.soniox_boundary_stop_pending.load(Ordering::Acquire) {
            self.record_soniox_boundary_pipeline(
                SonioxBoundaryPipelineCounter::QueueDropped,
                offered,
            );
            return 0;
        }
        let sender = self
            .embedding_jobs
            .read()
            .unwrap_or_else(|error| error.into_inner())
            .clone();
        let Some(sender) = sender else {
            self.record_soniox_boundary_pipeline(
                SonioxBoundaryPipelineCounter::QueueDropped,
                offered,
            );
            return 0;
        };
        let Some(now_ms) = self.soniox_boundary_audio_clock_ms() else {
            self.record_soniox_boundary_pipeline(
                SonioxBoundaryPipelineCounter::QueueDropped,
                offered,
            );
            return 0;
        };
        let mut accepted = 0_usize;
        for job in jobs {
            let queued = job.cut_ms > 0
                && job.end_ms > job.start_ms
                && job.cut_ms <= now_ms.saturating_add(SONIOX_BOUNDARY_MAX_LEAD_MS)
                && now_ms.saturating_sub(job.cut_ms) <= SONIOX_BOUNDARY_TTL_MS
                && sender.enqueue_boundary(job);
            self.record_soniox_boundary_pipeline(
                if queued {
                    SonioxBoundaryPipelineCounter::QueueAccepted
                } else {
                    SonioxBoundaryPipelineCounter::QueueDropped
                },
                1,
            );
            accepted = accepted.saturating_add(usize::from(queued));
        }
        accepted
    }

    /// Admit a label-free Soniox boundary observation. Sequence and time are
    /// validated before state mutation; equal-response distinct final cuts are
    /// allowed while an exact `(sequence, cut, stability)` replay is not.
    pub fn observe_soniox_boundary(
        &self,
        epoch: &VendorEpoch,
        observation_sequence: u64,
        cut_ms: i64,
        stability: BoundaryStability,
    ) -> bool {
        let Some(now_ms) = self.soniox_boundary_audio_clock_ms() else {
            return false;
        };
        if epoch.vendor != "soniox"
            || self.soniox_boundary_stop_pending.load(Ordering::Acquire)
            || observation_sequence == 0
            || cut_ms <= 0
            || cut_ms > now_ms.saturating_add(SONIOX_BOUNDARY_MAX_LEAD_MS)
            || now_ms.saturating_sub(cut_ms) > SONIOX_BOUNDARY_TTL_MS
        {
            return false;
        }

        let mut ready_jobs = Vec::new();
        let accepted = {
            let mut state = self
                .soniox_boundaries
                .lock()
                .unwrap_or_else(|error| error.into_inner());
            if !state.admission_open || state.active_epoch != Some(epoch.sequence) {
                return false;
            }
            self.sweep_soniox_boundary_records(&mut state, now_ms);
            if observation_sequence < state.greatest_sequence
                || cut_ms < state.greatest_cut_ms
                || state.records.iter().any(|record| {
                    record.observation_sequence == observation_sequence
                        && record.cut_ms == cut_ms
                        && record.stability == stability
                })
            {
                return false;
            }

            let matching_candidate = state.records.iter().position(|record| {
                matches!(record.state, SonioxBoundaryRecordState::Candidate { .. })
                    && record.cut_ms.abs_diff(cut_ms) <= SONIOX_BOUNDARY_CONFIRM_TOLERANCE_MS as u64
            });
            let (admit_cut, confirmed_index) = match (stability, matching_candidate) {
                (BoundaryStability::Provisional, Some(index)) => {
                    let record = &state.records[index];
                    let SonioxBoundaryRecordState::Candidate { first_seen_at_ms } = record.state
                    else {
                        unreachable!();
                    };
                    if observation_sequence <= record.observation_sequence
                        || now_ms.saturating_sub(first_seen_at_ms)
                            > SONIOX_BOUNDARY_CONFIRM_HORIZON_MS
                    {
                        return false;
                    }
                    (Some(record.cut_ms), Some(index))
                }
                (BoundaryStability::Final, Some(index)) => {
                    let record = &state.records[index];
                    if observation_sequence <= record.observation_sequence {
                        return false;
                    }
                    (Some(record.cut_ms), Some(index))
                }
                (BoundaryStability::Provisional, None) => {
                    if state.records.len() >= SONIOX_BOUNDARY_RECORD_CAP {
                        return false;
                    }
                    state.records.push_back(SonioxBoundaryRecord {
                        observation_sequence,
                        cut_ms,
                        stability,
                        expires_at_ms: cut_ms.saturating_add(SONIOX_BOUNDARY_TTL_MS),
                        state: SonioxBoundaryRecordState::Candidate {
                            first_seen_at_ms: now_ms,
                        },
                    });
                    state.greatest_sequence = state.greatest_sequence.max(observation_sequence);
                    state.greatest_cut_ms = state.greatest_cut_ms.max(cut_ms);
                    state.pending_high_water = state.pending_high_water.max(state.records.len());
                    self.record_soniox_boundary_pipeline(
                        SonioxBoundaryPipelineCounter::CandidateRecorded,
                        1,
                    );
                    return true;
                }
                (BoundaryStability::Final, None) => (Some(cut_ms), None),
            };

            let admit_cut = admit_cut.expect("admitted boundary has a cut");
            if confirmed_index.is_some() {
                self.record_soniox_boundary_pipeline(
                    SonioxBoundaryPipelineCounter::CandidateConfirmed,
                    1,
                );
            }
            if state
                .last_admitted_cut_ms
                .is_some_and(|last| admit_cut.saturating_sub(last) < self.local_context_advance_ms)
            {
                self.record_soniox_boundary_pipeline(
                    SonioxBoundaryPipelineCounter::AdmissionRejectedRate,
                    1,
                );
                if let Some(index) = confirmed_index {
                    let _ = state.records.remove(index);
                }
                return false;
            }
            if confirmed_index.is_none() && state.records.len() >= SONIOX_BOUNDARY_RECORD_CAP {
                return false;
            }
            if let Some(index) = confirmed_index {
                let _ = state.records.remove(index);
            }

            let generation = state.generation;
            let Some(job) = self.soniox_boundary_job(
                epoch.sequence,
                generation,
                observation_sequence,
                admit_cut,
            ) else {
                return false;
            };
            let dispatched = job.end_ms <= now_ms;
            state.records.push_back(SonioxBoundaryRecord {
                observation_sequence,
                cut_ms: admit_cut,
                stability,
                expires_at_ms: admit_cut.saturating_add(SONIOX_BOUNDARY_TTL_MS),
                state: SonioxBoundaryRecordState::Admitted { dispatched },
            });
            state.greatest_sequence = state.greatest_sequence.max(observation_sequence);
            state.greatest_cut_ms = state.greatest_cut_ms.max(admit_cut);
            state.last_admitted_cut_ms = Some(admit_cut);
            state.accepted_total = state.accepted_total.saturating_add(1);
            state.pending_high_water = state.pending_high_water.max(state.records.len());
            self.record_soniox_boundary_pipeline(SonioxBoundaryPipelineCounter::Admitted, 1);
            if !dispatched {
                self.record_soniox_boundary_pipeline(
                    SonioxBoundaryPipelineCounter::AdmittedDeferred,
                    1,
                );
            }
            if dispatched {
                ready_jobs.push(job);
            }
            true
        };
        let _ = self.enqueue_soniox_boundary_jobs(ready_jobs);
        accepted
    }

    /// Wake deferred boundary work from the audio clock. Cadence callers invoke
    /// this only after enqueueing every due cadence endpoint.
    pub fn pump_ready_soniox_boundaries(&self, now_ms: i64) -> usize {
        if self.soniox_boundary_stop_pending.load(Ordering::Acquire) {
            return 0;
        }
        let mut jobs = Vec::new();
        {
            let mut state = self
                .soniox_boundaries
                .lock()
                .unwrap_or_else(|error| error.into_inner());
            self.sweep_soniox_boundary_records(&mut state, now_ms);
            if !state.admission_open {
                return 0;
            }
            let epoch = state.active_epoch;
            let generation = state.generation;
            for record in &mut state.records {
                if let SonioxBoundaryRecordState::Admitted { dispatched } = &mut record.state {
                    if !*dispatched {
                        let Some(job) = self.soniox_boundary_job(
                            epoch.unwrap_or_default(),
                            generation,
                            record.observation_sequence,
                            record.cut_ms,
                        ) else {
                            *dispatched = true;
                            continue;
                        };
                        let still_valid = record.cut_ms > 0
                            && record.cut_ms <= now_ms.saturating_add(SONIOX_BOUNDARY_MAX_LEAD_MS)
                            && now_ms.saturating_sub(record.cut_ms) <= SONIOX_BOUNDARY_TTL_MS;
                        if still_valid && job.end_ms <= now_ms {
                            *dispatched = true;
                            jobs.push(job);
                        }
                    }
                }
            }
        }
        self.enqueue_soniox_boundary_jobs(jobs)
    }

    /// Linearize stop without waiting behind a boundary result's whole apply.
    /// The narrow gate can wait only for one already-running bounded in-memory
    /// mutation. Once this returns, no later mutation or event can enter and
    /// the stop-time tail can enter its priority lane immediately.
    pub(crate) fn request_soniox_boundary_stop(&self) {
        let mut lifecycle = self
            .soniox_boundaries
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        let _mutation_gate = self
            .soniox_boundary_mutation_gate
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        self.soniox_boundary_stop_pending
            .store(true, Ordering::Release);
        lifecycle.admission_open = false;
        lifecycle.active_epoch = None;
        if let Some(next_generation) = lifecycle.generation.checked_add(1) {
            lifecycle.generation = next_generation;
            self.soniox_boundary_plan_generation
                .store(next_generation, Ordering::Release);
        } else {
            self.soniox_boundary_plan_generation
                .store(u64::MAX, Ordering::Release);
        }
        self.record_soniox_boundary_lifecycle_closure(&lifecycle.records);
        lifecycle.records.clear();
        let generation = lifecycle.generation;
        drop(_mutation_gate);
        drop(lifecycle);
        self.advance_boundary_advisory_generation(generation);
    }

    /// Retire tracker state after stop has requested the priority tail. This is
    /// deliberately non-blocking: the atomic request is already authoritative,
    /// and a reconnect activation resets any bounded state left behind if an
    /// older apply guard happened to own the mutex at this instant.
    pub(crate) fn finish_soniox_boundary_stop(&self) {
        let state = self.soniox_boundaries.try_lock();
        let mut state = match state {
            Ok(state) => state,
            Err(std::sync::TryLockError::Poisoned(error)) => error.into_inner(),
            Err(std::sync::TryLockError::WouldBlock) => return,
        };
        state.admission_open = false;
        state.active_epoch = None;
        if let Some(next_generation) = state.generation.checked_add(1) {
            state.generation = next_generation;
            self.soniox_boundary_plan_generation
                .store(next_generation, Ordering::Release);
        } else {
            self.soniox_boundary_plan_generation
                .store(u64::MAX, Ordering::Release);
        }
        self.record_soniox_boundary_lifecycle_closure(&state.records);
        state.records.clear();
        let generation = state.generation;
        drop(state);
        self.advance_boundary_advisory_generation(generation);
    }

    /// Synchronous convenience used outside the stop-tail scheduler.
    pub fn retire_soniox_boundaries_for_stop(&self) {
        self.request_soniox_boundary_stop();
        self.finish_soniox_boundary_stop();
    }

    /// Revalidate a queued fixed-size job at the worker consumption boundary,
    /// immediately before any PCM extraction or native admission.
    pub(crate) fn is_soniox_boundary_job_current(
        &self,
        job: &crate::speaker_engine::embedding_worker::LocalBoundaryJob,
        now_ms: i64,
    ) -> bool {
        if self.soniox_boundary_stop_pending.load(Ordering::Acquire)
            || job.observation_sequence == 0
            || job.cut_ms <= 0
            || job.end_ms <= job.start_ms
            || job.cut_ms > now_ms.saturating_add(SONIOX_BOUNDARY_MAX_LEAD_MS)
            || now_ms.saturating_sub(job.cut_ms) > SONIOX_BOUNDARY_TTL_MS
        {
            return false;
        }
        let Some(expected) = self.soniox_boundary_job(
            job.boundary_epoch,
            job.generation,
            job.observation_sequence,
            job.cut_ms,
        ) else {
            return false;
        };
        if expected != *job {
            return false;
        }
        let state = self
            .soniox_boundaries
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        state.admission_open
            && state.active_epoch == Some(job.boundary_epoch)
            && state.generation == job.generation
            && state.records.iter().any(|record| {
                record.observation_sequence == job.observation_sequence
                    && record.cut_ms == job.cut_ms
                    && matches!(
                        record.state,
                        SonioxBoundaryRecordState::Admitted { dispatched: true }
                    )
            })
    }

    pub(crate) fn is_boundary_advisory_current(&self, generation: u64) -> bool {
        if self.soniox_boundary_stop_pending.load(Ordering::Acquire) {
            return false;
        }
        let state = self
            .soniox_boundaries
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        state.admission_open && state.generation == generation
    }

    /// Admission fence before each non-preemptible native call. The worker is
    /// single threaded, therefore no more than one boundary native call can be
    /// in flight when stop gives the tail lane priority.
    pub(crate) fn begin_soniox_boundary_native_call(
        &self,
        epoch_sequence: u64,
        generation: u64,
    ) -> bool {
        if self.soniox_boundary_stop_pending.load(Ordering::Acquire) {
            return false;
        }
        let mut state = self
            .soniox_boundaries
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        let admitted = state.admission_open
            && state.active_epoch == Some(epoch_sequence)
            && state.generation == generation
            && !self.soniox_boundary_stop_pending.load(Ordering::Acquire)
            && !state.native_call_in_flight;
        if admitted {
            state.native_call_in_flight = true;
        }
        admitted
    }

    pub(crate) fn end_soniox_boundary_native_call(&self, _epoch_sequence: u64, _generation: u64) {
        self.soniox_boundaries
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .native_call_in_flight = false;
    }

    /// Apply a fully computed boundary result as one mutation batch under the
    /// same guard as retirement. No partially applied boundary can survive a
    /// socket reconnect or manual stop.
    #[cfg(test)]
    pub(crate) fn apply_if_active_soniox_boundary_epoch<T>(
        &self,
        epoch_sequence: u64,
        generation: u64,
        apply: impl FnOnce(&Self) -> T,
    ) -> Option<T> {
        if self.soniox_boundary_stop_pending.load(Ordering::Acquire) {
            return None;
        }
        let state = self
            .soniox_boundaries
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        if !state.admission_open
            || state.active_epoch != Some(epoch_sequence)
            || state.generation != generation
            || self.soniox_boundary_stop_pending.load(Ordering::Acquire)
        {
            return None;
        }
        let result = apply(self);
        drop(state);
        Some(result)
    }

    /// Cooperative fence for a result that acquired the lifecycle guard just
    /// before stop requested retirement. It needs no mutex (and is therefore
    /// safe inside the guarded closure) and prevents expensive later stages.
    pub(crate) fn continue_soniox_boundary_apply(
        &self,
        _epoch_sequence: u64,
        _generation: u64,
    ) -> bool {
        !self.soniox_boundary_stop_pending.load(Ordering::Acquire)
    }

    #[cfg(test)]
    pub(crate) fn soniox_boundary_stop_requested_for_test(&self) -> bool {
        self.soniox_boundary_stop_pending.load(Ordering::Acquire)
    }

    #[cfg(test)]
    pub(crate) fn boundary_debug_snapshot(&self) -> SonioxBoundaryDebugSnapshot {
        let state = self
            .soniox_boundaries
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        SonioxBoundaryDebugSnapshot {
            current_records: state.records.len(),
            pending_high_water: state.pending_high_water,
            accepted_total: state.accepted_total,
        }
    }

    #[cfg(test)]
    pub(crate) fn record_boundary_event_attempt_for_test(&self) {
        self.boundary_event_attempts.fetch_add(1, Ordering::Relaxed);
    }

    #[cfg(test)]
    pub(crate) fn boundary_event_attempts_for_test(&self) -> u64 {
        self.boundary_event_attempts.load(Ordering::Relaxed)
    }

    /// `(rolling local window, bounded boundary planner)` — rows on which each
    /// relabel writer replaced an already-visible speaker name this session.
    #[cfg(test)]
    pub(crate) fn relabel_writer_counts_for_test(&self) -> (u64, u64) {
        (
            self.local_window_writer_relabels.load(Ordering::Relaxed),
            self.boundary_writer_relabels.load(Ordering::Relaxed),
        )
    }

    #[cfg(test)]
    fn exhaust_vendor_epoch_sequence_for_test(&self) {
        self.turn_ledger
            .write()
            .unwrap_or_else(|error| error.into_inner())
            .next_epoch_sequence = u64::MAX - 1;
    }

    #[cfg(test)]
    fn snapshot_boundary_rows_chunked(
        &self,
        job: &crate::speaker_engine::embedding_worker::LocalBoundaryJob,
        cancelled: &dyn BoundaryCancellation,
    ) -> Result<(u64, Vec<BoundaryRowProjection>, usize), SonioxBoundaryCommitError> {
        let expected = self.segments_content_epoch.load(Ordering::Acquire);
        let mut rows = Vec::with_capacity(MAX_SONIOX_BOUNDARY_ROW_DELTAS);
        let mut visits = 0usize;
        let mut index = 0usize;
        loop {
            if cancelled.cancelled() {
                return Err(SonioxBoundaryCommitError::Stopped);
            }
            let chunk_len =
                self.snapshot_boundary_rows_chunk_into(job, expected, index, &mut rows)?;
            visits = visits.saturating_add(chunk_len);
            index = index.saturating_add(chunk_len);
            if chunk_len < 64 {
                break;
            }
        }
        if self.segments_content_epoch.load(Ordering::Acquire) != expected {
            return Err(SonioxBoundaryCommitError::Stale);
        }
        Ok((expected, rows, visits))
    }

    /// Whether the local boundary pass may revisit a row's speaker.
    ///
    /// This is the revision window LUM-0267 asks for, and it already ships.
    /// Local-first attribution is the production default
    /// (`audio::resolve_speaker_identity_source` returns `true` unless an env
    /// or managed value says `vendor`); rows first attributed by the rolling
    /// window carry [`LOCAL_FIRST_WINDOW`]; and a later boundary pass with
    /// better evidence replaces them under [`LOCAL_FIRST_RELABEL`], which
    /// `AUTO_HEAL_REASONS` in `apps/desktop/src/lib/transcript.ts` renders as
    /// an "auto-corrected" marker. Rows are mutable after display — that part
    /// was built.
    ///
    /// Extracted and named because LUM-0267's fraction guard depends on it.
    /// That guard makes a turn whose embedding window is mostly somebody
    /// else's voice decline to name anyone, and declining is only the right
    /// answer if the resulting row can still be claimed later. Both outcomes
    /// it can produce are in this set: a row left with no speaker at all, and
    /// a row carrying the group's `LOCAL_FIRST_WINDOW` verdict. Neither is
    /// final, which is what makes refusing cheap.
    ///
    /// What is deliberately **not** repairable is a vendor-labelled row
    /// (`speechmatics_live`). In vendor-first mode the vendor owns attribution
    /// by configuration, and letting local acoustics overwrite it would invert
    /// the meaning of that setting rather than fix a bug — an owner decision,
    /// not a repair.
    fn row_is_repairable_by_boundary_pass(has_speaker: bool, reason: Option<&str>) -> bool {
        !has_speaker || matches!(reason, Some(LOCAL_FIRST_WINDOW) | Some(LOCAL_FIRST_RELABEL))
    }

    #[cfg(test)]
    pub(crate) fn row_is_repairable_for_test(has_speaker: bool, reason: Option<&str>) -> bool {
        Self::row_is_repairable_by_boundary_pass(has_speaker, reason)
    }

    fn snapshot_boundary_rows_chunk_into(
        &self,
        job: &crate::speaker_engine::embedding_worker::LocalBoundaryJob,
        expected_epoch: u64,
        cursor: usize,
        rows: &mut Vec<BoundaryRowProjection>,
    ) -> Result<usize, SonioxBoundaryCommitError> {
        let segments = self
            .segments
            .read()
            .unwrap_or_else(|error| error.into_inner());
        #[cfg(test)]
        let lock_allocations_before = boundary_commit_allocations::counts();
        if self.segments_content_epoch.load(Ordering::Acquire) != expected_epoch {
            return Err(SonioxBoundaryCommitError::Stale);
        }
        let remaining = segments.len().saturating_sub(cursor);
        let chunk_len = remaining.min(64);
        for offset in 0..chunk_len {
            let row = &segments[cursor + offset];
            let repairable = Self::row_is_repairable_by_boundary_pass(
                row.speaker_id.is_some(),
                row.speaker_update_reason.as_deref(),
            );
            if row.source_attribution_locked
                || !repairable
                || row.end_ms <= job.start_ms
                || row.start_ms >= job.end_ms
            {
                continue;
            }
            if rows.len() >= MAX_SONIOX_BOUNDARY_ROW_DELTAS {
                return Err(SonioxBoundaryCommitError::TooManyRows);
            }
            rows.push(BoundaryRowProjection {
                index: cursor + offset,
                id: FixedBoundaryKey::from_str(&row.id)
                    .map_err(|_| SonioxBoundaryCommitError::Capacity)?,
                start_ms: row.start_ms,
                end_ms: row.end_ms,
                speaker_id: row
                    .speaker_id
                    .as_deref()
                    .map(FixedBoundaryKey::from_str)
                    .transpose()
                    .map_err(|_| SonioxBoundaryCommitError::Capacity)?,
                speaker_revision: row.speaker_revision,
            });
        }
        #[cfg(test)]
        boundary_planner_test_metrics::record_row_lock(lock_allocations_before);
        Ok(chunk_len)
    }

    #[cfg(test)]
    fn snapshot_boundary_timeline_chunked(
        &self,
        cancelled: &dyn BoundaryCancellation,
    ) -> Result<(u64, Vec<BoundarySpanProjection>, usize), SonioxBoundaryCommitError> {
        let expected = self.local_timeline_content_epoch.load(Ordering::Acquire);
        let mut timeline = Vec::with_capacity(LOCAL_TIMELINE_CAP);
        let mut visits = 0usize;
        let mut index = 0usize;
        loop {
            if cancelled.cancelled() {
                return Err(SonioxBoundaryCommitError::Stopped);
            }
            let chunk_len =
                self.snapshot_boundary_timeline_chunk_into(expected, index, &mut timeline)?;
            visits = visits.saturating_add(chunk_len);
            index = index.saturating_add(chunk_len);
            if chunk_len < 64 {
                break;
            }
        }
        if self.local_timeline_content_epoch.load(Ordering::Acquire) != expected {
            return Err(SonioxBoundaryCommitError::Stale);
        }
        Ok((expected, timeline, visits))
    }

    fn snapshot_boundary_timeline_chunk_into(
        &self,
        expected_epoch: u64,
        cursor: usize,
        timeline: &mut Vec<BoundarySpanProjection>,
    ) -> Result<usize, SonioxBoundaryCommitError> {
        let source = self
            .local_timeline
            .read()
            .unwrap_or_else(|error| error.into_inner());
        #[cfg(test)]
        let lock_allocations_before = boundary_commit_allocations::counts();
        if self.local_timeline_content_epoch.load(Ordering::Acquire) != expected_epoch
            || source.len() > LOCAL_TIMELINE_CAP
        {
            return Err(SonioxBoundaryCommitError::Capacity);
        }
        let remaining = source.len().saturating_sub(cursor);
        let chunk_len = remaining.min(64);
        for offset in 0..chunk_len {
            let segment = &source[cursor + offset];
            timeline.push(BoundarySpanProjection {
                start_ms: segment.start_ms,
                end_ms: segment.end_ms,
                cluster_id: FixedBoundaryKey::from_str(&segment.cluster_id)
                    .map_err(|_| SonioxBoundaryCommitError::Capacity)?,
            });
        }
        #[cfg(test)]
        boundary_planner_test_metrics::record_timeline_lock(lock_allocations_before);
        Ok(chunk_len)
    }

    #[cfg(test)]
    pub(crate) fn plan_soniox_boundary_result(
        &self,
        job: crate::speaker_engine::embedding_worker::LocalBoundaryJob,
        inferred: Vec<SonioxBoundaryInference>,
        attempt: u8,
        cancelled: &dyn BoundaryCancellation,
    ) -> Result<SonioxBoundaryApplyPlan, SonioxBoundaryCommitError> {
        let limit = MAX_SONIOX_BOUNDARY_PLANNER_BYTES;
        let input_count = inferred.len();
        let mut fixed_inferred: [Option<SonioxBoundaryInference>; 2] =
            std::array::from_fn(|_| None);
        for (index, inference) in inferred.into_iter().enumerate() {
            let Some(slot) = fixed_inferred.get_mut(index) else {
                return Err(SonioxBoundaryCommitError::Invalid);
            };
            *slot = Some(inference);
        }
        let mut budget = PlannerBudget::for_inputs(
            input_count,
            limit,
            std::mem::size_of::<[Option<SonioxBoundaryInference>; 2]>(),
        )?;
        budget.claim_inputs()?;
        let Some(clock_ms) = self.soniox_boundary_audio_clock_ms() else {
            return Err(SonioxBoundaryCommitError::Invalid);
        };
        if input_count == 0
            || input_count > 2
            || !self.is_soniox_boundary_job_current(&job, clock_ms)
        {
            return Err(SonioxBoundaryCommitError::Invalid);
        }
        let transition_epoch = self.speaker_state_transition_epoch.load(Ordering::Acquire);
        if transition_epoch & 1 == 1 || transition_epoch == u64::MAX {
            return Err(SonioxBoundaryCommitError::Stale);
        }
        budget.claim_engine()?;
        let engine_inputs = fixed_inferred.map(|inference| {
            inference.map(|inference| BoundaryEmbeddingInput {
                embedding: inference.embedding,
                padded: inference.padded,
            })
        });
        let engine_plan = self
            .engine
            .plan_local_boundary_assignments(engine_inputs, cancelled)
            .map_err(|error| match error {
                BoundaryPlanError::Cancelled => SonioxBoundaryCommitError::Stopped,
                BoundaryPlanError::OverCapacity | BoundaryPlanError::UnsupportedEmbedding => {
                    SonioxBoundaryCommitError::Capacity
                }
                BoundaryPlanError::RevisionExhausted => SonioxBoundaryCommitError::Stale,
            })?;
        let result_keys = engine_plan.result_cluster_ids();
        budget.claim_snapshots()?;
        let (segments_epoch, rows, row_visits) =
            self.snapshot_boundary_rows_chunked(&job, cancelled)?;
        let (timeline_epoch, projected_timeline, timeline_visits) =
            self.snapshot_boundary_timeline_chunked(cancelled)?;
        if self.speaker_state_transition_epoch.load(Ordering::Acquire) != transition_epoch {
            return Err(SonioxBoundaryCommitError::Stale);
        }
        budget.claim_assembly()?;
        Self::assemble_soniox_boundary_plan(
            job,
            fixed_inferred,
            attempt,
            transition_epoch,
            engine_plan,
            result_keys,
            segments_epoch,
            rows,
            row_visits,
            timeline_epoch,
            projected_timeline,
            timeline_visits,
            cancelled,
            budget.reserved_bytes(),
        )
    }

    pub(crate) fn plan_soniox_boundary_result_weak(
        cancellation: &BoundaryPlanCancellation,
        job: crate::speaker_engine::embedding_worker::LocalBoundaryJob,
        inferred: [Option<SonioxBoundaryInference>; 2],
        attempt: u8,
        mut budget: PlannerBudget,
    ) -> Result<SonioxBoundaryApplyPlan, SonioxBoundaryCommitError> {
        if inferred.iter().all(Option::is_none) || cancellation.cancelled() {
            return Err(SonioxBoundaryCommitError::Invalid);
        }
        budget.claim_engine()?;
        let session = cancellation
            .upgrade_current()
            .ok_or(SonioxBoundaryCommitError::Stopped)?;
        #[cfg(test)]
        let meeting_id = session.meeting_id().to_string();
        let Some(clock_ms) = session.soniox_boundary_audio_clock_ms() else {
            return Err(SonioxBoundaryCommitError::Invalid);
        };
        if !session.is_soniox_boundary_job_current(&job, clock_ms) {
            return Err(SonioxBoundaryCommitError::Invalid);
        }
        let transition_epoch = session
            .speaker_state_transition_epoch
            .load(Ordering::Acquire);
        if transition_epoch & 1 == 1 || transition_epoch == u64::MAX {
            return Err(SonioxBoundaryCommitError::Stale);
        }
        let segments_epoch = session.segments_content_epoch.load(Ordering::Acquire);
        let timeline_epoch = session.local_timeline_content_epoch.load(Ordering::Acquire);
        let engine_projection = session.engine.snapshot_local_boundary_candidates();
        let match_threshold = session.engine.boundary_match_threshold();
        drop(session);
        let engine_inputs = inferred.map(|inference| {
            inference.map(|inference| BoundaryEmbeddingInput {
                embedding: inference.embedding,
                padded: inference.padded,
            })
        });
        let engine_plan = SpeakerEngine::plan_local_boundary_assignments_from_projection(
            engine_projection.map_err(|error| match error {
                BoundaryPlanError::Cancelled => SonioxBoundaryCommitError::Stopped,
                BoundaryPlanError::OverCapacity | BoundaryPlanError::UnsupportedEmbedding => {
                    SonioxBoundaryCommitError::Capacity
                }
                BoundaryPlanError::RevisionExhausted => SonioxBoundaryCommitError::Stale,
            })?,
            match_threshold,
            engine_inputs,
            cancellation,
            &mut |assignment, library, candidates, input, visits| {
                let session = cancellation
                    .upgrade_current()
                    .ok_or(BoundaryPlanError::Cancelled)?;
                session.engine.boundary_library_eligibility(
                    assignment,
                    library,
                    candidates,
                    input,
                    visits,
                    cancellation,
                )
            },
        )
        .map_err(|error| match error {
            BoundaryPlanError::Cancelled => SonioxBoundaryCommitError::Stopped,
            BoundaryPlanError::OverCapacity | BoundaryPlanError::UnsupportedEmbedding => {
                SonioxBoundaryCommitError::Capacity
            }
            BoundaryPlanError::RevisionExhausted => SonioxBoundaryCommitError::Stale,
        })?;
        let result_keys = engine_plan.result_cluster_ids();
        #[cfg(test)]
        if crate::speaker_engine::embedding_worker::pause_boundary_planning_for_test(
            &meeting_id,
            crate::speaker_engine::embedding_worker::BoundaryPlanningPause::AfterEngineProjection,
            cancellation,
        ) {
            return Err(SonioxBoundaryCommitError::Stopped);
        }

        budget.claim_snapshots()?;
        let mut rows = Vec::with_capacity(MAX_SONIOX_BOUNDARY_ROW_DELTAS);
        let mut row_visits = 0usize;
        let mut row_cursor = 0usize;
        loop {
            let session = cancellation
                .upgrade_current()
                .ok_or(SonioxBoundaryCommitError::Stopped)?;
            let chunk_len = session.snapshot_boundary_rows_chunk_into(
                &job,
                segments_epoch,
                row_cursor,
                &mut rows,
            )?;
            drop(session);
            row_visits = row_visits.saturating_add(chunk_len);
            row_cursor = row_cursor.saturating_add(chunk_len);
            #[cfg(test)]
            if crate::speaker_engine::embedding_worker::pause_boundary_planning_for_test(
                &meeting_id,
                crate::speaker_engine::embedding_worker::BoundaryPlanningPause::AfterRowChunk,
                cancellation,
            ) {
                return Err(SonioxBoundaryCommitError::Stopped);
            }
            if cancellation.cancelled() {
                return Err(SonioxBoundaryCommitError::Stopped);
            }
            if chunk_len < 64 {
                break;
            }
        }

        let mut projected_timeline = Vec::with_capacity(LOCAL_TIMELINE_CAP);
        let mut timeline_visits = 0usize;
        let mut timeline_cursor = 0usize;
        loop {
            let session = cancellation
                .upgrade_current()
                .ok_or(SonioxBoundaryCommitError::Stopped)?;
            let chunk_len = session.snapshot_boundary_timeline_chunk_into(
                timeline_epoch,
                timeline_cursor,
                &mut projected_timeline,
            )?;
            drop(session);
            timeline_visits = timeline_visits.saturating_add(chunk_len);
            timeline_cursor = timeline_cursor.saturating_add(chunk_len);
            #[cfg(test)]
            if crate::speaker_engine::embedding_worker::pause_boundary_planning_for_test(
                &meeting_id,
                crate::speaker_engine::embedding_worker::BoundaryPlanningPause::AfterTimelineChunk,
                cancellation,
            ) {
                return Err(SonioxBoundaryCommitError::Stopped);
            }
            if cancellation.cancelled() {
                return Err(SonioxBoundaryCommitError::Stopped);
            }
            if chunk_len < 64 {
                break;
            }
        }
        let session = cancellation
            .upgrade_current()
            .ok_or(SonioxBoundaryCommitError::Stopped)?;
        let transition_is_current = session
            .speaker_state_transition_epoch
            .load(Ordering::Acquire)
            == transition_epoch;
        drop(session);
        if !transition_is_current {
            return Err(SonioxBoundaryCommitError::Stale);
        }

        budget.claim_assembly()?;
        Self::assemble_soniox_boundary_plan(
            job,
            inferred,
            attempt,
            transition_epoch,
            engine_plan,
            result_keys,
            segments_epoch,
            rows,
            row_visits,
            timeline_epoch,
            projected_timeline,
            timeline_visits,
            cancellation,
            budget.reserved_bytes(),
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn assemble_soniox_boundary_plan(
        job: crate::speaker_engine::embedding_worker::LocalBoundaryJob,
        inferred: [Option<SonioxBoundaryInference>; 2],
        attempt: u8,
        transition_epoch: u64,
        engine_plan: BoundaryEnginePlan,
        result_keys: [Option<FixedBoundaryKey>; 2],
        segments_epoch: u64,
        rows: Vec<BoundaryRowProjection>,
        row_visits: usize,
        timeline_epoch: u64,
        mut projected_timeline: Vec<BoundarySpanProjection>,
        timeline_visits: usize,
        cancelled: &dyn BoundaryCancellation,
        reserved_bytes: usize,
    ) -> Result<SonioxBoundaryApplyPlan, SonioxBoundaryCommitError> {
        for input_index in 0..2 {
            let Some(inference) = inferred[input_index] else {
                continue;
            };
            let Some(cluster_id) = result_keys[input_index] else {
                continue;
            };
            if inference.end_ms <= inference.start_ms {
                continue;
            }
            if projected_timeline.len() >= LOCAL_TIMELINE_CAP {
                projected_timeline.remove(0);
            }
            projected_timeline.push(BoundarySpanProjection {
                start_ms: inference.start_ms,
                end_ms: inference.end_ms,
                cluster_id,
            });
        }

        let now = now_ms();
        let mut primitive_visits = engine_plan
            .primitive_visits
            .saturating_add(row_visits)
            .saturating_add(timeline_visits);
        let row_projection_bytes = rows.capacity() * size_of::<BoundaryRowProjection>();
        let (row_deltas, row_delta_count) = Self::plan_boundary_row_deltas(
            rows,
            &projected_timeline,
            result_keys,
            now,
            &mut primitive_visits,
            cancelled,
        )?;
        let mut replacement_timeline = VecDeque::with_capacity(LOCAL_TIMELINE_CAP);
        let mut timeline_string_bytes = 0usize;
        for segment in projected_timeline {
            let cluster_id = segment.cluster_id.as_str().to_string();
            timeline_string_bytes = timeline_string_bytes.saturating_add(cluster_id.capacity());
            replacement_timeline.push_back(LocalSpeakerSegment {
                start_ms: segment.start_ms,
                end_ms: segment.end_ms,
                cluster_id,
            });
        }
        let row_string_bytes = row_deltas
            .iter()
            .flatten()
            .map(|delta| {
                delta.id.capacity()
                    + delta
                        .expected_speaker_id
                        .as_ref()
                        .map_or(0, String::capacity)
                    + delta
                        .replacement_speaker_id
                        .as_ref()
                        .map_or(0, String::capacity)
                    + delta
                        .replacement_reason
                        .as_ref()
                        .map_or(0, String::capacity)
            })
            .sum::<usize>();
        let derived_planner_bytes = engine_plan
            .owned_bytes
            .saturating_add(replacement_timeline.capacity() * size_of::<LocalSpeakerSegment>())
            .saturating_add(timeline_string_bytes)
            .saturating_add(row_projection_bytes)
            .saturating_add(size_of_val(&row_deltas))
            .saturating_add(row_string_bytes);
        if derived_planner_bytes > reserved_bytes
            || reserved_bytes > MAX_SONIOX_BOUNDARY_PLANNER_BYTES
        {
            return Err(SonioxBoundaryCommitError::Capacity);
        }
        Ok(SonioxBoundaryApplyPlan {
            job,
            attempt,
            expected_segments_epoch: segments_epoch,
            expected_timeline_epoch: timeline_epoch,
            expected_transition_epoch: transition_epoch,
            engine_plan,
            replacement_timeline,
            row_deltas,
            row_delta_count,
            notify_updated: true,
            notify_heal: row_delta_count > 0,
            planner_bytes: reserved_bytes,
            primitive_visits,
        })
    }

    /// The bounded boundary planner's relabel writer: which rows this boundary
    /// job would move, and to whom.
    ///
    /// Reached in production from the embedding worker's main loop for every
    /// `WorkerInput::BoundaryPlan` (`embedding_worker.rs:971-1020`), which is
    /// fed by `observe_soniox_boundary` — direct Soniox and **every relayed
    /// vendor**, because `relay.rs` dispatches on the `speaker_boundary` frame
    /// type alone and never on the vendor name.
    ///
    /// Split out of `assemble_soniox_boundary_plan` so this decision can be
    /// driven directly by a test. It could not be before: the replay harness
    /// never constructs a vendor epoch, so `boundary_rx` stays empty for a whole
    /// session and this writer sees zero jobs — measured at 0 firings across
    /// 102.9 s of the reported recording while the other writer fired 11 times.
    /// Every fixture built on that harness was therefore measuring the other
    /// copy of the rule.
    ///
    /// Two asymmetries this writer used to carry, both gone now that the
    /// decision itself lives in [`RowRelabelEvidence`]:
    ///
    /// - it scored by the largest *single* overlapping run, never by summed
    ///   coverage, so two adjacent contexts holding half a row each counted as
    ///   the wider half;
    /// - its candidate set is at most the two clusters resolved from one
    ///   boundary job, and the row's own incumbent need not be among them — so
    ///   it could move a row away from an owner it had never scored. The
    ///   incumbent is now always scored, whether or not the job resolved it.
    ///
    /// Winner *selection* is unchanged and stays largest-single-overlap, which
    /// is what `local_speaker_evidence` does for the other writer; only the
    /// decision to overwrite a name is shared.
    fn plan_boundary_row_deltas(
        rows: Vec<BoundaryRowProjection>,
        projected_timeline: &[BoundarySpanProjection],
        result_keys: [Option<FixedBoundaryKey>; 2],
        now: i64,
        primitive_visits: &mut usize,
        cancelled: &dyn BoundaryCancellation,
    ) -> Result<
        (
            [Option<BoundaryRowDelta>; MAX_SONIOX_BOUNDARY_ROW_DELTAS],
            usize,
        ),
        SonioxBoundaryCommitError,
    > {
        let mut row_deltas: [Option<BoundaryRowDelta>; MAX_SONIOX_BOUNDARY_ROW_DELTAS] =
            std::array::from_fn(|_| None);
        let mut row_delta_count = 0usize;
        for row in rows {
            *primitive_visits = primitive_visits.saturating_add(1);
            if *primitive_visits > MAX_SONIOX_BOUNDARY_PLANNER_VISITS {
                return Err(SonioxBoundaryCommitError::Capacity);
            }
            if (*primitive_visits).is_multiple_of(64) && cancelled.cancelled() {
                return Err(SonioxBoundaryCommitError::Stopped);
            }
            // One accumulator per candidate, both on the stack: the row's own
            // incumbent is scored against each of them whether or not this
            // job's engine plan resolved it.
            let mut best_overlap = [0_i64; 2];
            let mut evidence: [RowRelabelEvidence; 2] = std::array::from_fn(|_| {
                RowRelabelEvidence::for_row(row.start_ms, row.end_ms, row.speaker_id.is_some())
            });
            for segment in projected_timeline {
                *primitive_visits = primitive_visits
                    .checked_add(1)
                    .ok_or(SonioxBoundaryCommitError::Capacity)?;
                if *primitive_visits > MAX_SONIOX_BOUNDARY_PLANNER_VISITS {
                    return Err(SonioxBoundaryCommitError::Capacity);
                }
                if (*primitive_visits).is_multiple_of(64) && cancelled.cancelled() {
                    return Err(SonioxBoundaryCommitError::Stopped);
                }
                #[cfg(test)]
                boundary_planner_test_metrics::record_span_visit();
                let overlap =
                    (row.end_ms.min(segment.end_ms) - row.start_ms.max(segment.start_ms)).max(0);
                for candidate_index in 0..2 {
                    let Some(candidate) = result_keys[candidate_index] else {
                        continue;
                    };
                    let role = if segment.cluster_id == candidate {
                        if overlap > 0 {
                            best_overlap[candidate_index] =
                                best_overlap[candidate_index].max(overlap);
                        }
                        RelabelSpanRole::Challenger
                    } else if row.speaker_id == Some(segment.cluster_id) {
                        RelabelSpanRole::Incumbent
                    } else {
                        RelabelSpanRole::Other
                    };
                    evidence[candidate_index].observe(segment.start_ms, segment.end_ms, role);
                }
            }
            let winner_index = (0..2)
                .filter(|index| result_keys[*index].is_some() && best_overlap[*index] > 0)
                .max_by_key(|index| (best_overlap[*index], *index));
            let Some(winner_index) = winner_index else {
                continue;
            };
            let cluster_id = result_keys[winner_index].expect("winner key");
            if row.speaker_id == Some(cluster_id) {
                continue;
            }
            if !evidence[winner_index].may_replace_visible_speaker() {
                continue;
            }
            if row_delta_count >= MAX_SONIOX_BOUNDARY_ROW_DELTAS {
                return Err(SonioxBoundaryCommitError::TooManyRows);
            }
            row_deltas[row_delta_count] = Some(BoundaryRowDelta {
                index: row.index,
                id: row.id.as_str().to_string(),
                start_ms: row.start_ms,
                end_ms: row.end_ms,
                expected_speaker_id: row.speaker_id.map(|id| id.as_str().to_string()),
                expected_speaker_revision: row.speaker_revision,
                replacement_speaker_id: Some(cluster_id.as_str().to_string()),
                replacement_updated_at: Some(now),
                replacement_reason: Some(if row.speaker_id.is_some() {
                    LOCAL_FIRST_RELABEL.to_string()
                } else {
                    LOCAL_FIRST_WINDOW.to_string()
                }),
            });
            row_delta_count += 1;
        }
        Ok((row_deltas, row_delta_count))
    }

    pub(crate) fn commit_soniox_boundary_plan(
        &self,
        mut plan: SonioxBoundaryApplyPlan,
    ) -> Result<SonioxBoundaryCommitReceipt, SonioxBoundaryCommitError> {
        // The live row attributor owns row speakers; the grid only builds its timeline.
        if self.grid_row_writers_retired() {
            return Err(SonioxBoundaryCommitError::Stopped);
        }
        #[cfg(test)]
        let mut allocation_marks = [0usize; 6];
        #[cfg(test)]
        {
            allocation_marks[0] = boundary_commit_allocations::count();
        }
        // Sole lock order: lifecycle -> stop gate -> sealed engine -> rows -> timeline.
        let lifecycle = self
            .soniox_boundaries
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        let mutation_gate = self
            .soniox_boundary_mutation_gate
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        let Some(clock_ms) = self.soniox_boundary_audio_clock_ms() else {
            return Err(SonioxBoundaryCommitError::Invalid);
        };
        if self.soniox_boundary_stop_pending.load(Ordering::Acquire)
            || !lifecycle.admission_open
            || lifecycle.active_epoch != Some(plan.job.boundary_epoch)
            || lifecycle.generation != plan.job.generation
        {
            return Err(SonioxBoundaryCommitError::Stopped);
        }
        if !Self::valid_soniox_boundary_time(plan.job.cut_ms, clock_ms)
            || plan.expected_transition_epoch & 1 == 1
            || self.speaker_state_transition_epoch.load(Ordering::Acquire)
                != plan.expected_transition_epoch
        {
            return Err(SonioxBoundaryCommitError::Stale);
        }
        let mut engine = self
            .engine
            .prepare_local_boundary_commit(plan.engine_plan)
            .map_err(|error| match error {
                EngineBoundaryCommitError::Stale => SonioxBoundaryCommitError::Stale,
                EngineBoundaryCommitError::Exhausted => SonioxBoundaryCommitError::Stale,
                EngineBoundaryCommitError::Capacity => SonioxBoundaryCommitError::Capacity,
            })?;
        let mut segments = self
            .segments_commit_write(plan.expected_segments_epoch)
            .ok_or(SonioxBoundaryCommitError::Stale)?;
        let mut timeline = self
            .timeline_commit_write(plan.expected_timeline_epoch)
            .ok_or(SonioxBoundaryCommitError::Stale)?;
        if engine.expected_assignment_epoch() == u64::MAX
            || timeline.capacity() < plan.replacement_timeline.len()
            || self.acoustic_status.turns_embedded.load(Ordering::Acquire) == u64::MAX
        {
            return Err(SonioxBoundaryCommitError::Capacity);
        }
        for delta in plan.row_deltas.iter().flatten() {
            let Some(row) = segments.get(delta.index) else {
                return Err(SonioxBoundaryCommitError::Stale);
            };
            if row.id != delta.id
                || row.start_ms != delta.start_ms
                || row.end_ms != delta.end_ms
                || row.speaker_id != delta.expected_speaker_id
                || row.speaker_revision != delta.expected_speaker_revision
                || row.speaker_revision == u64::MAX
            {
                return Err(SonioxBoundaryCommitError::Stale);
            }
        }
        if plan.row_deltas.iter().flatten().count() != plan.row_delta_count {
            return Err(SonioxBoundaryCommitError::Invalid);
        }
        #[cfg(test)]
        {
            allocation_marks[1] = boundary_commit_allocations::count();
        }

        pause_atomic_commit_for_test(&self.meeting_id, 0);
        let engine_output = engine.apply_prevalidated();
        #[cfg(test)]
        let engine_allocation_marks = engine_output.allocation_marks;
        #[cfg(test)]
        {
            allocation_marks[2] = boundary_commit_allocations::count();
        }
        pause_atomic_commit_for_test(&self.meeting_id, 1);
        let mut timeline_garbage = VecDeque::new();
        std::mem::swap(&mut timeline_garbage, &mut *timeline);
        std::mem::swap(&mut *timeline, &mut plan.replacement_timeline);
        #[cfg(test)]
        {
            allocation_marks[3] = boundary_commit_allocations::count();
        }
        pause_atomic_commit_for_test(&self.meeting_id, 2);
        let mut row_garbage: [Option<BoundaryRowGarbage>; MAX_SONIOX_BOUNDARY_ROW_DELTAS] =
            std::array::from_fn(|_| None);
        let mut row_swaps = 0usize;
        for (slot, delta) in plan.row_deltas.iter_mut().enumerate() {
            let Some(mut delta) = delta.take() else {
                continue;
            };
            let row = &mut segments[delta.index];
            // Same distinction the plan itself drew when it chose between
            // LOCAL_FIRST_RELABEL and LOCAL_FIRST_WINDOW: replacing a name a
            // reader could already see is not the same event as naming a row
            // for the first time. Allocation-free, so the sealed commit's
            // zero-allocation contract still measures zero.
            #[cfg(test)]
            let replaced_a_visible_name = row.speaker_id.is_some();
            let old_speaker =
                std::mem::replace(&mut row.speaker_id, delta.replacement_speaker_id.take());
            let old_reason = std::mem::replace(
                &mut row.speaker_update_reason,
                delta.replacement_reason.take(),
            );
            row.speaker_updated_at = delta
                .replacement_updated_at
                .map(|_| self.next_live_update_ms());
            row.speaker_revision += 1;
            row_garbage[slot] = Some(BoundaryRowGarbage {
                _speaker_id: old_speaker,
                _speaker_update_reason: old_reason,
            });
            row_swaps += 1;
            #[cfg(test)]
            if replaced_a_visible_name {
                self.boundary_writer_relabels
                    .fetch_add(1, Ordering::Relaxed);
            }
            pause_atomic_commit_for_test(&self.meeting_id, 3 + row_swaps - 1);
        }
        self.acoustic_status
            .turns_embedded
            .fetch_add(1, Ordering::Release);
        #[cfg(test)]
        {
            allocation_marks[4] = boundary_commit_allocations::count();
        }
        pause_atomic_commit_for_test(&self.meeting_id, 67);
        segments.mark_mutated();
        timeline.mark_mutated();
        let operation_count = engine_output.operation_count;
        let garbage = SonioxBoundaryCommitGarbage {
            _engine: engine_output,
            _timeline: timeline_garbage,
            _rows: row_garbage,
        };
        drop(timeline);
        drop(segments);
        drop(engine);
        drop(mutation_gate);
        drop(lifecycle);
        drop(garbage);
        #[cfg(test)]
        {
            allocation_marks[5] = boundary_commit_allocations::count();
        }
        Ok(SonioxBoundaryCommitReceipt {
            notify_updated: plan.notify_updated,
            notify_heal: plan.notify_heal,
            operation_count,
            row_swaps,
            attempt: plan.attempt,
            #[cfg(test)]
            allocation_marks,
            #[cfg(test)]
            engine_allocation_marks,
        })
    }

    pub fn validated_provider_label<'a>(
        epoch: &VendorEpoch,
        provider_label: Option<&'a str>,
    ) -> Option<&'a str> {
        Self::validated_provider_label_for_vendor(&epoch.vendor, provider_label)
    }

    /// An engine alias for one provider token in one socket. Provider labels
    /// restart after reconnect and may be reused by another vendor, so they
    /// cannot identify a person across epochs. Keep the full digest within
    /// the engine's 64-byte key bound; saved callbacks derive the same key.
    /// Callers without a socket lifecycle retain the legacy raw-label path.
    pub(crate) fn vendor_identity_label(
        epoch: Option<&VendorEpoch>,
        provider_label: Option<&str>,
    ) -> Option<String> {
        use sha2::{Digest, Sha256};

        let Some(epoch) = epoch else {
            return Self::validated_provider_label_for_vendor("legacy", provider_label)
                .map(str::to_string);
        };
        if epoch.sequence == u64::MAX {
            return None;
        }
        let label = Self::validated_provider_label(epoch, provider_label)?;
        let mut digest = Sha256::new();
        digest.update(b"lumen-provider-identity-v1\0");
        digest.update((epoch.vendor.len() as u64).to_le_bytes());
        digest.update(epoch.vendor.as_bytes());
        digest.update(epoch.sequence.to_le_bytes());
        digest.update(label.as_bytes());
        Some(format!("{:x}", digest.finalize()))
    }

    pub fn validated_provider_label_for_vendor<'a>(
        vendor: &str,
        provider_label: Option<&'a str>,
    ) -> Option<&'a str> {
        let label = provider_label?.trim();
        if label.is_empty() || label.len() > 64 || !label.is_ascii() {
            return None;
        }
        let numeric = || label.len() <= 3 && label.bytes().all(|byte| byte.is_ascii_digit());
        let speechmatics_native = || {
            label.strip_prefix('S').is_some_and(|digits| {
                !digits.is_empty()
                    && digits.len() <= 3
                    && digits.bytes().all(|b| b.is_ascii_digit())
            })
        };
        let lumen_wire = || {
            label.strip_prefix("lumen-").is_some_and(|opaque| {
                !opaque.is_empty()
                    && opaque.len() <= 58
                    && opaque.bytes().all(|byte| {
                        byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-'
                    })
            })
        };
        let valid = match vendor {
            "assemblyai" => label.len() <= 2 && label.bytes().all(|b| b.is_ascii_uppercase()),
            "meta" => label.len() <= 3 && label.bytes().all(|b| b.is_ascii_uppercase()),
            "soniox" | "relay" => numeric(),
            "speechmatics" => speechmatics_native() || lumen_wire(),
            "legacy" => label
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_')),
            _ => numeric() || speechmatics_native(),
        };
        valid.then_some(label)
    }

    pub fn provider_turn_evidence_token(
        &self,
        epoch: &VendorEpoch,
        provider_label: Option<&str>,
    ) -> Option<String> {
        self.turn_ledger
            .read()
            .unwrap_or_else(|error| error.into_inner())
            .scoped_provider_turn(epoch, provider_label)
            .map(|turn| turn.opaque_token.to_string())
    }

    pub fn local_candidate_evidence_token(&self, candidate_id: Option<&str>) -> Option<String> {
        let candidate = candidate_id?.trim();
        if candidate.is_empty() || candidate.len() > 128 {
            return None;
        }
        let ledger = self
            .turn_ledger
            .read()
            .unwrap_or_else(|error| error.into_inner());
        Some(ledger.opaque_evidence_token("candidate", 0, candidate))
    }

    /// Reserve immutable membership for a truthful partial hypothesis. An
    /// interval with no provider boundary and no unique acoustic owner stays
    /// neutral/keyless; ambiguous or sweeping evidence also closes any active
    /// reservation so it cannot bleed across a brief interruption.
    pub fn observe_partial_turn(
        &self,
        epoch: &VendorEpoch,
        start_ms: i64,
        end_ms: i64,
        provider_token: Option<&str>,
        local_evidence: LocalRangeEvidence,
    ) -> TurnBinding {
        // Read the timeline before taking the ledger lock: the ledger is the
        // outer lock everywhere else in this module, and taking the timeline
        // under it would invert that order.
        let owner_run_open_since_ms =
            self.local_owner_run_open_at(&local_evidence, start_ms.max(0));
        let another_voice_heard_before =
            self.another_voice_heard_before(&local_evidence, start_ms.max(0));
        let sole_voice_heard =
            self.sole_voice_heard_in(start_ms.max(0), end_ms.max(start_ms.max(0)));
        let timeline_reached_span_end =
            self.local_timeline_has_reached(end_ms.max(start_ms.max(0)));
        let mut ledger = self
            .turn_ledger
            .write()
            .unwrap_or_else(|error| error.into_inner());
        let provider_turn = ledger.scoped_provider_turn(epoch, provider_token);
        ledger.reserve(
            epoch,
            provider_turn,
            &local_evidence,
            start_ms.max(0),
            end_ms.max(start_ms.max(0)),
            ReservationContext {
                allow_unresolved: false,
                owner_run_open_since_ms,
                another_voice_heard_before,
                sole_voice_heard,
                timeline_reached_span_end,
            },
        )
    }

    /// Close every logical turn owned by one socket epoch. Reconnects always
    /// open a new epoch even when the vendor recycles the same raw label.
    pub fn close_epoch_turns(&self, epoch: &VendorEpoch, _reason: &str) {
        let mut ledger = self
            .turn_ledger
            .write()
            .unwrap_or_else(|error| error.into_inner());
        ledger.close_active(epoch.sequence);
        for membership in ledger
            .memberships
            .iter_mut()
            .filter(|membership| membership.epoch_sequence == epoch.sequence)
        {
            membership.closed = true;
        }
    }

    /// Close turns that begin before a truthful provider boundary without
    /// invalidating a future partial already reserved at or after the cut.
    /// Callers must fall back to `close_epoch_turns` when the raw boundary
    /// does not provide a valid timestamp.
    pub fn close_epoch_turns_before(&self, epoch: &VendorEpoch, cut_ms: i64, reason: &str) {
        if cut_ms < 0 {
            self.close_epoch_turns(epoch, reason);
            return;
        }
        let mut ledger = self
            .turn_ledger
            .write()
            .unwrap_or_else(|error| error.into_inner());
        ledger.close_before(epoch.sequence, cut_ms);
    }

    pub fn turn_assignment_reason_for_key(&self, turn_key: &str) -> Option<&'static str> {
        self.segments
            .read()
            .unwrap_or_else(|error| error.into_inner())
            .iter()
            .rev()
            .find(|segment| segment.turn_key.as_deref() == Some(turn_key))
            .map(|segment| segment.turn_assignment_reason.as_str())
    }

    pub fn record_provider_audio_progress(&self, final_audio_ms: i64, total_audio_ms: i64) {
        let mut evidence = self
            .stream_evidence
            .write()
            .unwrap_or_else(|error| error.into_inner());
        if final_audio_ms >= 0 {
            evidence.provider_final_audio_ms = Some(
                evidence
                    .provider_final_audio_ms
                    .unwrap_or(0)
                    .max(final_audio_ms),
            );
        }
        if total_audio_ms >= 0 {
            evidence.provider_total_audio_ms = Some(
                evidence
                    .provider_total_audio_ms
                    .unwrap_or(0)
                    .max(total_audio_ms),
            );
        }
    }

    /// Report the current uplink ring depth (LUM-0090 link 2). The STT send
    /// loops call this every iteration; it is the *only* observer of the audio
    /// that has been captured but not yet handed to the vendor.
    ///
    /// Why this exists: the acoustic tap is fed at drain (LUM-0063), so
    /// `tap.stream_end_ms()` is the *sent* clock, not the capture clock. Every
    /// gauge derived from the tap alone is therefore structurally blind to a
    /// backlogged uplink — which is how a 155 s real delay kept reading as
    /// "4.8–9.0 s of vendor finalization" for weeks.
    pub fn record_uplink_backlog_ms(&self, backlog_ms: i64) {
        let backlog_ms = backlog_ms.max(0);
        self.uplink_backlog_ms.store(backlog_ms, Ordering::Relaxed);
        let mut evidence = self
            .stream_evidence
            .write()
            .unwrap_or_else(|error| error.into_inner());
        if evidence.uplink_backlog_peak_ms.unwrap_or(0) < backlog_ms {
            evidence.uplink_backlog_peak_ms = Some(backlog_ms);
        }
    }

    /// Wall time the uplink has spent blocked awaiting the vendor socket.
    /// Monotonic; the send loop reports a running total.
    pub fn record_uplink_send_blocked_ms(&self, blocked_ms: i64) {
        if blocked_ms <= 0 {
            return;
        }
        let mut evidence = self
            .stream_evidence
            .write()
            .unwrap_or_else(|error| error.into_inner());
        if evidence.uplink_send_blocked_ms.unwrap_or(0) < blocked_ms {
            evidence.uplink_send_blocked_ms = Some(blocked_ms);
        }
    }

    /// Wire clock from the uplink send loop: audio (and bytes) the vendor socket
    /// has **accepted**, as opposed to `sent_audio_ms`, which advances when a
    /// chunk leaves the ring. Monotonic; the send loop reports running totals.
    ///
    /// Persisting both is the LUM-0090 B3 instrument: after a failure the pair
    /// says whether the send loop stopped reading the ring or the socket stopped
    /// taking bytes, without needing the (rotated) desktop log.
    pub fn record_uplink_wire(&self, wire_audio_ms: i64, wire_bytes: i64) {
        let mut evidence = self
            .stream_evidence
            .write()
            .unwrap_or_else(|error| error.into_inner());
        if evidence.uplink_wire_audio_ms.unwrap_or(-1) < wire_audio_ms {
            evidence.uplink_wire_audio_ms = Some(wire_audio_ms.max(0));
        }
        if evidence.uplink_wire_bytes.unwrap_or(-1) < wire_bytes {
            evidence.uplink_wire_bytes = Some(wire_bytes.max(0));
        }
    }

    /// One send-loop iteration that had audio waiting, split by cause
    /// (LUM-0166). See `TranscriptStreamEvidence::uplink_stall_blocked_ms` for
    /// what the pair discriminates and why it is not gated on a threshold.
    ///
    /// Call sites must NOT call this for an idle iteration: with an empty ring
    /// the whole gap is a legitimate wait and would be scored as starvation,
    /// which would bury the signal under the session's idle time.
    pub fn record_uplink_iteration(&self, total_ms: i64, blocked_ms: i64) {
        let total_ms = total_ms.max(0);
        let blocked_ms = blocked_ms.clamp(0, total_ms);
        let starved_ms = total_ms - blocked_ms;
        let mut evidence = self
            .stream_evidence
            .write()
            .unwrap_or_else(|error| error.into_inner());
        evidence.uplink_stall_blocked_ms =
            Some(evidence.uplink_stall_blocked_ms.unwrap_or(0) + blocked_ms);
        evidence.uplink_stall_starved_ms =
            Some(evidence.uplink_stall_starved_ms.unwrap_or(0) + starved_ms);
        if evidence.uplink_stall_peak_ms.unwrap_or(0) < total_ms {
            evidence.uplink_stall_peak_ms = Some(total_ms);
        }
        evidence.uplink_stall_iterations = Some(evidence.uplink_stall_iterations.unwrap_or(0) + 1);
    }

    /// Uncensored percentiles over every committed final this session, or `None`
    /// before the first commit. Nearest-rank, so every value is one a user
    /// actually waited through.
    pub fn commit_latency_distribution(&self) -> Option<CommitLatencyDistribution> {
        let samples = self
            .latency_samples
            .read()
            .unwrap_or_else(|error| error.into_inner());
        if samples.is_empty() {
            return None;
        }
        let mut end_to_end: Vec<i64> = samples.iter().map(|s| s.end_to_end_ms).collect();
        let mut uplink: Vec<i64> = samples.iter().filter_map(|s| s.uplink_backlog_ms).collect();
        drop(samples);
        end_to_end.sort_unstable();
        uplink.sort_unstable();
        Some(CommitLatencyDistribution {
            samples: end_to_end.len(),
            p50_ms: nearest_rank(&end_to_end, 0.50),
            p90_ms: nearest_rank(&end_to_end, 0.90),
            p99_ms: nearest_rank(&end_to_end, 0.99),
            max_ms: *end_to_end.last().unwrap_or(&0),
            uplink_p50_ms: nearest_rank(&uplink, 0.50),
        })
    }

    /// Current uplink backlog in ms, or `None` when no uplink has reported one
    /// (test buffers, batch paths). Never guessed.
    pub fn uplink_backlog_ms(&self) -> Option<i64> {
        match self.uplink_backlog_ms.load(Ordering::Relaxed) {
            value if value < 0 => None,
            value => Some(value),
        }
    }

    /// Number of finalized transcript lines committed so far. A session that
    /// stops with zero here is *dead*, not merely delayed, and must say so.
    pub fn committed_line_count(&self) -> usize {
        self.segments
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .len()
    }

    pub fn record_dropped_audio(&self, dropped_audio_ms: i64, signal: &str) {
        if dropped_audio_ms <= 0 {
            return;
        }
        let mut evidence = self
            .stream_evidence
            .write()
            .unwrap_or_else(|error| error.into_inner());
        // ACCUMULATE, do not `max`. This is "how much audio was lost", not "the
        // largest single loss" — a meeting that sheds 2 s twenty times lost 40 s,
        // and `max` reported 2 s. Decision 0001 deliberately trades losslessness
        // for liveness and names this number as the thing that must stay
        // observable, so under-reporting it hollows out the decision. Every
        // historical `dropped_audio_ms` in a persisted transcript document is a
        // lower bound of unknown tightness for this reason.
        evidence.dropped_audio_ms = evidence.dropped_audio_ms.saturating_add(dropped_audio_ms);
        evidence.completion_state = "incomplete".to_string();
        push_stream_signal(&mut evidence.degradation_signals, signal);
    }

    pub fn note_stream_degradation(&self, signal: &str) {
        let mut evidence = self
            .stream_evidence
            .write()
            .unwrap_or_else(|error| error.into_inner());
        push_stream_signal(&mut evidence.degradation_signals, signal);
    }

    pub fn mark_stream_incomplete(&self, signal: &str) {
        let mut evidence = self
            .stream_evidence
            .write()
            .unwrap_or_else(|error| error.into_inner());
        if evidence.completion_state != "complete" {
            evidence.completion_state = "incomplete".to_string();
        }
        push_stream_signal(&mut evidence.degradation_signals, signal);
    }

    pub fn mark_stream_complete(&self, barrier: &str) {
        let mut evidence = self
            .stream_evidence
            .write()
            .unwrap_or_else(|error| error.into_inner());
        evidence.completion_barrier = Some(barrier.to_string());
        if evidence.dropped_audio_ms == 0 {
            evidence.completion_state = "complete".to_string();
        }
    }

    /// Decompose the speech-end → committed-line delay at the commit seam and
    /// record the peak (LUM-0090). This is the vendor-agnostic seam — direct
    /// Speechmatics, direct Soniox, ElevenLabs and the managed relay all land
    /// here — so one implementation instruments every route.
    ///
    /// Two links are separable here, on one shared audio clock:
    ///
    /// * **link 2, capture → wire** = the uplink ring depth. Audio the user has
    ///   already spoken that has not reached the vendor at all.
    /// * **link 3, wire → vendor final** = `sent_clock − final.end_ms`. The
    ///   vendor's own finalization window plus any relay round trip.
    ///
    /// Their sum is what the user actually waits for. Reporting only link 3 —
    /// which is all this buffer could see before — makes a starved uplink
    /// indistinguishable from a slow vendor, and reads far too low.
    fn record_commit_latency_chain(&self, end_ms: i64) {
        let Some(tap) = self
            .turn_tap
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .as_ref()
            .cloned()
        else {
            return;
        };
        let sent_ms = tap.stream_end_ms();
        // Preserved verbatim so the diagnostics pill and the embedding worker's
        // caption-lag gauge stay on the same scale as before.
        let vendor_lag_ms = self.acoustic_status.record_arrival_lag(sent_ms, end_ms);
        let uplink_backlog_ms = self.uplink_backlog_ms();
        let end_to_end_ms = vendor_lag_ms.saturating_add(uplink_backlog_ms.unwrap_or(0));

        if end_to_end_ms > 0 {
            let mut evidence = self
                .stream_evidence
                .write()
                .unwrap_or_else(|error| error.into_inner());
            if evidence.final_arrival_peak_ms.unwrap_or(0) < end_to_end_ms {
                evidence.final_arrival_peak_ms = Some(end_to_end_ms);
            }
        }

        // Record EVERY observation, not only the ones loud enough to log. The
        // warn gate below censors the record at 2 s, which is why no median has
        // ever been computable for this ticket from shipped instrumentation.
        {
            let mut samples = self
                .latency_samples
                .write()
                .unwrap_or_else(|error| error.into_inner());
            samples.push_back(CommitLatencySample {
                end_to_end_ms,
                uplink_backlog_ms,
            });
            while samples.len() > MAX_LATENCY_SAMPLES {
                samples.pop_front();
            }
        }

        if end_to_end_ms < ARRIVAL_LAG_WARN_MS {
            return;
        }
        match uplink_backlog_ms {
            // Only the sum is attributable to one link or the other, so name the
            // dominant one explicitly rather than leaving the reader to guess.
            Some(backlog_ms) => {
                let dominant = if backlog_ms > vendor_lag_ms {
                    "UPLINK (captured audio has not reached the vendor)"
                } else {
                    "VENDOR (audio delivered; finalization is behind)"
                };
                log::warn!(
                    "[live-final] end-to-end {:.1}s = uplink {:.1}s + vendor {:.1}s \
                     (capture {}ms / sent {}ms / final {}ms) — dominant link: {dominant}",
                    end_to_end_ms as f64 / 1000.0,
                    backlog_ms as f64 / 1000.0,
                    vendor_lag_ms as f64 / 1000.0,
                    sent_ms.saturating_add(backlog_ms),
                    sent_ms,
                    end_ms,
                );
            }
            // No uplink reported a backlog: say so instead of implying zero.
            None => log::warn!(
                "[live-final] vendor lag {:.1}s (sent {}ms vs final {}ms); \
                 uplink backlog unreported, so this is a LOWER BOUND on the delay the user saw",
                vendor_lag_ms as f64 / 1000.0,
                sent_ms,
                end_ms,
            ),
        }
    }

    pub fn stream_evidence_snapshot(&self) -> TranscriptStreamEvidence {
        let mut evidence = self
            .stream_evidence
            .read()
            .unwrap_or_else(|error| error.into_inner())
            .clone();
        if let Some(tap) = self
            .turn_tap
            .read()
            .unwrap_or_else(|error| error.into_inner())
            .as_ref()
        {
            evidence.sent_audio_ms = Some(tap.stream_end_ms().max(0));
        }
        // Fold the uncensored distribution into the durable evidence. Without
        // this the samples die with the process and "what was the median caption
        // lag" stays answerable only by screen-sampling a live run.
        if let Some(distribution) = self.commit_latency_distribution() {
            evidence.final_arrival_p50_ms = Some(distribution.p50_ms);
            evidence.final_arrival_p90_ms = Some(distribution.p90_ms);
            evidence.final_arrival_p99_ms = Some(distribution.p99_ms);
            evidence.final_arrival_samples = Some(distribution.samples as i64);
            evidence.uplink_backlog_p50_ms = Some(distribution.uplink_p50_ms);
        }
        evidence
    }

    /// Enable/disable local-first attribution (LUM-0073a2), resolved once at
    /// session start from managed config. Set before the worker processes turns.
    pub fn set_local_first(&self, on: bool) {
        self.local_first.store(on, Ordering::Relaxed);
    }

    /// Whether local-first attribution is active this session.
    pub fn local_first(&self) -> bool {
        self.local_first.load(Ordering::Relaxed)
    }

    /// Session-frozen interval for the audio-clock local-context scheduler.
    /// This intentionally does not consult the managed config again: a route or
    /// dashboard edit mid-recording must not change which acoustic evidence was
    /// sampled for this meeting.
    pub(crate) fn local_context_advance_ms(&self) -> i64 {
        self.local_context_advance_ms
    }

    /// `i64::MIN` until `claim_local_context_end` records a genuine seed
    /// claim for this session, the seed's own end after that (see the
    /// field's doc). Read by the worker's dispatch to tile the first
    /// on-grid context against the seed instead of session start.
    pub(crate) fn local_context_seed_end_ms(&self) -> i64 {
        self.local_context_seed_end_ms.load(Ordering::Relaxed)
    }

    /// Mark this session as owned by the monotonic audio-clock scheduler.
    /// This is session-scoped and set before the scheduler thread begins, so
    /// no provider final can race it for the cadence frontier.
    pub(crate) fn activate_audio_clock_contexts(&self) {
        self.audio_clock_contexts_active
            .store(true, Ordering::Relaxed);
    }

    /// Re-point a committed text final onto the local speaker timeline
    /// (LUM-0073a2): attribute it to the local cluster with max time-overlap of
    /// its span, independent of the vendor's diarization label. Returns that
    /// local cluster id (so the caller can run acoustic recognition on it to
    /// NAME an enrolled voice), or `None` when local-first is off or no local
    /// segment overlaps yet — in which case the segment keeps its provisional
    /// vendor-label attribution and the caller falls back to the vendor path.
    #[cfg(test)]
    pub fn attribute_segment_to_local_speaker(
        &self,
        segment_id: &str,
        start_ms: i64,
        end_ms: i64,
    ) -> Option<String> {
        if !self.local_first() {
            return None;
        }
        let cluster_id = self.local_speaker_at(start_ms, end_ms)?;
        self.assign_segment_speaker(segment_id, &cluster_id, "local_first");
        Some(cluster_id)
    }

    /// LUM-0103/LUM-0133 diagnostic gate. Attribution failures are invisible after
    /// the fact: a transcript row with no speaker looks identical whether the
    /// embedder produced no acoustic window for that time, or produced one owned
    /// by someone else. Logging every recorded span and every lookup miss makes
    /// the local timeline reconstructable from a replay log.
    ///
    /// Debug builds only, opt-in via `LUMEN_DEBUG_SPEAKER_TIMELINE=1`, and read
    /// once — this sits on the per-word attribution path, so it must not do an
    /// env lookup per call. Emits at `info` because the desktop log plugin pins
    /// its global filter to `Info`, so `debug!` never reaches a sink.
    fn speaker_timeline_debug() -> bool {
        static ENABLED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
        *ENABLED.get_or_init(|| {
            cfg!(debug_assertions)
                && std::env::var("LUMEN_DEBUG_SPEAKER_TIMELINE").as_deref() == Ok("1")
        })
    }

    /// Emit one speaker-timeline debug line.
    ///
    /// Through `log::info!` for the application, which installs a sink, AND
    /// through stderr under `cfg(test)`, which does not. Without the second
    /// half this switch is silent in the harness it exists to be used from: the
    /// replay and the benchmarks all run under `cargo test`, no logger is
    /// initialised there, and every line went nowhere. The documented way to
    /// observe the acoustic timeline produced no output at all, which cost real
    /// time during LUM-0223 before anyone noticed the switch itself was broken.
    fn speaker_timeline_log(line: &str) {
        log::info!("{line}");
        #[cfg(test)]
        eprintln!("{line}");
    }

    /// The same emission, into a sink a test can read. Exists so the dual-sink
    /// behaviour above is asserted rather than assumed; the production path
    /// keeps its `log::info!` and its stderr copy.
    #[cfg(test)]
    fn speaker_timeline_log_into(sink: &mut Vec<String>, line: &str) {
        log::info!("{line}");
        sink.push(line.to_string());
    }

    /// Record one locally-derived single-speaker segment (LUM-0073a1). Called by
    /// the embedding worker for each embedded sub-turn; no-op for empty spans.
    /// Attach the channel-provenance track for this recording (LUM-0277).
    ///
    /// Optional by design. Replays and unit tests drive this buffer directly
    /// with no mixer behind them, and every read below treats an absent track
    /// as "no opinion" rather than as evidence of anything.
    pub fn set_channel_provenance(&self, provenance: Arc<crate::audio::ChannelProvenance>) {
        *self
            .channel_provenance
            .write()
            .unwrap_or_else(|error| error.into_inner()) = Some(provenance);
    }

    fn channel_verdict_for(
        &self,
        start_ms: i64,
        end_ms: i64,
    ) -> Option<crate::audio::ChannelVerdict> {
        let track = self
            .channel_provenance
            .read()
            .unwrap_or_else(|error| error.into_inner());
        track.as_ref()?.verdict_for_range_ms(start_ms, end_ms)
    }

    /// The channel a cluster's observations have consistently arrived on, or
    /// `None` when they have not been consistent enough to say (LUM-0277).
    ///
    /// Deliberately demanding: a supermajority AND a minimum number of
    /// observations. This answer is used to *refuse* attributions, so being
    /// wrong here suppresses a correct row — which is why one stray span on the
    /// other channel is not enough to establish anything, and why a cluster
    /// with a mixed history is left with no affinity at all rather than a
    /// narrow one.
    fn cluster_channel_affinity(&self, cluster_id: &str) -> Option<crate::audio::ChannelVerdict> {
        const MIN_OBSERVATIONS: u32 = 3;
        const SUPERMAJORITY_NUMERATOR: u32 = 4;
        const SUPERMAJORITY_DENOMINATOR: u32 = 5;
        let tally = self
            .cluster_channel_tally
            .read()
            .unwrap_or_else(|error| error.into_inner());
        let (local, remote) = tally.get(cluster_id).copied()?;
        let total = local.checked_add(remote)?;
        if total < MIN_OBSERVATIONS {
            return None;
        }
        if local * SUPERMAJORITY_DENOMINATOR >= total * SUPERMAJORITY_NUMERATOR {
            return Some(crate::audio::ChannelVerdict::Local);
        }
        if remote * SUPERMAJORITY_DENOMINATOR >= total * SUPERMAJORITY_NUMERATOR {
            return Some(crate::audio::ChannelVerdict::Remote);
        }
        None
    }

    /// Record which channel a span arrived on, against the cluster that claimed
    /// it. Only definite verdicts count: overlapping speech and silence say
    /// nothing about whose cluster this is.
    fn tally_cluster_channel(&self, start_ms: i64, end_ms: i64, cluster_id: &str) {
        let verdict = match self.channel_verdict_for(start_ms, end_ms) {
            Some(verdict) => verdict,
            None => return,
        };
        let mut tally = self
            .cluster_channel_tally
            .write()
            .unwrap_or_else(|error| error.into_inner());
        let entry = tally.entry(cluster_id.to_string()).or_insert((0, 0));
        match verdict {
            crate::audio::ChannelVerdict::Local => entry.0 = entry.0.saturating_add(1),
            crate::audio::ChannelVerdict::Remote => entry.1 = entry.1.saturating_add(1),
            crate::audio::ChannelVerdict::Indeterminate => {}
        }
    }

    /// Which verdict `local_range_evidence` reaches for a range, as a plain
    /// tag. For measurement only — the harness needs to tell an ambiguous row
    /// from a thinly-covered one, and the counts alone cannot.
    #[cfg(test)]
    pub fn local_range_evidence_for_test(
        &self,
        start_ms: i64,
        end_ms: i64,
    ) -> LocalRangeEvidenceKind {
        match self.local_range_evidence(start_ms, end_ms) {
            LocalRangeEvidence::Unique(_) => LocalRangeEvidenceKind::Unique,
            LocalRangeEvidence::Ambiguous => LocalRangeEvidenceKind::Ambiguous,
            LocalRangeEvidence::SweepContradiction => LocalRangeEvidenceKind::SweepContradiction,
            LocalRangeEvidence::None => LocalRangeEvidenceKind::None,
        }
    }

    pub fn record_local_speaker_segment(&self, start_ms: i64, end_ms: i64, cluster_id: String) {
        if end_ms <= start_ms || cluster_id.is_empty() {
            return;
        }
        if Self::speaker_timeline_debug() {
            Self::speaker_timeline_log(&format!(
                "[speaker-timeline] record span={start_ms}..{end_ms} ({}ms) cluster={cluster_id}",
                end_ms - start_ms
            ));
        }
        self.tally_cluster_channel(start_ms, end_ms, &cluster_id);
        let mut t = self
            .timeline_write()
            .expect("local timeline content epoch exhausted");
        t.push_back(LocalSpeakerSegment {
            start_ms,
            end_ms,
            cluster_id,
        });
        while t.len() > LOCAL_TIMELINE_CAP {
            t.pop_front();
        }
    }

    /// [`Self::record_local_speaker_segment`], keeping the embedding that
    /// decided the span so the stop-time pass can judge it again against
    /// centroids the whole meeting has informed. See [`RetainedSpanEmbedding`]
    /// and [`Self::reconcile_local_timeline_against_final_centroids`].
    pub fn record_local_speaker_segment_with_embedding(
        &self,
        start_ms: i64,
        end_ms: i64,
        cluster_id: String,
        embedding: Arc<[f32]>,
    ) {
        if end_ms <= start_ms || cluster_id.is_empty() {
            return;
        }
        self.record_local_speaker_segment(start_ms, end_ms, cluster_id);
        // Capped alongside the timeline, and evicted the same way: an embedding
        // whose span has aged out cannot be reconciled onto anything.
        let mut kept = self
            .local_span_embeddings
            .write()
            .unwrap_or_else(|error| error.into_inner());
        kept.push_back(RetainedSpanEmbedding {
            start_ms,
            end_ms,
            embedding,
        });
        while kept.len() > LOCAL_TIMELINE_CAP {
            kept.pop_front();
        }
    }

    /// Record that speech happened here without recording who it belongs to
    /// (see [`UnresolvedLocalSpan`]): the embedding worker calls this instead
    /// of dropping the span outright when a padded turn cleared neither
    /// [`Self::attribute_turn_to_known_voice`] nor
    /// [`Self::attribute_turn_with_cannot_link`]. No-op for an empty span, the
    /// same as [`Self::record_local_speaker_segment`]. Written to its own
    /// store, never to [`Self::local_timeline`] — see [`UnresolvedLocalSpan`]
    /// for why.
    pub fn record_unresolved_local_speaker_segment(&self, start_ms: i64, end_ms: i64) {
        if end_ms <= start_ms {
            return;
        }
        if Self::speaker_timeline_debug() {
            Self::speaker_timeline_log(&format!(
                "[speaker-timeline] record unresolved span={start_ms}..{end_ms} ({}ms)",
                end_ms - start_ms
            ));
        }
        let mut spans = self
            .unresolved_local_spans
            .write()
            .unwrap_or_else(|e| e.into_inner());
        spans.push_back(UnresolvedLocalSpan { start_ms, end_ms });
        while spans.len() > LOCAL_TIMELINE_CAP {
            spans.pop_front();
        }
    }

    /// Whether the unresolved-span store (see
    /// [`Self::record_unresolved_local_speaker_segment`]) holds a span
    /// overlapping `[start_ms, end_ms)`. Exists so evidence that somebody
    /// spoke in an unresolved span is genuinely observable — proving a real
    /// recording apart from a no-op — without that evidence ever being
    /// eligible to answer an owner-selection query the way
    /// [`Self::local_speaker_at`] and [`Self::local_range_evidence`] do.
    /// [`Self::local_timeline`]'s readers never call this: only a caller
    /// deliberately asking "was there evidence, not who" should.
    ///
    /// Not yet called from production: the display-layer consumer is a
    /// separate, owner-gated unit (LUM-0206 U4). Exercised today by
    /// `unresolved_local_speaker_segment_is_recorded_as_evidence_but_never_answers_as_an_identity`.
    #[allow(dead_code)]
    pub fn unresolved_local_speech_at(&self, start_ms: i64, end_ms: i64) -> bool {
        if end_ms <= start_ms {
            return false;
        }
        self.unresolved_local_spans
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .any(|span| span.start_ms < end_ms && span.end_ms > start_ms)
    }

    /// The LOCAL acoustic cluster with the greatest time-overlap of
    /// `[start_ms, end_ms]` (LUM-0073a1) — ties go to the newest observation,
    /// because it supersedes a stale rolling context at the same time range.
    /// This is the basis for attributing a vendor text final to who actually
    /// spoke, independent of the vendor's label.
    /// `None` when no local segment overlaps (silence, or before the first
    /// embedding lands): callers fall back to the vendor label.
    pub fn local_speaker_at(&self, start_ms: i64, end_ms: i64) -> Option<String> {
        let t = self
            .local_timeline
            .read()
            .unwrap_or_else(|e| e.into_inner());
        let resolved =
            Self::local_speaker_evidence(t.iter(), start_ms, end_ms).map(|(id, _, _)| id);
        // A miss is the interesting case: it is the difference between "the
        // embedder produced nothing here" and "it produced a window owned by
        // someone else". Report the timeline's own extent so a replay log shows
        // which it was.
        if resolved.is_none() && Self::speaker_timeline_debug() {
            Self::speaker_timeline_log(&format!(
                "[speaker-timeline] miss query={start_ms}..{end_ms} timeline_len={} extent={:?}",
                t.len(),
                t.front()
                    .zip(t.back())
                    .map(|(first, last)| (first.start_ms, last.end_ms))
            ));
        }
        resolved
    }

    /// The cluster a *fresh* `local_first_window` claim may name, or `None`
    /// when the acoustic timeline has not yet heard enough of the row to say.
    ///
    /// [`Self::local_speaker_at`] answers "who has the most overlap here",
    /// which is the right question once the analysis has covered the row and
    /// the wrong one at the moment the row commits. A vendor final commits as
    /// soon as its words are final; the embedder needs [`MIN_EMBED_TURN_MS`] of
    /// audio plus its own queue before it can have an opinion about the same
    /// span. So at commit time the spans touching a three-second row are
    /// routinely just the tail of the PREVIOUS speaker's run, and max-overlap
    /// hands the row to them on a sliver of evidence -- unopposed, because the
    /// person actually talking has no span here yet to oppose it with.
    ///
    /// That shape is what the LUM-0267 row-level measurement found: the rows
    /// carrying somebody else's name were as long as the correct ones (3 000 ms
    /// median, so not slivers), were stamped by this writer, and mostly carried
    /// the previous speaker's name. Five preceding experiments each asked a
    /// different version of *which* cluster to prefer, and none of them moved
    /// the number, because the right cluster was not yet a candidate.
    ///
    /// So the winner must cover [`MIN_LOCAL_WINDOW_COVERAGE_NUM`] /
    /// [`MIN_LOCAL_WINDOW_COVERAGE_DEN`] of the row before it may name it --
    /// the same bar [`Self::unambiguous_local_speaker_at`] applies at stop
    /// time. Withholding is cheap here in a way it is not at stop time: the row
    /// stays unnamed for the moment, and
    /// [`Self::attribute_segments_to_local_speakers_in_range`] revisits every
    /// row it has not named as soon as the window covering it is embedded, by
    /// which point the evidence exists. The trade is a wrong name now for a
    /// correct one a beat later, which is the preference on record.
    ///
    /// A zero-length row keeps the old answer: there is no fraction of it to
    /// require, and the callers that produce one are not the ones this guards.
    fn local_first_window_candidate(&self, start_ms: i64, end_ms: i64) -> Option<String> {
        let row_ms = end_ms.saturating_sub(start_ms);
        let timeline = self
            .local_timeline
            .read()
            .unwrap_or_else(|e| e.into_inner());
        let evidence = Self::local_speaker_evidence(timeline.iter(), start_ms, end_ms);
        drop(timeline);
        // LUM-0277. The microphone carries one person, so a window it carried
        // has an owner whether or not the embedder managed to place a turn
        // inside it. Every unnamed row measured on both fixtures was this case
        // — no acoustic span at all, nothing for a coverage bar to weigh — and
        // it is unreachable by any amount of clustering work because there is
        // nothing there to cluster.
        //
        // Applied only when exactly one cluster holds the microphone, so a
        // shared room falls back to silence rather than naming a housemate.
        let sole_local = self.sole_local_owner_for(start_ms, end_ms);
        let Some((cluster_id, _observations, overlap_ms)) = evidence else {
            return sole_local;
        };
        // The guarantee, and it applies however well the evidence covers the
        // row: a window one channel carried cannot belong to a cluster whose
        // every observation arrived on the other. Coverage measures how much of
        // the row an overlap explains; it says nothing about whether the
        // explanation is possible. Without this a far-end cluster whose span
        // laps fully across a row the microphone carried takes it outright,
        // which is the shape of "detects another speaker as one speaker".
        if let Some(verdict) = self.channel_verdict_for(start_ms, end_ms) {
            if verdict != crate::audio::ChannelVerdict::Indeterminate
                && self
                    .cluster_channel_affinity(&cluster_id)
                    .is_some_and(|affinity| affinity != verdict)
            {
                return sole_local;
            }
        }
        if row_ms > 0
            && overlap_ms.saturating_mul(MIN_LOCAL_WINDOW_COVERAGE_DEN)
                <= row_ms.saturating_mul(MIN_LOCAL_WINDOW_COVERAGE_NUM)
        {
            // Thin coverage asks "might the rest of this row be somebody
            // else?". On the microphone it cannot be.
            if sole_local.as_deref() == Some(cluster_id.as_str()) {
                return Some(cluster_id);
            }
            // The counterpart of `local_speaker_at`'s miss log: a withhold and
            // a miss are different events and a replay that cannot tell them
            // apart cannot explain an unattributed row.
            if Self::speaker_timeline_debug() {
                Self::speaker_timeline_log(&format!(
                    "[speaker-timeline] withheld query={start_ms}..{end_ms} \
                     winner={cluster_id} covered={overlap_ms}ms of {row_ms}ms"
                ));
            }
            return None;
        }
        Some(cluster_id)
    }

    /// Classify the complete interval without collapsing contradiction into a
    /// generic miss. Turn membership and text-only partials need to distinguish
    /// silence (`None`) from two voices (`Ambiguous`) and a long acoustic run
    /// sweeping across a too-short row (`SweepContradiction`).
    /// When did this owner's speech run open, if it is still open at `start_ms`?
    ///
    /// This separates the two situations the turn ledger cannot otherwise tell
    /// apart when an owner appears on a membership that never had one: the same
    /// person still talking with attribution finally catching up, and somebody
    /// new taking the floor under a vendor label that did not change.
    ///
    /// The evidence is when this owner's own speech run began. Attribution
    /// catching up means the run started well before the final that finally
    /// carries it — the run began when the person began, and only the embedding
    /// arrived late. A genuine handoff means the run began at the final, because
    /// that is the moment the new person started.
    ///
    /// "Well before" is one embedding window, the same
    /// [`MIN_EMBED_TURN_MS`] the rest of this module measures speech against.
    /// A bare "starts earlier" would not survive the jitter between pyannote's
    /// speech boundaries and the vendor's text boundaries, which routinely
    /// disagree by a couple of hundred milliseconds in both directions.
    /// Did the acoustic timeline hear a voice OTHER than the incoming owner in
    /// the embedding context immediately before `start_ms`?
    ///
    /// This is the half of the attribution-lag test that does not depend on the
    /// membership's own extent. Independent review showed why that matters: a
    /// live partial pushes `active.end_ms` to the wall clock, so any bound
    /// measured on the membership's span is unreachable in production and the
    /// lag escape silently stops firing the moment a partial lands between two
    /// finals.
    ///
    /// It cannot see a merged run — when the segmenter folds a short
    /// alternation into one labelled run there is no other voice to find, which
    /// is LUM-0192 and is recorded as the residual risk on this arm. It does
    /// catch every handoff the segmenter actually heard, which is the common
    /// case.
    fn another_voice_heard_before(
        &self,
        local_evidence: &LocalRangeEvidence,
        start_ms: i64,
    ) -> bool {
        let LocalRangeEvidence::Unique(owner) = local_evidence else {
            return false;
        };
        let window_start = start_ms.saturating_sub(DEFAULT_LOCAL_CONTEXT_ADVANCE_MS);
        let timeline = self
            .local_timeline
            .read()
            .unwrap_or_else(|error| error.into_inner());
        timeline.iter().any(|segment| {
            segment.cluster_id != *owner
                && segment.start_ms < start_ms
                && segment.end_ms > window_start
        })
    }

    fn local_owner_run_open_at(
        &self,
        local_evidence: &LocalRangeEvidence,
        start_ms: i64,
    ) -> Option<i64> {
        let LocalRangeEvidence::Unique(owner) = local_evidence else {
            return None;
        };
        let timeline = self
            .local_timeline
            .read()
            .unwrap_or_else(|error| error.into_inner());
        timeline
            .iter()
            .filter(|segment| {
                // Open AT `start_ms`, and nothing more. The caller compares the
                // returned start against the membership's own start, which is
                // the question that matters; an extra "and it began a full
                // embedding window earlier" test only looks reasonable. It made
                // the escape unreachable for a partial, because a partial
                // routinely begins exactly where the membership begins and has
                // nothing to reach back over — which is one of the two ways
                // independent review broke the previous shape of this rule.
                //
                // A run that ENDS on the boundary has stopped, so `end_ms` is
                // strict while `start_ms` is not.
                segment.cluster_id == *owner
                    && segment.start_ms <= start_ms
                    && segment.end_ms > start_ms
            })
            .map(|segment| segment.start_ms)
            .min()
    }

    /// How far the acoustic timeline has actually been analysed, in stream ms.
    ///
    /// This exists to separate two things [`Self::sole_voice_heard_in`] reports
    /// identically and which mean opposite things (LUM-0265):
    ///
    ///   * **the timeline covered this span and heard nobody** — a genuine
    ///     hole. There is no acoustic opinion to have, and never will be.
    ///   * **the timeline has not reached this span yet** — the embedding is
    ///     merely late. An opinion is coming; it has not arrived.
    ///
    /// Both come back `None`, and the reuse rule used to treat both as
    /// permission to fall back to the vendor's token. That is safe for the
    /// first and wrong for the second, because the handoff Soniox and
    /// Speechmatics do not label is exactly the one where the token does not
    /// move — so "no contradiction yet" was being read as "no contradiction".
    ///
    /// Returns `None` when nothing has been analysed at all.
    ///
    /// **It must read both span stores.** `local_timeline` holds only spans the
    /// engine could NAME. Audio it analysed and could not name goes to
    /// [`Self::unresolved_local_spans`] instead, and deliberately so (see
    /// [`UnresolvedLocalSpan`] — keeping unnameable evidence out of the owner
    /// timeline is what stops a sentinel leaking into a transcript row's
    /// `speaker_id`). Asking only the named store would reproduce the exact
    /// conflation this frontier exists to remove, one level down: "the engine
    /// listened here and found nobody it could name" would read as "the engine
    /// has not reached here yet", and the caller would wait for a verdict that
    /// has already been delivered.
    ///
    /// Reading the unresolved store here does not breach its rule. That rule is
    /// about selecting an OWNER; this asks only how far the engine has looked,
    /// which is the one question its own doc comment says a caller may put to
    /// it — "was there evidence, not who".
    fn local_timeline_analysed_to_ms(&self) -> Option<i64> {
        let named = self
            .local_timeline
            .read()
            .unwrap_or_else(|error| error.into_inner())
            .iter()
            .map(|segment| segment.end_ms)
            .max();
        let unresolved = self
            .unresolved_local_spans
            .read()
            .unwrap_or_else(|error| error.into_inner())
            .iter()
            .map(|span| span.end_ms)
            .max();
        // `None` sorts below `Some`, so this is "the later of the two, if
        // either exists".
        named.max(unresolved)
    }

    /// Whether the acoustic timeline has been analysed far enough to have an
    /// opinion about a span ending at `end_ms`.
    ///
    /// Conservative on purpose: an unanalysed timeline answers `false`, which
    /// withholds the vendor-token fallback rather than granting it.
    fn local_timeline_has_reached(&self, end_ms: i64) -> bool {
        self.local_timeline_analysed_to_ms()
            .is_some_and(|analysed_to| analysed_to >= end_ms)
    }

    /// The one voice the acoustic timeline heard inside `[start_ms, end_ms)`,
    /// when it heard exactly one.
    ///
    /// This is deliberately weaker than [`Self::local_range_evidence`], which
    /// additionally demands that voice cover half the span before it will *name*
    /// the span. A stretch of one person's speech that is mostly pause fails
    /// that bar and comes back `None` — which is right for naming a row, and
    /// useless for deciding whether the floor changed. The two questions are not
    /// the same question:
    ///
    ///   "who is this?"        needs coverage. A thin voice may be bleed.
    ///   "did anyone else       needs presence. A thin voice is still the only
    ///    take the floor?"      voice, and hearing nobody else is the evidence.
    ///
    /// Sweeping spans are excluded on exactly the same terms as
    /// `local_range_evidence`, so a coarse run that engulfs a brief span never
    /// counts as having been heard "inside" it. The two functions can therefore
    /// never contradict each other about who was present.
    ///
    /// Returns `None` for an empty span, for silence, and for two or more
    /// voices — every case where the timeline has no single opinion.
    fn sole_voice_heard_in(&self, start_ms: i64, end_ms: i64) -> Option<String> {
        let duration_ms = end_ms.saturating_sub(start_ms);
        if duration_ms <= 0 {
            return None;
        }
        let too_brief_to_decide_itself = duration_ms < MIN_EMBED_TURN_MS;
        let timeline = self
            .local_timeline
            .read()
            .unwrap_or_else(|error| error.into_inner());
        let mut heard: Option<&str> = None;
        for segment in timeline.iter() {
            let overlap_ms = (end_ms.min(segment.end_ms) - start_ms.max(segment.start_ms)).max(0);
            if overlap_ms == 0 {
                continue;
            }
            let sweeps_across = too_brief_to_decide_itself
                && start_ms.saturating_sub(segment.start_ms) >= MIN_EMBED_TURN_MS
                && segment.end_ms.saturating_sub(end_ms) >= MIN_EMBED_TURN_MS;
            if sweeps_across {
                continue;
            }
            match heard {
                Some(current) if current == segment.cluster_id => {}
                Some(_) => return None,
                None => heard = Some(segment.cluster_id.as_str()),
            }
        }
        heard.map(str::to_string)
    }

    pub fn local_range_evidence(&self, start_ms: i64, end_ms: i64) -> LocalRangeEvidence {
        let timeline = self
            .local_timeline
            .read()
            .unwrap_or_else(|error| error.into_inner());
        let admits = self.channel_admits_for(start_ms, end_ms);
        let sole_local = self.sole_local_owner_for(start_ms, end_ms);
        Self::local_range_evidence_over(
            timeline.iter(),
            start_ms,
            end_ms,
            admits.as_ref().map(|f| f as &dyn Fn(&str) -> bool),
            sole_local.as_deref(),
        )
    }

    /// Same rule as [`Self::local_range_evidence`], evaluated against an
    /// already-acquired timeline iterator instead of taking the lock itself.
    ///
    /// Exists for callers that must keep the documented timeline-before-
    /// segments lock order and already hold a timeline snapshot for another
    /// reason -- `finalize_adjacent_unattributed_fragments` snapshots the
    /// timeline before it takes `segments_write()`, and its LUM-0232
    /// vendor-epoch-bridge pass needs this exact classification while that
    /// write lock is held, so it must not re-enter the timeline lock.
    /// A predicate that admits only clusters whose channel history is
    /// compatible with the channel that carried `[start_ms, end_ms)`, or `None`
    /// when provenance has no opinion here (LUM-0277).
    ///
    /// `None` covers three cases that must all behave identically: no mixer
    /// behind this buffer, a window outside the retained track, and
    /// overlapping speech. In every one of them the caller should decide
    /// exactly as it did before this existed.
    /// The single cluster that owns the local microphone, when exactly one
    /// does (LUM-0277).
    ///
    /// There is one person at this machine. That is the whole claim, and it is
    /// what makes a coverage bar unnecessary for a window the microphone
    /// carried: whatever the acoustic timeline failed to cover inside such a
    /// row is either that same person or silence, because nobody else is on
    /// that channel.
    ///
    /// Guarded by "exactly one": two people sharing a room and a microphone is
    /// a real situation, and there the claim is false. When two clusters both
    /// have local affinity this answers `None` and the ordinary bars decide, so
    /// the rule disables itself precisely when its premise stops holding.
    fn sole_local_channel_cluster(&self) -> Option<String> {
        let tally = self
            .cluster_channel_tally
            .read()
            .unwrap_or_else(|error| error.into_inner());
        let ids: Vec<String> = tally.keys().cloned().collect();
        drop(tally);
        let mut sole: Option<String> = None;
        for id in ids {
            if self.cluster_channel_affinity(&id) == Some(crate::audio::ChannelVerdict::Local) {
                if sole.is_some() {
                    return None;
                }
                sole = Some(id);
            }
        }
        sole
    }

    /// [`Self::sole_local_channel_cluster`], but only when the window in
    /// question was itself carried by the microphone. A local-only cluster
    /// says nothing about a window the far end carried.
    fn sole_local_owner_for(&self, start_ms: i64, end_ms: i64) -> Option<String> {
        if self.channel_verdict_for(start_ms, end_ms)? != crate::audio::ChannelVerdict::Local {
            return None;
        }
        self.sole_local_channel_cluster()
    }

    fn channel_admits_for(&self, start_ms: i64, end_ms: i64) -> Option<impl Fn(&str) -> bool + '_> {
        let verdict = self.channel_verdict_for(start_ms, end_ms)?;
        if verdict == crate::audio::ChannelVerdict::Indeterminate {
            return None;
        }
        Some(move |cluster_id: &str| {
            self.cluster_channel_affinity(cluster_id)
                .is_none_or(|affinity| affinity == verdict)
        })
    }

    fn local_range_evidence_over<'a>(
        timeline: impl Iterator<Item = &'a LocalSpeakerSegment>,
        start_ms: i64,
        end_ms: i64,
        channel_admits: Option<&dyn Fn(&str) -> bool>,
        // The cluster that solely owns the microphone, when the window the
        // caller is asking about was carried by it. `None` everywhere else.
        sole_local_owner: Option<&str>,
    ) -> LocalRangeEvidence {
        let duration_ms = end_ms.saturating_sub(start_ms);
        if duration_ms <= 0 {
            return LocalRangeEvidence::None;
        }
        let too_brief_to_decide_itself = duration_ms < MIN_EMBED_TURN_MS;
        let mut candidates: HashMap<&str, i64> = HashMap::new();
        let mut swept = false;
        for segment in timeline {
            let overlap_ms = (end_ms.min(segment.end_ms) - start_ms.max(segment.start_ms)).max(0);
            if overlap_ms == 0 {
                continue;
            }
            let sweeps_across = too_brief_to_decide_itself
                && start_ms.saturating_sub(segment.start_ms) >= MIN_EMBED_TURN_MS
                && segment.end_ms.saturating_sub(end_ms) >= MIN_EMBED_TURN_MS;
            if sweeps_across {
                swept = true;
                continue;
            }
            candidates
                .entry(segment.cluster_id.as_str())
                .and_modify(|coverage| *coverage = (*coverage).max(overlap_ms))
                .or_insert(overlap_ms);
        }
        // LUM-0277. Which channel carried this window is a fact, not a
        // similarity score, and it is the one piece of evidence here that does
        // not degrade when the audio does. Used only to REMOVE candidates that
        // cannot be right: a row the microphone carried cannot belong to a
        // cluster every observation of which arrived from the far end. It never
        // adds a candidate and never lowers a bar, so it cannot manufacture an
        // owner — it can only stop the engine being confused by one it already
        // had reason to doubt.
        //
        // Silence and overlapping speech both read as `Indeterminate` and are
        // skipped: two people talking at once is exactly when the channels stop
        // separating, and pretending otherwise there would be the guess this is
        // built to avoid.
        if candidates.len() > 1 {
            if let Some(admits) = channel_admits {
                candidates.retain(|cluster_id, _| admits(cluster_id));
            }
        }
        if candidates.len() > 1 {
            return LocalRangeEvidence::Ambiguous;
        }
        if let Some((owner, coverage_ms)) = candidates.into_iter().next() {
            if coverage_ms.saturating_mul(2) >= duration_ms {
                return LocalRangeEvidence::Unique(owner.to_string());
            }
            // LUM-0277. The coverage bar asks "might the rest of this row be
            // somebody else?", and on the local microphone the answer is no:
            // there is one person at this machine, so the uncovered remainder
            // is either them or silence. This is not the bar being lowered —
            // it is a different question being answerable, and only where the
            // premise holds. `sole_local_owner` is `None` the moment two
            // clusters share the microphone, and the ordinary bar decides then.
            if let Some(sole) = sole_local_owner {
                if sole == owner {
                    return LocalRangeEvidence::Unique(owner.to_string());
                }
            }
            return LocalRangeEvidence::None;
        }
        if swept {
            return LocalRangeEvidence::SweepContradiction;
        }
        // LUM-0277. No acoustic span covers this row at all — the case that
        // accounts for every unnamed row on both fixtures, and the one neither
        // a coverage bar nor a better cluster decision can reach, because there
        // is nothing here to decide between.
        //
        // Provenance can answer it, and only here does it answer alone: the
        // microphone carried this window, and one person is at this machine.
        // That is not an inference from similarity, it is where the sound came
        // from. The engine failing to embed a turn does not make the owner of
        // the channel any less certain.
        //
        // Still bounded by the same premise as everywhere else — `None` the
        // moment two clusters share the microphone — so a shared room falls
        // back to saying nothing rather than naming the wrong housemate.
        if let Some(sole) = sole_local_owner {
            return LocalRangeEvidence::Unique(sole.to_string());
        }
        LocalRangeEvidence::None
    }

    /// Find the strongest single overlapping observation, preferring recency
    /// on equal coverage, and report how many windows support its cluster.
    /// Counting observations is used only as rewrite hysteresis; summing their
    /// overlap would let a long-running speaker's many old windows drown out a
    /// brief real speaker (caught by the labelled `fuzfh` native replay).
    ///
    /// **On the tie-break (LUM-0163).** `overlap >= *amount` means the *latest
    /// recorded* entry wins an equal-coverage tie. That is only defensible when
    /// contexts are scheduled in time order and do not overlap, which the audio
    /// clock guarantees: consecutive ends are exactly one cadence apart and each
    /// context spans `[end − cadence, end]`. Before LUM-0163 every vendor final
    /// ≥ `MIN_EMBED_TURN_MS` also added an off-grid context, so ties were common
    /// and "latest recorded" meant *whichever async embedding
    /// job happened to finish last*, which is not a choice at all.
    ///
    /// One deliberate overlap survives: the stop-time tail
    /// (`drain_embedding_pipeline`) enqueues a context at the audio end without
    /// going through `claim_local_context_end`, so it can overlap the last grid
    /// context. It is applied through the priority queue during stop, after the
    /// FIFO grid work, so it is the newest entry and wins the tie — the freshest
    /// acoustic evidence for the final turn, which is the point of scheduling
    /// it. That is one context per session, at a known position, not a race.
    ///
    /// **A run that only sweeps across a brief row is not evidence about that
    /// row (LUM-0193).** Overlap used to be compared against other overlaps and
    /// never against the row's own length, so the widest single-speaker run
    /// always won a row it merely contained. That is the interjection case
    /// exactly: the segmenter merges short alternations into one run, measured
    /// here rather than assumed — `scripts/der-shortturn-benchmark.sh 2.0 10`
    /// turns ten alternating 2 s turns into **3** pipeline runs on this tree
    /// (DER 52.24 %, B³-F1 0.714 at the shipped 0.40). The interior of a long
    /// run is therefore the one place a second voice is known to hide, and
    /// max-overlap answered it with the loudest possible confidence.
    ///
    /// So a row shorter than [`MIN_EMBED_TURN_MS`] — too short for the
    /// segmenter to have decided anything about on its own — refuses a run that
    /// carries a further full embeddable turn of its own speech on *both* sides
    /// of it: that run's identity was decided by speech the row does not
    /// contain. The honest answer is `None`, a visibly unknown row a reader can
    /// correct, instead of a name put in somebody's mouth.
    ///
    /// Deliberately narrow in three ways, because this feeds the live commit
    /// path (`push_final_segment`) and unattributed time counts as a miss:
    /// - it only ever removes a candidate, so it can neither invent nor rename
    ///   a speaker;
    /// - a run reaching or crossing either end of the row still wins it, so a
    ///   brief row continuing a turn from that turn's own edge is untouched;
    /// - a narrower run that actually matches the row now beats the wide one,
    ///   which is a repair and not a refusal.
    ///
    /// Tried and rejected: refusing on containment alone, with no length
    /// comparison. `local_speaker_timeline_attributes_by_max_overlap` pins an
    /// 800 ms row 100 ms inside a 1 s run and a 3 s row 1 s inside a 5 s run —
    /// both contained, both right — so containment on its own throws away
    /// answers that were correct. `observations` still counts the sweeping run:
    /// it is the rewrite hysteresis that
    /// `attribute_segments_to_local_speakers_in_range` reads, and shrinking it
    /// would let one late window churn a row that had already settled.
    ///
    /// The third element of the answer is how many milliseconds of the row the
    /// winner actually covers. A caller deciding a row the analysis may not
    /// have reached yet needs that number: "the most overlap of anyone" and
    /// "enough of this row to name it" are different claims, and only the
    /// second is safe at commit time. See
    /// [`Self::local_first_window_candidate`].
    fn local_speaker_evidence<'a>(
        timeline: impl Iterator<Item = &'a LocalSpeakerSegment>,
        start_ms: i64,
        end_ms: i64,
    ) -> Option<(String, usize, i64)> {
        let row_ms = end_ms.saturating_sub(start_ms);
        let too_brief_to_decide_itself = row_ms > 0 && row_ms < MIN_EMBED_TURN_MS;
        let mut observations: HashMap<&str, usize> = HashMap::new();
        // Clipped spans per cluster, unioned below. Summing them is wrong the
        // moment one cluster has two spans covering the same audio, which the
        // paced lane produces routinely: the boundary planner re-analyses a
        // region and writes its own span beside the rolling window's. Two A
        // spans over a 1 200 ms row summed to 1 772 ms — 148% of the row — and
        // a coverage bar reading that number is not a bar at all.
        let mut spans_by_cluster: HashMap<&str, Vec<(i64, i64)>> = HashMap::new();
        // LUM-0267: overlap is accumulated PER CLUSTER, not compared per span.
        //
        // This used to keep a single running best over individual spans, so a
        // row overlapping one cluster across two spans of 400 ms lost to
        // another cluster's single 600 ms span — even though the first owns
        // 800 ms of the row and the second only 600. The acoustic timeline
        // fragments a person's speech routinely (one span per embedding
        // context, plus a fresh span either side of every pause), so the true
        // owner was the one systematically disadvantaged, and the longer a
        // person spoke inside a row the more spans they were split into.
        //
        // Measured on the meeting-shaped live replay: rows carrying somebody
        // else's name fell from 23.3% to the figure recorded on the harness
        // leg, with no change in rows left unnamed.
        // Value is (total overlap, index of the last span that contributed).
        // The index is what keeps ties deterministic — see below.
        let mut overlap_by_cluster: HashMap<&str, (i64, usize)> = HashMap::new();
        for (position, seg) in timeline.enumerate() {
            #[cfg(test)]
            boundary_planner_test_metrics::record_span_visit();
            let overlap = (end_ms.min(seg.end_ms) - start_ms.max(seg.start_ms)).max(0);
            if overlap > 0 {
                *observations.entry(seg.cluster_id.as_str()).or_default() += 1;
                let sweeps_across = too_brief_to_decide_itself
                    && start_ms.saturating_sub(seg.start_ms) >= MIN_EMBED_TURN_MS
                    && seg.end_ms.saturating_sub(end_ms) >= MIN_EMBED_TURN_MS;
                if sweeps_across {
                    continue;
                }
                spans_by_cluster
                    .entry(seg.cluster_id.as_str())
                    .or_default()
                    .push((start_ms.max(seg.start_ms), end_ms.min(seg.end_ms)));
                let entry = overlap_by_cluster
                    .entry(seg.cluster_id.as_str())
                    .or_insert((0, position));
                entry.1 = position;
            }
        }
        // Ties keep the previous behaviour — the later span in timeline order
        // wins — because the timeline is append-ordered and the newest
        // observation is what the old rule preferred.
        //
        // Ordering by the recorded position rather than by iteration order is
        // not a detail: `overlap_by_cluster` is a HashMap, so iterating it to
        // settle a tie would pick a different winner between runs. The first
        // version of this change did exactly that and
        // `a_relabel_is_reported_differently_from_a_first_attribution` caught
        // it — two clusters with 10 000 ms each, and a coin flip deciding which
        // name the reader sees.
        for (cluster, (total, _)) in overlap_by_cluster.iter_mut() {
            if let Some(spans) = spans_by_cluster.get_mut(cluster) {
                *total = union_ms(spans);
            }
        }
        let best = overlap_by_cluster
            .iter()
            .max_by(|(_, (a_total, a_pos)), (_, (b_total, b_pos))| {
                a_total.cmp(b_total).then_with(|| a_pos.cmp(b_pos))
            })
            .map(|(id, (total, _))| (*id, *total));
        best.map(|(id, overlap_ms)| {
            (
                id.to_string(),
                observations.get(id).copied().unwrap_or(0),
                overlap_ms,
            )
        })
    }

    /// Stop-time repair is stricter than the live max-overlap lookup: every
    /// overlapping acoustic observation must agree on one cluster, and that
    /// cluster must cover at least half of the text-final span. Otherwise the
    /// row is a real turn boundary and remains explicitly unknown.
    fn unambiguous_local_speaker_at<'a>(
        timeline: impl Iterator<Item = &'a LocalSpeakerSegment>,
        start_ms: i64,
        end_ms: i64,
    ) -> Option<String> {
        let duration_ms = end_ms.saturating_sub(start_ms);
        if duration_ms <= 0 {
            return None;
        }
        let mut candidate: Option<&str> = None;
        // Accumulated, not the largest single span. The acoustic timeline
        // splits one person's speech across a span per embedding context plus a
        // fresh one after every pause, so comparing the biggest single span
        // against the row systematically understates whoever spoke longest —
        // the same defect `local_speaker_evidence` carried until LUM-0267, in a
        // function that had unanimity to hide it: two 400 ms spans of the one
        // voice present covered 800 ms of a 1 000 ms row and were refused on
        // the strength of 400.
        let mut clipped: Vec<(i64, i64)> = Vec::new();
        for segment in timeline {
            let overlap_ms = (end_ms.min(segment.end_ms) - start_ms.max(segment.start_ms)).max(0);
            if overlap_ms == 0 {
                continue;
            }
            if candidate.is_some_and(|speaker| speaker != segment.cluster_id) {
                return None;
            }
            candidate = Some(segment.cluster_id.as_str());
            clipped.push((start_ms.max(segment.start_ms), end_ms.min(segment.end_ms)));
        }
        let covered_ms = union_ms(&mut clipped);
        if covered_ms.saturating_mul(MIN_LOCAL_WINDOW_COVERAGE_DEN)
            <= duration_ms.saturating_mul(MIN_LOCAL_WINDOW_COVERAGE_NUM)
        {
            return None;
        }
        candidate.map(ToString::to_string)
    }

    /// Complete-timeline repair for a row no live writer would name: the one
    /// cluster that both covers the row and clearly out-covers every other.
    ///
    /// [`Self::unambiguous_local_speaker_at`] asks for unanimity -- one voice
    /// heard inside the row and no other, at all. That is the right bar while
    /// the timeline is still filling in, because a second voice appearing later
    /// could overturn the answer. It is the wrong bar once the drain has
    /// completed and the timeline is whole, and it fails on exactly the rows
    /// that need repair most: a row sitting on a real turn boundary carries the
    /// outgoing speaker's last 100 ms alongside the incoming speaker's 2 500,
    /// and unanimity refuses it on the strength of the 100.
    ///
    /// So this asks for dominance instead of purity. The winner must still
    /// cover half the row -- the same coverage bar, unchanged -- and must also
    /// hold at least twice as much of it as the runner-up. A genuine boundary
    /// row, split anywhere near evenly, fails the second test and stays
    /// unknown; a row that is one person's speech with somebody else's tail on
    /// it passes both, which is the answer a reader would give.
    ///
    /// Only ever called where the timeline is complete. On a partial timeline
    /// this would be the commit-time mistake in a different costume: dominance
    /// over the spans that happen to exist yet is not dominance.
    fn dominant_local_speaker_at<'a>(
        timeline: impl Iterator<Item = &'a LocalSpeakerSegment>,
        start_ms: i64,
        end_ms: i64,
    ) -> Option<String> {
        let duration_ms = end_ms.saturating_sub(start_ms);
        if duration_ms <= 0 {
            return None;
        }
        // Accumulated per cluster for the same reason `local_speaker_evidence`
        // does it: the acoustic timeline splits one person's speech across a
        // span per embedding context, so comparing individual spans
        // systematically understates whoever spoke longest.
        let mut spans: HashMap<&str, Vec<(i64, i64)>> = HashMap::new();
        for segment in timeline {
            let overlap_ms = (end_ms.min(segment.end_ms) - start_ms.max(segment.start_ms)).max(0);
            if overlap_ms > 0 {
                spans
                    .entry(segment.cluster_id.as_str())
                    .or_default()
                    .push((start_ms.max(segment.start_ms), end_ms.min(segment.end_ms)));
            }
        }
        // Unioned, not summed — see `union_ms`.
        let covered: HashMap<&str, i64> = spans
            .into_iter()
            .map(|(cluster, mut clipped)| (cluster, union_ms(&mut clipped)))
            .collect();
        // Sorted by (coverage, cluster id) so the winner never depends on
        // HashMap iteration order -- the same non-determinism trap
        // `local_speaker_evidence` documents, which a test caught there once
        // already.
        let mut ranked: Vec<(&str, i64)> = covered.into_iter().collect();
        ranked.sort_by(|(a_id, a_ms), (b_id, b_ms)| b_ms.cmp(a_ms).then_with(|| a_id.cmp(b_id)));
        let (winner, winner_ms) = *ranked.first()?;
        if winner_ms.saturating_mul(MIN_LOCAL_WINDOW_COVERAGE_DEN)
            <= duration_ms.saturating_mul(MIN_LOCAL_WINDOW_COVERAGE_NUM)
        {
            return None;
        }
        let runner_up_ms = ranked.get(1).map_or(0, |(_, ms)| *ms);
        if winner_ms < runner_up_ms.saturating_mul(2) {
            return None;
        }
        Some(winner.to_string())
    }

    /// Shared acoustic-engine status handle for the embedding worker (LUM-0073c).
    pub fn acoustic_status_arc(
        &self,
    ) -> Arc<crate::speaker_engine::embedding_worker::AcousticEngineStatus> {
        Arc::clone(&self.acoustic_status)
    }

    /// Snapshot of acoustic-engine liveness for the diagnostic surface: is the
    /// pipeline actually running on this device, how many turns has it embedded,
    /// and how many enrolled voices are loaded.
    pub fn acoustic_diagnostics(
        &self,
    ) -> crate::speaker_engine::embedding_worker::AcousticDiagnostics {
        self.acoustic_status.snapshot(self.engine.profile_count())
    }

    /// Attach the acoustic embedding pipeline (called once at session start).
    pub fn attach_embedding_pipeline(
        &self,
        sender: crate::speaker_engine::embedding_worker::EmbeddingJobSender,
    ) {
        *self
            .embedding_jobs
            .write()
            .unwrap_or_else(|e| e.into_inner()) = Some(sender);
    }

    /// Queue one local acoustic context from the STT audio clock, independent
    /// of when a vendor emits a final. A provider may hold its first final
    /// until it spans two people; using that final as the only wake-up then
    /// leaves the outgoing speaker with no local evidence and merges the two
    /// turns in the persisted transcript.
    pub(crate) fn enqueue_local_context_at(&self, end_ms: i64) -> bool {
        if !self.local_first() || end_ms <= 0 {
            return false;
        }
        let sender = self
            .embedding_jobs
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        let Some(sender) = sender else {
            return false;
        };
        if !self.claim_local_context_end(end_ms) {
            return false;
        }
        sender.enqueue_local_cadence(end_ms);
        true
    }

    /// Complete local acoustic attribution before the recording snapshot is
    /// persisted. The final tail context covers audio captured after the last
    /// vendor final, then a worker barrier waits on the background finalize
    /// thread only. A timeout remains fail-open for transcript text.
    pub fn drain_embedding_pipeline(&self, timeout: Duration) -> bool {
        let sender = self
            .embedding_jobs
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        let Some(sender) = sender else {
            if self.local_first() {
                self.retire_soniox_boundaries_for_stop();
            }
            let rows_complete = self.finish_row_attribution(timeout);
            self.acoustic_finalized.store(true, Ordering::Relaxed);
            return rows_complete;
        };

        let deadline = std::time::Instant::now() + timeout;
        let mut tail_complete = true;
        if self.local_first() {
            // Close boundary admission atomically before submitting the tail.
            // This request never waits for the apply mutex; the worker checks
            // it after the one native call that may already be in progress and
            // before any result apply or subsequent native call.
            self.request_soniox_boundary_stop();
            if let Some(tap) = self
                .turn_tap
                .read()
                .unwrap_or_else(|e| e.into_inner())
                .as_ref()
                .cloned()
            {
                let end_ms = tap.stream_end_ms();
                if end_ms > 0 {
                    // A normal FIFO tail job can sit behind every historical
                    // rolling context until the stop deadline expires. Give the
                    // final captured context one bounded priority pass so the
                    // last speaker does not remain "Identifying…" merely
                    // because the meeting stopped just before the next cadence.
                    tail_complete = sender.prioritize_tail(
                        crate::speaker_engine::embedding_worker::AcousticJob::LocalCadence {
                            end_ms,
                        },
                        deadline.saturating_duration_since(std::time::Instant::now()),
                    );
                }
            }
            self.finish_soniox_boundary_stop();
        }

        // LUM-0244: after the tail context and before the drain barrier, give
        // every remembered first sighting its record. FIFO order guarantees
        // all queued contexts land first; the barrier below waits for the
        // pass to complete, so `acoustic_finalized` only flips once the
        // stop-time promotion snapshot can see the drained clusters. The
        // enqueue is retried to the same deadline — a dropped finalize would
        // otherwise flip `acoustic_finalized` over a snapshot that never saw
        // the sightings.
        let finalize_enqueued = sender.finalize_pending_sightings(
            deadline.saturating_duration_since(std::time::Instant::now()),
        );

        let fifo_complete =
            sender.drain(deadline.saturating_duration_since(std::time::Instant::now()));
        // Last: the attributor's final pass over every unit, after the grid has
        // finished the turn timeline and before anything is saved, so the saved
        // speakers are the ones the reader last saw.
        let rows_complete = self
            .finish_row_attribution(deadline.saturating_duration_since(std::time::Instant::now()));
        let complete = finalize_enqueued && tail_complete && fifo_complete && rows_complete;
        if complete {
            self.acoustic_finalized.store(true, Ordering::Relaxed);
        }
        complete
    }

    /// Whether the finished meeting saved a speaker differently from how it read while recording
    /// (LUM-0318, LUM-0326), so the views must read the speakers again.
    pub fn speakers_changed_at_stop(&self) -> bool {
        self.speakers_changed_at_stop.load(Ordering::Relaxed)
    }

    /// Whether the set of resting speakers differs from the one this was last asked about
    /// (LUM-0329), so the views must read the speakers again. A rest begins when a small
    /// speaker's two minutes run out, and that is nobody's line: nothing else sends an
    /// event for it, and while one person talks on in a single turn nothing sends any. The
    /// recording loop asks every ten seconds, which bounds how long a chip outlives its rest.
    pub fn resting_speakers_changed(&self) -> bool {
        let resting: std::collections::BTreeSet<String> = self
            .snapshot_speakers_for_ui()
            .into_iter()
            .filter(|speaker| {
                speaker
                    .match_source
                    .eq_ignore_ascii_case(crate::db::SPEAKER_SOURCE_RESTING)
            })
            .map(|speaker| speaker.id)
            .collect();
        let mut told = self
            .resting_last_told
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        if *told == resting {
            return false;
        }
        *told = resting;
        true
    }

    pub fn meeting_id(&self) -> &str {
        &self.meeting_id
    }

    // ------------------------------------------------------------------
    // Segments
    // ------------------------------------------------------------------

    /// Append a final segment (Speechmatics `AddTranscript`). Resolves the
    /// diarization label (native or enrollment wire label) through the
    /// engine; returns the snapshot row plus whether a new speaker cluster
    /// was created.
    #[allow(dead_code)]
    pub fn push_final_segment(
        &self,
        start_ms: i64,
        end_ms: i64,
        text: String,
        language: Option<String>,
        confidence: Option<f64>,
        speaker_label: Option<&str>,
    ) -> (TranscriptSegmentRow, bool) {
        self.push_final_segment_with_lexical_evidence(
            start_ms,
            end_ms,
            text,
            language,
            confidence,
            speaker_label,
            Vec::new(),
        )
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "the buffer boundary mirrors the complete final transcript-segment schema"
    )]
    pub fn push_final_segment_with_lexical_evidence(
        &self,
        start_ms: i64,
        end_ms: i64,
        text: String,
        language: Option<String>,
        confidence: Option<f64>,
        speaker_label: Option<&str>,
        lexical_evidence: Vec<TranscriptLexicalEvidenceJson>,
    ) -> (TranscriptSegmentRow, bool) {
        self.push_final_segment_with_turn_evidence(
            start_ms,
            end_ms,
            text,
            language,
            confidence,
            speaker_label,
            lexical_evidence,
            None,
        )
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "the buffer boundary mirrors the complete final transcript segment plus turn evidence"
    )]
    pub fn push_final_segment_with_turn_evidence(
        &self,
        start_ms: i64,
        end_ms: i64,
        text: String,
        language: Option<String>,
        confidence: Option<f64>,
        speaker_label: Option<&str>,
        lexical_evidence: Vec<TranscriptLexicalEvidenceJson>,
        turn_evidence: Option<&TurnEvidence>,
    ) -> (TranscriptSegmentRow, bool) {
        // Validate all untrusted provider data and compute acoustic evidence
        // before taking either membership/segment lock.
        // Whether the vendor told us *where* this final sits, which is what
        // makes an exact replay recognisable as one.
        //
        // A vendor that sends no timing arrives as `(0, 0)`: ElevenLabs zeroes
        // the stamps when a final carries no word timing, and Soniox and the
        // relay fall back to `0`. There the only discriminator left is the
        // text, so a genuinely repeated short line would be dropped — real
        // transcript loss for a cosmetic stutter. That is what
        // `a_line_repeated_by_a_vendor_that_does_not_timestamp_is_not_dropped`
        // and `unpositioned_repetition_is_never_deduplicated` protect.
        //
        // This once also admitted a zero-length span at a NON-zero instant, on
        // the reasoning that the vendor had named the moment. That was wrong,
        // and `an_untimed_final_normalized_off_zero_is_still_not_a_replay`
        // holds the line: `normalize_provider_ms` adds the epoch's
        // `audio_origin_ms` to every provider stamp, so an untimed `(0, 0)`
        // reaches here as `(300000, 300000)` five minutes in, or after any
        // reconnect. "Non-zero instant" therefore does not mean "the vendor
        // named the moment" — it means the vendor said nothing and the clock
        // moved. Two distinct "Yeah."s then collapsed into one.
        //
        // The corpus evidence that motivated the change — eleven exact
        // adjacent repeats at zero-length non-zero instants — cannot tell the
        // two cases apart either, and so is not evidence of duplication. A
        // visible stutter is worth strictly less than a line nobody said twice
        // disappearing.
        let positioned = start_ms >= 0 && end_ms > start_ms;
        let start_ms = start_ms.max(0);
        let end_ms = end_ms.max(start_ms);
        let confidence =
            confidence.filter(|value| value.is_finite() && (0.0..=1.0).contains(value));
        let lexical_evidence: Vec<TranscriptLexicalEvidenceJson> = lexical_evidence
            .into_iter()
            .filter(|unit| {
                !unit.text.trim().is_empty()
                    && unit.text.chars().count() <= MAX_LEXICAL_EVIDENCE_TEXT_CHARS
                    && unit.start_ms >= 0
                    && unit.end_ms >= unit.start_ms
            })
            .map(|mut unit| {
                if unit.score.is_some_and(|score| !score.is_finite()) {
                    unit.score = None;
                }
                unit
            })
            .take(MAX_LEXICAL_EVIDENCE_UNITS_PER_SEGMENT)
            .collect();

        // Legacy/headless callers have no socket lifecycle to pass. Keep their
        // historical one-session provider-label scope at epoch zero; every
        // production adapter passes an explicit reconnect-scoped epoch.
        let implicit_epoch;
        let epoch = if let Some(evidence) = turn_evidence {
            &evidence.epoch
        } else {
            implicit_epoch = VendorEpoch {
                vendor: "legacy".to_string(),
                sequence: 0,
                audio_origin_ms: 0,
            };
            &implicit_epoch
        };
        let local_evidence = turn_evidence
            .map(|evidence| evidence.local_evidence.clone())
            .unwrap_or_else(|| self.local_range_evidence(start_ms, end_ms));
        let provider_token = turn_evidence
            .and_then(|evidence| evidence.provider_token.as_deref())
            .or(speaker_label);
        let identity_label = Self::vendor_identity_label(
            turn_evidence.map(|evidence| &evidence.epoch),
            Self::validated_provider_label(epoch, speaker_label),
        );

        // Read the timeline before the ledger lock, for the lock order named
        // below.
        let continues_previous_word =
            turn_evidence.is_some_and(|evidence| evidence.continues_previous_word);
        let owner_run_open_since_ms = self.local_owner_run_open_at(&local_evidence, start_ms);
        let another_voice_heard_before = self.another_voice_heard_before(&local_evidence, start_ms);
        let sole_voice_heard = self.sole_voice_heard_in(start_ms, end_ms);
        let timeline_reached_span_end = self.local_timeline_has_reached(end_ms);

        // The single critical section is ledger -> segments. Exact positioned
        // replay is rejected before key/row UUID allocation and before any
        // speaker-engine mutation or embedding job.
        let mut ledger = self
            .turn_ledger
            .write()
            .unwrap_or_else(|error| error.into_inner());
        let provider_turn = ledger.scoped_provider_turn(epoch, provider_token);
        let speaker_label = identity_label;
        let mut segments = self
            .segments_write()
            .expect("segments content epoch exhausted");
        let now = self.next_live_update_ms();
        if positioned {
            if let Some(existing) = late_boundary::replayed_partition(
                &ledger.boundary_replays,
                &segments,
                start_ms,
                end_ms,
                &text,
                epoch,
                provider_turn.as_ref(),
                &lexical_evidence,
            ) {
                return (self.snapshot_row(existing), false);
            }
            if let Some(existing) = Self::already_committed_in(
                &segments,
                start_ms,
                end_ms,
                &text,
                epoch,
                provider_turn.as_ref(),
            ) {
                return (self.snapshot_row(existing), false);
            }
        }

        // A final that resumes the previous final's word is not a new row and
        // not even a new segment — it is the rest of a word. Joining it here,
        // with no separator, is the only place the two halves can be put back
        // together: everything downstream joins segments with an unconditional
        // space, so a fragment left on its own reappears as "inc lined"
        // whichever row it lands in.
        //
        // Merging into the previous segment rather than persisting a flag keeps
        // this out of the schema entirely. The transcript document is built
        // from these segments and the `transcript_segment` table is
        // materialised from that document, so a merged buffer is a merged
        // transcript, a merged export and a merged search index with nothing
        // else to change.
        //
        // The caller re-emits the previous row's id with the longer text. The
        // live store recognises that as a growth of a row it already has; see
        // `appendLiveFinalSegment`.
        if continues_previous_word {
            // Same socket session only. Across a reconnect the vendor restarts
            // its token stream, so a half-word left open before the break is
            // not continued by the first fragment after it.
            let same_session = segments.back().is_some_and(|previous| {
                previous.turn_epoch.vendor == epoch.vendor
                    && previous.turn_epoch.sequence == epoch.sequence
                    && !previous.text.is_empty()
            });
            if let Some(previous) = segments.back_mut().filter(|_| same_session) {
                let joined = format!("{}{}", previous.text, text);
                previous.presentation = None;
                previous.text = Arc::from(joined.as_str());
                previous.end_ms = previous.end_ms.max(end_ms);
                // The continuation's lexical evidence belongs to the row that
                // absorbed its words. The normal path attaches it to the
                // segment it creates; this path creates none, so without this
                // the evidence for half a word is computed and then dropped —
                // silently, and only for the fragments this rule touches.
                // Bounded the same way as the normal path.
                if !lexical_evidence.is_empty() {
                    previous.lexical_evidence.extend(lexical_evidence);
                    previous
                        .lexical_evidence
                        .truncate(MAX_LEXICAL_EVIDENCE_UNITS_PER_SEGMENT);
                }
                if Self::advance_row_speaker_revision(previous) {
                    previous.speaker_updated_at = Some(now);
                }
                let merged = previous.clone();
                drop(segments);
                drop(ledger);
                return (self.snapshot_row(&merged), false);
            }
        }
        let binding = ledger.reserve(
            epoch,
            provider_turn.clone(),
            &local_evidence,
            start_ms,
            end_ms,
            ReservationContext {
                allow_unresolved: true,
                owner_run_open_since_ms,
                another_voice_heard_before,
                sole_voice_heard,
                timeline_reached_span_end,
            },
        );
        let turn_key: Arc<str> = Arc::from(
            binding
                .turn_key
                .as_deref()
                .expect("accepted final must receive immutable turn membership"),
        );
        let id = Uuid::new_v4().to_string();
        let presentation = crate::db::transcript_document::TranscriptPresentationJson::for_source(
            &turn_key, &id, now, &text,
        );
        let mut row = LiveTranscriptSegment {
            presentation,
            id,
            start_ms,
            end_ms,
            text: Arc::from(text),
            language: language.map(Arc::from),
            confidence,
            lexical_evidence,
            turn_epoch: epoch.clone(),
            provider_turn,
            speaker_id: None,
            turn_key: Some(turn_key),
            turn_assignment_reason: binding.assignment_reason,
            speaker_updated_at: None,
            speaker_update_reason: None,
            speaker_revision: 0,
            source_attribution_locked: false,
            provider_revision_applied: false,
            created_at: now,
        };
        segments.push_back(row.clone());
        while segments.len() > MAX_SEGMENTS_IN_MEMORY {
            let _ = segments.pop_front();
        }
        drop(segments);
        drop(ledger);

        self.record_commit_latency_chain(end_ms);
        let local_first = self.local_first();
        let mut new_speaker = false;
        if !local_first {
            if let Some(resolved) = speaker_label
                .as_deref()
                .and_then(|label| self.engine.observe_final(label))
            {
                new_speaker = resolved.created;
                row.speaker_id = Some(resolved.cluster_id);
                row.speaker_updated_at = Some(now);
                row.speaker_update_reason = Some("speechmatics_live".to_string());
            }
        } else if self.grid_row_writers_retired() {
            // The live row attributor names this row from its own audio on its
            // next pass; the grid's window claim would put a second, competing
            // answer on it first. A row that continues a turn already showing a
            // speaker shows that speaker now: the attributor judges the turn as
            // one unit, so this is the answer it would give, without the row
            // flashing unnamed first.
            if let Some(speaker) = self.row_attribution_turn_speaker(&row) {
                row.speaker_id = Some(speaker);
                row.speaker_updated_at = Some(now);
                row.speaker_update_reason =
                    Some(row_attribution::LOCAL_ROW_ATTRIBUTION.to_string());
            }
            self.queue_row_attribution_commit(&row);
        } else if let Some(cluster_id) = self.local_first_window_candidate(start_ms, end_ms) {
            // Preserve the existing live-owner policy (including its newest
            // equal-overlap tie-break). Membership remains stricter: an
            // ambiguous interval gets a new unresolved key even when legacy
            // display ownership can still choose a provisional winner.
            //
            // LUM-0232 (2026-08-21 mislabel trace): unless the vendor's own
            // evidence contradicts this exact claim -- this turn opened on a
            // provider token first seen in this epoch, and `cluster_id`'s own
            // finals here carry a different dominant token. That shape is a
            // first-ever voice the rolling window folded into somebody else's
            // cluster while the engine had just used the vendor's new token to
            // cut the turn; withholding leaves the row for the untouched
            // vendor-epoch bridge or a later local-timeline pass to claim on
            // real evidence, per the owner's recorded preference that an
            // unattributed row beats a wrong name (LUM-0230 finding 3/8).
            // Cheap check first (review B-6): a vendor with no realtime token
            // at all -- the common ElevenLabs-shaped case -- can never open a
            // `ProviderBoundary` turn, so skip the lock and the scan entirely
            // rather than paying for both on every commit only to learn that.
            let withheld = row.provider_turn.is_some() && {
                let existing = self.segments.read().unwrap_or_else(|e| e.into_inner());
                Self::local_first_window_claim_withheld(
                    existing.iter(),
                    row.turn_key.as_deref(),
                    row.turn_epoch.sequence,
                    row.provider_turn.as_ref(),
                    &cluster_id,
                )
            };
            if !withheld {
                row.speaker_id = Some(cluster_id);
                row.speaker_updated_at = Some(now);
                row.speaker_update_reason = Some(LOCAL_FIRST_WINDOW.to_string());
            }
        } else if local_evidence == LocalRangeEvidence::None {
            // LUM-0232: the local acoustic timeline has no opinion at all
            // about this span (not ambiguous, not swept -- silent). Before
            // rendering it unattributed, ask whether the vendor's own
            // diarization -- independent evidence about this exact span, not
            // a guess from its neighbours -- ties it, within this same
            // vendor epoch, to a span local acoustics already attributed
            // with confidence.
            if let Some(provider_turn) = row.provider_turn.as_ref() {
                // Timeline before segments, matching the documented lock
                // order used throughout this buffer.
                let local_timeline = self
                    .local_timeline
                    .read()
                    .unwrap_or_else(|e| e.into_inner());
                let donors = self.segments.read().unwrap_or_else(|e| e.into_inner());
                if let Some(cluster_id) = Self::vendor_epoch_bridge_owner(
                    donors.iter(),
                    local_timeline.iter(),
                    provider_turn,
                    &row.id,
                ) {
                    drop(donors);
                    drop(local_timeline);
                    row.speaker_id = Some(cluster_id);
                    row.speaker_updated_at = Some(now);
                    row.speaker_update_reason = Some(VENDOR_EPOCH_BRIDGE.to_string());
                }
            }
        }
        if row.speaker_id.is_some() {
            let mut segments = self
                .segments_write()
                .expect("segments content epoch exhausted");
            if let Some(stored) = segments.iter_mut().find(|stored| stored.id == row.id) {
                if !Self::advance_automatic_row_speaker_revision(stored) {
                    return (self.snapshot_row(stored), new_speaker);
                }
                stored.speaker_id.clone_from(&row.speaker_id);
                stored.speaker_updated_at = row.speaker_updated_at;
                stored
                    .speaker_update_reason
                    .clone_from(&row.speaker_update_reason);
            }
        }

        // Store the final before signalling the worker. A warm model can
        // otherwise finish its rolling window before this row exists, leaving
        // an isolated first/last speaker span unassigned until another provider
        // final happens to arrive.
        match final_acoustic_wakeup(
            local_first,
            self.audio_clock_contexts_active.load(Ordering::Relaxed),
            end_ms.saturating_sub(start_ms),
        ) {
            FinalAcousticWakeup::None => {}
            FinalAcousticWakeup::LocalContextAtFinalEnd => {
                let _ = self.enqueue_local_context_at(end_ms);
            }
            FinalAcousticWakeup::VendorTurnJob => {
                if let Some(sender) = self
                    .embedding_jobs
                    .read()
                    .unwrap_or_else(|e| e.into_inner())
                    .as_ref()
                {
                    // Keep the committed row's epoch-scoped identity alias.
                    // A queued old-socket job must not resolve a new socket's
                    // recycled provider token when it eventually runs.
                    sender.enqueue(crate::speaker_engine::embedding_worker::TurnJob {
                        label: speaker_label.unwrap_or_default(),
                        segment_id: row.id.clone(),
                        start_ms,
                        end_ms,
                    });
                }
            }
        }

        (self.snapshot_row(&row), new_speaker)
    }

    /// The already-committed row for an exactly repeated final, if there is one.
    ///
    /// Bounded to the recent tail: a retry replays the frames it just sent, so
    /// looking further back would cost a full scan on every commit to catch a
    /// case that cannot happen.
    fn already_committed_in<'a>(
        segments: &'a VecDeque<LiveTranscriptSegment>,
        start_ms: i64,
        end_ms: i64,
        text: &str,
        epoch: &VendorEpoch,
        provider_turn: Option<&ScopedProviderTurn>,
    ) -> Option<&'a LiveTranscriptSegment> {
        segments
            .iter()
            .rev()
            .take(DUPLICATE_FINAL_LOOKBACK_ROWS)
            .find(|row| {
                row.start_ms == start_ms
                    && row.end_ms == end_ms
                    && &*row.text == text
                    && ((row.turn_epoch.sequence == epoch.sequence
                        && row.provider_turn.as_ref() == provider_turn)
                        || (row.turn_epoch.vendor == epoch.vendor
                            && row.turn_epoch.sequence.abs_diff(epoch.sequence) == 1))
            })
    }

    /// Whether `reason` names an attribution the LOCAL acoustic timeline made
    /// with confidence about this exact span -- as opposed to a textual guess
    /// from a neighbouring row (`finalize_adjacent`), the vendor-label engine
    /// path used only when local-first is off (`speechmatics_live`), the
    /// separate meeting-wide durability repair
    /// (`reconcile_provider_correlated_fragments`'s `finalize_provider_correlation`,
    /// which reasons about a cluster's overall durability rather than this
    /// span), or the vendor-epoch bridge itself.
    ///
    /// This is the donor eligibility test for [`Self::vendor_epoch_bridge_owner`]
    /// (LUM-0232). Restricting donors to this whitelist, rather than excluding
    /// [`VENDOR_EPOCH_BRIDGE`] alone, is what makes "no transitive chains"
    /// hold regardless of call order: a bridged row's own reason is never in
    /// this list, so it can never itself become a donor, in this call or any
    /// later one.
    fn is_confident_local_attribution(reason: Option<&str>) -> bool {
        matches!(
            reason,
            Some(LOCAL_FIRST_WINDOW)
                | Some(LOCAL_FIRST_RELABEL)
                | Some(FINALIZE_LOCAL_TIMELINE_REASON)
        )
    }

    /// LUM-0232 (2026-08-21 mislabel trace; independent review 2026-08-21,
    /// findings `reviewer-early-first-context-and-window-claim-withhold.md`
    /// B-2/B-4/B-5): whether a `local_first_window` claim onto `candidate`
    /// must be withheld for the row identified by `(turn_key,
    /// turn_epoch_sequence, provider_turn)` -- the unbuilt half of this
    /// ticket's own recorded scope line, "refuse a reuse the vendor
    /// contradicts", applied to display attribution rather than membership.
    ///
    /// Fires only when every one of these holds, all read from already-
    /// committed rows, never from the vendor's raw label (LUM-0055):
    ///
    /// * the row's controlling turn was opened with
    ///   [`TurnAssignmentReason::ProviderBoundary`] -- the vendor's own token
    ///   change is the only reason this turn exists, not local acoustics
    ///   (`(provider_turn.is_some(), local_owner.is_some()) == (true, false)`
    ///   in [`LiveTurnLedger::allocate`]);
    /// * `provider_turn` was never carried by any OTHER turn before this one
    ///   in the same epoch -- a genuine first assertion of "a different
    ///   mouth", not a label the ledger has already scoped elsewhere;
    /// * `candidate`'s own already-attributed finals, scoped to THIS ROW'S
    ///   OWN epoch (`turn_epoch_sequence`), carry a DIFFERENT dominant
    ///   provider token, clearing the same evidentiary floor
    ///   `finalize_provider_correlation`'s anchor already requires
    ///   (`MIN_PROVIDER_CORRELATION_ANCHOR_FINALS` /
    ///   `MIN_PROVIDER_CORRELATION_ANCHOR_MS`, "a single
    ///   token/acknowledgement is not an anchor") -- the vendor's own
    ///   evidence contradicts the exact cluster the window wants to fold
    ///   this span into.
    ///
    /// The epoch scope on the third predicate is load-bearing (review B-2):
    /// a new epoch begins on every reconnect, so without it a returning
    /// speaker's novel-this-epoch token would be judged against the same
    /// cluster's OLD-epoch token and withhold a correct claim on every
    /// reconnect. `existing.turn_epoch.sequence` is compared directly rather
    /// than trusting `ScopedProviderTurn::epoch_sequence` alone, so a row
    /// with no provider token at all is still correctly excluded from the
    /// wrong epoch's count.
    ///
    /// Returns `false` -- never withhold -- when `provider_turn` is `None`
    /// (a vendor that sends no realtime diarization, like ElevenLabs, can
    /// never open a [`TurnAssignmentReason::ProviderBoundary`] turn to begin
    /// with, since that reason requires a provider token); when `candidate`
    /// has no prior tokened history in this epoch to contradict -- a
    /// brand-new cluster is a genuine first attribution, not a reuse, and
    /// must proceed exactly as before, which is what lets Speechmatics' own
    /// correct new-cluster mint for C's first words at 110.6s in the traced
    /// capture keep working unchanged; when no token clears the evidentiary
    /// floor (review B-5, a single stray tokened row must never veto a
    /// claim); and when the tokens that do clear it are tied for most
    /// frequent (review B-4 -- ties are resolved by proceeding, prefering
    /// the incoming claim, never by `HashMap` iteration order, which is what
    /// let same-turn rows already counted toward `candidate` -- present
    /// because `novel_in_epoch` correctly excludes them from ITS OWN check
    /// but the count above never did -- decide a coin flip).
    ///
    /// The row left unattributed here is not abandoned: the untouched
    /// vendor-epoch bridge ([`Self::vendor_epoch_bridge_owner`]) and the
    /// local-timeline replay can still claim it later, on real evidence --
    /// this function only ever turns a `Some` window claim into `None`, on
    /// this exact provider-boundary/novel-token/contradiction shape, per the
    /// owner's recorded preference that an unattributed row beats a wrong
    /// name (LUM-0230 finding 3/8).
    ///
    /// Consulted by two of the three production writers that stamp
    /// `local_first_window` -- the commit-time immediate branch and the
    /// rolling-window sweep. The third, the bounded Soniox boundary planner
    /// (`Self::plan_boundary_row_deltas`), is NOT consulted here: see that
    /// function's doc for why (review B-1).
    fn local_first_window_claim_withheld<'a, R: TokenHistoryRow + 'a>(
        segments: impl Iterator<Item = &'a R>,
        turn_key: Option<&str>,
        turn_epoch_sequence: u64,
        provider_turn: Option<&ScopedProviderTurn>,
        candidate: &str,
    ) -> bool {
        let Some(provider_turn) = provider_turn else {
            return false;
        };
        let mut opened_at_provider_boundary = false;
        let mut novel_in_epoch = true;
        // (finals, cumulative duration_ms), keyed by token -- scoped to this
        // row's own epoch below, never mixed across a reconnect (review B-2).
        let mut candidate_token_evidence: HashMap<&ScopedProviderTurn, (usize, i64)> =
            HashMap::new();
        for existing in segments {
            let same_turn = turn_key.is_some() && existing.turn_key() == turn_key;
            if same_turn
                && existing.turn_assignment_reason() == TurnAssignmentReason::ProviderBoundary
            {
                opened_at_provider_boundary = true;
            }
            if !same_turn && existing.provider_turn() == Some(provider_turn) {
                novel_in_epoch = false;
            }
            if existing.turn_epoch_sequence() == turn_epoch_sequence
                && existing.speaker_id() == Some(candidate)
            {
                if let Some(token) = existing.provider_turn() {
                    let evidence = candidate_token_evidence.entry(token).or_insert((0, 0));
                    evidence.0 += 1;
                    evidence.1 = evidence.1.saturating_add(
                        existing.end_ms().saturating_sub(existing.start_ms()).max(0),
                    );
                }
            }
        }
        if !opened_at_provider_boundary || !novel_in_epoch {
            return false;
        }
        Self::dominant_token_contradicts(provider_turn, candidate_token_evidence.into_iter())
    }

    /// The floor- and tie-break-aware verdict shared by every
    /// `local_first_window` consultation site (review B-4/B-5): given
    /// `candidate`'s recorded `(finals, duration_ms)` evidence per token,
    /// already scoped by the caller to the row's own epoch, does it contain
    /// a clear, substantial, dominant token DIFFERENT from `provider_turn`?
    ///
    /// Substantial mirrors `finalize_provider_correlation`'s own anchor
    /// filter exactly (`MIN_PROVIDER_CORRELATION_ANCHOR_FINALS` OR
    /// `MIN_PROVIDER_CORRELATION_ANCHOR_MS`) -- one stray tokened row must
    /// never veto a claim (B-5). "Clear" means a strict, single winner by
    /// finals count: zero substantial tokens, or two or more tied for the
    /// most finals, both return `false` -- proceed, never guess from
    /// `HashMap` iteration order (B-4). Ties are deliberately resolved by
    /// finals count only, not duration, matching the count the anchor floor
    /// itself is keyed on.
    fn dominant_token_contradicts<'a>(
        provider_turn: &ScopedProviderTurn,
        candidate_token_evidence: impl Iterator<Item = (&'a ScopedProviderTurn, (usize, i64))>,
    ) -> bool {
        let substantial: Vec<(&ScopedProviderTurn, usize)> = candidate_token_evidence
            .filter_map(|(token, (finals, duration_ms))| {
                (finals >= MIN_PROVIDER_CORRELATION_ANCHOR_FINALS
                    || duration_ms >= MIN_PROVIDER_CORRELATION_ANCHOR_MS)
                    .then_some((token, finals))
            })
            .collect();
        let Some(max_finals) = substantial.iter().map(|(_, finals)| *finals).max() else {
            return false;
        };
        let mut winners = substantial
            .into_iter()
            .filter(|(_, finals)| *finals == max_finals);
        let Some((dominant, _)) = winners.next() else {
            return false;
        };
        if winners.next().is_some() {
            return false;
        }
        dominant != provider_turn
    }

    /// LUM-0232 vendor-epoch bridge: find the owner for a span the local
    /// acoustic timeline is silent about, by looking for another row that
    /// shares its `ScopedProviderTurn` -- same vendor, same epoch, same
    /// vendor diarization token -- and that local acoustics attributed with
    /// confidence.
    ///
    /// A donor must clear two independent bars, both about THIS specific
    /// donor row, never about its neighbours:
    ///
    /// * Its stored reason names a real local-acoustic attribution (see
    ///   [`Self::is_confident_local_attribution`]) -- never the vendor-label
    ///   engine path, never a textual guess, and never the bridge itself
    ///   (this is what keeps a bridge from ever donating through another
    ///   bridge -- no transitive chains).
    /// * The CURRENT local timeline still independently names the donor's
    ///   own span the same owner, at the same strict bar
    ///   [`Self::local_range_evidence`] uses to name a row outright. A
    ///   reason string alone is provenance, not standing evidence -- a
    ///   cluster merge or a correction could leave a stale reason behind,
    ///   and only a live check catches that.
    ///
    /// `ScopedProviderTurn` already carries the vendor's raw label only as an
    /// opaque, epoch-scoped hash (`opaque_evidence_token`), never the label
    /// itself, so this compares tokens for equality and never reads one
    /// (LUM-0055). Equality also means this can never cross an epoch
    /// boundary: `ScopedProviderTurn` embeds `epoch_sequence`, so a token
    /// reused after a reconnect scopes to a distinct value and simply never
    /// matches.
    ///
    /// Returns `None` -- refusing to attribute -- when no eligible donor
    /// shares this provider turn, or when donors that do disagree with each
    /// other. Contested evidence is not a bridge.
    fn vendor_epoch_bridge_owner<'a, T>(
        segments: impl Iterator<Item = &'a LiveTranscriptSegment>,
        local_timeline: T,
        provider_turn: &ScopedProviderTurn,
        exclude_segment_id: &str,
    ) -> Option<String>
    where
        T: Iterator<Item = &'a LocalSpeakerSegment> + Clone,
    {
        let mut owner: Option<&str> = None;
        for row in segments {
            if row.id == exclude_segment_id {
                continue;
            }
            if row.provider_turn.as_ref() != Some(provider_turn) {
                continue;
            }
            if !Self::is_confident_local_attribution(row.speaker_update_reason.as_deref()) {
                continue;
            }
            let Some(candidate) = row.speaker_id.as_deref() else {
                continue;
            };
            let still_corroborated = matches!(
                // No channel constraint here: the vendor-epoch bridge is a
                // static helper with no buffer to ask, and it answers a
                // different question — whether a row can inherit an owner from
                // a sibling in the same vendor epoch, which provenance has
                // nothing to say about.
                Self::local_range_evidence_over(
                    local_timeline.clone(),
                    row.start_ms,
                    row.end_ms,
                    None,
                    None,
                ),
                LocalRangeEvidence::Unique(owner_id) if owner_id == candidate
            );
            if !still_corroborated {
                continue;
            }
            match owner {
                Some(existing) if existing != candidate => return None,
                Some(_) => {}
                None => owner = Some(candidate),
            }
        }
        owner.map(str::to_string)
    }

    /// Atomically claim a local rolling context once its end has moved by the
    /// configured cadence. Callbacks can be concurrent or out of order, so a
    /// stale timestamp never rewinds the claimed frontier: `end_ms <=
    /// observed` is refused unconditionally, before the one exception below
    /// is even considered.
    ///
    /// One named exception (LUM-0192 cause 3): `LocalContextClock`
    /// (`embedding_worker.rs`) seeds a session's first context off the
    /// cadence grid, at `EARLY_FIRST_CONTEXT_MS`, and then resumes the
    /// UN-SHIFTED grid from `local_context_advance_ms` onward, so every voice
    /// keeps seeing the same on-grid evidence it always did. That means the
    /// clock's own very next tick after the seed — the first ON-grid end,
    /// exactly `local_context_advance_ms` — is closer to the seed than a full
    /// cadence (`local_context_advance_ms - EARLY_FIRST_CONTEXT_MS`, 2 s at
    /// the shipping default) and would otherwise be refused by the rule
    /// below. Refusing it is not a one-tick skip: the clock's own cursor has
    /// already moved past that value, so
    /// `[EARLY_FIRST_CONTEXT_MS, local_context_advance_ms)` would go
    /// uncovered for the rest of the session — a permanent hole (constructed
    /// the un-exempted gate and watched exactly this claim fail). That is
    /// worse than the tight spacing this gate exists to prevent, so this one
    /// transition is let through instead.
    ///
    /// The exception is an exact-value match on `observed`
    /// (`crate::speaker_engine::embedding_worker::EARLY_FIRST_CONTEXT_MS`,
    /// clamped the same way the clock clamps it), not a general "`observed`
    /// is off the cadence grid" rule (`observed % local_context_advance_ms !=
    /// 0`), even though the two are equivalent for every claim
    /// `LocalContextClock` itself can ever produce. They are NOT equivalent
    /// once `final_acoustic_wakeup`'s `LocalContextAtFinalEnd` branch is
    /// considered: that branch claims an arbitrary vendor-final end_ms
    /// on this exact frontier whenever the audio-clock scheduler is not yet
    /// active, and such a value can land off-grid for reasons that have
    /// nothing to do with the seed. A general off-grid rule would then waive
    /// the full-cadence spacing requirement for that claim too — and for
    /// whatever claim follows it, since its own end would then also sit off
    /// whatever grid the cadence defines — reopening exactly the
    /// off-grid-duplication hole LUM-0163 exists to close, for an unbounded
    /// chain of claims rather than the one intended transition. The exact
    /// match closes that door: it can only ever fire for the one
    /// (seed, first-on-grid-end) pair this clock produces, so every other
    /// refusal — monotonic frontier, stale timestamps never rewind,
    /// concurrent callbacks safe, full-cadence spacing everywhere else —
    /// stays exactly as it was.
    ///
    /// On success, also records `local_context_seed_end_ms` when this claim
    /// is itself the seed (`observed == i64::MIN` — the very first claim
    /// ever on this frontier — and `end_ms` is exactly the seed value, which
    /// only exists when it is strictly less than the cadence). The worker
    /// reads that back to give the first on-grid context an explicit start
    /// at the seed's own end, so the two windows tile instead of the second
    /// nesting the first (review finding 1 on commit `530516dc`).
    fn claim_local_context_end(&self, end_ms: i64) -> bool {
        let advance_ms = self.local_context_advance_ms;
        let seed_ms =
            crate::speaker_engine::embedding_worker::EARLY_FIRST_CONTEXT_MS.min(advance_ms);
        let mut observed = self.last_local_context_end_ms.load(Ordering::Relaxed);
        loop {
            if observed != i64::MIN {
                let is_seed_catch_up =
                    observed == seed_ms && observed < advance_ms && end_ms == advance_ms;
                let too_soon = end_ms.saturating_sub(observed) < advance_ms;
                if end_ms <= observed || (too_soon && !is_seed_catch_up) {
                    return false;
                }
            }
            match self.last_local_context_end_ms.compare_exchange_weak(
                observed,
                end_ms,
                Ordering::Relaxed,
                Ordering::Relaxed,
            ) {
                Ok(_) => {
                    if observed == i64::MIN && end_ms == seed_ms && seed_ms < advance_ms {
                        self.local_context_seed_end_ms
                            .store(end_ms, Ordering::Relaxed);
                    }
                    return true;
                }
                Err(current) => observed = current,
            }
        }
    }

    pub fn snapshot_segments(&self) -> Vec<TranscriptSegmentRow> {
        let g = self.segments.read().unwrap_or_else(|e| e.into_inner());
        g.iter().map(|row| self.snapshot_row(row)).collect()
    }

    #[cfg(test)]
    pub(crate) fn snapshot_lexical_evidence(
        &self,
    ) -> HashMap<String, Vec<TranscriptLexicalEvidenceJson>> {
        self.segments
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .filter(|segment| !segment.lexical_evidence.is_empty())
            .map(|segment| (segment.id.clone(), segment.lexical_evidence.clone()))
            .collect()
    }

    pub fn snapshot_segments_since(&self, cursor_ms: i64) -> Vec<TranscriptSegmentRow> {
        let g = self.segments.read().unwrap_or_else(|e| e.into_inner());
        g.iter()
            .filter(|r| {
                r.created_at > cursor_ms || r.speaker_updated_at.is_some_and(|t| t > cursor_ms)
            })
            .map(|row| self.snapshot_row(row))
            .collect()
    }

    /// Acoustic-first assignment for a label-less turn (LUM-0066): fold the
    /// embedding into the nearest same-voice cluster or originate a new one,
    /// returning the owning cluster id.
    /// Test-only: production binds through the worker's corroborated path.
    #[cfg(test)]
    pub fn assign_turn_acoustically(&self, embedding: &[f32]) -> Option<String> {
        self.engine.assign_turn_acoustically(embedding)
    }

    /// [`crate::speaker_engine::SpeakerEngine::assign_turn_acoustically_corroborated`]
    /// — the live path's origination-gated variant (LUM-0244).
    pub(crate) fn assign_corroborated_excluding(
        &self,
        embedding: &[f32],
        excluded: &[&str],
    ) -> crate::speaker_engine::AcousticAssignment {
        self.engine
            .assign_corroborated_excluding(embedding, excluded)
    }

    pub(crate) fn bind_borrowed_sibling(&self, cluster_id: &str) -> bool {
        self.engine.bind_borrowed_sibling(cluster_id)
    }

    /// [`crate::speaker_engine::SpeakerEngine::originate_pending_voice`] —
    /// stop-time-only origination for a remembered first sighting (LUM-0244).
    pub fn originate_pending_voice(&self, embedding: &[f32]) -> Option<String> {
        self.engine.originate_pending_voice(embedding)
    }

    /// [`crate::speaker_engine::SpeakerEngine::nearest_cluster_cosine`] —
    /// read-only nearest-cluster lookup for the stop-time drain's fold bar.
    pub fn nearest_cluster_cosine(&self, embedding: &[f32]) -> Option<(String, f32)> {
        self.engine.nearest_cluster_cosine(embedding)
    }

    /// Match-only attribution for evidence that must not create a person —
    /// see [`crate::speaker_engine::SpeakerEngine::attribute_turn_to_known_voice`].
    pub fn attribute_turn_to_known_voice(&self, embedding: &[f32]) -> Option<String> {
        self.engine.attribute_turn_to_known_voice(embedding)
    }

    /// [`Self::attribute_turn_to_known_voice`], plus the door pyannote's own
    /// cannot-link verdict opens — see
    /// [`crate::speaker_engine::SpeakerEngine::attribute_turn_with_cannot_link`]
    /// for the full contract, including both "Known risk" paragraphs on its doc
    /// comment. `cannot_link` must be a genuine
    /// [`crate::speaker_engine::segmentation::TurnOrigin::same_speaker_as`]
    /// result for THIS turn against another run in the SAME window, passed
    /// straight through with no conversion — the caller is the only guard the
    /// engine has against a `None` (no opinion) or `Some(true)` (must-link)
    /// being spelled as a cannot-link.
    pub fn attribute_turn_with_cannot_link(
        &self,
        embedding: &[f32],
        cannot_link: Option<bool>,
    ) -> Option<String> {
        self.engine
            .attribute_turn_with_cannot_link(embedding, cannot_link)
    }

    /// Bind a turn to a cluster the segmentation model already attributed it to
    /// — see
    /// [`crate::speaker_engine::SpeakerEngine::attach_embedding_to_cluster`],
    /// including why `teach` must be false for a padded turn.
    pub fn attach_embedding_to_cluster(
        &self,
        cluster_id: &str,
        embedding: &[f32],
        teach: bool,
    ) -> bool {
        self.engine
            .attach_embedding_to_cluster(cluster_id, embedding, teach)
    }

    /// Test-observable: how many embeddings a cluster's centroid has folded
    /// in, mirroring `gates::MIN_EMBEDDING_OBSERVATIONS_FOR_AUTHORITY`'s bar.
    #[cfg(test)]
    pub(crate) fn embedding_count_for_cluster(&self, cluster_id: &str) -> u32 {
        self.engine.embedding_count_for_cluster(cluster_id)
    }

    /// Test-observable: the local speaker timeline's raw spans.
    #[cfg(test)]
    pub(crate) fn local_timeline_snapshot_for_test(&self) -> Vec<(i64, i64, String)> {
        self.local_timeline
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .map(|s| (s.start_ms, s.end_ms, s.cluster_id.clone()))
            .collect()
    }

    /// Point one committed segment at `speaker_id` (LUM-0066 late binding: a
    /// label-less segment commits with no speaker, then its embedding lands and
    /// names the acoustic cluster it belongs to). Returns true when it applied.
    pub fn assign_segment_speaker(&self, segment_id: &str, speaker_id: &str, reason: &str) -> bool {
        let mut segments = self
            .segments_write()
            .expect("segments content epoch exhausted");
        let now = self.next_live_update_ms();
        for row in segments.iter_mut() {
            if row.id == segment_id {
                if row.provider_revision_applied && reason == "acoustic_cluster" {
                    return false;
                }
                if row.speaker_id.as_deref() == Some(speaker_id) {
                    return false;
                }
                if !Self::advance_automatic_row_speaker_revision(row) {
                    return false;
                }
                row.speaker_id = Some(speaker_id.to_string());
                row.speaker_updated_at = Some(now);
                row.speaker_update_reason = Some(reason.to_string());
                return true;
            }
        }
        false
    }

    /// Reconcile every committed transcript row touched by a newly processed
    /// local acoustic window. Vendor finals can arrive in fragments shorter than
    /// the 1.2 s embedding floor, and the worker deliberately drains a late
    /// burst to its newest job. A rolling window can therefore discover local
    /// speaker spans for several earlier rows at once; only updating the newest
    /// row leaves the earlier provisional vendor clusters visible as phantom
    /// speakers (LUM-0103).
    ///
    /// Returns the distinct local cluster ids that own rows in the window so the
    /// worker can retry enrolled-voice recognition for each one.
    pub fn attribute_segments_to_local_speakers_in_range(
        &self,
        context_start_ms: i64,
        context_end_ms: i64,
    ) -> (Vec<String>, usize) {
        self.attribute_segments_in_range(context_start_ms, context_end_ms)
    }

    fn attribute_segments_in_range(
        &self,
        context_start_ms: i64,
        context_end_ms: i64,
    ) -> (Vec<String>, usize) {
        // The live row attributor owns row speakers; the grid only builds its timeline.
        if self.grid_row_writers_retired() {
            return (Vec::new(), 0);
        }
        if !self.local_first() || context_end_ms <= context_start_ms {
            return (Vec::new(), 0);
        }

        // Snapshot before taking the segment write lock. `apply_merge_effect`
        // writes segments then timeline, so retaining a timeline lock here would
        // invert lock order and permit a deadlock.
        let timeline: Vec<LocalSpeakerSegment> = self
            .local_timeline
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .cloned()
            .collect();
        if timeline.is_empty() {
            return (Vec::new(), 0);
        }

        let mut owners = HashSet::new();
        let mut reassigned = 0usize;
        let mut segments = self
            .segments_write()
            .expect("segments content epoch exhausted");
        let now = self.next_live_update_ms();
        // Snapshot before the mutable pass below, the same way
        // `finalize_adjacent_unattributed_fragments` snapshots its donor pool:
        // the LUM-0232 provider-token contradiction check (see
        // `local_first_window_claim_withheld`) needs read access to every
        // row's own turn/provider-token history while the loop holds one row
        // mutably, which an iterator over the same `VecDeque` cannot do.
        // Collects only `TokenHistoryFact`'s five fields (review B-6), never
        // `text` or `lexical_evidence` -- a full `LiveTranscriptSegment` clone
        // was the expensive way to do this and read nothing the predicate
        // uses.
        let token_history: Vec<TokenHistoryFact> = segments
            .iter()
            .map(TokenHistoryFact::from_segment)
            .collect();
        for row in segments.iter_mut() {
            if row.end_ms <= context_start_ms || row.start_ms >= context_end_ms {
                continue;
            }
            // Manual and recognition/merge ownership is terminal here. Only an
            // assignment made by this rolling local-window path may be revised
            // as more overlapping boundary evidence arrives — either of its two
            // reasons, since a row this path has already corrected once is still
            // its own to correct again.
            if row.speaker_id.is_some()
                && !matches!(
                    row.speaker_update_reason.as_deref(),
                    Some(LOCAL_FIRST_WINDOW) | Some(LOCAL_FIRST_RELABEL)
                )
            {
                continue;
            }
            // Only the challenger's identity is taken from here now. Its
            // observation count is deliberately dropped: the relabel rule counts
            // supporting windows itself, from the same spans, so there is one
            // counter behind the decision rather than two that can disagree.
            let Some((cluster_id, _observations, overlap_ms)) =
                Self::local_speaker_evidence(timeline.iter(), row.start_ms, row.end_ms)
            else {
                continue;
            };
            // The same coverage bar the commit-time claim clears
            // (`local_first_window_candidate`), because this is the same claim
            // by the same writer — both stamp `local_first_window`, and a rule
            // that holds on one arm and not the other is not a rule.
            //
            // It was missing here, and the measurement found it: a 6 500 ms row
            // named on a single 1 569 ms span, 24% of itself, by this sweep.
            // Arriving later than the commit path means having MORE evidence,
            // not being excused from having any: a span covering a quarter of a
            // row is as thin an argument at the end of a turn as at the start
            // of one.
            let row_ms = row.end_ms.saturating_sub(row.start_ms);
            if row_ms > 0
                && overlap_ms.saturating_mul(MIN_SWEEP_COVERAGE_DEN)
                    < row_ms.saturating_mul(MIN_SWEEP_COVERAGE_NUM)
            {
                continue;
            }
            owners.insert(cluster_id.clone());
            if row.speaker_id.as_deref() != Some(cluster_id.as_str()) {
                // Everything this path used to decide here lives in
                // [`RowRelabelEvidence`] now, because the bounded boundary
                // planner decides the same thing and the two copies drifted:
                // every guard added for the owner's reported row sat on this
                // one while their session took the other. The `Vec` sort that
                // used to compute union coverage here is gone with it — the
                // planner's contract forbids allocating, and one rule cannot
                // have two costs.
                //
                // What the evidence is gathered from, and why each piece
                // matters, is documented on that type. In short, for this row:
                // who the challenger is, who the name on it belongs to, and
                // every acoustic run that touches it.
                let mut evidence =
                    RowRelabelEvidence::for_row(row.start_ms, row.end_ms, row.speaker_id.is_some());
                for segment in &timeline {
                    let role = if segment.cluster_id == cluster_id {
                        RelabelSpanRole::Challenger
                    } else if row.speaker_id.as_deref() == Some(segment.cluster_id.as_str()) {
                        RelabelSpanRole::Incumbent
                    } else {
                        RelabelSpanRole::Other
                    };
                    evidence.observe(segment.start_ms, segment.end_ms, role);
                }
                if !evidence.may_replace_visible_speaker() {
                    continue;
                }
                // Two different events wear one name unless we separate them.
                // Giving an unattributed row its first speaker is the pipeline
                // working. Changing the name on a row the reader has already
                // read is a silent correction, and the frontend shows the
                // "auto-corrected" marker only for reasons on its allowlist —
                // so an unmarked relabel is the app quietly swapping who said
                // something while somebody is looking at it.
                let corrects_a_visible_name = row.speaker_id.is_some();
                // LUM-0232 (2026-08-21 mislabel trace): a first attribution
                // (never a relabel -- this rule is scoped to `local_first_window`
                // claims only) is withheld when the vendor's own evidence
                // contradicts it: this turn opened on a provider token first
                // seen in this epoch, and `cluster_id`'s own finals here carry
                // a different dominant token. See
                // `local_first_window_claim_withheld` for the full contract.
                if !corrects_a_visible_name
                    && row.provider_turn.is_some()
                    && Self::local_first_window_claim_withheld(
                        token_history.iter(),
                        row.turn_key.as_deref(),
                        row.turn_epoch.sequence,
                        row.provider_turn.as_ref(),
                        &cluster_id,
                    )
                {
                    continue;
                }
                if !Self::advance_automatic_row_speaker_revision(row) {
                    continue;
                }
                #[cfg(test)]
                if corrects_a_visible_name {
                    self.local_window_writer_relabels
                        .fetch_add(1, Ordering::Relaxed);
                }
                row.speaker_id = Some(cluster_id);
                row.speaker_updated_at = Some(now);
                row.speaker_update_reason = Some(
                    if corrects_a_visible_name {
                        LOCAL_FIRST_RELABEL
                    } else {
                        LOCAL_FIRST_WINDOW
                    }
                    .to_string(),
                );
                reassigned += 1;
            }
        }

        let mut owners: Vec<String> = owners.into_iter().collect();
        owners.sort();
        (owners, reassigned)
    }

    /// Resolve tiny unassigned fragments once capture and the acoustic worker
    /// have both stopped. A vendor can deliver its last word after the final
    /// local window has drained, leaving a permanent `Identifying…` row even
    /// though it is contiguous with an already-resolved utterance. Inherit only
    /// when close neighbours on both sides agree; one-sided adjacency may be a
    /// new speaker's first words and must remain explicitly unknown.
    pub fn finalize_provider_correlated_fragments(&self) -> usize {
        self.reconcile_provider_correlated_fragments(None)
    }

    /// Repair provider-labelled fragments touched by one completed acoustic
    /// window. Anchor evidence remains meeting-wide, but only rows overlapping
    /// this half-open range may change owner. Turn membership is deliberately
    /// absent from the repair list, so a late owner correction cannot move text
    /// to another turn.
    pub fn reconcile_provider_fragments_in_range(
        &self,
        context_start_ms: i64,
        context_end_ms: i64,
    ) -> usize {
        if context_end_ms <= context_start_ms {
            return 0;
        }
        self.reconcile_provider_correlated_fragments(Some((context_start_ms, context_end_ms)))
    }

    fn reconcile_provider_correlated_fragments(&self, scope: Option<(i64, i64)>) -> usize {
        // The live row attributor owns row speakers; the grid only builds its timeline.
        if self.grid_row_writers_retired() {
            return 0;
        }
        if !self.local_first() {
            return 0;
        }

        let projected = self.snapshot_speakers_for_saving(usize::MAX);
        let provisional_ids: HashSet<String> = projected
            .iter()
            .filter(|speaker| crate::db::speaker_source_is_hidden(&speaker.match_source))
            .map(|speaker| speaker.id.clone())
            .collect();
        let durable_ids: HashSet<String> = projected
            .iter()
            .filter(|speaker| !crate::db::speaker_source_is_hidden(&speaker.match_source))
            .map(|speaker| speaker.id.clone())
            .collect();
        if provisional_ids.is_empty() && durable_ids.is_empty() {
            return 0;
        }

        #[derive(Default)]
        struct AnchorEvidence {
            duration_ms: i64,
            finals: usize,
        }

        let snapshot: Vec<LiveTranscriptSegment> = self
            .segments
            .read()
            .unwrap_or_else(|error| error.into_inner())
            .iter()
            .cloned()
            .collect();
        let mut anchors: HashMap<ScopedProviderTurn, HashMap<String, AnchorEvidence>> =
            HashMap::new();
        let mut provider_labels_by_provisional: HashMap<String, HashSet<ScopedProviderTurn>> =
            HashMap::new();
        for row in &snapshot {
            let Some(provider_turn) = row.provider_turn.as_ref() else {
                continue;
            };
            let Some(speaker_id) = row.speaker_id.as_ref() else {
                continue;
            };
            if durable_ids.contains(speaker_id) {
                let evidence = anchors
                    .entry(provider_turn.clone())
                    .or_default()
                    .entry(speaker_id.clone())
                    .or_default();
                evidence.duration_ms = evidence
                    .duration_ms
                    .saturating_add(row.end_ms.saturating_sub(row.start_ms).max(0));
                evidence.finals = evidence.finals.saturating_add(1);
            } else if provisional_ids.contains(speaker_id) {
                provider_labels_by_provisional
                    .entry(speaker_id.clone())
                    .or_default()
                    .insert(provider_turn.clone());
            }
        }

        // A provider label is usable only when exactly one local speaker has a
        // substantial durable anchor. Ignore isolated sub-threshold durable
        // fragments: real providers can flip a 60 ms acknowledgment at a turn
        // boundary, and letting that veto seconds of otherwise consistent
        // evidence leaves every brief turn for that person permanently
        // unknown. Two substantial local owners still conflict and fail
        // closed.
        let provider_to_durable: HashMap<ScopedProviderTurn, String> = anchors
            .into_iter()
            .filter_map(|(provider_turn, candidates)| {
                let mut substantial = candidates.into_iter().filter(|(_, evidence)| {
                    evidence.duration_ms >= MIN_PROVIDER_CORRELATION_ANCHOR_MS
                        || evidence.finals >= MIN_PROVIDER_CORRELATION_ANCHOR_FINALS
                });
                let (speaker_id, _) = substantial.next()?;
                substantial
                    .next()
                    .is_none()
                    .then_some((provider_turn, speaker_id))
            })
            .collect();
        if provider_to_durable.is_empty() {
            return 0;
        }

        let mut repairs = Vec::new();
        for row in &snapshot {
            if scope.is_some_and(|(start_ms, end_ms)| {
                !overlaps_half_open(row.start_ms, row.end_ms, start_ms, end_ms)
            }) {
                continue;
            }
            let Some(provider_turn) = row.provider_turn.as_ref() else {
                continue;
            };
            let Some(target_id) = provider_to_durable.get(provider_turn) else {
                continue;
            };
            if row.speaker_id.as_deref() == Some(target_id.as_str()) {
                continue;
            }
            let repairable = row
                .speaker_id
                .as_ref()
                .is_none_or(|speaker_id| provisional_ids.contains(speaker_id));
            if !repairable {
                continue;
            }

            if let Some(current_id) = row.speaker_id.as_ref() {
                let single_provider_cluster = provider_labels_by_provisional
                    .get(current_id)
                    .is_some_and(|labels| labels.len() == 1);
                if single_provider_cluster {
                    let contradiction = match (
                        self.engine.embedding_for_cluster(current_id),
                        self.engine.embedding_for_cluster(target_id),
                    ) {
                        (Some((current, current_count)), Some((target, target_count)))
                            if current_count
                                >= crate::speaker_engine::gates::MIN_EMBEDDING_OBSERVATIONS_FOR_AUTHORITY
                                && target_count
                                    >= crate::speaker_engine::gates::MIN_EMBEDDING_OBSERVATIONS_FOR_AUTHORITY
                                && current.len() == target.len() =>
                        {
                            crate::speaker_engine::gates::cosine_similarity(&current, &target)
                                < crate::speaker_engine::gates::MAX_ACOUSTIC_COSINE_FOR_DISTINCT
                        }
                        _ => false,
                    };
                    if contradiction {
                        continue;
                    }
                }
            }

            repairs.push((row.id.clone(), row.speaker_id.clone(), target_id.clone()));
        }

        let mut resolved = 0usize;
        let mut segments = self
            .segments_write()
            .expect("segments content epoch exhausted");
        let now = self.next_live_update_ms();
        for (segment_id, expected_current, target_id) in repairs {
            let Some(row) = segments.iter_mut().find(|row| row.id == segment_id) else {
                continue;
            };
            if row.speaker_id != expected_current {
                continue;
            }
            if !Self::advance_automatic_row_speaker_revision(row) {
                continue;
            }
            row.speaker_id = Some(target_id);
            row.speaker_updated_at = Some(now);
            row.speaker_update_reason = Some("finalize_provider_correlation".to_string());
            resolved += 1;
        }
        resolved
    }

    pub fn finalize_adjacent_unattributed_fragments(&self) -> usize {
        // The live row attributor owns row speakers; the grid only builds its timeline.
        if self.grid_row_writers_retired() {
            return 0;
        }
        // A local cluster backed only by a tiny boundary fragment is rendered
        // as provisional/Unknown. Treat that row like a null attribution for
        // the conservative two-sided adjacency repair below. This does not
        // promote the weak cluster or guess across a real speaker boundary.
        let provisional_ids: HashSet<String> = self
            .snapshot_speakers_for_saving(usize::MAX)
            .into_iter()
            .filter(|speaker| crate::db::speaker_source_is_hidden(&speaker.match_source))
            .map(|speaker| speaker.id)
            .collect();
        // The worker drain completes before this method runs. A short vendor
        // final may have committed before its covering acoustic context, so
        // replay the now-complete local timeline before falling back to textual
        // adjacency. Snapshot first to preserve the timeline -> segments lock
        // order used throughout this buffer.
        let timeline: Vec<LocalSpeakerSegment> = self
            .local_timeline
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .cloned()
            .collect();
        // How far the engine has actually LOOKED, which is not the same as how
        // far it could name (LUM-0265). Snapshotted here, beside the timeline
        // and before the segments lock, to keep the timeline -> segments order.
        let analysed_to_ms = self.local_timeline_analysed_to_ms();
        let mut segments = self
            .segments_write()
            .expect("segments content epoch exhausted");
        let now = self.next_live_update_ms();
        let mut resolved = 0usize;
        // LUM-0232 review B-3: a row the window writers withheld is not a row
        // this heartbeat repair (run every 10s, not only at stop) may hand
        // back to the exact cluster the vendor contradicted. One lean
        // snapshot, reused by both writers below, the same way the sweep
        // site's `token_history` is (review B-6): never `text` or
        // `lexical_evidence`.
        let token_history: Vec<TokenHistoryFact> = segments
            .iter()
            .map(TokenHistoryFact::from_segment)
            .collect();

        if self.local_first() && !timeline.is_empty() {
            for row in segments.iter_mut().filter(|row| row.speaker_id.is_none()) {
                // Dominance, not unanimity: the worker drain has completed
                // above, so this is the whole timeline and a lone 100 ms tail
                // from the outgoing speaker is not a reason to leave a row
                // unknown. See `dominant_local_speaker_at`.
                let Some(speaker_id) =
                    Self::dominant_local_speaker_at(timeline.iter(), row.start_ms, row.end_ms)
                else {
                    continue;
                };
                if row.provider_turn.is_some()
                    && Self::local_first_window_claim_withheld(
                        token_history.iter(),
                        row.turn_key.as_deref(),
                        row.turn_epoch.sequence,
                        row.provider_turn.as_ref(),
                        &speaker_id,
                    )
                {
                    continue;
                }
                if !Self::advance_automatic_row_speaker_revision(row) {
                    continue;
                }
                row.speaker_id = Some(speaker_id);
                row.speaker_updated_at = Some(now);
                row.speaker_update_reason = Some(FINALIZE_LOCAL_TIMELINE_REASON.to_string());
                resolved += 1;
            }
        }

        // LUM-0232: the vendor-epoch bridge. A row the strict acoustic replay
        // just above still could not name -- `LocalRangeEvidence::None`, the
        // local timeline has NO opinion about this exact span, not a
        // contradicted or ambiguous one -- may still share a vendor
        // diarization token, within this same vendor epoch, with a row local
        // acoustics DID attribute with confidence. That is the vendor
        // asserting "same mouth" about a span independent of its neighbours,
        // which is why this is not the adjacency guess below: it reads the
        // row's own vendor evidence, never a neighbouring row's owner.
        //
        // Snapshot first: `vendor_epoch_bridge_owner` needs read access to
        // every row's `provider_turn`/`speaker_id`/`speaker_update_reason`
        // while the loop below holds `row` mutably, and a snapshot also
        // freezes the pool of eligible donors before any row in it can be
        // bridged itself -- which is what keeps a bridge from ever donating
        // through another bridge (no transitive chains).
        if self.local_first() {
            let donor_snapshot: Vec<LiveTranscriptSegment> = segments.iter().cloned().collect();
            for row in segments.iter_mut().filter(|row| row.speaker_id.is_none()) {
                let admits = self.channel_admits_for(row.start_ms, row.end_ms);
                let sole_local = self.sole_local_owner_for(row.start_ms, row.end_ms);
                if Self::local_range_evidence_over(
                    timeline.iter(),
                    row.start_ms,
                    row.end_ms,
                    admits.as_ref().map(|f| f as &dyn Fn(&str) -> bool),
                    sole_local.as_deref(),
                ) != LocalRangeEvidence::None
                {
                    continue;
                }
                let Some(provider_turn) = row.provider_turn.as_ref() else {
                    continue;
                };
                let Some(owner) = Self::vendor_epoch_bridge_owner(
                    donor_snapshot.iter(),
                    timeline.iter(),
                    provider_turn,
                    &row.id,
                ) else {
                    continue;
                };
                if !Self::advance_automatic_row_speaker_revision(row) {
                    continue;
                }
                row.speaker_id = Some(owner);
                row.speaker_updated_at = Some(now);
                row.speaker_update_reason = Some(VENDOR_EPOCH_BRIDGE.to_string());
                resolved += 1;
            }
        }

        let mut run_start = 0usize;
        while run_start < segments.len() {
            let repairable = |row: &LiveTranscriptSegment| {
                row.speaker_id
                    .as_ref()
                    .is_none_or(|speaker_id| provisional_ids.contains(speaker_id))
            };
            if !repairable(&segments[run_start]) {
                run_start += 1;
                continue;
            }

            let mut run_end = run_start;
            while run_end + 1 < segments.len()
                && repairable(&segments[run_end + 1])
                && segments[run_end + 1]
                    .start_ms
                    .saturating_sub(segments[run_end].end_ms)
                    <= FINALIZE_ADJACENCY_GAP_MS
            {
                run_end += 1;
            }

            let run_duration = segments[run_end]
                .end_ms
                .saturating_sub(segments[run_start].start_ms);
            if run_duration <= FINALIZE_MAX_UNATTRIBUTED_RUN_MS {
                // How far a resolved neighbour may sit depends on how long the
                // run is, because that is what the risk depends on: an
                // interjection-length run really can belong to somebody else,
                // and a word sliver cannot (LUM-0245).
                let gap_allowance = if run_duration <= MAX_WORD_SLIVER_RUN_MS {
                    FINALIZE_SLIVER_ADJACENCY_GAP_MS
                } else {
                    FINALIZE_ADJACENCY_GAP_MS
                };
                let previous = run_start.checked_sub(1).and_then(|candidate| {
                    let row = &segments[candidate];
                    row.speaker_id.as_ref().and_then(|speaker_id| {
                        let gap = segments[run_start].start_ms.saturating_sub(row.end_ms);
                        (gap <= gap_allowance).then(|| speaker_id.clone())
                    })
                });
                let next = segments.get(run_end + 1).and_then(|row| {
                    row.speaker_id.as_ref().and_then(|speaker_id| {
                        let gap = row.start_ms.saturating_sub(segments[run_end].end_ms);
                        (gap <= gap_allowance).then(|| speaker_id.clone())
                    })
                });
                let inherited = match (previous, next) {
                    (Some(left), Some(right)) if left == right => Some(left),
                    _ => None,
                };

                // Textual adjacency is a guess, and acoustic evidence outranks
                // it (LUM-0193). Inheriting a short unattributed run from the
                // identical speaker on both sides is right for that person's own
                // filler — "yeah", "mm hmm" — and catastrophic for somebody
                // else's interjection, which has exactly the same shape. A
                // participant who only ever says short things is nothing but
                // runs of this shape, so this rule silently dissolved them into
                // whoever they interrupted, under that person's name.
                //
                // The guard only ever REFUSES an inheritance; it can never
                // create or rename a speaker. When the acoustic timeline covers
                // any row of the run and names a different voice, the honest
                // outcome is to leave the run unattributed — an unknown row is
                // visibly uncertain and a user can fix it, whereas a confident
                // wrong name is a quote put in somebody's mouth.
                // The refusal uses the STRICT lookup, not the max-overlap one.
                // Overruling a textual inheritance needs evidence good enough to
                // stand on its own: every overlapping observation agreeing, and
                // covering at least half the row. A max-overlap guess would veto
                // inheritances that were right, trading a wrong name for an
                // unknown one and losing on both fixtures.
                let acoustically_contradicted = inherited.as_ref().is_some_and(|candidate| {
                    (run_start..=run_end).any(|index| {
                        Self::unambiguous_local_speaker_at(
                            timeline.iter(),
                            segments[index].start_ms,
                            segments[index].end_ms,
                        )
                        .is_some_and(|observed| observed != *candidate)
                    })
                });

                // LUM-0232 review B-3: `acoustically_contradicted` only
                // catches a DIFFERENT observed cluster, never the inherited
                // candidate itself, so a row the window writers withheld --
                // exactly this run's shape, a short interjection bounded by
                // the same speaker on both sides -- could otherwise be
                // handed straight back to the cluster the vendor contradicted
                // at its provider-boundary turn. Any row in the run failing
                // the same gate refuses the whole run's inheritance,
                // conservative the same way `acoustically_contradicted` is.
                let vendor_contradicted = inherited.as_ref().is_some_and(|candidate| {
                    (run_start..=run_end).any(|index| {
                        let row = &segments[index];
                        row.provider_turn.is_some()
                            && Self::local_first_window_claim_withheld(
                                token_history.iter(),
                                row.turn_key.as_deref(),
                                row.turn_epoch.sequence,
                                row.provider_turn.as_ref(),
                                candidate,
                            )
                    })
                });

                // LUM-0265: and the run must have been LOOKED AT before its
                // silence counts for anything.
                //
                // Both guards above are refusals, so both are false when the
                // acoustic timeline has nothing to say. That is correct when
                // the timeline has finished with this stretch and found no
                // voice worth a segment — a 150 ms sliver can never earn its
                // own embedding, and inheriting it from the identical speaker
                // on both sides is right 95.7% of the time
                // (`a_word_sliver_inherits_across_a_wider_gap_than_an_utterance_may`).
                //
                // It is not correct while the embedding covering the run is
                // still in flight. There the guards are quiet because nobody
                // has listened yet, and inheriting on that quiet is how
                // somebody else's short interjection gets published under the
                // name of whoever they interrupted — the owner's "some small
                // chunks are identified under wrong speaker".
                //
                // Deferring costs a pass, not a decision: this runs on a
                // heartbeat, the run stays visibly unattributed until then, and
                // the next pass decides with the evidence actually in hand.
                // An empty timeline is the third case, and it must not be
                // folded into the second. A session whose acoustic engine
                // produced nothing at all — no embedder, a local-only stream,
                // the first seconds before the first window lands — will never
                // grow an opinion, so waiting for one waits forever and this
                // rule would simply stop existing there. That is the behaviour
                // before this change, and it stays.
                let run_examined = match analysed_to_ms {
                    None => true,
                    Some(analysed_to) => analysed_to >= segments[run_end].end_ms,
                };

                // LUM-0267: above a word sliver, inheriting needs acoustic
                // evidence FOR the candidate, not merely the absence of
                // evidence against them.
                //
                // Every other guard here is a refusal, so all of them stay
                // quiet when the timeline has no opinion — and that is exactly
                // the shape somebody else's interjection has: too short and too
                // surrounded to earn its own window, bounded by the same person
                // on both sides. This writer's own comment predicted it ("right
                // for that person's own filler and catastrophic for somebody
                // else's interjection, which has exactly the same shape"), and
                // the live replay measured it: wrong on 2 of the 2 rows it
                // wrote, while the writers either side were right 83% and 79%
                // of the time.
                //
                // **This reverses LUM-0206**, which decided that unresolved
                // evidence must not veto a correct inheritance. The owner took
                // that decision on 2026-08-29 with the trade measured in front
                // of them: rows carrying somebody else's name 23.3% -> 16.7%,
                // rows left unnamed 10.0% -> 13.3%, on the meeting-shaped live
                // fixture. The standing preference it rests on is that an
                // unattributed row beats a wrong name (LUM-0230 finding 3/8) —
                // an unknown row is visibly uncertain and a reader can fix it;
                // a confident wrong name is a quote in somebody's mouth.
                //
                // The known cost is the reader's own fillers: those now go
                // unnamed when no window covered them. A 150 ms sliver is
                // exempt and keeps its measured 95.7%, and so does a session
                // with no acoustic opinion at all — no embedder, a local-only
                // stream, the seconds before the first window lands. Demanding
                // support there would not defer the decision, it would delete
                // the rule, because that timeline will never grow an opinion.
                let support_required =
                    run_duration > MAX_WORD_SLIVER_RUN_MS && analysed_to_ms.is_some();
                let acoustically_supported = inherited.as_ref().is_some_and(|candidate| {
                    (run_start..=run_end).any(|index| {
                        Self::unambiguous_local_speaker_at(
                            timeline.iter(),
                            segments[index].start_ms,
                            segments[index].end_ms,
                        )
                        .is_some_and(|observed| observed == *candidate)
                    })
                });
                if let Some(speaker_id) = inherited
                    .filter(|_| !support_required || acoustically_supported)
                    .filter(|_| run_examined && !acoustically_contradicted && !vendor_contradicted)
                {
                    for index in run_start..=run_end {
                        if !Self::advance_automatic_row_speaker_revision(&mut segments[index]) {
                            continue;
                        }
                        segments[index].speaker_id = Some(speaker_id.clone());
                        segments[index].speaker_updated_at = Some(now);
                        segments[index].speaker_update_reason =
                            Some("finalize_adjacent".to_string());
                        resolved += 1;
                    }
                }
            }

            run_start = run_end + 1;
        }

        resolved
    }

    /// Judge every local timeline span again, at the end, against the centroids
    /// the whole meeting produced — and move the ones that were decided too
    /// early against a centroid that barely existed yet.
    ///
    /// This is the last thing the LUM-0267 measurement left standing. Every
    /// other writer in this file reads the timeline; when a stretch of one
    /// person's audio is *on the timeline* under somebody else's cluster, no
    /// attribution rule can reach it, and the rows over it were wrong with
    /// their wrong cluster covering 85–100% of them. Coverage floors, dominance,
    /// adjacency support — all of them correctly concluded that the evidence
    /// said A. The evidence said A because the evidence was wrong.
    ///
    /// Why the end is different from the moment the span was written: a cluster
    /// centroid starts at one observation and is folded toward every later one.
    /// A span embedded in the opening seconds is compared against a roster that
    /// is one person deep and a centroid that is one window wide; the same span
    /// compared at the end meets a centroid built from everything that person
    /// said. Nothing about the audio changed — the reference did. That is the
    /// same insight as the commit-time coverage floor (do not decide before the
    /// evidence exists), one layer down: do not *keep* a decision made before
    /// the reference existed.
    ///
    /// **Deliberately hard to trigger.** A span moves only when
    ///
    /// * its nearest centroid is not the cluster it currently sits on, and
    /// * that nearest centroid clears the single-observation identity bar
    ///   ([`gates::MIN_ACOUSTIC_COSINE_FOR_SINGLE_OBS_MATCH`], 0.60) — the bar
    ///   this codebase already uses for "this is that person" on thin evidence,
    ///   and
    /// * it beats the current cluster by [`MIN_RECLUSTER_COSINE_MARGIN`].
    ///
    /// A near-tie is left where it is. That is not timidity: a span the
    /// centroids genuinely disagree about is a span whose audio resembles two
    /// people, and swapping it on a hair's-breadth lead trades one arbitrary
    /// answer for another while rewriting a name somebody has already read.
    ///
    /// Returns the number of spans moved. Rows are NOT rewritten here — the
    /// caller re-runs the ordinary attribution over the affected range, so
    /// every existing guard on changing a visible name still applies and this
    /// pass cannot become a back door around them.
    /// `LUMEN_DEBUG_RECLUSTER=1` logs every span the pass looked at with both
    /// cosines, which is the only way to tell "the centroids agree with the
    /// timeline" from "the margin refused a real move".
    fn recluster_debug() -> bool {
        static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
        *ON.get_or_init(|| std::env::var("LUMEN_DEBUG_RECLUSTER").is_ok())
    }

    pub fn reconcile_local_timeline_against_final_centroids(&self) -> ReclusterOutcome {
        if !self.local_first() {
            return ReclusterOutcome::default();
        }
        let kept: Vec<RetainedSpanEmbedding> = self
            .local_span_embeddings
            .read()
            .unwrap_or_else(|error| error.into_inner())
            .iter()
            .cloned()
            .collect();
        if kept.is_empty() {
            return ReclusterOutcome::default();
        }
        // Decided against one roster, then applied — the same discipline the
        // stop-time sighting drain follows. Deciding and moving in one pass
        // lets each move change the centroid the next span is judged against,
        // which is a merge attractor: spans cascade onto whichever cluster
        // happened to be corrected first.
        let mut moves: Vec<(i64, i64, String)> = Vec::new();
        let mut demotions: Vec<(i64, i64)> = Vec::new();
        for span in &kept {
            let current = {
                let timeline = self
                    .local_timeline
                    .read()
                    .unwrap_or_else(|error| error.into_inner());
                timeline
                    .iter()
                    .find(|segment| {
                        segment.start_ms == span.start_ms && segment.end_ms == span.end_ms
                    })
                    .map(|segment| segment.cluster_id.clone())
            };
            // A span that is no longer on the timeline — aged out, merged away,
            // replaced by the boundary planner — has nothing to reconcile.
            let Some(current) = current else { continue };
            let Some((nearest, nearest_cosine)) =
                self.engine.nearest_cluster_cosine(&span.embedding)
            else {
                continue;
            };
            if Self::recluster_debug() {
                let current_cosine = self
                    .engine
                    .embedding_for_cluster(&current)
                    .map(|(centroid, _)| {
                        crate::speaker_engine::gates::cosine_similarity(&centroid, &span.embedding)
                    })
                    .unwrap_or(-1.0);
                Self::speaker_timeline_log(&format!(
                    "[recluster] span={}..{} current={current} cos={current_cosine:.3} \
                     nearest={nearest} cos={nearest_cosine:.3}",
                    span.start_ms, span.end_ms
                ));
            }
            // A span nobody's centroid recognises names nobody. Demoted, not
            // moved: the engine listened here and heard speech, and it cannot
            // say whose — which is what the unresolved store exists to record.
            //
            // The bar is the single-observation identity bar the rest of this
            // codebase already uses for "this is that person" on thin evidence.
            // Spans this pass sees confidently sit at 0.85–0.97; the ones under
            // the bar sit at 0.48–0.58, and they are not a tail of the same
            // distribution, they are a different population. Two of them, at
            // 0.556 and 0.584, were the entire evidence for the last wrong row
            // in the unpaced measurement — a 4 500 ms row named for the wrong
            // reader on two spans the embedder half-recognised.
            //
            // Only at stop time, where a span's weakness is final. Mid-session
            // the same span may simply be early.
            //
            // LUM-0276: the bar is the same question asked against this span's
            // own noise floor rather than a constant. The constant was 0.60,
            // and it is the last raw cosine floor on this path — the same shape
            // of mistake the assignment fix removed. On a degraded leg every
            // cosine compresses upward: 9 of 37 spans on the conference fixture
            // fall under 0.60 while sitting clear of every rival cluster, and
            // demoting those costs their rows a name for a reason that is about
            // the codec rather than the speaker. `settled_span_still_belongs`
            // keeps the absolute floor underneath and adds the normalised lead
            // on top, falling back to exactly this constant when there is no
            // cohort to judge against.
            if !self.engine.settled_span_still_belongs(&span.embedding) {
                demotions.push((span.start_ms, span.end_ms));
                continue;
            }
            if nearest == current {
                continue;
            }
            let current_cosine = self
                .engine
                .embedding_for_cluster(&current)
                .map(|(centroid, _)| {
                    crate::speaker_engine::gates::cosine_similarity(&centroid, &span.embedding)
                })
                .unwrap_or(-1.0);
            if nearest_cosine - current_cosine < MIN_RECLUSTER_COSINE_MARGIN {
                continue;
            }
            moves.push((span.start_ms, span.end_ms, nearest));
        }
        if moves.is_empty() && demotions.is_empty() {
            return ReclusterOutcome::default();
        }
        // Only what actually changed. Handing the caller the whole retained
        // extent would have it re-attribute rows this pass never touched, and
        // the sweep it re-runs has a lower coverage bar than the commit path —
        // so a blanket re-run names rows on evidence the live writers had
        // already, correctly, declined to name them on. Measured: it put a
        // wrong name back on a row that was honestly unnamed.
        let touched: Vec<(i64, i64)> = moves
            .iter()
            .map(|(start_ms, end_ms, _)| (*start_ms, *end_ms))
            .chain(demotions.iter().copied())
            .collect();
        let changed_extent = touched
            .iter()
            .map(|(start_ms, _)| *start_ms)
            .min()
            .zip(touched.iter().map(|(_, end_ms)| *end_ms).max());
        let mut changed = 0usize;
        {
            let mut timeline = self
                .timeline_write()
                .expect("local timeline content epoch exhausted");
            for (start_ms, end_ms, target) in moves {
                for segment in timeline.iter_mut() {
                    if segment.start_ms == start_ms
                        && segment.end_ms == end_ms
                        && segment.cluster_id != target
                    {
                        segment.cluster_id = target.clone();
                        changed += 1;
                    }
                }
            }
            let before = timeline.len();
            timeline.retain(|segment| {
                !demotions.iter().any(|(start_ms, end_ms)| {
                    segment.start_ms == *start_ms && segment.end_ms == *end_ms
                })
            });
            changed += before.saturating_sub(timeline.len());
        }
        // Outside the timeline lock, and after it: the unresolved store is a
        // separate lock and the documented order in this buffer is timeline
        // first. Recording the demoted spans as speech-without-an-owner is what
        // keeps "the engine heard nobody here" distinguishable from "the engine
        // has not reached here yet" — the distinction `analysed_to_ms` and every
        // caller that reads it depend on.
        for (start_ms, end_ms) in &demotions {
            self.record_unresolved_local_speaker_segment(*start_ms, *end_ms);
        }
        // A name whose evidence has just been demoted is a name with nothing
        // behind it. The window writers read the acoustic timeline and nothing
        // else, so when the timeline stops saying anything about a row they
        // wrote, their claim is void and the row goes back to unattributed.
        //
        // Leaving it would be the worst of the three outcomes: not a right
        // name, not an honest blank, but a confident wrong name with no
        // evidence at all under it. Measured before this existed — a 4 500 ms
        // row kept a reader's name after both spans supporting it were demoted.
        //
        // Scoped to the two reasons this pass is entitled to undo. Manual
        // ownership, recognition, merges and the vendor bridge do not read the
        // acoustic timeline, so demoting a span says nothing about them.
        let orphaned = self.clear_window_claims_without_evidence(&demotions);
        ReclusterOutcome {
            spans_changed: changed,
            rows_cleared: orphaned,
            changed_extent,
        }
    }

    /// Strip the speaker from every row the rolling-window writers own that no
    /// longer has any acoustic evidence under it, among rows overlapping
    /// `demoted`. Returns how many were cleared.
    fn clear_window_claims_without_evidence(&self, demoted: &[(i64, i64)]) -> usize {
        // The live row attributor owns row speakers; the grid only builds its timeline.
        if self.grid_row_writers_retired() {
            return 0;
        }
        if demoted.is_empty() {
            return 0;
        }
        let timeline: Vec<LocalSpeakerSegment> = self
            .local_timeline
            .read()
            .unwrap_or_else(|error| error.into_inner())
            .iter()
            .cloned()
            .collect();
        let mut segments = self
            .segments_write()
            .expect("segments content epoch exhausted");
        let now = self.next_live_update_ms();
        let mut cleared = 0usize;
        for row in segments.iter_mut() {
            if row.speaker_id.is_none()
                || !matches!(
                    row.speaker_update_reason.as_deref(),
                    Some(LOCAL_FIRST_WINDOW) | Some(LOCAL_FIRST_RELABEL)
                )
            {
                continue;
            }
            let touched = demoted
                .iter()
                .any(|(start_ms, end_ms)| *start_ms < row.end_ms && *end_ms > row.start_ms);
            if !touched {
                continue;
            }
            if Self::local_speaker_evidence(timeline.iter(), row.start_ms, row.end_ms).is_some() {
                continue;
            }
            if !Self::advance_automatic_row_speaker_revision(row) {
                continue;
            }
            row.speaker_id = None;
            row.speaker_updated_at = Some(now);
            row.speaker_update_reason = Some(RECLUSTER_EVIDENCE_WITHDRAWN.to_string());
            cleared += 1;
        }
        cleared
    }

    /// Reassign every segment from one speaker UUID to another.
    pub fn reassign_all_segments_from_speaker(
        &self,
        from_speaker_id: &str,
        to_speaker_id: &str,
        reason: &str,
    ) -> usize {
        if from_speaker_id == to_speaker_id {
            return 0;
        }
        let mut count = 0usize;
        let mut segments = self
            .segments_write()
            .expect("segments content epoch exhausted");
        let now = self.next_live_update_ms();
        for row in segments.iter_mut() {
            if row.speaker_id.as_deref() == Some(from_speaker_id) {
                if !Self::advance_automatic_row_speaker_revision(row) {
                    continue;
                }
                row.speaker_id = Some(to_speaker_id.to_string());
                row.speaker_updated_at = Some(now);
                row.speaker_update_reason = Some(reason.to_string());
                count += 1;
            }
        }
        count
    }

    /// Reassign every in-memory segment overlapping `[start_ms, end_ms]` to
    /// `speaker_id`. Used by the Transcript tab's per-sentence speaker picker
    /// while capture is still in RAM.
    /// Reassign every buffered segment inside the half-open span
    /// `[start_ms, end_ms)`.
    ///
    /// The live buffer has to answer this question the same way the database
    /// does, or a correction means one thing during the meeting and another
    /// after it. See `DbHandle::assign_speaker_for_range` for why touching the
    /// boundary is not overlapping: rows are contiguous, so a closed range
    /// silently took a bite out of the neighbouring speaker's row.
    /// [`Self::assign_speaker_for_range`], but able to spare rows in the span
    /// that belong to somebody else.
    ///
    /// The live buffer has to answer this exactly as the database does, or a
    /// block correction means one thing while the meeting is running and a
    /// different thing once it is saved. See
    /// `DbHandle::assign_speaker_for_range_restricted` for why a block-wide
    /// span needs an owner and a single-row span did not.
    pub fn assign_speaker_for_range_restricted(
        &self,
        start_ms: i64,
        end_ms: i64,
        speaker_id: Option<&str>,
        reason: &str,
        restriction: RangeOwnerRestriction<'_>,
    ) -> usize {
        let mut count = 0usize;
        let mut segments = self
            .segments_write()
            .expect("segments content epoch exhausted");
        let now = self.next_live_update_ms();
        for row in segments.iter_mut() {
            if !overlaps_half_open(row.start_ms, row.end_ms, start_ms, end_ms) {
                continue;
            }
            if let RangeOwnerRestriction::CurrentOwner(owner) = restriction {
                if row.speaker_id.as_deref() != owner {
                    continue;
                }
            }
            if !Self::advance_row_speaker_revision(row) {
                continue;
            }
            row.source_attribution_locked = false;
            row.speaker_id = speaker_id.map(|s| s.to_string());
            row.speaker_updated_at = Some(now);
            row.speaker_update_reason = Some(reason.to_string());
            count += 1;
        }
        count
    }

    /// Most common `speaker_id` among segments inside `[start_ms, end_ms)`.
    pub fn dominant_speaker_id_in_range(&self, start_ms: i64, end_ms: i64) -> Option<String> {
        let g = self.segments.read().unwrap_or_else(|e| e.into_inner());
        let mut counts: HashMap<String, usize> = HashMap::new();
        for row in g.iter() {
            if !overlaps_half_open(row.start_ms, row.end_ms, start_ms, end_ms) {
                continue;
            }
            if let Some(ref sid) = row.speaker_id {
                *counts.entry(sid.clone()).or_default() += 1;
            }
        }
        counts
            .into_iter()
            .max_by_key(|(_, count)| *count)
            .map(|(sid, _)| sid)
    }

    fn touch_segments_for_speaker(&self, speaker_id: &str, reason: &str) {
        let mut segments = self
            .segments_write()
            .expect("segments content epoch exhausted");
        let now = self.next_live_update_ms();
        for row in segments.iter_mut() {
            if row.speaker_id.as_deref() == Some(speaker_id) {
                if !Self::advance_automatic_row_speaker_revision(row) {
                    continue;
                }
                row.speaker_updated_at = Some(now);
                row.speaker_update_reason = Some(reason.to_string());
            }
        }
    }

    /// The engine may remove an intermediate survivor before returning its
    /// batch. Resolve only that engine-issued chain before projecting rows.
    fn apply_merge_effects(&self, effects: &[MergeEffect]) {
        for (index, effect) in effects.iter().enumerate() {
            let mut canonical = effect.canonical_id.as_str();
            for later in &effects[index + 1..] {
                if later.orphan_id == canonical {
                    canonical = &later.canonical_id;
                }
            }
            if canonical == effect.canonical_id {
                self.apply_merge_effect(effect);
            } else {
                self.apply_merge_effect(&MergeEffect {
                    orphan_id: effect.orphan_id.clone(),
                    canonical_id: canonical.to_string(),
                    reason: effect.reason.clone(),
                });
            }
        }
    }

    /// Apply an engine merge effect to the segment store: the orphan's
    /// segments now belong to the canonical cluster.
    fn apply_merge_effect(&self, effect: &MergeEffect) {
        // A merge moves the orphan's rows onto the survivor, so it must move the
        // orphan's *standing* too. Without this, a cluster whose name a reader
        // has already seen loses it the moment it loses a merge: its rows land
        // on a survivor that never qualified, `match_source` recomputes to
        // `provisional`, and the row reads "Unknown speaker" again — the exact
        // defect the one-way promotion rule exists to prevent, arriving by a
        // different door.
        //
        // Found by independent review, not by us: the evidence tie-break added
        // alongside that rule is what first allows an already-promoted cluster
        // to lose a merge at all, so this door was opened by the same change
        // that closed the other one.
        //
        // Deliberately one-directional in effect but written as a union: the
        // survivor keeps its own promotion, and inherits the orphan's. Speech
        // that has ever earned a name keeps one, whichever side of the merge it
        // was on. The corroboration set moves for the same reason — it is the
        // evidence behind a promotion, and stranding it on a dead id would let
        // the survivor be demoted for want of proof the merge just absorbed.
        if self.cluster_was_promoted(&effect.orphan_id) {
            self.mark_cluster_promoted(&effect.canonical_id);
        }
        if let Ok(mut corroborated) = self.cannot_link_corroborated.write() {
            if corroborated.contains(&effect.orphan_id) {
                corroborated.insert(effect.canonical_id.clone());
            }
        }
        let _ = self.reassign_all_segments_from_speaker(
            &effect.orphan_id,
            &effect.canonical_id,
            &effect.reason,
        );
        self.canonicalize_source_rows_after_merge(effect);
        // Local-first attribution owns live speaker assignment (LUM-0073a2).
        // A merge in the engine removes the orphan cluster and re-points labels,
        // but the local timeline lives in this buffer. If it keeps spans for the
        // orphan id, a later final whose time overlaps that span can be assigned
        // back to the already-merged-away cluster, resurrecting delayed/flaky
        // speaker attribution in exactly the local-first live path. Keep the
        // timeline canonical alongside transcript rows.
        let mut timeline = self
            .timeline_write()
            .expect("local timeline content epoch exhausted");
        for seg in timeline.iter_mut() {
            if seg.cluster_id == effect.orphan_id {
                seg.cluster_id = effect.canonical_id.clone();
            }
        }
    }

    fn snapshot_row(&self, row: &LiveTranscriptSegment) -> TranscriptSegmentRow {
        TranscriptSegmentRow {
            presentation: row.presentation.clone(),
            id: row.id.clone(),
            meeting_id: self.meeting_id.clone(),
            start_ms: row.start_ms,
            end_ms: row.end_ms,
            text: row.text.to_string(),
            language: row.language.as_ref().map(ToString::to_string),
            confidence: row.confidence,
            speaker_id: row.speaker_id.clone(),
            turn_key: row.turn_key.as_ref().map(ToString::to_string),
            speaker_updated_at: row.speaker_updated_at,
            speaker_update_reason: row.speaker_update_reason.clone(),
            created_at: row.created_at,
        }
    }

    // ------------------------------------------------------------------
    // Speaker projection
    // ------------------------------------------------------------------

    pub fn snapshot_speakers(&self) -> Vec<SpeakerRow> {
        self.engine.snapshot_rows()
    }

    /// Speakers with actual evidence in this session: at least one final
    /// segment, the in-flight partial, a display name, or a voice-profile
    /// link. Clusters created proactively (SpeakersResult ahead of finals,
    /// forks that never received a word) are internal bookkeeping and must
    /// not reach the speaker strip or the flush document.
    pub fn snapshot_speakers_for_ui(&self) -> Vec<SpeakerRow> {
        self.snapshot_speakers_for_ui_limited(usize::MAX)
    }

    /// Same as [`Self::snapshot_speakers_for_ui`], but treats `max_visible` as a
    /// hard budget for anonymous clusters. Named/manual/profile-linked speakers
    /// are always kept; anonymous clusters compete by evidence strength (number
    /// of segments, total spoken duration, then first appearance). This suppresses
    /// short vendor over-detection artifacts like `Speaker 10` / `Speaker 11`
    /// when the meeting has fewer real participants than Speechmatics briefly
    /// hypothesized.
    pub fn snapshot_speakers_for_ui_limited(&self, max_visible: usize) -> Vec<SpeakerRow> {
        self.snapshot_speakers_with_evidence(max_visible, true)
    }

    /// The speakers as they are saved and as the repair paths read them: the same list
    /// without the live views' resting state (LUM-0329). Resting is how a view shows a small
    /// speaker that has gone silent while the meeting runs; it is never a saved value, and a
    /// resting speaker's lines are its own.
    pub fn snapshot_speakers_for_saving(&self, max_visible: usize) -> Vec<SpeakerRow> {
        self.snapshot_speakers_with_evidence(max_visible, false)
    }

    fn snapshot_speakers_with_evidence(&self, max_visible: usize, rest: bool) -> Vec<SpeakerRow> {
        let evidence: HashSet<String> = {
            let g = self.segments.read().unwrap_or_else(|e| e.into_inner());
            g.iter().filter_map(|r| r.speaker_id.clone()).collect()
        };
        let mut rows = self.engine.snapshot_rows_with_evidence(&evidence);

        #[derive(Default, Clone, Copy)]
        struct Stat {
            count: usize,
            substantial_count: usize,
            duration_ms: i64,
            max_contiguous_ms: i64,
            first_start_ms: i64,
            /// Where the speaker's newest line ends.
            last_end_ms: i64,
        }

        let settled_before_ms = if self.local_first()
            && self.audio_clock_contexts_active.load(Ordering::Relaxed)
            && !self.acoustic_finalized.load(Ordering::Relaxed)
        {
            self.last_local_context_end_ms
                .load(Ordering::Relaxed)
                .checked_sub(
                    self.local_context_advance_ms
                        .saturating_mul(LOCAL_SPEAKER_SETTLE_CADENCES),
                )
        } else {
            None
        };
        let mut intervals: HashMap<String, Vec<(i64, i64)>> = HashMap::new();
        // Speakers every one of whose lines the live row attributor wrote (LUM-0299). The
        // attributor founds a speaker only from two seconds of voiced audio or two rows that
        // agree, and the live view shows it only after two agreeing passes; the grid's budget
        // and settle window below, built for the grid's weak hypotheses, kept such a person
        // under "Unknown speaker" for about ten seconds more. See [`MIN_ATTRIBUTOR_SPEECH_MS`].
        let mut written_by_attributor: HashMap<String, bool> = HashMap::new();
        // Every committed line, with or without a speaker: what the attributor's floor is a
        // share of (LUM-0318).
        let mut meeting_spans: Vec<(i64, i64)> = Vec::new();
        {
            let g = self.segments.read().unwrap_or_else(|e| e.into_inner());
            for seg in g.iter() {
                meeting_spans.push((seg.start_ms, seg.end_ms));
                let Some(sid) = seg.speaker_id.as_ref() else {
                    continue;
                };
                let by_attributor = row_attribution::is_row_attribution_reason(
                    seg.speaker_update_reason.as_deref(),
                );
                *written_by_attributor.entry(sid.clone()).or_insert(true) &= by_attributor;
                // The watermark waits out the grid's next two contexts, which may still
                // rewrite a line's owner. No grid writer touches an attributor line.
                if !by_attributor
                    && settled_before_ms.is_some_and(|watermark| seg.end_ms > watermark)
                {
                    continue;
                }
                intervals
                    .entry(sid.clone())
                    .or_default()
                    .push((seg.start_ms, seg.end_ms));
            }
        }
        let mut stats: HashMap<String, Stat> = HashMap::new();
        for (speaker_id, mut spans) in intervals {
            spans.sort_unstable();
            let mut stat = Stat {
                first_start_ms: spans.first().map_or(0, |span| span.0),
                ..Stat::default()
            };
            let mut covered_until: Option<i64> = None;
            let mut contiguous_run: Option<(i64, i64)> = None;
            for (start_ms, end_ms) in spans {
                let end_ms = end_ms.max(start_ms);
                if end_ms == start_ms {
                    continue;
                }
                let added_ms = end_ms.saturating_sub(
                    covered_until.map_or(start_ms, |last_end| last_end.max(start_ms)),
                );
                if match covered_until {
                    None => true,
                    Some(last_end) => start_ms >= last_end,
                } {
                    // Adjacent/disjoint provider finals are separate textual
                    // observations; overlapping revisions of the same span are
                    // not allowed to multiply this count.
                    stat.count += 1;
                    if added_ms >= MIN_CONFIRMED_LOCAL_SPEECH_MS {
                        stat.substantial_count += 1;
                    }
                }
                stat.duration_ms = stat.duration_ms.saturating_add(added_ms);
                covered_until = Some(covered_until.map_or(end_ms, |last_end| last_end.max(end_ms)));

                contiguous_run = Some(match contiguous_run {
                    Some((run_start, run_end)) if start_ms <= run_end => {
                        (run_start, run_end.max(end_ms))
                    }
                    Some((run_start, run_end)) => {
                        stat.max_contiguous_ms = stat
                            .max_contiguous_ms
                            .max(run_end.saturating_sub(run_start));
                        (start_ms, end_ms)
                    }
                    None => (start_ms, end_ms),
                });
            }
            if let Some((run_start, run_end)) = contiguous_run {
                stat.max_contiguous_ms = stat
                    .max_contiguous_ms
                    .max(run_end.saturating_sub(run_start));
            }
            stat.last_end_ms = covered_until.unwrap_or(stat.first_start_ms);
            stats.insert(speaker_id, stat);
        }

        // Weak local acoustic identities are provisional. Overlapping finals
        // and 4 s contexts can observe the same mixed boundary several times,
        // so raw embedding/row counts alone are not confirmation. Require both
        // unique speech coverage and repeated finalized text evidence, unless
        // one clean sustained span is already long enough. The words and
        // embeddings remain available for recognition/heal, but no durable
        // person is created from one acknowledgement or boundary run.
        let row_ids: Vec<String> = rows.iter().map(|row| row.id.clone()).collect();
        // The meeting's clock for the views is its lines: where the newest one ends.
        let meeting_end_ms = meeting_spans.iter().map(|span| span.1).max().unwrap_or(0);
        let attributor_floor_ms = attributor_speech_floor_ms(
            crate::speaker_engine::row_attribution::covered_ms(meeting_spans),
        );
        let meeting_finished = self.acoustic_finalized.load(Ordering::Relaxed);
        let mut changed_at_stop = false;
        for row in &mut rows {
            let stat = stats.get(&row.id).copied().unwrap_or_default();
            let unattributed = row.name.as_ref().is_none_or(|n| n.trim().is_empty())
                && row
                    .voice_profile_id
                    .as_ref()
                    .is_none_or(|p| p.trim().is_empty())
                && row.match_source == "unknown";
            let embedding_count = self.engine.embedding_count_for_cluster(&row.id);
            // LUM-0231 made a below-authority library name earn the same
            // evidence budget a bare "Speaker N" placeholder earns, because the
            // matcher of the day could "name a real enrolled person off one
            // short, noisy embedding" — a fixed 0.60 cosine floor that a short
            // or wrong-voice embedding could clear.
            //
            // That premise is no longer true, and holding a recognised person
            // behind a placeholder's budget now costs the reader more than it
            // saves. The match is cohort-normalised (LUM-0245) and measured:
            // across 140 held-out LibriSpeech turns at 1.3 s, 2 s, 3 s and 5 s
            // chunks, **zero** were named as the wrong reader; replayed over
            // five real field recordings it changed no correct name and dropped
            // three the audio refutes. What the old rule bought is not being
            // bought any more.
            //
            // What it costs is the whole reason this was reported: a person the
            // engine has just RECOGNISED sits under "Unknown speaker" until
            // they have produced 5 s across three finals, on top of a settle
            // watermark that withholds the most recent 4 s — a floor near 9 s
            // before their own name appears.
            //
            // The safety net that made LUM-0231 a display rule rather than a
            // matching rule is unchanged and is what makes this safe to drop:
            // the name stays `auto_named_below_authority`, so it remains
            // revisable, and `withdraw_refuted_auto_name` actively removes it
            // if later audio stops supporting it. A rare wrong name now
            // corrects itself instead of being prevented by making every right
            // one wait.
            //
            // The placeholder budget below is untouched for genuinely
            // unattributed clusters, which is the case it was designed for.
            // LUM-0231 made a below-authority library name earn the same
            // evidence budget a bare "Speaker N" placeholder earns, because the
            // matcher of the day could "name a real enrolled person off one
            // short, noisy embedding" — a fixed cosine floor a short or
            // wrong-voice embedding could clear.
            //
            // That is still true of the absolute-cosine fallback, which runs
            // when the library is too small to estimate a noise floor, so the
            // rule stands there. It is measurably NOT true of the
            // cohort-normalised path (LUM-0245): across 140 held-out turns at
            // 1.3 s, 2 s, 3 s and 5 s chunks, zero came back as the wrong
            // person, and replayed over five real field recordings it changed
            // no correct name and dropped three the audio refutes.
            //
            // Holding those behind a placeholder's budget is what the reader
            // experiences as the defect: a person the engine has just
            // RECOGNISED sits under "Unknown speaker" until they produce 5 s
            // across three finals, on top of a settle watermark withholding the
            // most recent 4 s — a floor near 9 s before their own name appears.
            //
            // The safety net is unchanged and is what makes this safe: the name
            // stays `auto_named_below_authority`, so it remains revisable, and
            // `withdraw_refuted_auto_name` removes it if later audio stops
            // supporting it. A rare wrong name corrects itself rather than
            // being prevented by making every right one wait.
            let thin_library_match = row.match_source == "voice_library"
                && self.engine.acoustic_match_is_below_authority(&row.id)
                && !self.engine.acoustic_match_was_cohort_normalised(&row.id);
            let written_only_by_attributor =
                written_by_attributor.get(&row.id).copied().unwrap_or(false);
            let local_hypothesis = (unattributed || thin_library_match)
                // Only local acoustic hypotheses get this treatment. A vendor
                // row with no embedding evidence must not disappear merely
                // because its first final was short.
                && embedding_count > 0;
            let confirmed_by_repeated_finals = stat.duration_ms > MIN_CONFIRMED_LOCAL_SPEECH_MS
                && stat.count >= MIN_CONFIRMED_LOCAL_FINALS;
            // Vendor final fragmentation must not decide whether the same local
            // acoustic owner exists. ElevenLabs can emit one long final for
            // each turn, while Speechmatics emits several shorter finals.
            // Two non-overlapping finals that each independently clear the
            // existing 5 s evidence floor are stronger than three tiny
            // fragments and remain distinct from overlapping revisions.
            let confirmed_by_repeated_substantial_finals = stat.substantial_count >= 2;
            let confirmed_by_sustained_speech =
                stat.max_contiguous_ms >= MIN_SUSTAINED_LOCAL_SPEECH_MS;
            // A meeting whose attributed rows all belong to ONE voice cannot
            // contain the failure this gate exists to prevent: inventing an
            // extra participant, or migrating rows onto the wrong person,
            // needs a second identity in the room, and there is none.
            // Measured live (LUM-0192, 2026-08-21): an 8 s single-reader
            // session produced two finals of 2.9 s and 4.1 s — under three
            // finals, under the per-final floor, under the 8 s contiguous
            // bar — and rendered "Unknown speaker" on every transcript line
            // forever. The sole voice still clears the ordinary speech floor
            // with real acoustic evidence, so a stray blip is not numbered;
            // and only a bare placeholder benefits — a below-authority
            // library NAME keeps earning its full budget (LUM-0231), because
            // `unattributed` is false the moment a name attaches.
            let confirmed_as_sole_voice = unattributed
                && stats.len() == 1
                && stat.duration_ms >= MIN_CONFIRMED_LOCAL_SPEECH_MS
                && embedding_count > 0;
            // The attributor's own bars decided this speaker exists; it needs only
            // the attributor's founding amount of speech (LUM-0299). Numbered this
            // way, it is remembered as promoted below like any other, so a line
            // another writer moves onto it later cannot take its number away.
            //
            // An anonymous speaker the attributor founded is numbered on the growing
            // floor alone (LUM-0318). The other routes were built for the grid's weak
            // hypotheses; on the attributor's speakers they numbered the short fragments
            // a long meeting accumulates: 5 s across three lines, 8 s at once, or, below,
            // a voice unlike the others with no minimum at all.
            let floor_alone = written_only_by_attributor && unattributed;
            // At Stop, a quiet person whose voice is clearly their own is kept under the floor
            // (LUM-0326). The attributor's final pass judged it on the same lines: at least 10 s,
            // unlike every shown speaker, its own turns alike.
            let quiet_speaker =
                floor_alone && meeting_finished && self.is_row_attribution_quiet_speaker(&row.id);
            // One numbered early that then held less than the floor as it stood and had no
            // line for a while was not shown while the meeting ran (LUM-0329).
            let rested = floor_alone
                && meeting_end_ms.saturating_sub(stat.last_end_ms) >= ATTRIBUTOR_REST_MS;
            // One the floor hid while recording is new to the open views.
            changed_at_stop |= quiet_speaker
                && local_hypothesis
                && (rested || !self.cluster_was_promoted(&row.id));
            let confirmed_by_attributor = written_only_by_attributor
                && (quiet_speaker
                    || stat.duration_ms
                        >= if floor_alone {
                            attributor_floor_ms
                        } else {
                            MIN_ATTRIBUTOR_SPEECH_MS
                        });
            let insufficient_evidence = !confirmed_by_attributor
                && (floor_alone
                    || (!confirmed_by_repeated_finals
                        && !confirmed_by_repeated_substantial_finals
                        && !confirmed_by_sustained_speech
                        && !confirmed_as_sole_voice));
            // Duration is a proxy for "is this a real person", and it is the
            // wrong proxy for somebody who only ever says short things
            // (LUM-0193). Acoustic distinctness answers the question directly:
            // a cluster whose voice is nothing like any other voice in the
            // meeting is a different person, however little they said. A
            // marginal one still needs the duration evidence, because that is
            // where a spurious cluster would hide.
            //
            // This escape hatch is scoped to the genuinely unattributed case
            // only. It proves this cluster's voice is unlike every OTHER
            // cluster in the meeting, which says nothing about whether a thin
            // library match picked the RIGHT enrolled profile — that
            // precision question is exactly what the evidence budget below
            // exists to answer, so a below-authority library name gets no
            // shortcut around it.
            let acoustically_distinct = insufficient_evidence
                && unattributed
                && !floor_alone
                && embedding_count > 0
                && self.cluster_is_acoustically_distinct(&row.id, &row_ids);
            let would_be_provisional =
                local_hypothesis && insufficient_evidence && !acoustically_distinct;
            // Promotion is recomputed from scratch every call, but the
            // verdict must not be: `cluster_is_acoustically_distinct` compares
            // against the full, ever-growing current cluster roster, so a
            // later, unrelated cluster landing in the gray zone can flip
            // `acoustically_distinct` for a row whose own evidence never
            // changed. Remember every genuine non-provisional verdict this
            // gate reaches — never for the grandfather check just below,
            // only for a row that actually cleared it this round — and once
            // remembered, never demote that id again for the life of the
            // meeting. A name may still be corrected elsewhere (rename,
            // voice-library recognition, consolidation); it may not be
            // withdrawn to Unknown speaker.
            if local_hypothesis && !would_be_provisional {
                self.mark_cluster_promoted(&row.id);
            }
            // A library name the attributor gave can be withdrawn later. A speaker that held the
            // floor while it was named keeps its place when the name goes, as it would have kept
            // it unnamed (LUM-0318); once the meeting has finished it is judged afresh like any
            // other unnamed speaker.
            if written_only_by_attributor
                && !unattributed
                && embedding_count > 0
                && stat.duration_ms >= attributor_floor_ms
            {
                self.mark_cluster_promoted(&row.id);
            }
            // Once the meeting has finished, a speaker the attributor founded is judged
            // afresh over the whole meeting (LUM-0318): one numbered early, while the floor
            // was low, that holds less than the whole meeting's floor is saved as "Unknown
            // speaker". Its lines keep their speaker (LUM-0146); the saved views hide it.
            let judged_afresh = floor_alone && meeting_finished;
            // While the meeting runs, one that rested is not shown either. It is not
            // forgotten: its lines keep their speaker, and its next line shows it again at
            // once, without waiting for the floor.
            let resting = rest && rested && !meeting_finished;
            let promoted = self.cluster_was_promoted(&row.id);
            if would_be_provisional && (judged_afresh || resting || !promoted) {
                // Hidden at Stop, and until then shown or held in the numbering as resting:
                // the open views have to read it again, or the numbers do not close up.
                changed_at_stop |= judged_afresh && promoted;
                // One that had a number and is resting says so, and the views keep its place
                // in the numbering: nobody else's number moves, and it gets its own back.
                row.match_source = if resting && promoted {
                    crate::db::SPEAKER_SOURCE_RESTING
                } else {
                    crate::db::SPEAKER_SOURCE_PROVISIONAL
                }
                .to_string();
            }
        }
        if changed_at_stop {
            self.speakers_changed_at_stop.store(true, Ordering::Relaxed);
        }

        if rows.len() <= max_visible {
            return rows;
        }

        let mut protected = Vec::new();
        let mut anonymous = Vec::new();
        for row in rows {
            let has_identity = row.name.as_ref().is_some_and(|n| !n.trim().is_empty())
                || row
                    .voice_profile_id
                    .as_ref()
                    .is_some_and(|p| !p.trim().is_empty())
                || row.match_source == "manual";
            // A resting speaker is drawn nowhere, so it needs no place under the cap, and the
            // views hold its number only while the list carries it (LUM-0329).
            let resting = row
                .match_source
                .eq_ignore_ascii_case(crate::db::SPEAKER_SOURCE_RESTING);
            if has_identity || resting {
                protected.push(row);
            } else {
                anonymous.push(row);
            }
        }

        let held = protected
            .iter()
            .filter(|row| {
                !row.match_source
                    .eq_ignore_ascii_case(crate::db::SPEAKER_SOURCE_RESTING)
            })
            .count();
        let slots = max_visible.saturating_sub(held);
        anonymous.sort_by(|a, b| {
            let sa = stats.get(&a.id).copied().unwrap_or_default();
            let sb = stats.get(&b.id).copied().unwrap_or_default();
            crate::db::speaker_source_is_hidden(&a.match_source)
                .cmp(&crate::db::speaker_source_is_hidden(&b.match_source))
                .then_with(|| {
                    sb.count
                        .cmp(&sa.count)
                        .then_with(|| sb.duration_ms.cmp(&sa.duration_ms))
                        .then_with(|| sa.first_start_ms.cmp(&sb.first_start_ms))
                        .then_with(|| a.label.cmp(&b.label))
                })
        });
        protected.extend(anonymous.into_iter().take(slots));
        protected.sort_by(|a, b| {
            a.created_at
                .cmp(&b.created_at)
                .then_with(|| a.label.cmp(&b.label))
        });
        protected
    }

    /// Remember that `cluster_id` was reached through a genuine cannot-link
    /// verdict (a [`Self::attribute_turn_with_cannot_link`] call with
    /// `cannot_link == Some(false)`, its result surviving the caller's own
    /// refusal check) rather than a second acoustic sighting.
    /// [`Self::cluster_is_acoustically_distinct`] reads this in place of
    /// `observations` for such a cluster: a padded window never teaches
    /// (`attach_embedding_to_cluster`'s `teach` is always false for one, LUM-0192),
    /// so a speaker who only ever speaks briefly can never accumulate a second
    /// folded observation no matter how many times pyannote corroborates them.
    ///
    /// Callers must only pass an id a genuine `Some(false)` call actually
    /// returned, never a guess and never a refused candidate — this method does
    /// not re-check either condition, so a wrong caller here is a silent
    /// LUM-0103 regression. Idempotent and one-way: nothing removes an id once
    /// recorded, matching how `embedding_count` itself only ever grows.
    pub fn record_cannot_link_corroboration(&self, cluster_id: &str) {
        self.cannot_link_corroborated
            .write()
            .unwrap_or_else(|e| e.into_inner())
            .insert(cluster_id.to_string());
    }

    /// Record that `cluster_id` just cleared [`Self::snapshot_speakers_for_ui_limited`]'s
    /// evidence/distinctness gate on its own merits — never called for the
    /// grandfather branch itself, only for a row the untouched gate genuinely
    /// resolved to non-`"provisional"` on this call. Idempotent and one-way,
    /// matching [`Self::record_cannot_link_corroboration`]: nothing ever
    /// removes an id once recorded, so a name once earned cannot later be
    /// un-earned by a change elsewhere in the meeting.
    fn mark_cluster_promoted(&self, cluster_id: &str) {
        self.promoted_clusters
            .write()
            .unwrap_or_else(|e| e.into_inner())
            .insert(cluster_id.to_string());
    }

    /// True once [`Self::mark_cluster_promoted`] has recorded this cluster —
    /// i.e. some earlier snapshot found it genuinely evidence-confirmed or
    /// acoustically distinct. [`Self::snapshot_speakers_for_ui_limited`]
    /// consults this to keep that verdict monotonic for the rest of the
    /// meeting: it can only ever suppress a demotion this id already earned
    /// its way out of, never grant one it never reached.
    fn cluster_was_promoted(&self, cluster_id: &str) -> bool {
        self.promoted_clusters
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .contains(cluster_id)
    }

    /// True when this cluster's voice is unlike every other cluster's voice —
    /// below [`crate::speaker_engine::gates::MAX_ACOUSTIC_COSINE_FOR_DISTINCT`]
    /// against all of them (LUM-0193).
    ///
    /// This is deliberately a different question from "has this voice spoken
    /// enough". A brief participant fails every duration bar by definition, so
    /// asking only about duration guarantees they are never shown as a person.
    /// Asking about distinctness instead is what the evidence actually supports:
    /// on the brief-speaker fixture their turns sit at cosine 0.294, 0.174,
    /// 0.226 and 0.266 to the nearest other voice, while turns that genuinely
    /// belong to an existing speaker match at around 0.808.
    fn cluster_is_acoustically_distinct(&self, cluster_id: &str, all_ids: &[String]) -> bool {
        let Some((centroid, observations)) = self.engine.embedding_for_cluster(cluster_id) else {
            return false;
        };
        if centroid.is_empty() {
            return false;
        }
        // Distinct once is a curiosity; distinct repeatedly is a person. This is
        // the same authority bar the engine uses elsewhere, and it is what keeps
        // a single odd window from being promoted into a participant. A cluster
        // the segmenter's own cannot-link verdict corroborated (see
        // `record_cannot_link_corroboration`) already carries that repetition by
        // a different, independent route — pyannote comparing this run against
        // another one inside the SAME window — which is exactly the population
        // `observations` can never count for (LUM-0206/LUM-0161): a brief
        // speaker's only evidence is padded windows, and padded windows never
        // fold. Everyone else's bar is unchanged.
        let segmenter_corroborated = self
            .cannot_link_corroborated
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .contains(cluster_id);
        if observations < crate::speaker_engine::gates::MIN_EMBEDDING_OBSERVATIONS_FOR_AUTHORITY
            && !segmenter_corroborated
        {
            return false;
        }
        let mut compared = 0usize;
        for other in all_ids {
            if other == cluster_id {
                continue;
            }
            let Some((other_centroid, _)) = self.engine.embedding_for_cluster(other) else {
                continue;
            };
            if other_centroid.len() != centroid.len() || other_centroid.is_empty() {
                continue;
            }
            compared += 1;
            let cosine =
                crate::speaker_engine::gates::cosine_similarity(&centroid, &other_centroid);
            // LUM-0267: a centroid built from ONE embedding is not the
            // authority-grade thing 0.30 was calibrated for, and a single
            // embedding from a turn near the embedder's floor is the least
            // reliable vector here — it resembles nobody because there was not
            // enough audio, not because somebody new spoke.
            let bar = if observations
                < crate::speaker_engine::gates::MIN_EMBEDDING_OBSERVATIONS_FOR_AUTHORITY
            {
                crate::speaker_engine::gates::MAX_ACOUSTIC_COSINE_FOR_DISTINCT_SINGLE_OBS
            } else {
                crate::speaker_engine::gates::MAX_ACOUSTIC_COSINE_FOR_DISTINCT
            };
            if cosine >= bar {
                return false;
            }
        }
        // A lone cluster has nothing to be distinct from; duration still decides.
        compared > 0
    }

    pub fn contains_speaker_id(&self, speaker_id: &str) -> bool {
        self.engine.contains_cluster(speaker_id)
    }

    /// Resolve a diarization label (native `S{n}` or enrollment wire label)
    /// to its current speaker UUID, without creating a cluster. Honours
    /// merges and per-line corrections by construction (alias index).
    pub fn speaker_id_by_label(&self, label: &str) -> Option<String> {
        self.engine.cluster_id_for_label(label)
    }

    /// Primary diarization label for a speaker UUID, if the cluster exists.
    pub fn diarization_label_for_speaker_id(&self, speaker_id: &str) -> Option<String> {
        self.engine.label_for_cluster(speaker_id)
    }

    pub fn voice_profile_id_for_label(&self, label: &str) -> Option<String> {
        self.engine.profile_id_for_label(label)
    }

    pub fn voice_profile_linked_to_other_cluster(&self, label: &str, profile_id: &str) -> bool {
        self.engine
            .profile_linked_to_other_cluster(label, profile_id)
    }

    /// True when the label currently resolves to a user-touched cluster —
    /// cheap hot-path short-circuit before paying for DB recognition gates
    /// (the engine would refuse the recognition anyway: manual is terminal).
    pub fn label_resolves_to_manual(&self, label: &str) -> bool {
        self.engine
            .cluster_id_for_label(label)
            .and_then(|id| self.engine.row_for_cluster(&id))
            .is_some_and(|r| r.match_source == "manual")
    }

    // ------------------------------------------------------------------
    // Live observation (delegates)
    // ------------------------------------------------------------------

    /// An in-flight partial is tagged with `label`: resolve (creating the
    /// cluster when unseen) and mark it the active talker so the speaker
    /// strip shows them before their first final commits.
    pub fn observe_partial_label(&self, label: &str) -> Option<crate::speaker_engine::Resolved> {
        self.engine.observe_partial(label)
    }

    /// Stash a SpeakersResult print batch on the label's cluster (forking
    /// when the prints say the vendor recycled the label for a new voice).
    pub fn observe_prints_for_label(
        &self,
        label: &str,
        prints: &[String],
    ) -> Option<PrintsOutcome> {
        self.engine.observe_prints(label, prints)
    }

    /// Unconditionally union prints onto the cluster behind `speaker_id` —
    /// reserved for paths where a human already asserted the prints belong
    /// to this voice (manual merge carrying the duplicate's stash).
    pub fn union_pending_identifiers_for_speaker(&self, speaker_id: &str, prints: &[String]) {
        self.engine.union_prints(speaker_id, prints);
    }

    pub fn pending_identifiers_for_speaker(&self, speaker_id: &str) -> Vec<String> {
        self.engine.prints_for_cluster(speaker_id)
    }

    /// Every label the engine resolved to this speaker's cluster (schema v2
    /// `aliases` — flush document and `speaker.aliases` column).
    pub fn aliases_for_speaker(&self, speaker_id: &str) -> Vec<String> {
        self.engine.aliases_for_cluster(speaker_id)
    }

    pub fn take_pending_identifiers_for_speaker(&self, speaker_id: &str) -> Vec<String> {
        self.engine.take_prints_for_cluster(speaker_id)
    }

    // ------------------------------------------------------------------
    // Acoustic authority (LUM-0055 delegates)
    // ------------------------------------------------------------------

    /// Feed a turn's acoustic embedding for a diarization label. May fork
    /// the label onto a fresh cluster when the audio says the vendor is
    /// writing two different voices under one label (D-SPK-1 live defense).
    #[cfg(test)]
    pub fn observe_turn_embedding_for_label(
        &self,
        label: &str,
        embedding: &[f32],
    ) -> Option<crate::speaker_engine::TurnEmbeddingOutcome> {
        self.engine.observe_turn_embedding(label, embedding)
    }

    #[cfg(test)]
    pub(crate) fn restore_historical_embedding_for_test(
        &self,
        id: &str,
        embedding: Vec<f32>,
        observations: u32,
    ) {
        self.engine
            .restore_historical_embedding_for_test(id, embedding, observations);
    }

    /// Acoustic centroid + observation count for a speaker (persistence /
    /// enrollment path).
    pub fn embedding_for_speaker(&self, speaker_id: &str) -> Option<(Vec<f32>, u32)> {
        self.engine.embedding_for_cluster(speaker_id)
    }

    /// Publish a complete persisted library under one engine revision.
    pub(crate) fn load_voice_library(&self, library: crate::db::VoiceLibrarySnapshot) -> bool {
        self.engine.load_voice_library(library)
    }

    /// Seed persisted negative examples ("this voice is NOT profile X").
    pub fn load_profile_negative_examples(&self, negatives: Vec<(String, Vec<f32>)>) {
        self.engine.load_profile_negatives(negatives)
    }

    /// How many enrolled voices this session's engine can currently match
    /// against. Diagnostic, and the observable the mid-session enrollment
    /// re-seed is pinned on (LUM-0245).
    /// Test-only: read by the enrollment tests in `ipc/pipeline.rs`.
    #[cfg(test)]
    pub fn enrolled_profile_count(&self) -> usize {
        self.engine.profile_count()
    }

    /// Seed the canonical voice-library embeddings (one per profile) —
    /// powers the D-SPK-2 recognition veto and acoustic library matching.
    pub fn load_profile_embeddings(&self, embeddings: Vec<(String, Vec<f32>)>) {
        self.engine.load_profile_embeddings(embeddings)
    }

    /// Seed the display name per enrolled profile (LUM-0064 acoustic naming).
    pub fn load_profile_names(&self, names: Vec<(String, String)>) {
        self.engine.load_profile_names(names)
    }

    /// Vendor-agnostic acoustic recognition for the cluster behind `label`
    /// (LUM-0064): attach an enrolled name when the cluster's acoustic centroid
    /// confidently matches one profile. Returns the attached identity when it
    /// fired so the caller can refresh the UI.
    pub fn try_acoustic_recognition_for_label(
        &self,
        label: &str,
    ) -> Option<crate::speaker_engine::AcousticRecognition> {
        let cluster_id = self.engine.cluster_id_for_label(label)?;
        self.try_acoustic_recognition_for_cluster(&cluster_id)
    }

    /// Acoustic recognition addressed by cluster id (LUM-0066 label-less path).
    /// When the recognition healed a vendor re-label (merged this cluster into
    /// the profile's existing holder — LUM-0070), the orphan's segments are
    /// re-pointed here so the transcript follows the heal.
    pub fn try_acoustic_recognition_for_cluster(
        &self,
        cluster_id: &str,
    ) -> Option<crate::speaker_engine::AcousticRecognition> {
        // The attributor names its own speakers from the same library.
        if self.grid_row_writers_retired() {
            return None;
        }
        let _transition = self.begin_speaker_state_transition()?;
        let rec = self.engine.apply_acoustic_recognition(cluster_id)?;
        if let Some(effect) = &rec.merged {
            self.apply_merge_effect(effect);
        }
        Some(rec)
    }

    /// Offer every cluster that owns a transcript row, and has no name yet, to
    /// library recognition once at stop time (LUM-0276).
    ///
    /// Recognition is otherwise only ever attempted for clusters the
    /// re-attribution sweep hands back, and a cluster whose single row was
    /// claimed at commit time and never revisited is not among them. Measured
    /// on the `single-turn` fixture: five clusters own rows, **four are ever
    /// offered to recognition**, and the fifth — a real participant, matching
    /// their enrolled voice at 0.684 against a runner-up of 0.114 — is never
    /// offered at all. Its row reads "Speaker 5" for the whole meeting, and
    /// nothing about the naming rules is responsible: they simply never run.
    ///
    /// Safe to call broadly because it decides nothing itself.
    /// `apply_acoustic_recognition` keeps every bar it already had — a manual
    /// name is never eligible, an `Auto` name that reached authority is left
    /// alone, and an unconvincing match still returns `Unknown`. All this
    /// changes is *which* clusters get asked.
    ///
    /// Returns how many gained a name.
    /// Withdraw a name the local timeline does not support (LUM-0285).
    ///
    /// Measured on the host-led fixture: four rows carried somebody else's name
    /// while no span for that cluster covered them — the writer had nothing and
    /// took the neighbour. A name nobody's voice supports is worse than no name,
    /// because a reader cannot tell it from one that is earned.
    ///
    /// Deliberately narrow. It only clears a name when the owning cluster has
    /// **no** overlap at all with the row; a thin overlap is left alone, because
    /// thin coverage is what the commit-time bar already weighs and re-judging
    /// it here would duplicate that decision with less context.
    pub fn withdraw_unsupported_names(&self) -> usize {
        // The attributor's rows own no grid span, so every one would look unsupported.
        if self.grid_row_writers_retired() {
            return 0;
        }
        let timeline: Vec<LocalSpeakerSegment> = self
            .local_timeline
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .cloned()
            .collect();
        if timeline.is_empty() {
            return 0;
        }
        let mut segments = self
            .segments_write()
            .expect("segments content epoch exhausted");
        let mut withdrawn = 0usize;
        for row in segments.iter_mut() {
            let Some(owner) = row.speaker_id.clone() else {
                continue;
            };
            let supported = timeline.iter().any(|span| {
                span.cluster_id == owner && span.start_ms < row.end_ms && span.end_ms > row.start_ms
            });
            if supported {
                continue;
            }
            if !Self::advance_automatic_row_speaker_revision(row) {
                continue;
            }
            row.speaker_id = None;
            row.speaker_updated_at = Some(self.next_live_update_ms());
            row.speaker_update_reason = Some("withdrawn_unsupported".to_string());
            withdrawn += 1;
        }
        withdrawn
    }

    pub fn recognise_unnamed_row_owners(&self) -> usize {
        // The attributor names its own speakers from the same library.
        if self.grid_row_writers_retired() {
            return 0;
        }
        let owners: std::collections::BTreeSet<String> = self
            .segments
            .read()
            .unwrap_or_else(|error| error.into_inner())
            .iter()
            .filter_map(|segment| segment.speaker_id.clone())
            .collect();
        let mut named = 0usize;
        for cluster_id in owners {
            if self
                .try_acoustic_recognition_for_cluster(&cluster_id)
                .is_some()
            {
                named += 1;
            }
        }
        named
    }

    /// Correction-time negatives awaiting DB persistence (drained).
    pub fn drain_pending_negative_examples(&self) -> Vec<(String, Vec<f32>)> {
        self.engine.drain_pending_negative_examples()
    }

    /// One-time-per-session claim to persist a cluster's acoustic centroid into
    /// a profile — `false` means it was already enrolled and the caller must
    /// skip the count-weighted DB merge (avoids DOUBLE-COUNT).
    pub fn claim_acoustic_enrollment(&self, speaker_id: &str, profile_id: &str) -> bool {
        self.engine
            .claim_acoustic_enrollment(speaker_id, profile_id)
    }

    pub(crate) fn release_acoustic_enrollment(&self, speaker_id: &str, profile_id: &str) {
        self.engine
            .release_acoustic_enrollment(speaker_id, profile_id);
    }

    // ------------------------------------------------------------------
    // Recognition + consolidation (delegates with segment side effects)
    // ------------------------------------------------------------------

    /// Attach a recognized voice profile to the cluster behind `label`.
    /// When the profile already lives on another cluster and the evidence
    /// says same voice, the duplicate folds into the canonical cluster and
    /// its segments are reassigned. Returns `true` when anything changed.
    pub fn apply_voice_profile_recognition_for_label(
        &self,
        label: &str,
        voice_profile_id: &str,
        display_name: &str,
        source: RecognitionSource,
    ) -> bool {
        let Some(_transition) = self.begin_speaker_state_transition() else {
            return false;
        };
        match self
            .engine
            .recognize(label, voice_profile_id, display_name, source)
        {
            RecognitionOutcome::Applied { cluster_id } => {
                self.touch_segments_for_speaker(&cluster_id, "voice_library_live");
                true
            }
            RecognitionOutcome::Merged(effect) => {
                self.apply_merge_effect(&effect);
                true
            }
            RecognitionOutcome::Unchanged { .. } | RecognitionOutcome::Refused => false,
        }
    }

    /// Fold together clusters whose accumulated voice-prints say they are
    /// the same physical voice; reassigns the orphans' segments. Returns
    /// `true` when at least one merge happened.
    ///
    /// Measures each cluster's row-level evidence from this buffer's own
    /// segment store and hands it to the engine's survivor tie-break
    /// (LUM-0222 `heal-overwrites-correct-speaker`): the engine holds no
    /// segments of its own, so without this it cannot tell a correctly
    /// identified new speaker with more finalized rows from one that merely
    /// existed first.
    pub fn consolidate_speaker_clusters(&self) -> bool {
        // Merging clusters behind the attributor's back would move rows it placed.
        if self.grid_row_writers_retired() {
            return false;
        }
        let Some(_transition) = self.begin_speaker_state_transition() else {
            return false;
        };
        let row_evidence = self.cluster_row_evidence();
        let effects = self.engine.consolidate_with_row_evidence(&row_evidence);
        self.apply_merge_effects(&effects);
        !effects.is_empty()
    }

    /// Finalized row count and total spoken duration currently attributed to
    /// each speaker, keyed by cluster id. Built fresh from the live segment
    /// store immediately before every consolidation call — see
    /// [`Self::consolidate_speaker_clusters`] and
    /// [`crate::speaker_engine::ClusterRowEvidence`].
    fn cluster_row_evidence(&self) -> HashMap<String, ClusterRowEvidence> {
        let mut evidence: HashMap<String, ClusterRowEvidence> = HashMap::new();
        let segments = self.segments.read().unwrap_or_else(|e| e.into_inner());
        for row in segments.iter() {
            let Some(speaker_id) = row.speaker_id.as_deref() else {
                continue;
            };
            let entry = evidence.entry(speaker_id.to_string()).or_default();
            entry.finalized_rows += 1;
            entry.duration_ms += (row.end_ms - row.start_ms).max(0);
        }
        evidence
    }

    /// Local-first acoustic capture has no provider identity namespace to
    /// corroborate a newly created cluster. Keep first-turn clusters distinct
    /// until each has repeated acoustic evidence; this avoids a boundary
    /// window permanently merging a real new speaker into the previous one.
    pub fn consolidate_local_first_speaker_clusters(&self) -> bool {
        // Merging clusters behind the attributor's back would move rows it placed.
        if self.grid_row_writers_retired() {
            return false;
        }
        let Some(_transition) = self.begin_speaker_state_transition() else {
            return false;
        };
        let effects = self.engine.consolidate_local_first();
        self.apply_merge_effects(&effects);
        !effects.is_empty()
    }

    // ------------------------------------------------------------------
    // Manual operations (delegates)
    // ------------------------------------------------------------------

    /// Apply a manual display name to the speaker, if it lives in this
    /// buffer. Returns the meeting id on success (callers use it to emit).
    pub fn apply_speaker_name_if_in_buffer(&self, speaker_id: &str, name: &str) -> Option<String> {
        let _transition = self.begin_speaker_state_transition()?;
        if !self.engine.contains_cluster(speaker_id) {
            return None;
        }
        if self.engine.rename(speaker_id, name) {
            self.touch_segments_for_speaker(speaker_id, "manual_live");
            Some(self.meeting_id.clone())
        } else {
            None
        }
    }

    /// Mirror `speaker_rename`'s voice-profile linkage onto the engine
    /// so collision handling sees the manually-linked profile.
    pub fn apply_voice_profile_link_in_buffer(
        &self,
        speaker_id: &str,
        voice_profile_id: &str,
    ) -> bool {
        let Some(_transition) = self.begin_speaker_state_transition() else {
            return false;
        };
        self.engine.link_profile(speaker_id, voice_profile_id)
    }

    /// Register a manually created speaker row (per-line correction).
    pub fn register_manual_speaker(&self, row: SpeakerRow) -> bool {
        let Some(_transition) = self.begin_speaker_state_transition() else {
            return false;
        };
        self.engine.register_manual_cluster(
            &row.id,
            &row.label,
            row.name.as_deref(),
            row.voice_profile_id.as_deref(),
        )
    }

    /// Per-line correction: future words tagged with `label` belong to
    /// `target`. Past segments keep their original attribution.
    pub fn route_diarization_label_for_future_segments(&self, label: &str, target: &SpeakerRow) {
        let Some(_transition) = self.begin_speaker_state_transition() else {
            return;
        };
        if !self.engine.contains_cluster(&target.id) {
            let _ = self.engine.register_manual_cluster(
                &target.id,
                &target.label,
                target.name.as_deref(),
                target.voice_profile_id.as_deref(),
            );
        }
        let _ = self.engine.route_label_to_cluster(label, &target.id);
    }

    /// Whole-cluster manual reassignment: the cluster behind `label` IS
    /// `target`. Reassigns every past segment, folds the orphan cluster
    /// (prints included) into the target, and routes future words there.
    pub fn redirect_diarization_label_to_speaker(
        &self,
        label: &str,
        target: SpeakerRow,
        reason: &str,
    ) -> bool {
        if label.trim().is_empty() {
            return false;
        }
        let Some(_transition) = self.begin_speaker_state_transition() else {
            return false;
        };
        let old_id = self.engine.cluster_id_for_label(label);
        if !self.engine.contains_cluster(&target.id) {
            let _ = self.engine.register_manual_cluster(
                &target.id,
                &target.label,
                target.name.as_deref(),
                target.voice_profile_id.as_deref(),
            );
        } else {
            // Re-assert the target's identity from the authoritative row —
            // the user-facing rename/merge already wrote it to the DB.
            if target.name.as_ref().is_some_and(|n| !n.trim().is_empty()) {
                let _ = self
                    .engine
                    .rename(&target.id, target.name.as_deref().unwrap_or(""));
            }
            if let Some(vp) = target.voice_profile_id.as_deref() {
                let _ = self.engine.link_profile(&target.id, vp);
            }
        }
        match old_id {
            Some(old) if old != target.id => {
                // Continuous learning (LUM-0025): the user is asserting this
                // voice is `target`, so an auto-attached library profile on
                // the old cluster was a WRONG match — capture the cluster's
                // acoustic centroid as a negative example for that profile
                // before the merge folds it away.
                if let Some(row) = self.engine.row_for_cluster(&old) {
                    if row.match_source == "voice_library" {
                        if let Some(wrong_pid) = row.voice_profile_id.as_deref() {
                            if target.voice_profile_id.as_deref() != Some(wrong_pid) {
                                let _ = self.engine.record_correction_negative(&old, wrong_pid);
                            }
                        }
                    }
                }
                if let Some(effect) = self.engine.merge_clusters(&old, &target.id, reason) {
                    self.apply_merge_effect(&effect);
                    true
                } else {
                    false
                }
            }
            Some(_) => {
                // Label already resolves to the target — refresh segments so
                // the UI re-renders with the asserted identity.
                self.touch_segments_for_speaker(&target.id, reason);
                true
            }
            None => self.engine.route_label_to_cluster(label, &target.id),
        }
    }

    #[cfg(test)]
    pub(crate) fn atomic_boundary_job_fixture_for_test(
        &self,
        row_count: usize,
        timeline_count: usize,
    ) -> crate::speaker_engine::embedding_worker::LocalBoundaryJob {
        self.set_local_first(true);
        let tap = Arc::new(TurnAudioTap::new(1_000, 30));
        self.attach_turn_tap(Arc::clone(&tap));
        let epoch = self.begin_vendor_epoch("soniox");
        assert!(self.activate_soniox_boundary_epoch(&epoch));
        tap.push(&vec![0; 8_000]);
        let generation = self
            .active_soniox_boundary_generation(&epoch)
            .expect("active generation");
        assert!(self.observe_soniox_boundary(&epoch, 1, 4_000, BoundaryStability::Final,));
        {
            let mut rows = self.segments_write().expect("test segment epoch available");
            rows.clear();
            for index in 0..row_count {
                rows.push_back(LiveTranscriptSegment {
                    presentation: None,
                    id: format!("row-{index}"),
                    start_ms: 3_500,
                    end_ms: 4_500,
                    text: Arc::from("fixture"),
                    language: None,
                    confidence: None,
                    lexical_evidence: Vec::new(),
                    turn_epoch: epoch.clone(),
                    provider_turn: None,
                    speaker_id: None,
                    turn_key: None,
                    turn_assignment_reason: TurnAssignmentReason::Unresolved,
                    speaker_updated_at: None,
                    speaker_update_reason: None,
                    speaker_revision: 0,
                    source_attribution_locked: false,
                    provider_revision_applied: false,
                    created_at: 0,
                });
            }
        }
        {
            let mut timeline = self
                .timeline_write()
                .expect("test timeline epoch available");
            timeline.clear();
            for index in 0..timeline_count {
                timeline.push_back(LocalSpeakerSegment {
                    start_ms: 3_000,
                    end_ms: 5_000,
                    cluster_id: format!("fixture-seed-{index}"),
                });
            }
        }
        self.soniox_boundary_job(epoch.sequence, generation, 1, 4_000)
            .expect("centered fixture job")
    }

    #[cfg(test)]
    pub(crate) fn atomic_boundary_max_planner_fixture_for_test(
        &self,
    ) -> (
        crate::speaker_engine::embedding_worker::LocalBoundaryJob,
        Vec<SonioxBoundaryInference>,
    ) {
        let job =
            self.atomic_boundary_job_fixture_for_test(MAX_SEGMENTS_IN_MEMORY, LOCAL_TIMELINE_CAP);
        {
            let mut rows = self.segments_write().expect("max fixture rows");
            for (index, row) in rows.iter_mut().enumerate() {
                row.id = format!("r{index:063}");
                if index >= MAX_SONIOX_BOUNDARY_ROW_DELTAS {
                    row.start_ms = 20_000 + index as i64 * 2;
                    row.end_ms = row.start_ms + 1;
                }
            }
        }
        {
            let mut timeline = self.timeline_write().expect("max fixture timeline");
            let cluster_id = "t".repeat(64);
            for segment in timeline.iter_mut() {
                segment.cluster_id.clone_from(&cluster_id);
            }
        }
        self.engine.force_boundary_projection_cap_for_test();
        (
            job,
            vec![SonioxBoundaryInference {
                start_ms: 3_000,
                end_ms: 5_000,
                embedding: {
                    let mut embedding = vec![0.0; 256];
                    embedding[0] = 1.0;
                    FixedBoundaryEmbedding::from_slice(&embedding).expect("fixed test embedding")
                },
                padded: false,
            }],
        )
    }

    #[cfg(test)]
    fn atomic_boundary_fixture_for_test(&self, row_count: usize) -> AtomicBoundaryFixture {
        let job = self.atomic_boundary_job_fixture_for_test(row_count, 0);
        let cancelled = AtomicBool::new(false);
        let inference = vec![SonioxBoundaryInference {
            start_ms: 3_000,
            end_ms: 5_000,
            embedding: {
                let mut embedding = vec![0.0; 256];
                embedding[0] = 1.0;
                FixedBoundaryEmbedding::from_slice(&embedding).expect("fixed test embedding")
            },
            padded: false,
        }];
        AtomicBoundaryFixture {
            plan: self.plan_soniox_boundary_result(job.clone(), inference.clone(), 0, &cancelled),
            job,
            inference,
        }
    }

    #[cfg(test)]
    fn commit_atomic_boundary_for_test(
        &self,
        fixture: AtomicBoundaryFixture,
    ) -> Result<(), SonioxBoundaryCommitError> {
        self.commit_soniox_boundary_plan(fixture.plan?).map(|_| ())
    }

    #[cfg(test)]
    fn commit_atomic_boundary_receipt_for_test(
        &self,
        fixture: AtomicBoundaryFixture,
    ) -> Result<SonioxBoundaryCommitReceipt, SonioxBoundaryCommitError> {
        self.commit_soniox_boundary_plan(fixture.plan?)
    }

    #[cfg(test)]
    pub(crate) fn atomic_boundary_state_for_test(&self) -> AtomicBoundaryState {
        let rows = self
            .segments
            .read()
            .unwrap_or_else(|error| error.into_inner());
        AtomicBoundaryState {
            changed_rows: rows.iter().filter(|row| row.speaker_id.is_some()).count(),
            clusters: self.engine.snapshot_rows().len(),
            timeline: self
                .local_timeline
                .read()
                .unwrap_or_else(|error| error.into_inner())
                .len(),
            turns_embedded: self.acoustic_status.turns_embedded.load(Ordering::Acquire),
        }
    }

    #[cfg(test)]
    fn bump_segments_content_revision_for_test(&self) -> bool {
        self.segments_content_epoch
            .fetch_update(Ordering::AcqRel, Ordering::Acquire, |revision| {
                revision.checked_add(1)
            })
            .is_ok()
    }

    #[cfg(test)]
    fn bump_timeline_content_revision_for_test(&self) -> bool {
        self.local_timeline_content_epoch
            .fetch_update(Ordering::AcqRel, Ordering::Acquire, |revision| {
                revision.checked_add(1)
            })
            .is_ok()
    }

    #[cfg(test)]
    fn atomic_boundary_revisions_for_test(&self) -> AtomicBoundaryRevisions {
        AtomicBoundaryRevisions {
            segments: self.segments_content_epoch.load(Ordering::Acquire),
            timeline: self.local_timeline_content_epoch.load(Ordering::Acquire),
            transition: self.speaker_state_transition_epoch.load(Ordering::Acquire),
        }
    }

    #[cfg(test)]
    fn exhaust_atomic_boundary_revisions_for_test(&self) {
        self.segments_content_epoch
            .store(u64::MAX, Ordering::Release);
        self.local_timeline_content_epoch
            .store(u64::MAX, Ordering::Release);
        self.speaker_state_transition_epoch
            .store(u64::MAX, Ordering::Release);
    }

    #[cfg(test)]
    fn begin_speaker_state_transition_for_test(&self) -> bool {
        self.begin_speaker_state_transition().is_some()
    }

    #[cfg(test)]
    fn install_atomic_commit_pause_for_test(
        &self,
        after_operation: usize,
    ) -> AtomicCommitPauseHandle {
        let (entered_tx, entered_rx) = std::sync::mpsc::channel();
        let (release_tx, release_rx) = std::sync::mpsc::channel();
        *ATOMIC_COMMIT_PAUSE
            .lock()
            .unwrap_or_else(|error| error.into_inner()) = Some(AtomicCommitPause {
            meeting_id: self.meeting_id.clone(),
            after_operation,
            entered: entered_tx,
            release: release_rx,
        });
        AtomicCommitPauseHandle {
            entered: entered_rx,
            release: release_tx,
        }
    }
}

#[cfg(test)]
struct AtomicBoundaryFixture {
    plan: Result<SonioxBoundaryApplyPlan, SonioxBoundaryCommitError>,
    job: crate::speaker_engine::embedding_worker::LocalBoundaryJob,
    inference: Vec<SonioxBoundaryInference>,
}

#[cfg(test)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct AtomicBoundaryState {
    pub(crate) changed_rows: usize,
    pub(crate) clusters: usize,
    pub(crate) timeline: usize,
    pub(crate) turns_embedded: u64,
}

#[cfg(test)]
#[derive(Debug, Clone, Copy)]
struct AtomicBoundaryRevisions {
    segments: u64,
    timeline: u64,
    transition: u64,
}

#[cfg(test)]
struct AtomicCommitPauseHandle {
    entered: std::sync::mpsc::Receiver<()>,
    release: std::sync::mpsc::Sender<()>,
}

#[cfg(test)]
impl AtomicCommitPauseHandle {
    fn wait_until_entered(&self) {
        self.entered
            .recv_timeout(Duration::from_secs(2))
            .expect("commit pause reached");
    }

    fn release(&self) {
        self.release.send(()).expect("release commit");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn commit_with_turn(
        buffer: &LiveTranscriptBuffer,
        epoch: &VendorEpoch,
        start_ms: i64,
        end_ms: i64,
        text: &str,
        provider_token: Option<&str>,
        local_evidence: LocalRangeEvidence,
    ) -> TranscriptSegmentRow {
        let evidence = TurnEvidence {
            epoch: epoch.clone(),
            provider_token: provider_token.map(str::to_string),
            local_evidence,
            continues_previous_word: false,
        };
        buffer
            .push_final_segment_with_turn_evidence(
                start_ms,
                end_ms,
                text.to_string(),
                Some("en".to_string()),
                None,
                provider_token,
                Vec::new(),
                Some(&evidence),
            )
            .0
    }

    #[test]
    fn partial_and_matching_final_retain_one_immutable_key() {
        let buffer = LiveTranscriptBuffer::new("m-turn-partial-final".into());
        let epoch = buffer.begin_vendor_epoch("soniox");
        let partial =
            buffer.observe_partial_turn(&epoch, 1_000, 1_500, Some("1"), LocalRangeEvidence::None);
        let final_row = commit_with_turn(
            &buffer,
            &epoch,
            1_000,
            1_900,
            "stable words",
            Some("1"),
            LocalRangeEvidence::None,
        );

        assert_eq!(partial.turn_key, final_row.turn_key);
        assert!(final_row.turn_key.is_some());
    }

    /// One sentence must not break into two rows at the moment attribution
    /// catches up with it (owner report, 2026-08-12).
    ///
    /// The reported pair — "So the first half of a sentence that keeps going" at 00:03 and "of items
    /// to get to, which never paused, if we
    /// have a little bit of time." at 00:06 — is one clause, one speaker, one
    /// unchanged vendor label, rendered as two rows.
    ///
    /// That is the ordinary shape of every turn on this engine, not an edge
    /// case: the acoustic window has not run when a turn's opening words commit,
    /// so the first final of a turn carries no local owner and the next one
    /// does.
    #[test]
    fn attribution_catching_up_mid_sentence_does_not_open_a_second_row() {
        let buffer = LiveTranscriptBuffer::new("m-turn-lag-split".into());
        buffer.set_local_first(true);
        let epoch = buffer.begin_vendor_epoch("speechmatics");
        let opening = commit_with_turn(
            &buffer,
            &epoch,
            3_000,
            6_000,
            "So the first half of a sentence that keeps going",
            Some("S1"),
            LocalRangeEvidence::None,
        );
        // The 3–7 s acoustic context finishes: the host was talking for all of
        // it, including the span the first final already committed.
        buffer.record_local_speaker_segment(3_000, 7_000, "host".into());
        let rest = commit_with_turn(
            &buffer,
            &epoch,
            6_000,
            11_000,
            "and the second half of that same sentence, which never paused.",
            Some("S1"),
            LocalRangeEvidence::Unique("host".into()),
        );

        assert_eq!(
            opening.turn_key, rest.turn_key,
            "attribution arriving late is the same person still talking, not a \
             new turn — splitting here cuts the sentence in half"
        );
    }

    /// What each adapter actually puts on a committed final, measured from the
    /// adapter code and not assumed:
    ///
    /// * `speechmatics` — a native `S{n}` diarization tag on every final that
    ///   carries at least one word result (`diarization_label_from_final`,
    ///   speechmatics.rs:2290, reaching the ledger at speechmatics.rs:2122).
    /// * `soniox` — a numeric token per final token, carried across tokens that
    ///   omit it by `active_provider_token` (soniox.rs:2327-2330).
    /// * `elevenlabs` — never. The adapter hard-codes `provider_token: None`
    ///   (elevenlabs.rs:1442 for finals, :1051 for partials) because ElevenLabs
    ///   Realtime has no diarization at all.
    ///
    /// Every turn-continuity rule in this module is therefore measured against
    /// all three, with the third proving the rule does not secretly depend on a
    /// vendor token.
    const TURN_CONTINUITY_VENDORS: [(&str, Option<&str>); 3] = [
        ("speechmatics", Some("S1")),
        ("soniox", Some("1")),
        ("elevenlabs", None),
    ];

    /// One committed final in a per-vendor turn script.
    struct ScriptedFinal {
        start_ms: i64,
        end_ms: i64,
        /// Acoustic spans to record *before* this final commits, so a script
        /// can reproduce attribution landing late, thinly, or not at all.
        timeline: &'static [(i64, i64, &'static str)],
        evidence: Option<&'static str>,
        text: &'static str,
    }

    /// The instrument RC4 says this repository has never had: how many rows one
    /// continuous stretch of speech is cut into, counted per vendor.
    ///
    /// A row here is a membership, because that is what the reader sees as a
    /// separate block with its own name. Returns the distinct turn keys in
    /// commit order, so a failure can say *where* the turn broke rather than
    /// only that a count was wrong.
    fn rows_per_continuous_turn(
        vendor: &str,
        token: Option<&str>,
        script: &[ScriptedFinal],
    ) -> usize {
        let buffer = LiveTranscriptBuffer::new(format!("m-rows-per-turn-{vendor}"));
        buffer.set_local_first(true);
        let epoch = buffer.begin_vendor_epoch(vendor);
        let mut keys: Vec<String> = Vec::new();
        for step in script {
            for (start_ms, end_ms, cluster) in step.timeline {
                buffer.record_local_speaker_segment(*start_ms, *end_ms, (*cluster).into());
            }
            let evidence = match step.evidence {
                Some(owner) => LocalRangeEvidence::Unique(owner.to_string()),
                None => LocalRangeEvidence::None,
            };
            let row = commit_with_turn(
                &buffer,
                &epoch,
                step.start_ms,
                step.end_ms,
                step.text,
                token,
                evidence,
            );
            let key = row
                .turn_key
                .expect("every accepted final gets a membership");
            if keys.last() != Some(&key) {
                keys.push(key);
            }
        }
        keys.len()
    }

    /// One person talking through an attribution lapse must be ONE row on every
    /// vendor.
    ///
    /// The lapse modelled here is the ordinary one, not a hole in the audio: the
    /// acoustic run is real and unbroken, but the embedding windows that have
    /// landed cover only 2 500 ms of a 6 000 ms final, so
    /// [`LiveTranscriptBuffer::local_range_evidence`] refuses to name the span
    /// and returns `None`. Nobody else is heard inside it.
    ///
    /// Speechmatics and Soniox survive this because their provider token bridges
    /// it. ElevenLabs has no token, so before this rule existed the `(None,
    /// Some(_))` ledger arm was unreachable there and the row split
    /// unconditionally — and then split a second time, because the owner's next
    /// run no longer reaches back to the membership the split had just created.
    #[test]
    fn one_speaker_talking_through_an_attribution_lapse_is_one_row_on_every_vendor() {
        const SCRIPT: [ScriptedFinal; 3] = [
            ScriptedFinal {
                start_ms: 0,
                end_ms: 4_000,
                timeline: &[(0, 4_000, "host")],
                evidence: Some("host"),
                text: "So the first half of a sentence that keeps going",
            },
            ScriptedFinal {
                start_ms: 4_000,
                end_ms: 10_000,
                timeline: &[(4_000, 6_500, "host")],
                evidence: None,
                text:
                    "and the second half of that same sentence, uh, and I might be able to do one",
            },
            ScriptedFinal {
                start_ms: 10_000,
                end_ms: 14_000,
                timeline: &[(6_500, 14_000, "host")],
                evidence: Some("host"),
                text: "that might be fun, and simply continued.",
            },
        ];

        for (vendor, token) in TURN_CONTINUITY_VENDORS {
            assert_eq!(
                rows_per_continuous_turn(vendor, token, &SCRIPT),
                1,
                "{vendor}: one person never stopped talking, and the only voice \
                 heard anywhere inside the quiet stretch was theirs — cutting \
                 this into rows renders one sentence as a conversation"
            );
        }
    }

    /// The other half, and it must also hold on every vendor: a different voice
    /// heard inside the span opens a new row even when the vendor's own label
    /// never changed.
    ///
    /// This is the shape that produced 19.2 s and 25.4 s rows on a slice with 23
    /// speaker changes. Soniox and Speechmatics keep one label across a short
    /// handoff, and the incoming voice's first final is exactly the one whose
    /// embedding coverage is too thin to name it — so the ledger saw `(None,
    /// Some(A))`, matched the unchanged token, and filed B's words under A.
    #[test]
    fn a_thin_voice_that_is_not_the_owner_opens_a_row_on_every_vendor() {
        const SCRIPT: [ScriptedFinal; 2] = [
            ScriptedFinal {
                start_ms: 0,
                end_ms: 4_000,
                timeline: &[(0, 4_000, "host")],
                evidence: Some("host"),
                text: "so that is where we landed.",
            },
            ScriptedFinal {
                start_ms: 4_000,
                end_ms: 10_000,
                timeline: &[(4_000, 6_500, "guest")],
                evidence: None,
                text: "Actually, can I jump in there?",
            },
        ];

        for (vendor, token) in TURN_CONTINUITY_VENDORS {
            assert_eq!(
                rows_per_continuous_turn(vendor, token, &SCRIPT),
                2,
                "{vendor}: the only voice heard inside this final was somebody \
                 other than the row's owner — an unchanged vendor label is not \
                 evidence that the first speaker kept the floor"
            );
        }
    }

    /// The owner-confirmed D2 result, re-measured on every vendor rather than on
    /// the one the owner happens to run.
    ///
    /// The audit expected this to fail on ElevenLabs, on the grounds that the
    /// `(None, Some(_))` arm is dead without a provider token. That reasoning
    /// names the wrong arm: D2 is `(Some(_), None)` — attribution *arriving*,
    /// not lapsing — and that arm's escape
    /// (`owner_run_open_since_ms <= active.start_ms`) never mentions a provider
    /// token. This test is the refutation, kept so the claim cannot be made a
    /// third time without evidence.
    #[test]
    fn d2_attribution_catching_up_holds_on_every_vendor() {
        const SCRIPT: [ScriptedFinal; 2] = [
            ScriptedFinal {
                start_ms: 3_000,
                end_ms: 6_000,
                timeline: &[],
                evidence: None,
                text: "So the first half of a sentence that keeps going",
            },
            ScriptedFinal {
                start_ms: 6_000,
                end_ms: 11_000,
                timeline: &[(3_000, 7_000, "host")],
                evidence: Some("host"),
                text: "and the second half of that same sentence, which never paused.",
            },
        ];

        for (vendor, token) in TURN_CONTINUITY_VENDORS {
            assert_eq!(
                rows_per_continuous_turn(vendor, token, &SCRIPT),
                1,
                "{vendor}: attribution arriving late is the same person still \
                 talking — this is the owner-confirmed D2 result"
            );
        }
    }

    /// A genuine handoff under an unchanged vendor label must still open a row
    /// on every vendor. The counter-weight to the two tests above: they must not
    /// be satisfiable by a rule that simply stops splitting.
    #[test]
    fn a_named_handoff_under_an_unchanged_label_opens_a_row_on_every_vendor() {
        const SCRIPT: [ScriptedFinal; 2] = [
            ScriptedFinal {
                start_ms: 3_000,
                end_ms: 6_000,
                timeline: &[],
                evidence: None,
                text: "so that is where we landed.",
            },
            ScriptedFinal {
                start_ms: 6_000,
                end_ms: 10_000,
                timeline: &[(6_000, 10_000, "newcomer")],
                evidence: Some("newcomer"),
                text: "Actually, can I jump in there?",
            },
        ];

        for (vendor, token) in TURN_CONTINUITY_VENDORS {
            assert_eq!(
                rows_per_continuous_turn(vendor, token, &SCRIPT),
                2,
                "{vendor}: a voice that was not already speaking is a new turn, \
                 whatever the vendor's label says"
            );
        }
    }

    /// The same handoff before the embedding lands, on every vendor (LUM-0265).
    ///
    /// The test above gives the incoming voice a timeline entry and an
    /// evidence verdict, so the engine can say "somebody else took the floor".
    /// Live, that verdict is the one thing that has NOT arrived when the
    /// vendor's final does — the embedding covering those milliseconds has not
    /// run. Nothing contradicts continuity, and the rule used to read that as
    /// continuity.
    ///
    /// It has to hold on all three vendors and for different reasons.
    /// Speechmatics and Soniox both keep their label across a short handoff, so
    /// the token agrees with the wrong answer. ElevenLabs emits no token at all,
    /// so there is nothing to agree with. In every case the honest answer is
    /// that the floor is unproven, and an unproven floor may not swallow the
    /// incoming speaker.
    #[test]
    fn an_unproven_handoff_opens_a_row_on_every_vendor() {
        const SCRIPT: [ScriptedFinal; 2] = [
            ScriptedFinal {
                start_ms: 3_000,
                end_ms: 6_000,
                timeline: &[(3_000, 6_000, "host")],
                evidence: Some("host"),
                text: "so that is where we landed.",
            },
            // No timeline entry and no evidence: the acoustic engine has not
            // reached these words yet. This is the live edge, every time.
            ScriptedFinal {
                start_ms: 6_000,
                end_ms: 10_000,
                timeline: &[],
                evidence: None,
                text: "Actually, can I jump in there?",
            },
        ];

        for (vendor, token) in TURN_CONTINUITY_VENDORS {
            assert_eq!(
                rows_per_continuous_turn(vendor, token, &SCRIPT),
                2,
                "{vendor}: words the engine has not listened to yet must not be \
                 filed under the speaker who happened to be talking before them"
            );
        }
    }

    /// A merged acoustic run must not let the escape glue two people into one
    /// row. Reported by independent review as a regression of the escape above.
    ///
    /// The escape trusts "this owner's run began well before the final". When
    /// pyannote merges a short alternation into one run — the LUM-0192 failure
    /// the relabel guard in this same file is written to defend against — the
    /// incoming owner's run reaches back over the *previous* speaker's speech,
    /// and that test passes for the wrong reason.
    #[test]
    fn a_merged_acoustic_run_does_not_glue_two_speakers_into_one_row() {
        let buffer = LiveTranscriptBuffer::new("m-merged-run-glue".into());
        buffer.set_local_first(true);
        let epoch = buffer.begin_vendor_epoch("speechmatics");
        let alice = commit_with_turn(
            &buffer,
            &epoch,
            3_000,
            6_000,
            "so that is where we landed.",
            Some("S1"),
            LocalRangeEvidence::None,
        );
        // One run swallowing Alice's tail and all of Bob's speech.
        buffer.record_local_speaker_segment(4_000, 8_000, "bob".into());
        let bob = commit_with_turn(
            &buffer,
            &epoch,
            6_000,
            9_000,
            "Actually, can I jump in there?",
            Some("S1"),
            LocalRangeEvidence::Unique("bob".into()),
        );

        assert_ne!(
            alice.turn_key, bob.turn_key,
            "a merged run is not evidence that this owner held the floor all \
             along — gluing here renders two people as one row under one name"
        );
    }

    /// The counter-case to the coverage rule, from independent review: a name
    /// resting on less evidence must not be frozen in place by it.
    ///
    /// A row whose text span is mostly pause. Bleed from the neighbouring turn
    /// names it after the host on 900 ms; two later contexts then hear the real
    /// speaker for 1 800 ms. An earlier form of this guard demanded half the
    /// row (2 000 ms of a 4 000 ms row) and refused forever, because the row
    /// simply does not contain that much speech for anybody.
    #[test]
    fn a_better_supported_challenger_still_takes_a_row_that_is_mostly_pause() {
        let b = LiveTranscriptBuffer::new("m-mostly-pause".into());
        b.set_local_first(true);
        b.record_local_speaker_segment(10_000, 10_900, "host".into());
        let (row, _) = b.push_final_segment(
            10_000,
            14_000,
            "and then... the other thing.".into(),
            None,
            None,
            None,
        );
        let _ = b.attribute_segments_to_local_speakers_in_range(10_000, 11_000);
        let speaker_of = |id: &str| -> Option<String> {
            b.snapshot_segments()
                .into_iter()
                .find(|segment| segment.id == id)
                .and_then(|segment| segment.speaker_id)
        };
        // LUM-0267 changed this line. 900 ms is 22% of a four-second row, and
        // the sweep now wants a third of one before putting a name on it — the
        // measurement caught this same sweep naming a 6 500 ms row from a
        // single 1 569 ms span. Bleed no longer wins a row by being the only
        // thing anyone has looked at yet.
        assert!(
            speaker_of(&row.id).is_none(),
            "900 ms of a 4 000 ms row is bleed, not an owner"
        );

        b.record_local_speaker_segment(11_000, 12_000, "guest".into());
        b.record_local_speaker_segment(12_000, 12_800, "guest".into());
        let (_, reassigned) = b.attribute_segments_to_local_speakers_in_range(11_000, 14_000);

        assert_eq!(
            reassigned, 1,
            "1 800 ms of real speech owns this row, even though it does not \
             reach half of one that is mostly pause"
        );
        assert_eq!(speaker_of(&row.id).as_deref(), Some("guest"));

        // The relabel this fixture used to cover, with an incumbent holding its
        // row on evidence rather than on having been first: the challenger
        // still has to out-cover them, and does.
        let contested = LiveTranscriptBuffer::new("m-mostly-pause-contested".into());
        contested.set_local_first(true);
        contested.record_local_speaker_segment(10_000, 11_500, "host".into());
        let (held, _) = contested.push_final_segment(
            10_000,
            14_000,
            "and then... the other thing.".into(),
            None,
            None,
            None,
        );
        let _ = contested.attribute_segments_to_local_speakers_in_range(10_000, 11_500);
        let held_by = |id: &str| -> Option<String> {
            contested
                .snapshot_segments()
                .into_iter()
                .find(|segment| segment.id == id)
                .and_then(|segment| segment.speaker_id)
        };
        assert_eq!(
            held_by(&held.id).as_deref(),
            Some("host"),
            "1 500 ms of 4 000 clears the sweep's third"
        );
        contested.record_local_speaker_segment(11_500, 12_500, "guest".into());
        contested.record_local_speaker_segment(12_500, 13_400, "guest".into());
        let (_, swapped) = contested.attribute_segments_to_local_speakers_in_range(11_500, 14_000);
        assert_eq!(swapped, 1, "1 900 ms outranks 1 500 ms");
        assert_eq!(held_by(&held.id).as_deref(), Some("guest"));
    }

    /// A merged run that swallows a whole previous turn must not glue it to the
    /// next speaker. Independent review, 2026-08-13.
    ///
    /// The harder shape of the merged-run defect: the run reaches back to the
    /// membership's own start, so the reach-back test alone says "this owner was
    /// already talking" and reuses. Acoustically it is indistinguishable from a
    /// genuine continuation — the merge IS the engine failing to hear the
    /// boundary. What separates them is time: six seconds of committed finals is
    /// longer than attribution can lag, so it is somebody's turn, not a wait.
    #[test]
    fn a_merged_run_reaching_the_membership_start_does_not_glue_a_whole_turn() {
        let buffer = LiveTranscriptBuffer::new("m-merged-whole-turn".into());
        buffer.set_local_first(true);
        let epoch = buffer.begin_vendor_epoch("soniox");
        let held_floor = commit_with_turn(
            &buffer,
            &epoch,
            20_000,
            26_000,
            "so that is roughly where we landed on it.",
            Some("S1"),
            LocalRangeEvidence::None,
        );
        // One merged run covering BOTH speakers, labelled with the second one.
        buffer.record_local_speaker_segment(20_000, 30_000, "second-voice".into());
        let took_over = commit_with_turn(
            &buffer,
            &epoch,
            26_000,
            30_000,
            "Can I jump in there for a second?",
            Some("S1"),
            LocalRangeEvidence::Unique("second-voice".into()),
        );

        assert_ne!(
            held_floor.turn_key, took_over.turn_key,
            "six seconds of committed finals is a turn, not attribution lag - \
             folding them together prints two people under one name, and nothing \
             downstream can split a turn key again"
        );
    }

    /// A partial landing between the two finals must not silently disable the
    /// lag escape. Independent review, 2026-08-13, blocking finding.
    ///
    /// The membership's `end_ms` is pushed to the wall clock by every partial,
    /// so any bound measured on the membership's own extent is unreachable in
    /// production: one partial and the sentence splits again, with every unit
    /// test still green because unit tests emit no partials.
    #[test]
    fn a_partial_between_two_finals_does_not_disable_the_lag_escape() {
        let buffer = LiveTranscriptBuffer::new("m-partial-lag".into());
        buffer.set_local_first(true);
        let epoch = buffer.begin_vendor_epoch("speechmatics");
        let opening = commit_with_turn(
            &buffer,
            &epoch,
            3_000,
            6_000,
            "So the first half of a sentence that keeps going",
            Some("S1"),
            LocalRangeEvidence::None,
        );
        buffer.record_local_speaker_segment(3_000, 7_000, "host".into());
        // The vendor keeps streaming: a partial reaches far past the finals and
        // drags the membership's end with it.
        let _ = buffer.observe_partial_turn(
            &epoch,
            3_000,
            20_000,
            Some("S1"),
            LocalRangeEvidence::Unique("host".into()),
        );
        let rest = commit_with_turn(
            &buffer,
            &epoch,
            6_000,
            11_000,
            "and the second half of that same sentence, which never paused.",
            Some("S1"),
            LocalRangeEvidence::Unique("host".into()),
        );

        assert_eq!(
            opening.turn_key, rest.turn_key,
            "a partial is not a speaker change - measuring the lag window on the \
             membership's own extent makes this escape unreachable in production"
        );
    }

    /// When the segmenter DID hear the outgoing speaker, the lag escape must not
    /// fold them into the incoming speaker's row - however short their turn was.
    ///
    /// This is the half of the merged-run risk that is actually detectable. The
    /// bound on how far the incoming final sits from the membership start cannot
    /// catch a short outgoing turn on its own; hearing somebody else in the
    /// run-up can, and does.
    #[test]
    fn a_short_outgoing_turn_the_engine_heard_is_not_folded_in() {
        let buffer = LiveTranscriptBuffer::new("m-short-outgoing".into());
        buffer.set_local_first(true);
        let epoch = buffer.begin_vendor_epoch("soniox");
        // Under the cadence bound alone this membership is short enough to be
        // mistaken for attribution lag.
        let interjector = commit_with_turn(
            &buffer,
            &epoch,
            20_000,
            22_500,
            "sorry, quick thing.",
            Some("S1"),
            LocalRangeEvidence::None,
        );
        // The host's run brackets the interjection, so the reach-back test alone
        // says "the host was already talking" and would fold the guest in. What
        // stops it is that the engine also HEARD the guest in the run-up.
        buffer.record_local_speaker_segment(19_000, 26_000, "host".into());
        buffer.record_local_speaker_segment(20_000, 22_500, "guest".into());
        let resumes = commit_with_turn(
            &buffer,
            &epoch,
            22_600,
            26_000,
            "right, so as I was saying.",
            Some("S1"),
            LocalRangeEvidence::Unique("host".into()),
        );

        assert_ne!(
            interjector.turn_key, resumes.turn_key,
            "the engine heard a different voice in the run-up, so this is a \
             handoff and folding it prints two people under one name"
        );
    }

    /// The speaker-timeline debug switch must actually emit something.
    ///
    /// It emitted only through `log::info!`, and no logger is installed under
    /// `cargo test` — which is where the replay and every benchmark run. So the
    /// documented way to observe the acoustic timeline produced no output at
    /// all, and that was discovered only after it had cost real investigation
    /// time. This pins the dual sink rather than the formatting.
    #[test]
    fn the_speaker_timeline_debug_switch_reaches_a_sink_the_harness_has() {
        // The emitter is what is under test; the env switch is read once per
        // process through a OnceLock, so it cannot be toggled per test.
        let mut emitted = Vec::new();
        LiveTranscriptBuffer::speaker_timeline_log_into(&mut emitted, "[speaker-timeline] probe");
        assert_eq!(
            emitted,
            vec!["[speaker-timeline] probe".to_string()],
            "a debug line must reach a sink that exists under cargo test, not \
             only a logger the harness never installs"
        );
    }

    /// The other half of the rule above: a genuine handoff under a vendor label
    /// that never changes must still open a new row.
    ///
    /// This is what the `(Some(_), None)` arm exists for. Without it, one slice
    /// with 23 speaker changes produced 19.2 s and 25.4 s rows, each wearing one
    /// name. The evidence that separates it from attribution lag is that the
    /// incoming owner's speech starts *at* this final, not a full embedding
    /// window before it.
    #[test]
    fn a_new_voice_under_an_unchanged_vendor_label_still_opens_a_row() {
        let buffer = LiveTranscriptBuffer::new("m-turn-unchanged-label-handoff".into());
        buffer.set_local_first(true);
        let epoch = buffer.begin_vendor_epoch("speechmatics");
        let held_floor = commit_with_turn(
            &buffer,
            &epoch,
            3_000,
            6_000,
            "so that is where we landed.",
            Some("S1"),
            LocalRangeEvidence::None,
        );
        // The newcomer's speech run begins where their words begin.
        buffer.record_local_speaker_segment(6_000, 10_000, "newcomer".into());
        let took_over = commit_with_turn(
            &buffer,
            &epoch,
            6_000,
            10_000,
            "Actually, can I jump in there?",
            Some("S1"),
            LocalRangeEvidence::Unique("newcomer".into()),
        );

        assert_ne!(
            held_floor.turn_key, took_over.turn_key,
            "a voice that was not already speaking is a new turn, whatever the \
             vendor's label says"
        );
    }

    #[test]
    fn same_scoped_token_continues_but_token_change_opens_another_turn() {
        let buffer = LiveTranscriptBuffer::new("m-turn-token-change".into());
        let epoch = buffer.begin_vendor_epoch("speechmatics");
        let first = commit_with_turn(
            &buffer,
            &epoch,
            1_000,
            1_500,
            "first",
            Some("S1"),
            LocalRangeEvidence::None,
        );
        let same = commit_with_turn(
            &buffer,
            &epoch,
            1_500,
            2_000,
            "continued",
            Some("S1"),
            LocalRangeEvidence::None,
        );
        let changed = commit_with_turn(
            &buffer,
            &epoch,
            2_000,
            2_500,
            "interruption",
            Some("S2"),
            LocalRangeEvidence::None,
        );

        assert_eq!(first.turn_key, same.turn_key);
        assert_ne!(same.turn_key, changed.turn_key);
    }

    #[test]
    fn reconnect_epoch_isolates_a_recycled_raw_provider_label() {
        let buffer = LiveTranscriptBuffer::new("m-turn-reconnect".into());
        let first_epoch = buffer.begin_vendor_epoch("soniox");
        let first = commit_with_turn(
            &buffer,
            &first_epoch,
            1_000,
            1_500,
            "before reconnect",
            Some("1"),
            LocalRangeEvidence::None,
        );
        buffer.close_epoch_turns(&first_epoch, "socket_error");
        let second_epoch = buffer.begin_vendor_epoch("soniox");
        let second = commit_with_turn(
            &buffer,
            &second_epoch,
            2_000,
            2_500,
            "after reconnect",
            Some("1"),
            LocalRangeEvidence::None,
        );

        assert_ne!(first.turn_key, second.turn_key);
    }

    #[test]
    fn cross_vendor_acceptance_unknown_breaks_local_only_membership_and_late_heal_is_owner_only() {
        fn assert_equal_cut_keeps_partial(start_ms: i64, end_ms: i64, cut_ms: i64) {
            let buffer = LiveTranscriptBuffer::new(format!(
                "cross-vendor-equal-cut-{start_ms}-{end_ms}-{cut_ms}"
            ));
            let epoch = buffer.begin_vendor_epoch("soniox");
            let partial = buffer.observe_partial_turn(
                &epoch,
                start_ms,
                end_ms,
                Some("8"),
                LocalRangeEvidence::None,
            );
            buffer.close_epoch_turns_before(&epoch, cut_ms, "speaker_change");
            let final_row = commit_with_turn(
                &buffer,
                &epoch,
                start_ms,
                start_ms.saturating_add(300),
                "future reply",
                Some("8"),
                LocalRangeEvidence::None,
            );
            assert_eq!(
                final_row.turn_key, partial.turn_key,
                "a future partial at the exact cut changed membership: \
                 partial=[{start_ms},{end_ms}) cut={cut_ms}"
            );
        }

        assert_equal_cut_keeps_partial(4_200, 4_200, 4_200);
        assert_equal_cut_keeps_partial(4_200, 4_500, 4_200);
        assert_equal_cut_keeps_partial(0, 0, 0);

        let invalid_buffer = LiveTranscriptBuffer::new("cross-vendor-invalid-cut".into());
        let invalid_epoch = invalid_buffer.begin_vendor_epoch("soniox");
        let invalid_partial = invalid_buffer.observe_partial_turn(
            &invalid_epoch,
            100,
            100,
            Some("8"),
            LocalRangeEvidence::None,
        );
        invalid_buffer.close_epoch_turns_before(&invalid_epoch, -1, "invalid_speaker_change");
        let after_invalid_cut = commit_with_turn(
            &invalid_buffer,
            &invalid_epoch,
            100,
            400,
            "fallback reply",
            Some("8"),
            LocalRangeEvidence::None,
        );
        assert_ne!(
            after_invalid_cut.turn_key, invalid_partial.turn_key,
            "a negative cut was silently clamped into a precise close instead of failing coarse"
        );

        let buffer = LiveTranscriptBuffer::new("cross-vendor-unknown-boundary".into());
        buffer.set_local_first(true);
        buffer.record_local_speaker_segment(0, 1_000, "owner-a".into());
        buffer.record_local_speaker_segment(2_000, 3_000, "owner-a".into());
        let epoch = buffer.begin_vendor_epoch("elevenlabs");
        assert!(buffer
            .provider_turn_evidence_token(&epoch, Some("../../hostile-raw-owner\ncredential"))
            .is_none());
        let first = commit_with_turn(
            &buffer,
            &epoch,
            0,
            1_000,
            "before unknown",
            None,
            LocalRangeEvidence::Unique("owner-a".into()),
        );
        let unknown = commit_with_turn(
            &buffer,
            &epoch,
            1_000,
            2_000,
            "honestly unknown",
            None,
            LocalRangeEvidence::None,
        );
        let returning = commit_with_turn(
            &buffer,
            &epoch,
            2_000,
            3_000,
            "after unknown",
            None,
            LocalRangeEvidence::Unique("owner-a".into()),
        );

        assert_ne!(
            first.turn_key, unknown.turn_key,
            "unknown speech inherited A's membership"
        );
        assert_ne!(
            unknown.turn_key, returning.turn_key,
            "returning A inherited unknown membership"
        );
        assert_ne!(
            first.turn_key, returning.turn_key,
            "an unknown interruption must split A/A"
        );
        let rows_before_heal = buffer.snapshot_segments();
        assert_eq!(
            rows_before_heal
                .iter()
                .map(|row| row.speaker_id.as_deref())
                .collect::<Vec<_>>(),
            vec![Some("owner-a"), None, Some("owner-a")]
        );
        let immutable = rows_before_heal
            .iter()
            .map(|row| {
                (
                    row.id.clone(),
                    row.start_ms,
                    row.end_ms,
                    row.text.clone(),
                    row.turn_key.clone(),
                    row.created_at,
                )
            })
            .collect::<Vec<_>>();
        assert!(buffer.assign_segment_speaker(&unknown.id, "owner-b", "late_repair"));
        let rows_after_heal = buffer.snapshot_segments();
        assert_eq!(
            rows_after_heal
                .iter()
                .map(|row| {
                    (
                        row.id.clone(),
                        row.start_ms,
                        row.end_ms,
                        row.text.clone(),
                        row.turn_key.clone(),
                        row.created_at,
                    )
                })
                .collect::<Vec<_>>(),
            immutable,
            "late attribution changed immutable turn content or membership"
        );
        assert_eq!(rows_after_heal[1].speaker_id.as_deref(), Some("owner-b"));
    }

    #[test]
    fn late_owner_healing_never_changes_turn_membership() {
        let buffer = LiveTranscriptBuffer::new("m-turn-owner-heal".into());
        buffer.set_local_first(true);
        let epoch = buffer.begin_vendor_epoch("elevenlabs");
        let row = commit_with_turn(
            &buffer,
            &epoch,
            1_000,
            1_900,
            "who owns this",
            None,
            LocalRangeEvidence::None,
        );
        let key = row.turn_key.clone();
        assert!(buffer.assign_segment_speaker(&row.id, "speaker-a", "local_first"));
        assert_eq!(buffer.snapshot_segments()[0].turn_key, key);
        assert!(buffer.assign_segment_speaker(&row.id, "speaker-b", "late_repair"));
        assert_eq!(buffer.snapshot_segments()[0].turn_key, key);
    }

    #[test]
    fn positioned_duplicate_returns_existing_row_and_key_before_allocation() {
        let buffer = LiveTranscriptBuffer::new("m-turn-duplicate".into());
        let epoch = buffer.begin_vendor_epoch("speechmatics");
        let first = commit_with_turn(
            &buffer,
            &epoch,
            1_000,
            1_900,
            "replayed final",
            Some("S1"),
            LocalRangeEvidence::None,
        );
        let replay = commit_with_turn(
            &buffer,
            &epoch,
            1_000,
            1_900,
            "replayed final",
            Some("S1"),
            LocalRangeEvidence::None,
        );

        assert_eq!(first.id, replay.id);
        assert_eq!(first.turn_key, replay.turn_key);
        assert_eq!(buffer.snapshot_segments().len(), 1);
    }

    #[test]
    fn opening_zero_based_interval_deduplicates_before_row_key_and_acoustic_job() {
        let buffer = LiveTranscriptBuffer::new("m-turn-opening-duplicate".into());
        let (sender, scheduled) = crate::speaker_engine::embedding_worker::test_job_channel();
        buffer.attach_embedding_pipeline(sender);
        let epoch = buffer.begin_vendor_epoch("speechmatics");
        let first = commit_with_turn(
            &buffer,
            &epoch,
            0,
            900,
            "opening final",
            Some("S1"),
            LocalRangeEvidence::None,
        );
        let replay = commit_with_turn(
            &buffer,
            &epoch,
            0,
            900,
            "opening final",
            Some("S1"),
            LocalRangeEvidence::None,
        );

        assert_eq!(first.id, replay.id);
        assert_eq!(first.turn_key, replay.turn_key);
        assert_eq!(buffer.snapshot_segments().len(), 1);
        assert!(
            scheduled.drain().is_empty(),
            "a sub-embed opening replay must not schedule either an initial or duplicate job"
        );
    }

    #[test]
    fn unpositioned_repetition_is_never_deduplicated() {
        let buffer = LiveTranscriptBuffer::new("m-turn-unpositioned".into());
        let epoch = buffer.begin_vendor_epoch("elevenlabs");
        let first = commit_with_turn(&buffer, &epoch, 0, 0, "yes", None, LocalRangeEvidence::None);
        let repeated =
            commit_with_turn(&buffer, &epoch, 0, 0, "yes", None, LocalRangeEvidence::None);

        assert_ne!(first.id, repeated.id);
        assert_eq!(buffer.snapshot_segments().len(), 2);
    }

    #[test]
    fn provider_boundary_token_is_never_copied_into_participant_id() {
        let buffer = LiveTranscriptBuffer::new("m-turn-provider-boundary".into());
        let epoch = buffer.begin_vendor_epoch("relay");
        let row = commit_with_turn(
            &buffer,
            &epoch,
            1_000,
            1_500,
            "provider boundary",
            Some("provider-speaker-7"),
            LocalRangeEvidence::None,
        );

        assert_ne!(row.speaker_id.as_deref(), Some("provider-speaker-7"));
        assert!(row.turn_key.is_some());
    }

    #[test]
    fn provider_and_local_evidence_tokens_are_opaque_bounded_and_epoch_local() {
        let buffer = LiveTranscriptBuffer::new("m-turn-opaque-evidence".into());
        let first_epoch = buffer.begin_vendor_epoch("speechmatics");
        let first = buffer
            .provider_turn_evidence_token(&first_epoch, Some("S1"))
            .expect("valid provider label");
        let same = buffer
            .provider_turn_evidence_token(&first_epoch, Some("S1"))
            .expect("same valid provider label");
        assert_eq!(first, same);
        assert!(first.starts_with("provider-"));
        assert!(!first.contains("S1"));

        let second_epoch = buffer.begin_vendor_epoch("speechmatics");
        let reconnected = buffer
            .provider_turn_evidence_token(&second_epoch, Some("S1"))
            .expect("valid recycled provider label");
        assert_ne!(first, reconnected);

        let local = buffer
            .local_candidate_evidence_token(Some("cluster-private-uuid"))
            .expect("opaque local evidence");
        assert!(local.starts_with("candidate-"));
        assert!(!local.contains("cluster-private-uuid"));
    }

    #[test]
    fn invalid_name_profile_and_oversize_provider_labels_are_absent() {
        let buffer = LiveTranscriptBuffer::new("m-turn-invalid-label".into());
        let epoch = buffer.begin_vendor_epoch("speechmatics");
        for invalid in [
            "Alice Smith".to_string(),
            "profile-alice".to_string(),
            "S1234".to_string(),
            "S1".repeat(40),
        ] {
            assert_eq!(
                buffer.provider_turn_evidence_token(&epoch, Some(&invalid)),
                None,
                "invalid label escaped: {invalid}"
            );
            let row = commit_with_turn(
                &buffer,
                &epoch,
                2_000,
                2_500,
                &format!("invalid {invalid}"),
                Some(&invalid),
                LocalRangeEvidence::None,
            );
            assert!(
                row.speaker_id.is_none(),
                "invalid label created an identity"
            );
        }
    }

    #[test]
    fn range_evidence_distinguishes_ambiguity_and_sweep_contradiction() {
        let buffer = LiveTranscriptBuffer::new("m-turn-range-evidence".into());
        buffer.record_local_speaker_segment(0, 2_000, "speaker-a".into());
        buffer.record_local_speaker_segment(2_000, 4_000, "speaker-b".into());
        assert_eq!(
            buffer.local_range_evidence(1_000, 3_000),
            LocalRangeEvidence::Ambiguous
        );

        let swept = LiveTranscriptBuffer::new("m-turn-sweep".into());
        swept.record_local_speaker_segment(0, 4_000, "speaker-a".into());
        assert_eq!(
            swept.local_range_evidence(1_500, 2_100),
            LocalRangeEvidence::SweepContradiction
        );
    }

    #[test]
    fn stream_evidence_tracks_progress_recovery_and_irrecoverable_drop() {
        let buffer = LiveTranscriptBuffer::new("m-stream-evidence".into());
        assert_eq!(
            buffer.stream_evidence_snapshot(),
            TranscriptStreamEvidence::default()
        );

        buffer.record_provider_audio_progress(1_000, 1_200);
        buffer.record_provider_audio_progress(900, 1_100);
        buffer.mark_stream_incomplete("socket_closed");
        buffer.mark_stream_complete("provider_finished");

        let recovered = buffer.stream_evidence_snapshot();
        assert_eq!(recovered.provider_final_audio_ms, Some(1_000));
        assert_eq!(recovered.provider_total_audio_ms, Some(1_200));
        assert_eq!(recovered.completion_state, "complete");
        assert_eq!(
            recovered.completion_barrier.as_deref(),
            Some("provider_finished")
        );
        assert_eq!(recovered.degradation_signals, vec!["socket_closed"]);

        buffer.record_dropped_audio(250, "relay_dropped_audio");
        buffer.mark_stream_complete("provider_finished_after_drop");
        let dropped = buffer.stream_evidence_snapshot();
        assert_eq!(dropped.dropped_audio_ms, 250);
        assert_eq!(dropped.completion_state, "incomplete");
        assert_eq!(
            dropped.completion_barrier.as_deref(),
            Some("provider_finished_after_drop")
        );
    }

    #[test]
    fn stream_degradation_signals_are_sanitized_deduplicated_and_bounded() {
        let buffer = LiveTranscriptBuffer::new("m-stream-signals".into());
        buffer.note_stream_degradation("");
        buffer.note_stream_degradation(" duplicate ");
        buffer.note_stream_degradation("duplicate");
        for index in 0..(MAX_STREAM_DEGRADATION_SIGNALS + 4) {
            buffer.note_stream_degradation(&format!("signal_{index:02}"));
        }

        let signals = buffer.stream_evidence_snapshot().degradation_signals;
        assert_eq!(signals.len(), MAX_STREAM_DEGRADATION_SIGNALS);
        assert_eq!(
            signals
                .iter()
                .filter(|signal| signal.as_str() == "duplicate")
                .count(),
            1
        );
        assert!(signals.windows(2).all(|pair| pair[0] < pair[1]));
    }

    fn add_durable_provider_anchor(
        buffer: &LiveTranscriptBuffer,
        embedding: &[f32],
        provider_label: &str,
        start_ms: i64,
    ) -> String {
        let speaker_id = buffer
            .assign_turn_acoustically(embedding)
            .expect("durable local cluster");
        assert_eq!(
            buffer.assign_turn_acoustically(embedding),
            Some(speaker_id.clone()),
            "durable provider anchor must also carry authority-grade acoustics"
        );
        for index in 0..3 {
            let start = start_ms + index * 2_200;
            let (segment, _) = buffer.push_final_segment(
                start,
                start + 2_100,
                format!("anchor {provider_label} {index}"),
                None,
                None,
                Some(provider_label),
            );
            assert!(buffer.assign_segment_speaker(&segment.id, &speaker_id, "local_first_window"));
        }
        assert_ne!(
            buffer
                .snapshot_speakers_for_ui()
                .into_iter()
                .find(|speaker| speaker.id == speaker_id)
                .expect("durable speaker projection")
                .match_source,
            "provisional"
        );
        speaker_id
    }

    #[test]
    fn push_segment_without_speaker() {
        let b = LiveTranscriptBuffer::new("m1".into());
        let (row, new_spk) =
            b.push_final_segment(0, 100, "hi".into(), Some("en".into()), None, None);
        assert!(!new_spk);
        assert!(row.speaker_id.is_none());
        assert_eq!(b.snapshot_segments().len(), 1);
    }

    #[test]
    fn push_final_segment_records_arrival_lag_independent_of_the_worker() {
        // The arrival-lag gauge (LUM-0090) is written at commit with the tap
        // clock and NO embedding worker attached — proving it isolates the
        // transport/vendor-finalization hop from on-device backlog.
        let b = LiveTranscriptBuffer::new("m-arrival".into());
        assert_eq!(
            b.acoustic_diagnostics().last_arrival_lag_ms,
            -1,
            "no final committed yet"
        );

        // Without a tap clock (test-only / non-live callers), the metric stays
        // unmeasured instead of guessing from wall clock.
        let _ = b.push_final_segment(0, 100, "pre-tap".into(), None, None, None);
        assert_eq!(b.acoustic_diagnostics().last_arrival_lag_ms, -1);

        let tap = Arc::new(TurnAudioTap::new(1000, 10));
        b.attach_turn_tap(Arc::clone(&tap));
        tap.push(&(0..10_000).map(|i| i as i16).collect::<Vec<_>>());

        let _ = b.push_final_segment(9_000, 9_500, "hello".into(), None, None, None);
        let d = b.acoustic_diagnostics();
        assert_eq!(d.last_arrival_lag_ms, 500);
        assert_eq!(d.max_arrival_lag_ms, 500);

        tap.push(&(0..2_000).map(|i| i as i16).collect::<Vec<_>>());
        let _ = b.push_final_segment(9_500, 10_000, "late".into(), None, None, None);
        let d = b.acoustic_diagnostics();
        assert_eq!(d.last_arrival_lag_ms, 2_000);
        assert_eq!(d.max_arrival_lag_ms, 2_000);
    }

    /// LUM-0277 — the guarantee this ticket exists to make.
    ///
    /// The microphone carries the person at this machine and nobody else. A row
    /// it carried must never be attributed to a cluster whose every observation
    /// arrived from the far end, however the acoustic evidence happens to
    /// overlap. That is not a confidence judgement to be tuned; it is where the
    /// sound came from.
    ///
    /// This is the class of error the owner reported as "detects another
    /// speaker as one speaker" — their own voice and a remote participant in
    /// one cluster — and it is the one thing here that no threshold can fix,
    /// because a raw cosine cannot know which cable a sound arrived on.
    #[test]
    fn a_microphone_row_is_never_given_to_a_far_end_cluster() {
        const RATE: u32 = 16_000;
        const TICK: usize = RATE as usize / 50; // 20 ms

        let b = LiveTranscriptBuffer::new("m-provenance".into());
        b.set_local_first(true);
        let provenance = Arc::new(crate::audio::ChannelProvenance::new(RATE, 600, TICK));
        // 0–4 s far end, 4–8 s microphone.
        for _ in 0..200 {
            provenance.push_tick(TICK, 0.0, 0.20);
        }
        for _ in 0..200 {
            provenance.push_tick(TICK, 0.20, 0.0);
        }
        b.set_channel_provenance(Arc::clone(&provenance));

        // A far-end cluster earns its affinity honestly, on far-end audio.
        for i in 0..4 {
            let start = i * 900;
            b.record_local_speaker_segment(start, start + 800, "remote-cluster".into());
        }
        assert_eq!(
            b.cluster_channel_affinity("remote-cluster"),
            Some(crate::audio::ChannelVerdict::Remote),
            "the fixture must establish a far-end cluster or it proves nothing"
        );

        // Now that same cluster's evidence laps FULLY across a row the
        // microphone carried — the exact shape that merges two people today.
        // Full coverage on purpose: a partial overlap would be refused by the
        // coverage bar for reasons that have nothing to do with provenance,
        // and the test would pass without proving anything. (It did, until
        // this was checked against the rule removed.)
        b.record_local_speaker_segment(4_000, 4_800, "remote-cluster".into());

        let owner = b.local_first_window_candidate(4_000, 4_800);
        assert_ne!(
            owner.as_deref(),
            Some("remote-cluster"),
            "a row the microphone carried was handed to a far-end cluster"
        );
    }

    #[test]
    fn local_speaker_timeline_attributes_by_max_overlap() {
        // LUM-0073a1: the foundation of local-first attribution. A text final's
        // speaker is the local cluster whose single-speaker segments cover most
        // of the final's time span — the vendor's own label is not consulted.
        let b = LiveTranscriptBuffer::new("m-timeline".into());
        // Host speaks 0-5000, an interjection by cB covers 5000-6000.
        b.record_local_speaker_segment(0, 5000, "cA".into());
        b.record_local_speaker_segment(5000, 6000, "cB".into());

        // A text final over 1000-4000 sits entirely inside cA.
        assert_eq!(b.local_speaker_at(1000, 4000).as_deref(), Some("cA"));
        // A final straddling the boundary but mostly cA -> cA (4.5s vs 0.5s).
        assert_eq!(b.local_speaker_at(500, 5500).as_deref(), Some("cA"));
        // A final mostly inside the interjection -> cB.
        assert_eq!(b.local_speaker_at(5100, 5900).as_deref(), Some("cB"));
        // Silence beyond any segment -> None (caller falls back to vendor label).
        assert_eq!(b.local_speaker_at(8000, 9000), None);

        // Guards on a fresh buffer: a zero-width span and an empty cluster id
        // are both ignored, so nothing is recorded.
        let g = LiveTranscriptBuffer::new("m-guard".into());
        g.record_local_speaker_segment(100, 100, "cX".into());
        g.record_local_speaker_segment(0, 100, "".into());
        assert_eq!(g.local_speaker_at(0, 200), None);
    }

    /// The interior-row refusal, and its negative twin in the same test so the
    /// fix cannot quietly become a blanket refusal.
    ///
    /// A 6 s single-speaker run is not one live context — the audio clock cuts
    /// contexts at `local_context_advance_ms` (4 s by default) — it is what the
    /// segmenter produces when it merges an alternation, which is why a brief
    /// row deep inside one is the interjection shape rather than attribution
    /// lag. Before this, `local_speaker_evidence` handed that row to X on raw
    /// overlap alone; X is the only cluster the timeline mentions, so the answer
    /// carried no doubt at all.
    #[test]
    fn brief_interior_row_refuses_a_run_that_only_sweeps_across_it() {
        let b = LiveTranscriptBuffer::new("m-interior-refusal".into());
        b.record_local_speaker_segment(0, 6_000, "cX".into());

        // (a) 400 ms strictly interior, with a full embeddable turn of cX's own
        // speech on either side of it: no answer.
        assert_eq!(b.local_speaker_at(2_800, 3_200), None);

        // (b) NEGATIVE TWIN — the same 400 ms row continuing cX's run from the
        // run's own trailing edge is still cX. The run stops where the row does,
        // so nothing about cX was decided after these words.
        assert_eq!(b.local_speaker_at(5_600, 6_000).as_deref(), Some("cX"));
        // …and the same at the leading edge, and across it.
        assert_eq!(b.local_speaker_at(0, 400).as_deref(), Some("cX"));
        assert_eq!(b.local_speaker_at(5_800, 6_200).as_deref(), Some("cX"));

        // (c) A row long enough for the segmenter to have judged on its own is
        // untouched however deeply it sits inside the run. The refusal is about
        // rows too brief to have contributed to the run's identity, not about
        // being contained.
        assert_eq!(b.local_speaker_at(2_000, 4_000).as_deref(), Some("cX"));

        // (d) The repair, not just the refusal: a narrower run that actually
        // matches the brief row now wins it, and it wins BY the refusal rather
        // than on overlap.
        //
        // Measured from this function in an isolated worktree, printed per
        // candidate, twice at each state: against the 400 ms row, cX's 0..6_000
        // run overlaps 400 ms and 2_900..3_300 overlaps 300 ms. So cX used to win
        // outright on strictly greater overlap — `Some(("cX", 1))` with the
        // timeline in either iteration order — and the `overlap >= *amount`
        // recency tie-break was never engaged at all. The comment that stood here
        // said "3_000..3_400 covers 400 ms of the row against cX's 400 ms, and
        // before this change the tie went to whichever entry was recorded last":
        // the interval, the 400 and the mechanism were all wrong, and none of the
        // three was observable from this test, because part (a) panics under the
        // only mutation anyone had applied. The narrower run wins here because cX
        // sweeps across the row and is removed, leaving 300 ms as the best
        // remaining overlap.
        b.record_local_speaker_segment(2_900, 3_300, "cInterjector".into());
        assert_eq!(
            b.local_speaker_at(2_800, 3_200).as_deref(),
            Some("cInterjector")
        );

        // (e) The observation count is unchanged on purpose: it is rewrite
        // hysteresis, and the sweeping run is still a window that saw this time
        // range. cX and cInterjector each contribute one.
        let timeline = [
            LocalSpeakerSegment {
                start_ms: 0,
                end_ms: 6_000,
                cluster_id: "cX".into(),
            },
            LocalSpeakerSegment {
                start_ms: 2_900,
                end_ms: 3_300,
                cluster_id: "cInterjector".into(),
            },
        ];
        assert_eq!(
            LiveTranscriptBuffer::local_speaker_evidence(timeline.iter(), 2_800, 3_200),
            Some(("cInterjector".to_string(), 1, 300))
        );
    }

    /// The exact boundary of the refusal above, pinned so nobody reads it as
    /// more than it is: it changes the LIVE answer only. Stop-time repair asks a
    /// different question through `unambiguous_local_speaker_at` — every
    /// overlapping observation must agree AND cover at least half the row — and
    /// that question is still answered `cX` here.
    ///
    /// Deliberately not changed with it. The comment above
    /// `acoustically_contradicted` records what happened when the max-overlap
    /// lookup was used for the stop-time decision: it vetoed inheritances that
    /// were right and "lost on both fixtures". So the saved transcript keeps the
    /// attribution it had (LUM-0134: an unresolved word gets no later correction
    /// event once the acoustic window has passed it), and only the live row is
    /// honest about not knowing yet. Anyone extending this refusal to stop time
    /// owes the two fixtures that argument lost on.
    #[test]
    fn the_live_refusal_does_not_change_what_stop_time_repair_concludes() {
        let b = LiveTranscriptBuffer::new("m-interior-stop-time".into());
        b.set_local_first(true);
        b.record_local_speaker_segment(0, 6_000, "cX".into());

        let (row, _) = b.push_final_segment(2_800, 3_200, "brief".into(), None, None, None);
        assert!(
            row.speaker_id.is_none(),
            "the live commit path refuses a run that only sweeps across the row"
        );

        assert_eq!(b.finalize_adjacent_unattributed_fragments(), 1);
        let stored = b.snapshot_segments();
        assert_eq!(stored[0].speaker_id.as_deref(), Some("cX"));
        assert_eq!(
            stored[0].speaker_update_reason.as_deref(),
            Some("finalize_local_timeline")
        );
    }

    #[test]
    fn finalize_does_not_guess_a_one_sided_unattributed_tail() {
        let b = LiveTranscriptBuffer::new("m-final-tail".into());
        let (resolved, _) = b.push_final_segment(0, 1_000, "resolved".into(), None, None, None);
        b.assign_segment_speaker(&resolved.id, "speaker-a", "local_first_window");
        let _ = b.push_final_segment(1_000, 1_400, "tail".into(), None, None, None);
        let _ = b.push_final_segment(3_000, 3_400, "distant".into(), None, None, None);

        assert_eq!(b.finalize_adjacent_unattributed_fragments(), 0);
        let rows = b.snapshot_segments();
        assert!(rows[1].speaker_id.is_none());
        assert!(rows[2].speaker_id.is_none());
    }

    /// The adjacency repair is safe to run repeatedly, mid-meeting.
    ///
    /// It used to run in exactly one place — the flush `stop_recording` calls —
    /// so a row it could name sat unattributed for the whole session. On the
    /// labelled replay that was 30 speechmatics rows named at the final frame,
    /// the worst having read `Unknown speaker` for 117 of 120 seconds: the
    /// reader's report, exactly.
    ///
    /// Running it on the heartbeat instead is only safe if a second pass is a
    /// no-op — otherwise a 10-second tick would keep rewriting rows for the
    /// length of a meeting, and every rewrite is text moving under somebody who
    /// is reading it. This pins that.
    #[test]
    fn the_adjacency_repair_is_idempotent_so_it_can_run_on_a_heartbeat() {
        let b = LiveTranscriptBuffer::new("m-heal-idempotent".into());
        b.set_local_first(true);
        b.record_local_speaker_segment(0, 6_000, "cX".into());

        // The shape the two-sided repair exists for: a row the live path
        // refuses to name because the run only sweeps across it.
        let (row, _) = b.push_final_segment(2_800, 3_200, "brief".into(), None, None, None);
        assert!(row.speaker_id.is_none(), "precondition: live refuses it");

        assert_eq!(b.finalize_adjacent_unattributed_fragments(), 1);
        let settled: Vec<Option<String>> = b
            .snapshot_segments()
            .iter()
            .map(|row| row.speaker_id.clone())
            .collect();

        for _ in 0..5 {
            assert_eq!(
                b.finalize_adjacent_unattributed_fragments(),
                0,
                "a repeated pass must resolve nothing, or a heartbeat would \
                 rewrite rows under a reader for the length of a meeting"
            );
        }
        assert_eq!(
            b.snapshot_segments()
                .iter()
                .map(|row| row.speaker_id.clone())
                .collect::<Vec<_>>(),
            settled,
            "repeated passes must not change what the first one decided"
        );
    }

    /// LUM-0267. The reported symptom, reproduced at its source: a vendor
    /// final commits the moment its words are final, and the embedder needs
    /// 1.2 s of audio plus its own queue before it can say anything about the
    /// same span. So at commit time the only acoustic span touching a fresh
    /// three-second row is routinely the OUTGOING speaker's tail -- and
    /// max-overlap hands the row to them, unopposed, because the person
    /// actually talking has no span here yet to oppose it with.
    ///
    /// The row waits instead. The sweep names it a beat later, correctly.
    #[test]
    fn a_row_the_previous_speaker_only_laps_into_waits_instead_of_taking_their_name() {
        let b = LiveTranscriptBuffer::new("m-coverage-floor-lag".into());
        b.set_local_first(true);
        // The outgoing speaker's run, ending 400 ms into the next row.
        b.record_local_speaker_segment(0, 6_400, "outgoing".into());

        let (row, _) = b.push_final_segment(
            6_000,
            9_000,
            "the next person speaking".into(),
            None,
            None,
            None,
        );
        assert!(
            row.speaker_id.is_none(),
            "400 ms of a 3 000 ms row is not enough of it to put a name on"
        );

        // The embedding covering the row lands.
        b.record_local_speaker_segment(6_400, 9_200, "incoming".into());
        let (_, rewrites) = b.attribute_segments_to_local_speakers_in_range(6_400, 9_200);
        assert_eq!(rewrites, 1);
        assert_eq!(
            b.snapshot_segments()[0].speaker_id.as_deref(),
            Some("incoming"),
            "the deferred decision is the correct one"
        );
    }

    /// The other half of the floor's contract, so nobody reads it as a general
    /// tax on attribution: a row its speaker actually covers is still named on
    /// the spot, with no wait and no sweep.
    #[test]
    fn the_coverage_floor_still_names_a_row_on_the_spot_when_the_evidence_covers_it() {
        let b = LiveTranscriptBuffer::new("m-coverage-floor-clears".into());
        b.set_local_first(true);
        b.record_local_speaker_segment(6_000, 8_600, "incoming".into());
        let (row, _) = b.push_final_segment(6_000, 9_000, "well covered".into(), None, None, None);
        assert_eq!(row.speaker_id.as_deref(), Some("incoming"));
        assert_eq!(
            row.speaker_update_reason.as_deref(),
            Some(LOCAL_FIRST_WINDOW)
        );
    }

    /// Exactly one millisecond either side of the bar, pinned, because the bar
    /// is the whole rule and a rounding slip in it is invisible in a total.
    ///
    /// The bar is a MAJORITY of the row, not a tie. An even split is two
    /// people's row, and naming it for either is a coin flip dressed as a
    /// decision — which is what it was: the last boundary row on the live
    /// measurement was decided on exactly half, and decided wrong.
    #[test]
    fn the_coverage_floor_wants_a_majority_of_the_row_not_a_tie() {
        let tied = LiveTranscriptBuffer::new("m-coverage-floor-tied".into());
        tied.set_local_first(true);
        tied.record_local_speaker_segment(0, 5_500, "outgoing".into());
        let (at, _) =
            tied.push_final_segment(4_000, 7_000, "exactly half".into(), None, None, None);
        assert!(
            at.speaker_id.is_none(),
            "1 500 of 3 000 is a tie, and a tie names nobody"
        );

        let majority = LiveTranscriptBuffer::new("m-coverage-floor-majority".into());
        majority.set_local_first(true);
        majority.record_local_speaker_segment(0, 5_501, "outgoing".into());
        let (over, _) =
            majority.push_final_segment(4_000, 7_000, "one ms over".into(), None, None, None);
        assert_eq!(
            over.speaker_id.as_deref(),
            Some("outgoing"),
            "1 501 of 3 000 is a majority, and a majority decides"
        );
    }

    /// The stop-time re-clustering pass, on the shape that motivated it: a span
    /// whose embedding no centroid recognises. It names nobody, and the row it
    /// was the only evidence for loses its name with it.
    #[test]
    fn a_span_no_centroid_recognises_is_demoted_and_takes_its_row_with_it() {
        let b = LiveTranscriptBuffer::new("m-recluster-demote".into());
        b.set_local_first(true);
        // An established voice, and a span whose audio is nothing like it. Both
        // land on the same cluster, because the engine assigned the second when
        // that cluster was the only one there was.
        let voice = b
            .assign_turn_acoustically(&[1.0, 0.0, 0.0, 0.0])
            .expect("cluster");
        b.record_local_speaker_segment_with_embedding(
            0,
            4_000,
            voice.clone(),
            std::sync::Arc::from([1.0f32, 0.0, 0.0, 0.0].as_slice()),
        );
        b.record_local_speaker_segment_with_embedding(
            6_000,
            10_000,
            voice.clone(),
            std::sync::Arc::from([0.0f32, 1.0, 0.0, 0.0].as_slice()),
        );
        let (row, _) = b.push_final_segment(
            6_000,
            10_000,
            "whose words are these".into(),
            None,
            None,
            None,
        );
        assert_eq!(
            row.speaker_id.as_deref(),
            Some(voice.as_str()),
            "the live writers name it, on the evidence they have"
        );

        let outcome = b.reconcile_local_timeline_against_final_centroids();
        assert_eq!(outcome.spans_changed, 1, "only the unrecognised span moves");
        assert_eq!(outcome.rows_cleared, 1);
        assert!(outcome.changed_extent.is_some());

        let after = b.snapshot_segments();
        let subject = after
            .iter()
            .find(|segment| segment.id == row.id)
            .expect("row");
        assert!(
            subject.speaker_id.is_none(),
            "a name whose evidence was withdrawn is not a name"
        );
        assert_eq!(
            subject.speaker_update_reason.as_deref(),
            Some(RECLUSTER_EVIDENCE_WITHDRAWN),
            "and it says so, rather than looking like a row nobody ever named"
        );
        // The engine heard speech there and could not say whose — which is a
        // different fact from silence, and the one the frontier depends on.
        assert!(b.unresolved_local_speech_at(6_000, 10_000));
    }

    /// The other half of the contract: a span the centroids do recognise is
    /// left exactly alone, and so is the row it supports. The pass is a repair,
    /// not a sweep that re-decides a settled meeting.
    #[test]
    fn reclustering_leaves_a_span_its_own_centroid_recognises_alone() {
        let b = LiveTranscriptBuffer::new("m-recluster-noop".into());
        b.set_local_first(true);
        let voice = b
            .assign_turn_acoustically(&[1.0, 0.0, 0.0, 0.0])
            .expect("cluster");
        b.record_local_speaker_segment_with_embedding(
            0,
            4_000,
            voice.clone(),
            std::sync::Arc::from([1.0f32, 0.0, 0.0, 0.0].as_slice()),
        );
        let (row, _) = b.push_final_segment(0, 4_000, "their own words".into(), None, None, None);
        assert_eq!(row.speaker_id.as_deref(), Some(voice.as_str()));

        let outcome = b.reconcile_local_timeline_against_final_centroids();
        assert_eq!(outcome.spans_changed, 0);
        assert_eq!(outcome.rows_cleared, 0);
        assert!(outcome.changed_extent.is_none());
        assert_eq!(
            b.snapshot_segments()[0].speaker_id.as_deref(),
            Some(voice.as_str())
        );
    }

    /// A row a human named, or that recognition or a merge named, is not this
    /// pass's to withdraw: none of those writers reads the acoustic timeline,
    /// so demoting a span says nothing about their claim.
    #[test]
    fn reclustering_never_withdraws_a_name_it_did_not_derive() {
        let b = LiveTranscriptBuffer::new("m-recluster-respects-owners".into());
        b.set_local_first(true);
        let voice = b
            .assign_turn_acoustically(&[1.0, 0.0, 0.0, 0.0])
            .expect("cluster");
        b.record_local_speaker_segment_with_embedding(
            6_000,
            10_000,
            voice.clone(),
            std::sync::Arc::from([0.0f32, 1.0, 0.0, 0.0].as_slice()),
        );
        let (row, _) =
            b.push_final_segment(6_000, 10_000, "attributed by hand".into(), None, None, None);
        // A reader corrected it, which is the strongest claim there is.
        assert!(b.assign_segment_speaker(&row.id, "the-reader-said-so", "manual"));

        let outcome = b.reconcile_local_timeline_against_final_centroids();
        assert_eq!(outcome.spans_changed, 1, "the span is still demoted");
        assert_eq!(outcome.rows_cleared, 0, "but the row is not this pass's");
        assert_eq!(
            b.snapshot_segments()[0].speaker_id.as_deref(),
            Some("the-reader-said-so"),
            "a name a human chose survives an acoustic pass entirely"
        );
    }

    /// `union_ms` counts audio once however many spans cover it, and the paced
    /// lane is why it has to: two writers analyse the same region and each
    /// records its own span, so summing them reported a 1 200 ms row as covered
    /// for 1 772 ms. Every coverage rule here divides by the row's own length,
    /// so a numerator that can exceed it does not round oddly — it turns the
    /// rule off, on precisely the lane where both writers are running.
    #[test]
    fn coverage_counts_overlapping_spans_of_one_voice_once() {
        // The measured shape: two A spans over a 1 200 ms row, 600 ms and
        // 1 172 ms, overlapping between 8 000 and 8 572.
        let mut doubled = [(8_000, 8_600), (7_400, 8_572)];
        assert_eq!(union_ms(&mut doubled), 1_200, "the row, not 1 772");

        // Disjoint spans still add up, which is the case the union must not
        // break: one person split across two contexts owns both stretches.
        let mut disjoint = [(0, 400), (900, 1_500)];
        assert_eq!(union_ms(&mut disjoint), 1_000);

        // Touching counts as joined — two spans meeting exactly at a boundary
        // are one stretch of speech, not two with a zero-length gap.
        let mut touching = [(0, 400), (400, 900)];
        assert_eq!(union_ms(&mut touching), 900);

        // Fully engulfed contributes nothing of its own.
        let mut engulfed = [(0, 2_000), (500, 900)];
        assert_eq!(union_ms(&mut engulfed), 2_000);

        // Unsorted input, because the timeline is append-ordered by when a span
        // was WRITTEN, not by when the audio happened — the boundary planner
        // routinely appends a span that starts earlier than the one before it.
        let mut unsorted = [(900, 1_500), (0, 400), (300, 950)];
        assert_eq!(union_ms(&mut unsorted), 1_500);

        assert_eq!(union_ms(&mut []), 0);
    }

    /// The rule that bug defeated, end to end: a row whose only real evidence
    /// is a minority of it stays unnamed even when a second writer has recorded
    /// its own overlapping span of the same voice.
    #[test]
    fn a_second_writers_duplicate_span_does_not_buy_a_row_more_coverage() {
        let b = LiveTranscriptBuffer::new("m-duplicate-span-coverage".into());
        b.set_local_first(true);
        // Two spans of one cluster covering the same 1 400 ms of a 3 000 ms
        // row. Summed they are 2 700 ms and clear half; unioned they are
        // 1 400 ms and do not.
        b.record_local_speaker_segment(2_600, 4_000, "outgoing".into());
        b.record_local_speaker_segment(2_700, 4_000, "outgoing".into());
        let (row, _) =
            b.push_final_segment(2_600, 5_600, "the next person".into(), None, None, None);
        assert!(
            row.speaker_id.is_none(),
            "1 400 ms of a 3 000 ms row, recorded twice, is still 1 400 ms"
        );
    }

    /// Stop-time repair asks for dominance, not purity: once the drain has
    /// completed the timeline is whole, and a lone 100 ms tail from the
    /// outgoing speaker is not a reason to leave a row unknown for good.
    #[test]
    fn withdraws_a_name_no_local_span_supports_and_keeps_one_that_is_supported() {
        // LUM-0285. Measured on the host-led fixture: rows carried a neighbour's
        // name in regions where no span for that cluster existed at all. A name
        // nobody's voice supports reads exactly like one that was earned.
        let buffer = LiveTranscriptBuffer::new("withdraw-unsupported".into());
        buffer.set_local_first(true);
        buffer.record_local_speaker_segment(0, 4_000, "host".into());

        // The first row sits inside host's span, so the live path names it.
        let (supported, _) =
            buffer.push_final_segment(0, 3_000, "supported".into(), None, None, None);
        // The second is far outside it and gets host's name anyway — which is
        // the shape this pass exists to undo.
        let (unsupported, _) =
            buffer.push_final_segment(10_000, 11_000, "unsupported".into(), None, None, None);
        let _ = buffer.assign_segment_speaker(&supported.id, "host", "local_first_window");
        let _ = buffer.assign_segment_speaker(&unsupported.id, "host", "local_first_window");
        let before = buffer.snapshot_segments();
        assert!(
            before
                .iter()
                .all(|r| r.speaker_id.as_deref() == Some("host")),
            "both rows must start out named host for this test to mean anything"
        );

        assert_eq!(
            buffer.withdraw_unsupported_names(),
            1,
            "exactly one row is unsupported"
        );

        let rows = buffer.snapshot_segments();
        let by_id = |id: &str| {
            rows.iter()
                .find(|r| r.id == id)
                .expect("row present")
                .speaker_id
                .clone()
        };
        assert_eq!(
            by_id(&supported.id).as_deref(),
            Some("host"),
            "a row its owner's span covers keeps the name"
        );
        assert_eq!(
            by_id(&unsupported.id),
            None,
            "a row no span of its owner touches loses it"
        );
    }

    #[test]
    fn withdrawal_does_nothing_when_the_timeline_is_empty() {
        // Before the embedder has produced anything, every name is unsupported
        // by this test's own definition — and withdrawing them all would be a
        // catastrophe rather than a repair. So an empty timeline means no
        // opinion, not "nobody is supported".
        let buffer = LiveTranscriptBuffer::new("withdraw-empty-timeline".into());
        buffer.set_local_first(true);
        let (row, _) = buffer.push_final_segment(0, 3_000, "row".into(), None, None, None);
        let _ = buffer.assign_segment_speaker(&row.id, "host", "local_first_window");
        assert_eq!(buffer.withdraw_unsupported_names(), 0);
        assert_eq!(
            buffer.snapshot_segments()[0].speaker_id.as_deref(),
            Some("host")
        );
    }

    #[test]
    fn stop_time_repair_names_a_row_one_voice_dominates_despite_a_tail() {
        let timeline = vec![
            LocalSpeakerSegment {
                start_ms: 0,
                end_ms: 4_100,
                cluster_id: "outgoing".into(),
            },
            LocalSpeakerSegment {
                start_ms: 4_100,
                end_ms: 7_000,
                cluster_id: "incoming".into(),
            },
        ];
        assert_eq!(
            LiveTranscriptBuffer::dominant_local_speaker_at(timeline.iter(), 4_000, 7_000)
                .as_deref(),
            Some("incoming"),
            "2 900 ms against 100 ms is not a contested row"
        );
        // Unanimity refuses the same row, which is why the two rules exist.
        assert_eq!(
            LiveTranscriptBuffer::unambiguous_local_speaker_at(timeline.iter(), 4_000, 7_000),
            None
        );
    }

    /// And the bar it must not fall below: a row genuinely split between two
    /// voices stays unknown. Dominance is twice the runner-up, so anything
    /// near even fails it.
    #[test]
    fn stop_time_repair_leaves_a_genuinely_split_row_unknown() {
        let even = vec![
            LocalSpeakerSegment {
                start_ms: 0,
                end_ms: 5_500,
                cluster_id: "first".into(),
            },
            LocalSpeakerSegment {
                start_ms: 5_500,
                end_ms: 9_000,
                cluster_id: "second".into(),
            },
        ];
        assert_eq!(
            LiveTranscriptBuffer::dominant_local_speaker_at(even.iter(), 4_000, 7_000),
            None,
            "1 500 against 1 500 is a real boundary, not a tail"
        );
        // A row that merely leans is not a row one voice dominates either.
        let leaning = vec![
            LocalSpeakerSegment {
                start_ms: 0,
                end_ms: 5_650,
                cluster_id: "first".into(),
            },
            LocalSpeakerSegment {
                start_ms: 5_650,
                end_ms: 9_000,
                cluster_id: "second".into(),
            },
        ];
        assert_eq!(
            LiveTranscriptBuffer::dominant_local_speaker_at(leaning.iter(), 4_000, 7_000),
            None,
            "1 650 against 1 350 clears half the row but not twice the runner-up"
        );
        // The bar itself, pinned: two thirds against one third is exactly
        // twice, and is admitted. A row this lopsided has an owner.
        let lopsided = vec![
            LocalSpeakerSegment {
                start_ms: 0,
                end_ms: 6_000,
                cluster_id: "first".into(),
            },
            LocalSpeakerSegment {
                start_ms: 6_000,
                end_ms: 9_000,
                cluster_id: "second".into(),
            },
        ];
        assert_eq!(
            LiveTranscriptBuffer::dominant_local_speaker_at(lopsided.iter(), 4_000, 7_000)
                .as_deref(),
            Some("first")
        );
    }

    /// Coverage is still required after dominance: a row that is mostly silence
    /// is not named by the one short voice inside it, however alone that voice
    /// is. This is the rule `unambiguous_local_speaker_at` already had, kept.
    #[test]
    fn stop_time_repair_still_refuses_a_row_that_is_mostly_silence() {
        let sparse = vec![LocalSpeakerSegment {
            start_ms: 4_000,
            end_ms: 4_800,
            cluster_id: "lone".into(),
        }];
        assert_eq!(
            LiveTranscriptBuffer::dominant_local_speaker_at(sparse.iter(), 4_000, 7_000),
            None,
            "800 ms of a 3 000 ms row names nothing, uncontested or not"
        );
    }

    #[test]
    fn finalize_uses_acoustic_evidence_that_landed_after_the_vendor_final() {
        // Soniox/ElevenLabs can commit a short final before the rolling local
        // context that covers it has finished embedding. Stop-time drain makes
        // that acoustic timeline authoritative, but the old finalizer looked
        // only at neighbouring transcript rows and left the segment unknown.
        let b = LiveTranscriptBuffer::new("m-final-late-acoustic".into());
        b.set_local_first(true);
        let (late_final, _) =
            b.push_final_segment(10_000, 11_140, "late short final".into(), None, None, None);
        assert!(late_final.speaker_id.is_none());

        let speaker_id = b
            .assign_turn_acoustically(&[1.0, 0.0, 0.0, 0.0])
            .expect("local cluster");
        b.record_local_speaker_segment(9_500, 11_500, speaker_id.clone());

        assert_eq!(b.finalize_adjacent_unattributed_fragments(), 1);
        let finalized = b.snapshot_segments();
        assert_eq!(
            finalized[0].speaker_id.as_deref(),
            Some(speaker_id.as_str())
        );
        assert_eq!(
            finalized[0].speaker_update_reason.as_deref(),
            Some("finalize_local_timeline")
        );
    }

    #[test]
    fn finalize_keeps_conflicting_acoustic_boundary_evidence_unknown() {
        let b = LiveTranscriptBuffer::new("m-final-acoustic-boundary".into());
        b.set_local_first(true);
        let (boundary, _) =
            b.push_final_segment(1_000, 1_200, "brief overlap".into(), None, None, None);
        assert!(boundary.speaker_id.is_none());

        b.record_local_speaker_segment(0, 1_200, "speaker-a".into());
        b.record_local_speaker_segment(1_000, 2_000, "speaker-b".into());

        assert_eq!(b.finalize_adjacent_unattributed_fragments(), 0);
        assert!(b.snapshot_segments()[0].speaker_id.is_none());
    }

    /// LUM-0232: the local acoustic timeline is completely silent about a
    /// span, but the vendor labelled it with the SAME token, in the SAME
    /// epoch, as a span local acoustics already attributed with confidence.
    /// That is the vendor's own independent statement about this exact span
    /// -- not a guess from its neighbours -- and it fires on the live path,
    /// the moment the final commits.
    #[test]
    fn vendor_epoch_bridge_attributes_a_span_the_local_timeline_never_covered() {
        let buffer = LiveTranscriptBuffer::new("m-vendor-bridge-basic".into());
        buffer.set_local_first(true);
        let epoch = buffer.begin_vendor_epoch("speechmatics");

        buffer.record_local_speaker_segment(0, 2_000, "host".into());
        let donor = commit_with_turn(
            &buffer,
            &epoch,
            0,
            2_000,
            "the confidently attributed half",
            Some("S1"),
            LocalRangeEvidence::Unique("host".into()),
        );
        assert_eq!(donor.speaker_id.as_deref(), Some("host"));
        assert_eq!(
            donor.speaker_update_reason.as_deref(),
            Some(LOCAL_FIRST_WINDOW)
        );

        // A brief interjection the acoustic timeline never covers at all --
        // pure silence in the local record -- but the vendor carries the
        // SAME diarization token for it, in the SAME epoch.
        let recipient = commit_with_turn(
            &buffer,
            &epoch,
            5_000,
            5_400,
            "Yeah.",
            Some("S1"),
            LocalRangeEvidence::None,
        );

        assert_eq!(
            recipient.speaker_id.as_deref(),
            Some("host"),
            "the same vendor token in the same epoch bridges the acoustic gap"
        );
        assert_eq!(
            recipient.speaker_update_reason.as_deref(),
            Some(VENDOR_EPOCH_BRIDGE)
        );
    }

    /// The same bridge, on Soniox's label shape rather than Speechmatics'.
    ///
    /// Worth its own test because the two vendors' tokens are validated by
    /// different rules — `validated_provider_label_for_vendor` accepts bare
    /// digits for `soniox` and an `S`-prefix for `speechmatics`, and a label
    /// that fails validation arrives as `None`, which silently disables the
    /// bridge rather than failing loudly.
    ///
    /// A live Soniox meeting produced zero bridges while Speechmatics produced
    /// 23, and the two candidate explanations — no donor was available, versus
    /// the Soniox label never reaching the bridge — are indistinguishable from
    /// the capture, which carries no provider token. This settles it.
    #[test]
    fn vendor_epoch_bridge_works_on_soniox_numeric_labels_too() {
        let buffer = LiveTranscriptBuffer::new("m-vendor-bridge-soniox".into());
        buffer.set_local_first(true);
        let epoch = buffer.begin_vendor_epoch("soniox");

        buffer.record_local_speaker_segment(0, 2_000, "host".into());
        let donor = commit_with_turn(
            &buffer,
            &epoch,
            0,
            2_000,
            "the confidently attributed half",
            Some("1"),
            LocalRangeEvidence::Unique("host".into()),
        );
        assert_eq!(donor.speaker_id.as_deref(), Some("host"));

        let recipient = commit_with_turn(
            &buffer,
            &epoch,
            5_000,
            5_400,
            "Yeah.",
            Some("1"),
            LocalRangeEvidence::None,
        );

        assert_eq!(
            recipient.speaker_id.as_deref(),
            Some("host"),
            "a bare numeric Soniox token bridges the same way an S-prefixed one does"
        );
        assert_eq!(
            recipient.speaker_update_reason.as_deref(),
            Some(VENDOR_EPOCH_BRIDGE)
        );
    }

    /// A vendor label is only meaningful within the epoch that issued it —
    /// across a reconnect the vendor may renumber and reissue the same raw
    /// token for somebody else entirely. `ScopedProviderTurn` embeds the
    /// epoch sequence for exactly this reason.
    #[test]
    fn vendor_epoch_bridge_does_not_cross_an_epoch_boundary() {
        let buffer = LiveTranscriptBuffer::new("m-vendor-bridge-epoch".into());
        buffer.set_local_first(true);
        let epoch_one = buffer.begin_vendor_epoch("speechmatics");

        buffer.record_local_speaker_segment(0, 2_000, "host".into());
        let donor = commit_with_turn(
            &buffer,
            &epoch_one,
            0,
            2_000,
            "before the reconnect",
            Some("S1"),
            LocalRangeEvidence::Unique("host".into()),
        );
        assert_eq!(donor.speaker_id.as_deref(), Some("host"));

        // Reconnect: a new epoch begins and may reuse token "S1" for a
        // different speaker altogether.
        let epoch_two = buffer.begin_vendor_epoch("speechmatics");
        let recipient = commit_with_turn(
            &buffer,
            &epoch_two,
            10_000,
            10_400,
            "Yeah.",
            Some("S1"),
            LocalRangeEvidence::None,
        );

        assert!(
            recipient.speaker_id.is_none(),
            "the same raw token in a NEW epoch must not bridge across the reconnect"
        );
    }

    /// `SweepContradiction` means the acoustic timeline actively disagrees
    /// with this span (a long run sweeps clean across a too-short row), not
    /// that it is silent about it. The bridge exists to fill a genuine gap,
    /// never to overrule contradicting acoustic evidence, so it must refuse
    /// here even though the vendor label matches a confidently attributed
    /// donor.
    #[test]
    fn vendor_epoch_bridge_refuses_a_sweep_contradiction() {
        let buffer = LiveTranscriptBuffer::new("m-vendor-bridge-sweep".into());
        buffer.set_local_first(true);
        let epoch = buffer.begin_vendor_epoch("speechmatics");

        buffer.record_local_speaker_segment(0, 2_000, "host".into());
        let donor = commit_with_turn(
            &buffer,
            &epoch,
            0,
            2_000,
            "confidently attributed",
            Some("S1"),
            LocalRangeEvidence::Unique("host".into()),
        );
        assert_eq!(donor.speaker_id.as_deref(), Some("host"));

        let recipient = commit_with_turn(
            &buffer,
            &epoch,
            5_000,
            5_100,
            "Mm.",
            Some("S1"),
            LocalRangeEvidence::SweepContradiction,
        );

        assert!(
            recipient.speaker_id.is_none(),
            "a sweep contradiction is disagreement, not silence, and must not be bridged"
        );
    }

    /// No transitive chains: a row that itself got its owner from the bridge
    /// must never become a donor for a second one. Whitelisting the donor
    /// reasons rather than excluding [`VENDOR_EPOCH_BRIDGE`] alone is what
    /// makes this hold — `assign_segment_speaker` stages the earlier row's
    /// reason directly, the same way the rest of this suite pins a row's
    /// attribution without driving the full acoustic pipeline.
    #[test]
    fn a_bridged_span_cannot_become_a_donor_for_a_second_bridge() {
        let buffer = LiveTranscriptBuffer::new("m-vendor-bridge-no-chain".into());
        buffer.set_local_first(true);
        let epoch = buffer.begin_vendor_epoch("speechmatics");

        let bridged_donor = commit_with_turn(
            &buffer,
            &epoch,
            0,
            2_000,
            "already bridged once",
            Some("S1"),
            LocalRangeEvidence::None,
        );
        assert!(
            bridged_donor.speaker_id.is_none(),
            "precondition: no acoustic owner yet"
        );
        assert!(buffer.assign_segment_speaker(&bridged_donor.id, "host", VENDOR_EPOCH_BRIDGE));

        // A second span shares the SAME token, in the SAME epoch, with the
        // local timeline equally silent about it.
        let recipient = commit_with_turn(
            &buffer,
            &epoch,
            5_000,
            5_400,
            "Yeah.",
            Some("S1"),
            LocalRangeEvidence::None,
        );

        assert!(
            recipient.speaker_id.is_none(),
            "a row attributed by the bridge itself must never become a donor"
        );
    }

    /// LUM-0055 mirrors `assert_no_raw_provider_label`: the bridge only ever
    /// compares `ScopedProviderTurn`s (an epoch-scoped hash of the vendor's
    /// label) for equality, and it only ever writes `speaker_id` (an
    /// internal cluster id) and the constant [`VENDOR_EPOCH_BRIDGE`] reason.
    /// The raw label itself must never reach a serialized row.
    #[test]
    fn vendor_epoch_bridge_never_leaks_the_raw_provider_label() {
        let buffer = LiveTranscriptBuffer::new("m-vendor-bridge-no-leak".into());
        buffer.set_local_first(true);
        let epoch = buffer.begin_vendor_epoch("speechmatics");
        let raw_label = "lumen-supersecretdiarizationtoken7";

        buffer.record_local_speaker_segment(0, 2_000, "host".into());
        let _donor = commit_with_turn(
            &buffer,
            &epoch,
            0,
            2_000,
            "confidently attributed",
            Some(raw_label),
            LocalRangeEvidence::Unique("host".into()),
        );
        let recipient = commit_with_turn(
            &buffer,
            &epoch,
            5_000,
            5_400,
            "Yeah.",
            Some(raw_label),
            LocalRangeEvidence::None,
        );
        assert_eq!(
            recipient.speaker_id.as_deref(),
            Some("host"),
            "precondition: the bridge fired"
        );
        assert_eq!(
            recipient.speaker_update_reason.as_deref(),
            Some(VENDOR_EPOCH_BRIDGE)
        );

        let serialized =
            serde_json::to_string(&buffer.snapshot_segments()).expect("serialize transcript rows");
        assert!(
            !serialized.contains(raw_label),
            "raw provider label escaped the epoch-scoped evidence boundary via the vendor-epoch \
             bridge: {serialized}"
        );
    }

    /// ElevenLabs realtime sends no diarization label at all — every final
    /// arrives with `provider_token: None` (`transcription/elevenlabs.rs`).
    /// With no vendor label there is no relational evidence to bridge on, so
    /// a span the local timeline is silent about stays exactly as
    /// unattributed as it always has.
    #[test]
    fn vendor_epoch_bridge_does_nothing_without_a_vendor_label_like_elevenlabs_realtime() {
        let buffer = LiveTranscriptBuffer::new("m-vendor-bridge-no-label".into());
        buffer.set_local_first(true);
        let epoch = buffer.begin_vendor_epoch("elevenlabs");

        buffer.record_local_speaker_segment(0, 2_000, "host".into());
        let donor = commit_with_turn(
            &buffer,
            &epoch,
            0,
            2_000,
            "confidently attributed",
            None,
            LocalRangeEvidence::Unique("host".into()),
        );
        assert_eq!(donor.speaker_id.as_deref(), Some("host"));

        let recipient = commit_with_turn(
            &buffer,
            &epoch,
            5_000,
            5_400,
            "Yeah.",
            None,
            LocalRangeEvidence::None,
        );

        assert!(
            recipient.speaker_id.is_none(),
            "no vendor label means no bridge -- ElevenLabs realtime must be unaffected"
        );
    }

    /// LUM-0232 (2026-08-21 mislabel trace): the real defect traced on the
    /// fresh Speechmatics capture at 35.4-37.5s. Speaker A's first-ever
    /// interjection opens a turn on a brand-new provider token while the
    /// local timeline's lagging window still overlaps the outgoing
    /// speaker's cluster below the majority bar `local_range_evidence`
    /// requires (so reservation sees `None` and the turn opens via
    /// `ProviderBoundary`) but above the weaker bar the window claim itself
    /// uses -- exactly the shape that folded A's words under B's name. The
    /// window claim must be withheld, leaving the row unattributed rather
    /// than wrong, per the owner's recorded preference that an unattributed
    /// row beats a wrong name (LUM-0230 finding 3/8).
    #[test]
    /// The lagging window in this family runs to 36 000 ms so it covers 600 ms
    /// of the 800 ms row. That is above the LUM-0267 commit-time coverage floor
    /// (`local_first_window_candidate`) on purpose: these tests are about the
    /// provider-token guard, and a fixture the floor withholds first would
    /// assert the guard's outcome while proving nothing about the guard.
    /// Thinner coverage is exercised where it belongs, on the floor's own
    /// tests.
    fn local_first_window_claim_is_withheld_when_a_novel_provider_token_contradicts_the_candidate_cluster(
    ) {
        let buffer = LiveTranscriptBuffer::new("m-window-claim-withhold".into());
        buffer.set_local_first(true);
        let epoch = buffer.begin_vendor_epoch("speechmatics");

        // `cluster-d` has an established history under token "S1" in this epoch.
        buffer.record_local_speaker_segment(0, 2_000, "cluster-d".into());
        let established = commit_with_turn(
            &buffer,
            &epoch,
            0,
            2_000,
            "the outgoing speaker's own speech",
            Some("S1"),
            LocalRangeEvidence::Unique("cluster-d".into()),
        );
        assert_eq!(established.speaker_id.as_deref(), Some("cluster-d"));

        // The lagging rolling window still partially overlaps the new
        // speaker's span with `cluster-d`'s just-ended speech.
        buffer.record_local_speaker_segment(34_000, 36_000, "cluster-d".into());

        // A brand-new voice, first ever in this epoch, on a brand-new token
        // "S2" -- the vendor asserting "different mouth" right here.
        let interjection = commit_with_turn(
            &buffer,
            &epoch,
            35_400,
            36_200,
            "Simplification",
            Some("S2"),
            LocalRangeEvidence::None,
        );

        assert!(
            interjection.speaker_id.is_none(),
            "a provider-boundary turn on a novel token contradicting the \
             candidate's own dominant token must stay unattributed, not \
             printed under cluster-d's name: got {:?} / {:?}",
            interjection.speaker_id,
            interjection.speaker_update_reason
        );
    }

    /// Independent review B-3: a withheld row is not durably withheld if the
    /// 10-second heartbeat repair (`finalize_adjacent_unattributed_fragments`,
    /// which runs throughout the meeting, not only at stop) can hand it right
    /// back to the exact cluster the vendor contradicted. Reproduces the
    /// withheld case above, then lets the acoustic timeline accumulate enough
    /// raw coverage of `cluster-d` over the same span to clear
    /// `unambiguous_local_speaker_at`'s >= 50% bar -- which is precisely the
    /// local-timeline-replay writer's reclaim condition -- and asserts the
    /// repair still refuses it.
    #[test]
    fn finalize_does_not_reclaim_a_withheld_row_for_the_contradicted_cluster() {
        let buffer = LiveTranscriptBuffer::new("m-window-claim-repair-after-withhold".into());
        buffer.set_local_first(true);
        let epoch = buffer.begin_vendor_epoch("speechmatics");

        buffer.record_local_speaker_segment(0, 2_000, "cluster-d".into());
        let established = commit_with_turn(
            &buffer,
            &epoch,
            0,
            2_000,
            "the outgoing speaker's own speech",
            Some("S1"),
            LocalRangeEvidence::Unique("cluster-d".into()),
        );
        assert_eq!(established.speaker_id.as_deref(), Some("cluster-d"));

        buffer.record_local_speaker_segment(34_000, 36_000, "cluster-d".into());
        let interjection = commit_with_turn(
            &buffer,
            &epoch,
            35_400,
            36_200,
            "Simplification",
            Some("S2"),
            LocalRangeEvidence::None,
        );
        assert!(
            interjection.speaker_id.is_none(),
            "precondition: withheld exactly as in the case above"
        );

        // The rolling acoustic window keeps observing `cluster-d` here,
        // reaching full raw coverage of the withheld row's own span -- the
        // shape that would otherwise clear `unambiguous_local_speaker_at`'s
        // unanimity-and->=50%-coverage bar and hand the row straight back.
        buffer.record_local_speaker_segment(35_000, 36_400, "cluster-d".into());

        let resolved = buffer.finalize_adjacent_unattributed_fragments();

        let settled = buffer
            .snapshot_segments()
            .into_iter()
            .find(|row| row.id == interjection.id)
            .expect("interjection row still present");
        assert!(
            settled.speaker_id.is_none(),
            "the 10s repair must not hand a withheld row back to the cluster \
             the vendor contradicted at its provider-boundary turn: got {:?} \
             (resolved={resolved})",
            settled.speaker_id
        );
    }

    /// The contrastive "agreeing" case: a genuinely new local cluster, never
    /// committed before, has no tokened history at all to contradict. This is
    /// a first attribution, not a reuse, and mirrors what Speechmatics itself
    /// does correctly for speaker C's first words at 110.6s in the traced
    /// capture -- minting a brand-new cluster on a brand-new token. The new
    /// guard must not touch it.
    #[test]
    fn local_first_window_claim_proceeds_when_the_novel_token_has_no_conflicting_candidate_history()
    {
        let buffer = LiveTranscriptBuffer::new("m-window-claim-no-conflict".into());
        buffer.set_local_first(true);
        let epoch = buffer.begin_vendor_epoch("speechmatics");

        // A brand-new cluster with no prior committed finals at all -- nothing
        // for the incoming token to contradict.
        buffer.record_local_speaker_segment(9_600, 10_800, "cluster-c".into());

        let first_words = commit_with_turn(
            &buffer,
            &epoch,
            10_000,
            10_800,
            "my grandad's actually",
            Some("S3"),
            LocalRangeEvidence::None,
        );

        assert_eq!(
            first_words.speaker_id.as_deref(),
            Some("cluster-c"),
            "a genuinely new cluster with no conflicting token history is a \
             first attribution, not a reuse, and must proceed exactly as before"
        );
        assert_eq!(
            first_words.speaker_update_reason.as_deref(),
            Some(LOCAL_FIRST_WINDOW)
        );
    }

    /// A provider token that already appeared earlier in the same epoch --
    /// under a DIFFERENT turn -- is not novel, even if an intervening token
    /// closed and reopened the turn. The window claim must proceed exactly
    /// as it did before this rule existed.
    #[test]
    fn local_first_window_claim_is_unchanged_when_the_provider_token_is_not_novel() {
        let buffer = LiveTranscriptBuffer::new("m-window-claim-not-novel".into());
        buffer.set_local_first(true);
        let epoch = buffer.begin_vendor_epoch("speechmatics");

        // Token "S1" is used once already, early in the epoch, on a turn that
        // is then closed by an intervening different-token turn.
        buffer.record_local_speaker_segment(0, 2_000, "cluster-a".into());
        let first_use = commit_with_turn(
            &buffer,
            &epoch,
            0,
            2_000,
            "first use of S1",
            Some("S1"),
            LocalRangeEvidence::Unique("cluster-a".into()),
        );
        assert_eq!(first_use.speaker_id.as_deref(), Some("cluster-a"));

        buffer.record_local_speaker_segment(3_000, 5_000, "cluster-a".into());
        let closes_it = commit_with_turn(
            &buffer,
            &epoch,
            3_000,
            5_000,
            "an intervening different token",
            Some("S9"),
            LocalRangeEvidence::Unique("cluster-a".into()),
        );
        assert_eq!(closes_it.speaker_id.as_deref(), Some("cluster-a"));

        // `cluster-b` has its own established history under a different token.
        buffer.record_local_speaker_segment(10_000, 12_000, "cluster-b".into());
        let established = commit_with_turn(
            &buffer,
            &epoch,
            10_000,
            12_000,
            "cluster-b's own speech",
            Some("S2"),
            LocalRangeEvidence::Unique("cluster-b".into()),
        );
        assert_eq!(established.speaker_id.as_deref(), Some("cluster-b"));

        // The lagging window overlaps `cluster-b`'s just-ended speech again.
        buffer.record_local_speaker_segment(34_000, 36_000, "cluster-b".into());

        // Token "S1" reappears -- a provider boundary (a different token was
        // active), but NOT novel: it was already committed under `first_use`'s
        // turn earlier in this same epoch.
        let recurrence = commit_with_turn(
            &buffer,
            &epoch,
            35_400,
            36_200,
            "S1 recurs",
            Some("S1"),
            LocalRangeEvidence::None,
        );

        assert_eq!(
            recurrence.speaker_id.as_deref(),
            Some("cluster-b"),
            "a provider token that already appeared earlier in this epoch is \
             not novel, so the window claim proceeds unchanged even against a \
             different-token candidate"
        );
        assert_eq!(
            recurrence.speaker_update_reason.as_deref(),
            Some(LOCAL_FIRST_WINDOW)
        );
    }

    /// A vendor that sends no realtime diarization token at all (ElevenLabs)
    /// can never open a turn with `TurnAssignmentReason::ProviderBoundary`,
    /// since that reason requires a provider token. The new guard must be a
    /// no-op for it -- the window claim proceeds exactly as before.
    #[test]
    fn local_first_window_claim_is_unchanged_for_a_vendor_with_no_provider_token() {
        let buffer = LiveTranscriptBuffer::new("m-window-claim-no-token-vendor".into());
        buffer.set_local_first(true);
        let epoch = buffer.begin_vendor_epoch("elevenlabs");

        buffer.record_local_speaker_segment(0, 2_000, "cluster-d".into());
        let established = commit_with_turn(
            &buffer,
            &epoch,
            0,
            2_000,
            "cluster-d's own speech",
            None,
            LocalRangeEvidence::Unique("cluster-d".into()),
        );
        assert_eq!(established.speaker_id.as_deref(), Some("cluster-d"));

        // The lagging window overlaps `cluster-d`'s just-ended speech,
        // exactly as in the withheld case above -- but ElevenLabs realtime
        // sends no provider token at all.
        buffer.record_local_speaker_segment(34_000, 36_000, "cluster-d".into());

        let interjection = commit_with_turn(
            &buffer,
            &epoch,
            35_400,
            36_200,
            "a new voice, no vendor label",
            None,
            LocalRangeEvidence::None,
        );

        assert_eq!(
            interjection.speaker_id.as_deref(),
            Some("cluster-d"),
            "a no-token vendor can never open a ProviderBoundary turn, so the \
             window claim must proceed exactly as before"
        );
        assert_eq!(
            interjection.speaker_update_reason.as_deref(),
            Some(LOCAL_FIRST_WINDOW)
        );
    }

    /// The same withholding, exercised through the OTHER call site that
    /// stamps `local_first_window` -- the rolling-window sweep
    /// (`attribute_segments_to_local_speakers_in_range`), which is where four
    /// of the five finals in the traced capture actually flowed (LUM-0232,
    /// 2026-08-21 mislabel trace): committed with no owner at all, then given
    /// one later once the rolling acoustic window caught up.
    #[test]
    fn local_first_window_sweep_withholds_the_same_provider_token_contradiction() {
        let buffer = LiveTranscriptBuffer::new("m-window-claim-sweep-withhold".into());
        buffer.set_local_first(true);
        let epoch = buffer.begin_vendor_epoch("speechmatics");

        buffer.record_local_speaker_segment(0, 2_000, "cluster-d".into());
        let established = commit_with_turn(
            &buffer,
            &epoch,
            0,
            2_000,
            "cluster-d's own speech",
            Some("S1"),
            LocalRangeEvidence::Unique("cluster-d".into()),
        );
        assert_eq!(established.speaker_id.as_deref(), Some("cluster-d"));

        // Commits with no acoustic timeline coverage at all yet, so it stays
        // unattributed right after commit -- exactly the "of" / "symbols.
        // You" / "could think" / "of." shape in the traced capture, which
        // committed with `owner null` and were only given a speaker later,
        // by the sweep.
        let fragment = commit_with_turn(
            &buffer,
            &epoch,
            35_400,
            36_200,
            "a fragment with no owner yet",
            Some("S2"),
            LocalRangeEvidence::None,
        );
        assert!(
            fragment.speaker_id.is_none(),
            "precondition: commits with no owner"
        );

        // The rolling acoustic window now catches up -- partially overlapping
        // `cluster-d`'s just-ended speech, below `cluster-d`'s own
        // established token history.
        buffer.record_local_speaker_segment(34_000, 36_000, "cluster-d".into());

        let (_owners, reassigned) =
            buffer.attribute_segments_to_local_speakers_in_range(30_000, 40_000);

        assert_eq!(
            reassigned, 0,
            "the sweep must not fold a provider-boundary turn's novel, \
             contradicted token into cluster-d's row"
        );
        let settled = buffer
            .snapshot_segments()
            .into_iter()
            .find(|row| row.id == fragment.id)
            .expect("fragment row still present");
        assert!(
            settled.speaker_id.is_none(),
            "must stay unattributed, not silently claimed by the sweep: got {:?}",
            settled.speaker_id
        );
    }

    /// Independent review B-2: a new vendor epoch begins on every reconnect
    /// (`StreamExit::Reconnect`), so a returning speaker's token is ALWAYS
    /// novel in the new epoch by construction. Without scoping the dominance
    /// count to the row's own epoch, the candidate's OLD-epoch token would
    /// win the vote and withhold a correct claim on every single reconnect.
    #[test]
    fn local_first_window_claim_does_not_withhold_across_a_reconnect_using_an_old_epochs_token() {
        let buffer = LiveTranscriptBuffer::new("m-window-claim-second-epoch".into());
        buffer.set_local_first(true);
        let epoch_one = buffer.begin_vendor_epoch("speechmatics");

        // `cluster-d`'s established history is entirely in epoch_one, under
        // token "S1", well past the evidentiary floor.
        buffer.record_local_speaker_segment(0, 2_000, "cluster-d".into());
        let established = commit_with_turn(
            &buffer,
            &epoch_one,
            0,
            2_000,
            "cluster-d's own speech before the reconnect",
            Some("S1"),
            LocalRangeEvidence::Unique("cluster-d".into()),
        );
        assert_eq!(established.speaker_id.as_deref(), Some("cluster-d"));

        // Reconnect: a brand-new epoch begins. `ScopedProviderTurn` embeds
        // the epoch sequence, so the vendor's raw label "S1" scopes to a
        // DIFFERENT token here -- novel in epoch_two by construction, the
        // same as every reconnect looks.
        let epoch_two = buffer.begin_vendor_epoch("speechmatics");

        // The lagging window overlaps `cluster-d`'s own just-ended speech
        // again -- this time genuinely `cluster-d` returning after the
        // reconnect, not a different voice.
        buffer.record_local_speaker_segment(34_000, 36_000, "cluster-d".into());
        let returns = commit_with_turn(
            &buffer,
            &epoch_two,
            35_400,
            36_200,
            "cluster-d resumes after the reconnect",
            Some("S1"),
            LocalRangeEvidence::None,
        );

        assert_eq!(
            returns.speaker_id.as_deref(),
            Some("cluster-d"),
            "a returning speaker's post-reconnect token must never be judged \
             against the same cluster's OLD-epoch token -- every reconnect \
             looks novel, and withholding here would strand every reconnect"
        );
        assert_eq!(
            returns.speaker_update_reason.as_deref(),
            Some(LOCAL_FIRST_WINDOW)
        );
    }

    /// Independent review B-8: the tests above pin predicates 2 and 3, but
    /// only ever exercise predicate 1 (opened at a provider boundary) via the
    /// trivial route -- no token at all. The discriminating case is a turn
    /// that HAS a token but opened because local acoustics ALSO agreed at
    /// reservation time (`TurnAssignmentReason::ProviderAcousticAgreement`,
    /// token plus a local owner), not because the token was the only reason
    /// the turn exists. A regression that dropped the `ProviderBoundary`
    /// check while keeping the token check would pass every other test here
    /// and still wrongly withhold this one.
    #[test]
    fn local_first_window_claim_proceeds_when_the_turn_opened_via_acoustic_agreement_not_provider_boundary(
    ) {
        let buffer = LiveTranscriptBuffer::new("m-window-claim-acoustic-agreement-origin".into());
        buffer.set_local_first(true);
        let epoch = buffer.begin_vendor_epoch("speechmatics");

        // `cluster-d` has an established history under token "S1", well past
        // the evidentiary floor -- the same contradicting candidate as the
        // withheld case above.
        buffer.record_local_speaker_segment(0, 2_000, "cluster-d".into());
        let established = commit_with_turn(
            &buffer,
            &epoch,
            0,
            2_000,
            "cluster-d's own speech",
            Some("S1"),
            LocalRangeEvidence::Unique("cluster-d".into()),
        );
        assert_eq!(established.speaker_id.as_deref(), Some("cluster-d"));

        // The lagging window overlaps `cluster-d`'s just-ended speech again,
        // on a brand-new token "S2" -- but this time local acoustics ALSO
        // agree at reservation time, so the turn opens with
        // `TurnAssignmentReason::ProviderAcousticAgreement`, never
        // `ProviderBoundary`.
        buffer.record_local_speaker_segment(34_000, 36_000, "cluster-d".into());
        let interjection = commit_with_turn(
            &buffer,
            &epoch,
            35_400,
            36_200,
            "a new voice with acoustic agreement",
            Some("S2"),
            LocalRangeEvidence::Unique("cluster-d".into()),
        );

        assert_eq!(
            interjection.speaker_id.as_deref(),
            Some("cluster-d"),
            "a turn opened via ProviderAcousticAgreement, not ProviderBoundary, \
             must never be withheld through this gate -- the vendor's token \
             was not the only reason this turn exists, so predicate 1 alone \
             must block it even though predicates 2 and 3 both hold"
        );
        assert_eq!(
            interjection.speaker_update_reason.as_deref(),
            Some(LOCAL_FIRST_WINDOW)
        );
    }

    /// Independent review B-5: a candidate's dominant token must clear the
    /// same evidentiary floor `finalize_provider_correlation`'s own anchor
    /// already requires -- "a single token/acknowledgement is not an
    /// anchor" -- before it may veto a claim. A single 400 ms stray row is
    /// neither 3 finals nor 2 000 ms, so it must not contradict anything.
    #[test]
    fn local_first_window_claim_proceeds_when_the_only_conflicting_row_is_below_the_evidentiary_floor(
    ) {
        let buffer = LiveTranscriptBuffer::new("m-window-claim-below-floor".into());
        buffer.set_local_first(true);
        let epoch = buffer.begin_vendor_epoch("speechmatics");

        buffer.record_local_speaker_segment(0, 400, "cluster-d".into());
        let stray = commit_with_turn(
            &buffer,
            &epoch,
            0,
            400,
            "Mm.",
            Some("S1"),
            LocalRangeEvidence::Unique("cluster-d".into()),
        );
        assert_eq!(stray.speaker_id.as_deref(), Some("cluster-d"));

        buffer.record_local_speaker_segment(34_000, 36_000, "cluster-d".into());
        let interjection = commit_with_turn(
            &buffer,
            &epoch,
            35_400,
            36_200,
            "a new voice against one stray row",
            Some("S2"),
            LocalRangeEvidence::None,
        );

        assert_eq!(
            interjection.speaker_id.as_deref(),
            Some("cluster-d"),
            "a single tokened row below the evidentiary floor (< 3 finals and \
             < 2000ms) must never veto a claim"
        );
        assert_eq!(
            interjection.speaker_update_reason.as_deref(),
            Some(LOCAL_FIRST_WINDOW)
        );
    }

    /// Independent review B-4: a tie between two substantial, equally-sized
    /// tokens in a candidate's history must never be broken by `HashMap`
    /// iteration order. With no clear single winner, the claim proceeds.
    #[test]
    fn local_first_window_claim_proceeds_on_a_tie_between_two_substantial_tokens() {
        let buffer = LiveTranscriptBuffer::new("m-window-claim-tie".into());
        buffer.set_local_first(true);
        let epoch = buffer.begin_vendor_epoch("speechmatics");

        // `cluster-d` carries two distinct tokens in its history, each
        // clearing the evidentiary floor on its own (3 finals apiece) -- an
        // even split, with no clear majority either way.
        buffer.record_local_speaker_segment(0, 3_000, "cluster-d".into());
        for (start_ms, end_ms, text) in [
            (0, 1_000, "one"),
            (1_000, 2_000, "two"),
            (2_000, 3_000, "three"),
        ] {
            let row = commit_with_turn(
                &buffer,
                &epoch,
                start_ms,
                end_ms,
                text,
                Some("S1"),
                LocalRangeEvidence::Unique("cluster-d".into()),
            );
            assert_eq!(row.speaker_id.as_deref(), Some("cluster-d"));
        }
        buffer.record_local_speaker_segment(10_000, 13_000, "cluster-d".into());
        for (start_ms, end_ms, text) in [
            (10_000, 11_000, "four"),
            (11_000, 12_000, "five"),
            (12_000, 13_000, "six"),
        ] {
            let row = commit_with_turn(
                &buffer,
                &epoch,
                start_ms,
                end_ms,
                text,
                Some("S9"),
                LocalRangeEvidence::Unique("cluster-d".into()),
            );
            assert_eq!(row.speaker_id.as_deref(), Some("cluster-d"));
        }

        buffer.record_local_speaker_segment(34_000, 36_000, "cluster-d".into());
        let interjection = commit_with_turn(
            &buffer,
            &epoch,
            35_400,
            36_200,
            "a new voice against a tied history",
            Some("S2"),
            LocalRangeEvidence::None,
        );

        assert_eq!(
            interjection.speaker_id.as_deref(),
            Some("cluster-d"),
            "a tie between two substantial tokens must never be broken by an \
             arbitrary HashMap-order winner -- with no clear dominant token \
             the claim proceeds"
        );
        assert_eq!(
            interjection.speaker_update_reason.as_deref(),
            Some(LOCAL_FIRST_WINDOW)
        );
    }

    /// The end-of-meeting repair path must run the same bridge, not just the
    /// live path. Row A commits before its covering acoustic context has
    /// embedded (the ordinary "attribution lags the vendor final" shape), so
    /// only the finalize pass -- first `finalize_local_timeline`, then the
    /// vendor-epoch bridge -- can name either row.
    #[test]
    fn finalize_bridges_a_late_span_after_the_local_timeline_repair_names_its_donor() {
        let b = LiveTranscriptBuffer::new("m-vendor-bridge-finalize".into());
        b.set_local_first(true);
        let epoch = b.begin_vendor_epoch("speechmatics");

        let donor = commit_with_turn(
            &b,
            &epoch,
            0,
            2_000,
            "the late-acoustic half",
            Some("S1"),
            LocalRangeEvidence::None,
        );
        assert!(
            donor.speaker_id.is_none(),
            "precondition: no acoustic owner at commit time"
        );
        let recipient = commit_with_turn(
            &b,
            &epoch,
            5_000,
            5_400,
            "Yeah.",
            Some("S1"),
            LocalRangeEvidence::None,
        );
        assert!(recipient.speaker_id.is_none());

        // The acoustic window for row A's span finishes only after both
        // finals have already committed.
        b.record_local_speaker_segment(0, 2_000, "host".into());

        assert_eq!(
            b.finalize_adjacent_unattributed_fragments(),
            2,
            "one row from the strict acoustic replay, one from the vendor-epoch bridge"
        );
        let rows = b.snapshot_segments();
        assert_eq!(rows[0].speaker_id.as_deref(), Some("host"));
        assert_eq!(
            rows[0].speaker_update_reason.as_deref(),
            Some("finalize_local_timeline")
        );
        assert_eq!(
            rows[1].speaker_id.as_deref(),
            Some("host"),
            "the finalize pass must also run the vendor-epoch bridge, not only the strict replay"
        );
        assert_eq!(
            rows[1].speaker_update_reason.as_deref(),
            Some(VENDOR_EPOCH_BRIDGE)
        );
    }

    /// LUM-0206 review (2026-08-12), BLOCK 1 / the security review's probe:
    /// before unresolved spans had their own store,
    /// `unambiguous_local_speaker_at` had no sentinel filter and a row
    /// overlapped only by unresolved evidence read as an unambiguous single
    /// candidate — the sentinel itself — and got it written into
    /// `row.speaker_id`. The save path (`db/transcript_document.rs`) then had
    /// to null that out and log it as if it were a real dangling-speaker
    /// defect.
    #[test]
    fn finalize_never_resolves_a_row_covered_only_by_unresolved_evidence() {
        let b = LiveTranscriptBuffer::new("m-final-unresolved-only".into());
        b.set_local_first(true);
        let (row, _) = b.push_final_segment(
            10_000,
            11_140,
            "unresolved coverage only".into(),
            None,
            None,
            None,
        );
        assert!(row.speaker_id.is_none());

        // A real, unrelated cluster elsewhere keeps `local_timeline`
        // non-empty, so the loop below genuinely runs
        // `unambiguous_local_speaker_at` against this row rather than
        // short-circuiting on an empty timeline.
        let elsewhere = b
            .assign_turn_acoustically(&[1.0, 0.0, 0.0, 0.0])
            .expect("unrelated cluster");
        b.record_local_speaker_segment(0, 2_000, elsewhere);
        b.record_unresolved_local_speaker_segment(9_500, 11_500);

        assert_eq!(
            b.finalize_adjacent_unattributed_fragments(),
            0,
            "unresolved evidence alone must never resolve a row to an identity"
        );
        assert!(b.snapshot_segments()[0].speaker_id.is_none());
    }

    /// LUM-0193: a brief participant's interjection has exactly the shape this
    /// rule was built for — a short run between two turns by the same person —
    /// so without an acoustic veto their words are published under whoever they
    /// interrupted.
    ///
    /// The veto only fires for a row already held by a *provisional* cluster.
    /// An unattributed row with strict acoustic evidence is claimed earlier in
    /// the same function by `finalize_local_timeline`, so setting up the
    /// provisional state is the whole point of this fixture: the interjection's
    /// own cluster is deliberately close enough to the host's voice (cosine
    /// ~0.35) to be neither a match nor "clearly distinct", which is exactly the
    /// low-evidence state the projection marks provisional.
    #[test]
    fn finalize_does_not_inherit_a_provisional_run_the_acoustics_assign_elsewhere() {
        let b = LiveTranscriptBuffer::new("m-final-brief-interjection".into());
        b.set_local_first(true);

        // The host: plenty of speech, so their cluster is durable and their rows
        // are not themselves repairable.
        let host = b
            .assign_turn_acoustically(&[1.0, 0.0, 0.0, 0.0])
            .expect("host cluster");
        // Pushed in time order: the run walk reads the segment array in order,
        // so an out-of-order fixture would leave the interjection with no
        // following neighbour and nothing to inherit from.
        let (before, _) = b.push_final_segment(
            0,
            6_000,
            "the host talking at length".into(),
            None,
            None,
            None,
        );

        // The interjection, on its own low-evidence cluster.
        let guest = b
            .assign_turn_acoustically(&[0.35, 0.937, 0.0, 0.0])
            .expect("guest cluster");
        assert_ne!(guest, host, "0.35 is neither a match nor clearly distinct");
        let (remark, _) =
            b.push_final_segment(6_200, 7_000, "yeah agreed".into(), None, None, None);

        let (after, _) = b.push_final_segment(
            7_200,
            14_000,
            "the host continuing at length".into(),
            None,
            None,
            None,
        );
        assert!(b.assign_segment_speaker(&before.id, &host, "local_first_window"));
        assert!(b.assign_segment_speaker(&after.id, &host, "local_first_window"));
        assert!(b.assign_segment_speaker(&remark.id, &guest, "local_first_window"));
        b.record_local_speaker_segment(0, 6_000, host.clone());
        b.record_local_speaker_segment(6_200, 7_000, guest.clone());
        b.record_local_speaker_segment(7_200, 14_000, host.clone());

        b.finalize_adjacent_unattributed_fragments();

        let rows = b.snapshot_segments();
        let repaired = rows
            .iter()
            .find(|row| row.id == remark.id)
            .expect("remark row");
        assert_ne!(
            repaired.speaker_id.as_deref(),
            Some(host.as_str()),
            "a brief participant's words must never be published under another person's name"
        );
    }

    /// The same rule must keep working for its original purpose: one speaker's
    /// own filler between two of their own turns, with no acoustic evidence to
    /// the contrary, is still theirs.
    #[test]
    fn finalize_still_inherits_a_run_no_acoustic_evidence_contradicts() {
        let b = LiveTranscriptBuffer::new("m-final-own-filler".into());
        b.set_local_first(true);

        let (before, _) =
            b.push_final_segment(0, 4_000, "the host talking".into(), None, None, None);
        let (filler, _) = b.push_final_segment(4_200, 5_200, "mm hmm".into(), None, None, None);
        let (after, _) =
            b.push_final_segment(5_400, 9_000, "the host continuing".into(), None, None, None);

        assert!(b.assign_segment_speaker(&before.id, "host", "local_first_window"));
        assert!(b.assign_segment_speaker(&after.id, "host", "local_first_window"));

        assert_eq!(b.finalize_adjacent_unattributed_fragments(), 1);
        let rows = b.snapshot_segments();
        let repaired = rows
            .iter()
            .find(|row| row.id == filler.id)
            .expect("filler row");
        assert_eq!(repaired.speaker_id.as_deref(), Some("host"));
    }

    /// LUM-0206 review (2026-08-12) asserted the opposite of what this now
    /// checks, and the reversal is deliberate.
    ///
    /// Its point was that unresolved evidence — "somebody spoke here, we do not
    /// know who" — must not veto a correct textual inheritance the way a real
    /// second voice would. That reasoning is still sound about *vetoes*, and
    /// `acoustically_contradicted` still treats unresolved spans as no
    /// contradiction.
    ///
    /// What changed is that inheriting above a word sliver now needs evidence
    /// FOR the candidate rather than merely nothing against them. Unresolved
    /// coverage is not that evidence, so this fixture — a 1 s filler with only
    /// an unresolved span over it — is now left unnamed.
    ///
    /// The owner took that trade on 2026-08-29 with both numbers in front of
    /// them: rows carrying somebody else's name 23.3% -> 16.7%, rows left
    /// unnamed 10.0% -> 13.3%, measured on the meeting-shaped live replay. The
    /// cost is exactly this test's case — the reader's own filler goes unnamed
    /// — and the benefit is that somebody else's interjection, which has the
    /// identical shape and no acoustic evidence either, stops being published
    /// under the wrong name.
    #[test]
    fn finalize_leaves_an_unsupported_run_unnamed_even_when_nothing_contradicts() {
        let b = LiveTranscriptBuffer::new("m-final-own-filler-unresolved".into());
        b.set_local_first(true);

        let (before, _) =
            b.push_final_segment(0, 4_000, "the host talking".into(), None, None, None);
        let (filler, _) = b.push_final_segment(4_200, 5_200, "mm hmm".into(), None, None, None);
        let (after, _) =
            b.push_final_segment(5_400, 9_000, "the host continuing".into(), None, None, None);

        assert!(b.assign_segment_speaker(&before.id, "host", "local_first_window"));
        assert!(b.assign_segment_speaker(&after.id, "host", "local_first_window"));
        // Evidence that somebody spoke during the filler, without naming who.
        // It is still not a contradiction — and it is not support either.
        b.record_unresolved_local_speaker_segment(4_200, 5_200);

        assert_eq!(
            b.finalize_adjacent_unattributed_fragments(),
            0,
            "a one-second run with no acoustic evidence naming anyone must not \
             inherit: the reader's own filler and somebody else's interjection \
             have the same shape here, and only one of them is safe to guess"
        );
        let rows = b.snapshot_segments();
        let repaired = rows
            .iter()
            .find(|row| row.id == filler.id)
            .expect("filler row");
        assert_eq!(repaired.speaker_id.as_deref(), None);
    }

    /// The two carve-outs, which are what keeps the rule from being a blanket
    /// refusal.
    ///
    /// A supported run is normally claimed before adjacency is reached at all —
    /// the timeline pass earlier in `finalize_adjacent_unattributed_fragments`
    /// uses the same `unambiguous_local_speaker_at` predicate — so in practice
    /// this rule reads as "above a sliver, with acoustics running, an
    /// unsupported run stays unnamed". These are the cases where it must not.
    #[test]
    fn finalize_still_inherits_a_sliver_and_a_session_without_acoustics() {
        // 1. A word sliver, too short to earn its own embedding, inherits even
        //    with the acoustic engine running and no opinion about it.
        let sliver = LiveTranscriptBuffer::new("m-final-sliver".into());
        sliver.set_local_first(true);
        // Analysed all the way past the sliver — otherwise `run_examined`
        // refuses it for a different reason and this proves nothing — but with
        // only unresolved evidence over the sliver itself, so there is nothing
        // naming anybody there.
        sliver.record_local_speaker_segment(0, 4_000, "host".into());
        sliver.record_unresolved_local_speaker_segment(4_000, 9_000);
        let (before, _) =
            sliver.push_final_segment(0, 4_000, "the host talking".into(), None, None, None);
        let (tiny, _) = sliver.push_final_segment(4_100, 4_200, "uh".into(), None, None, None);
        let (after, _) =
            sliver.push_final_segment(4_300, 9_000, "still the host".into(), None, None, None);
        let _ = sliver.assign_segment_speaker(&before.id, "host", "local_first_window");
        let _ = sliver.assign_segment_speaker(&after.id, "host", "local_first_window");
        sliver.finalize_adjacent_unattributed_fragments();
        assert_eq!(
            sliver
                .snapshot_segments()
                .into_iter()
                .find(|row| row.id == tiny.id)
                .and_then(|row| row.speaker_id),
            Some("host".to_string()),
            "a 100 ms sliver keeps the measured 95.7% inheritance"
        );

        // 2. A session whose acoustic engine produced nothing at all still
        //    inherits, or the rule would simply not exist there.
        let silent = LiveTranscriptBuffer::new("m-final-no-acoustics".into());
        silent.set_local_first(true);
        let (before, _) =
            silent.push_final_segment(0, 4_000, "the host talking".into(), None, None, None);
        let (filler, _) =
            silent.push_final_segment(4_200, 5_200, "mm hmm".into(), None, None, None);
        let (after, _) =
            silent.push_final_segment(5_400, 9_000, "the host continuing".into(), None, None, None);
        assert!(silent.assign_segment_speaker(&before.id, "host", "local_first_window"));
        assert!(silent.assign_segment_speaker(&after.id, "host", "local_first_window"));
        assert_eq!(silent.finalize_adjacent_unattributed_fragments(), 1);
        assert_eq!(
            silent
                .snapshot_segments()
                .into_iter()
                .find(|row| row.id == filler.id)
                .and_then(|row| row.speaker_id),
            Some("host".to_string()),
            "with no acoustic opinion anywhere, waiting for support waits forever"
        );
    }

    /// LUM-0245. A word sliver — under 150 ms, too short to be anyone's turn —
    /// sandwiched between the SAME resolved speaker belongs to that speaker even
    /// when the neighbours are further away than the ordinary 750 ms allowance.
    /// Measured over six field recordings, that inheritance is right 95.7% of
    /// the time at this distance, against 98.7% inside 750 ms.
    #[test]
    fn a_word_sliver_inherits_across_a_wider_gap_than_an_utterance_may() {
        let b = LiveTranscriptBuffer::new("m-sliver".into());
        b.set_local_first(true);

        let (before, _) =
            b.push_final_segment(0, 4_000, "the host talking".into(), None, None, None);
        // 90 ms, and 1.5 s from each neighbour: outside the ordinary allowance.
        let (sliver, _) = b.push_final_segment(5_500, 5_590, "ing".into(), None, None, None);
        let (after, _) = b.push_final_segment(
            7_090,
            11_000,
            "the host continuing".into(),
            None,
            None,
            None,
        );

        assert!(b.assign_segment_speaker(&before.id, "host", "local_first_window"));
        assert!(b.assign_segment_speaker(&after.id, "host", "local_first_window"));

        assert_eq!(b.finalize_adjacent_unattributed_fragments(), 1);
        let rows = b.snapshot_segments();
        let repaired = rows.iter().find(|row| row.id == sliver.id).expect("sliver");
        assert_eq!(repaired.speaker_id.as_deref(), Some("host"));
    }

    /// A run the acoustic timeline has not reached yet waits for it (LUM-0265).
    ///
    /// The two refusal guards above are both false when the timeline has
    /// nothing to say, so an interjection whose embedding is still in flight
    /// used to be handed straight to the surrounding speaker. That is the
    /// owner's "some small chunks are identified under wrong speaker": the
    /// guards were quiet because nobody had listened, and quiet was read as
    /// consent.
    ///
    /// The run must stay unattributed until the timeline has actually passed
    /// it, and must then resolve on the next pass. A heartbeat runs this, so
    /// waiting costs a pass rather than an answer.
    #[test]
    fn a_run_the_timeline_has_not_reached_waits_for_it() {
        let b = LiveTranscriptBuffer::new("m-unexamined".into());
        b.set_local_first(true);

        let (before, _) =
            b.push_final_segment(0, 4_000, "the host talking".into(), None, None, None);
        let (sliver, _) = b.push_final_segment(5_500, 5_590, "ing".into(), None, None, None);
        let (after, _) = b.push_final_segment(
            7_090,
            11_000,
            "the host continuing".into(),
            None,
            None,
            None,
        );
        assert!(b.assign_segment_speaker(&before.id, "host", "local_first_window"));
        assert!(b.assign_segment_speaker(&after.id, "host", "local_first_window"));

        // The engine is alive and has analysed the host's opening, but has not
        // yet reached the sliver. Nothing here contradicts the inheritance;
        // nothing here supports it either.
        b.record_local_speaker_segment(0, 4_000, "host".into());
        // State the precondition rather than trusting it: the frontier stops
        // at 4 000 ms and the sliver ends at 5 590 ms, so the run really is
        // ahead of the analysis. Without this the test could pass because the
        // inheritance was refused for some entirely different reason.
        assert_eq!(
            b.local_timeline_snapshot_for_test()
                .iter()
                .map(|(_, end_ms, _)| *end_ms)
                .max(),
            Some(4_000),
            "precondition: the timeline has not reached the sliver"
        );
        assert_eq!(
            b.finalize_adjacent_unattributed_fragments(),
            0,
            "an unexamined run must not be named on the silence of an engine \
             that has not got to it yet"
        );
        let rows = b.snapshot_segments();
        let waiting = rows.iter().find(|row| row.id == sliver.id).expect("sliver");
        assert_eq!(
            waiting.speaker_id, None,
            "it stays visibly unattributed, which a reader can see and fix"
        );

        // The window covering the sliver lands. Now the silence is a measured
        // fact — too brief to embed, nobody else heard — and the inheritance is
        // the best evidence there is.
        b.record_local_speaker_segment(7_090, 11_000, "host".into());
        assert_eq!(b.finalize_adjacent_unattributed_fragments(), 1);
        let rows = b.snapshot_segments();
        let repaired = rows.iter().find(|row| row.id == sliver.id).expect("sliver");
        assert_eq!(repaired.speaker_id.as_deref(), Some("host"));
    }

    /// Analysed-and-unnameable is not the same as not-yet-analysed (LUM-0265).
    ///
    /// This is the defect an adversarial review of the first version of the
    /// deferral found, and the live legs then corroborated: rows that used to
    /// inherit were staying "Unknown speaker" instead.
    ///
    /// The frontier asks how far the engine has LOOKED. Reading it off
    /// `local_timeline` alone answers a different question — how far the engine
    /// could NAME — because audio it analysed and could not attribute is
    /// deliberately kept in `unresolved_local_spans` instead. A meeting whose
    /// last stretch is all sub-1.2 s turns produces exactly that: unresolved
    /// spans and no named ones. The frontier froze, the deferral never lifted,
    /// and since the stop-time flush is the LAST automatic pass, those rows
    /// were written to disk with no speaker at all — permanently, where before
    /// the change they inherited the speaker standing on both sides of them.
    #[test]
    fn a_run_covered_only_by_unresolved_evidence_still_inherits() {
        let b = LiveTranscriptBuffer::new("m-unresolved-frontier".into());
        b.set_local_first(true);

        let (before, _) =
            b.push_final_segment(0, 4_000, "the host talking".into(), None, None, None);
        let (sliver, _) = b.push_final_segment(5_500, 5_590, "ing".into(), None, None, None);
        let (after, _) = b.push_final_segment(
            7_090,
            11_000,
            "the host continuing".into(),
            None,
            None,
            None,
        );
        assert!(b.assign_segment_speaker(&before.id, "host", "local_first_window"));
        assert!(b.assign_segment_speaker(&after.id, "host", "local_first_window"));

        // The engine listened right across the sliver and past it, and could
        // not name any of it — every turn there was too brief to embed. Nothing
        // lands in `local_timeline`; the evidence lands in the unresolved store.
        b.record_local_speaker_segment(0, 4_000, "host".into());
        b.record_unresolved_local_speaker_segment(5_400, 11_000);

        assert_eq!(
            b.finalize_adjacent_unattributed_fragments(),
            1,
            "the engine HAS looked here and reported nobody nameable; that is a \
             verdict, not a pending answer, and the inheritance must proceed"
        );
        let rows = b.snapshot_segments();
        let repaired = rows.iter().find(|row| row.id == sliver.id).expect("sliver");
        assert_eq!(repaired.speaker_id.as_deref(), Some("host"));
    }

    /// The other half of the same rule, and the reason it is keyed on duration.
    /// An interjection-length run at the same distance is only 81% likely to be
    /// the surrounding speaker — that is somebody else's "Yeah", and inheriting
    /// it is the LUM-0193 failure where a quiet participant was dissolved into
    /// whoever they interrupted. It must stay unattributed.
    #[test]
    fn an_interjection_length_run_still_refuses_the_wider_gap() {
        let b = LiveTranscriptBuffer::new("m-interjection".into());
        b.set_local_first(true);

        let (before, _) =
            b.push_final_segment(0, 4_000, "the host talking".into(), None, None, None);
        // 400 ms — long enough to be a different person's turn.
        let (interjection, _) =
            b.push_final_segment(5_500, 5_900, "absolutely".into(), None, None, None);
        let (after, _) = b.push_final_segment(
            7_400,
            11_000,
            "the host continuing".into(),
            None,
            None,
            None,
        );

        assert!(b.assign_segment_speaker(&before.id, "host", "local_first_window"));
        assert!(b.assign_segment_speaker(&after.id, "host", "local_first_window"));

        assert_eq!(b.finalize_adjacent_unattributed_fragments(), 0);
        let rows = b.snapshot_segments();
        let untouched = rows
            .iter()
            .find(|row| row.id == interjection.id)
            .expect("interjection");
        assert_eq!(untouched.speaker_id, None);
    }

    /// A sliver between two DIFFERENT speakers has no adjacency answer at all,
    /// whatever the gap. Widening the allowance must not turn a real handoff
    /// into a coin flip.
    #[test]
    fn a_sliver_at_a_real_handoff_is_left_unattributed() {
        let b = LiveTranscriptBuffer::new("m-sliver-handoff".into());
        b.set_local_first(true);

        let (before, _) =
            b.push_final_segment(0, 4_000, "the host talking".into(), None, None, None);
        let (sliver, _) = b.push_final_segment(5_500, 5_590, "ing".into(), None, None, None);
        let (after, _) =
            b.push_final_segment(7_090, 11_000, "the guest replying".into(), None, None, None);

        assert!(b.assign_segment_speaker(&before.id, "host", "local_first_window"));
        assert!(b.assign_segment_speaker(&after.id, "guest", "local_first_window"));

        assert_eq!(b.finalize_adjacent_unattributed_fragments(), 0);
        let rows = b.snapshot_segments();
        assert_eq!(
            rows.iter()
                .find(|row| row.id == sliver.id)
                .unwrap()
                .speaker_id,
            None
        );
    }

    #[test]
    fn finalize_splits_a_mixed_provisional_cluster_by_unique_provider_anchors() {
        let b = LiveTranscriptBuffer::new("m-final-provider-correlation".into());
        b.set_local_first(true);
        let speaker_a = add_durable_provider_anchor(&b, &[1.0, 0.0, 0.0, 0.0], "provider-1", 0);
        let speaker_b =
            add_durable_provider_anchor(&b, &[0.0, 1.0, 0.0, 0.0], "provider-2", 10_000);

        let mixed_cluster = b
            .assign_turn_acoustically(&[0.0, 0.0, 1.0, 0.0])
            .expect("weak mixed-boundary cluster");
        let (fragment_a, _) = b.push_final_segment(
            20_000,
            20_500,
            "short provider one fragment".into(),
            None,
            None,
            Some("provider-1"),
        );
        let (fragment_b, _) = b.push_final_segment(
            21_000,
            21_500,
            "short provider two fragment".into(),
            None,
            None,
            Some("provider-2"),
        );
        assert!(b.assign_segment_speaker(&fragment_a.id, &mixed_cluster, "local_first_window"));
        assert!(b.assign_segment_speaker(&fragment_b.id, &mixed_cluster, "local_first_window"));
        assert_eq!(
            b.snapshot_speakers_for_ui()
                .into_iter()
                .find(|speaker| speaker.id == mixed_cluster)
                .expect("provisional projection")
                .match_source,
            "provisional"
        );

        assert_eq!(b.finalize_provider_correlated_fragments(), 2);
        let rows = b.snapshot_segments();
        assert_eq!(
            rows.iter()
                .find(|row| row.id == fragment_a.id)
                .and_then(|row| row.speaker_id.as_deref()),
            Some(speaker_a.as_str())
        );
        assert_eq!(
            rows.iter()
                .find(|row| row.id == fragment_b.id)
                .and_then(|row| row.speaker_id.as_deref()),
            Some(speaker_b.as_str())
        );
    }

    #[test]
    fn finalize_provider_correlation_refuses_conflicting_durable_anchors() {
        let b = LiveTranscriptBuffer::new("m-final-provider-conflict".into());
        b.set_local_first(true);
        let _ = add_durable_provider_anchor(&b, &[1.0, 0.0, 0.0, 0.0], "shared-provider", 0);
        let _ = add_durable_provider_anchor(&b, &[0.0, 1.0, 0.0, 0.0], "shared-provider", 10_000);
        let provisional = b
            .assign_turn_acoustically(&[0.0, 0.0, 1.0, 0.0])
            .expect("provisional cluster");
        let (fragment, _) = b.push_final_segment(
            20_000,
            20_500,
            "ambiguous provider fragment".into(),
            None,
            None,
            Some("shared-provider"),
        );
        assert!(b.assign_segment_speaker(&fragment.id, &provisional, "local_first_window"));

        assert_eq!(b.finalize_provider_correlated_fragments(), 0);
        assert_eq!(
            b.snapshot_segments()
                .into_iter()
                .find(|row| row.id == fragment.id)
                .and_then(|row| row.speaker_id),
            Some(provisional)
        );
    }

    #[test]
    fn finalize_provider_correlation_ignores_one_tiny_durable_boundary_outlier() {
        let b = LiveTranscriptBuffer::new("m-final-provider-boundary-outlier".into());
        b.set_local_first(true);
        let durable = add_durable_provider_anchor(&b, &[1.0, 0.0, 0.0, 0.0], "shared-provider", 0);
        let outlier_speaker =
            add_durable_provider_anchor(&b, &[0.0, 1.0, 0.0, 0.0], "other-provider", 10_000);
        let (outlier, _) = b.push_final_segment(
            18_000,
            18_060,
            "no".into(),
            None,
            None,
            Some("shared-provider"),
        );
        assert!(b.assign_segment_speaker(&outlier.id, &outlier_speaker, "local_first_window"));
        let provisional = b
            .assign_turn_acoustically(&[0.0, 0.0, 1.0, 0.0])
            .expect("provisional cluster");
        let (fragment, _) = b.push_final_segment(
            20_000,
            20_500,
            "brief correlated fragment".into(),
            None,
            None,
            Some("shared-provider"),
        );
        assert!(b.assign_segment_speaker(&fragment.id, &provisional, "local_first_window"));

        assert_eq!(b.finalize_provider_correlated_fragments(), 1);
        assert_eq!(
            b.snapshot_segments()
                .into_iter()
                .find(|row| row.id == fragment.id)
                .and_then(|row| row.speaker_id),
            Some(durable)
        );
        assert_eq!(
            b.snapshot_segments()
                .into_iter()
                .find(|row| row.id == outlier.id)
                .and_then(|row| row.speaker_id),
            Some(outlier_speaker),
            "terminal correlation must never rewrite an already-durable row"
        );
    }

    #[test]
    fn live_provider_correlation_repairs_only_the_acoustic_range_without_changing_keys() {
        let b = LiveTranscriptBuffer::new("m-live-provider-range".into());
        b.set_local_first(true);
        let durable = add_durable_provider_anchor(&b, &[1.0, 0.0, 0.0, 0.0], "provider-1", 0);
        let provisional = b
            .assign_turn_acoustically(&[0.0, 1.0, 0.0, 0.0])
            .expect("provisional cluster");
        let (inside, _) = b.push_final_segment(
            9_000,
            9_500,
            "inside the completed acoustic range".into(),
            None,
            None,
            Some("provider-1"),
        );
        let (outside, _) = b.push_final_segment(
            13_000,
            13_500,
            "outside the completed acoustic range".into(),
            None,
            None,
            Some("provider-1"),
        );
        assert!(b.assign_segment_speaker(&inside.id, &provisional, "local_first_window"));
        assert!(b.assign_segment_speaker(&outside.id, &provisional, "local_first_window"));
        let inside_key = inside.turn_key.clone().expect("inside turn key");
        let outside_key = outside.turn_key.clone().expect("outside turn key");

        assert_eq!(b.reconcile_provider_fragments_in_range(8_500, 10_000), 1);
        let rows = b.snapshot_segments();
        let repaired_inside = rows
            .iter()
            .find(|row| row.id == inside.id)
            .expect("inside row");
        let untouched_outside = rows
            .iter()
            .find(|row| row.id == outside.id)
            .expect("outside row");
        assert_eq!(
            repaired_inside.speaker_id.as_deref(),
            Some(durable.as_str())
        );
        assert_eq!(
            repaired_inside.turn_key.as_deref(),
            Some(inside_key.as_str())
        );
        assert_eq!(
            untouched_outside.speaker_id.as_deref(),
            Some(provisional.as_str())
        );
        assert_eq!(
            untouched_outside.turn_key.as_deref(),
            Some(outside_key.as_str())
        );
        assert_eq!(
            b.reconcile_provider_fragments_in_range(8_500, 10_000),
            0,
            "a repeated pass emits no owner-heal signal when nothing changes"
        );
    }

    #[test]
    fn finalize_provider_correlation_requires_a_substantial_anchor() {
        let b = LiveTranscriptBuffer::new("m-final-provider-weak-anchor".into());
        b.set_local_first(true);
        let durable = add_durable_provider_anchor(&b, &[1.0, 0.0, 0.0, 0.0], "strong-provider", 0);
        let (weak_anchor, _) = b.push_final_segment(
            8_000,
            8_600,
            "one weak label sample".into(),
            None,
            None,
            Some("weak-provider"),
        );
        assert!(b.assign_segment_speaker(&weak_anchor.id, &durable, "local_first_window"));
        let provisional = b
            .assign_turn_acoustically(&[0.0, 1.0, 0.0, 0.0])
            .expect("provisional cluster");
        let (fragment, _) = b.push_final_segment(
            10_000,
            10_500,
            "same weak label".into(),
            None,
            None,
            Some("weak-provider"),
        );
        assert!(b.assign_segment_speaker(&fragment.id, &provisional, "local_first_window"));

        assert_eq!(b.finalize_provider_correlated_fragments(), 0);
        assert_eq!(
            b.snapshot_segments()
                .into_iter()
                .find(|row| row.id == fragment.id)
                .and_then(|row| row.speaker_id),
            Some(provisional)
        );
    }

    #[test]
    fn finalize_provider_correlation_honors_authority_grade_acoustic_contradiction() {
        let b = LiveTranscriptBuffer::new("m-final-provider-acoustic-veto".into());
        b.set_local_first(true);
        let _ = add_durable_provider_anchor(&b, &[1.0, 0.0, 0.0, 0.0], "provider-anchor", 0);
        let provisional = b
            .assign_turn_acoustically(&[0.0, 1.0, 0.0, 0.0])
            .expect("provisional cluster");
        assert_eq!(
            b.assign_turn_acoustically(&[0.0, 1.0, 0.0, 0.0]),
            Some(provisional.clone())
        );
        let (fragment, _) = b.push_final_segment(
            10_000,
            10_500,
            "acoustically contradictory fragment".into(),
            None,
            None,
            Some("provider-anchor"),
        );
        assert!(b.assign_segment_speaker(&fragment.id, &provisional, "local_first_window"));

        assert_eq!(b.finalize_provider_correlated_fragments(), 0);
        assert_eq!(
            b.snapshot_segments()
                .into_iter()
                .find(|row| row.id == fragment.id)
                .and_then(|row| row.speaker_id),
            Some(provisional)
        );
    }

    #[test]
    fn finalize_collapses_a_brief_provisional_fragment_between_the_same_speaker() {
        let b = LiveTranscriptBuffer::new("m-final-provisional-fragment".into());
        let (left, _) = b.push_final_segment(0, 1_000, "left".into(), None, None, Some("S1"));
        let (fragment, _) = b.push_final_segment(1_000, 1_120, "uh".into(), None, None, None);
        let local_fragment = b
            .assign_turn_acoustically(&[1.0, 0.0, 0.0, 0.0])
            .expect("brief local hypothesis");
        assert!(b.assign_segment_speaker(&fragment.id, &local_fragment, "local_first_window"));
        let (right, _) = b.push_final_segment(1_120, 2_000, "right".into(), None, None, Some("S1"));
        assert_eq!(left.speaker_id, right.speaker_id);
        assert_eq!(
            b.snapshot_speakers_for_ui()
                .into_iter()
                .find(|speaker| speaker.id == local_fragment)
                .expect("provisional row")
                .match_source,
            "provisional"
        );

        assert_eq!(b.finalize_adjacent_unattributed_fragments(), 1);
        let finalized = b.snapshot_segments();
        assert_eq!(finalized[1].speaker_id, finalized[0].speaker_id);
        assert_eq!(
            finalized[1].speaker_update_reason.as_deref(),
            Some("finalize_adjacent")
        );
    }

    #[test]
    fn finalize_preserves_ambiguous_fragment_between_different_speakers() {
        let b = LiveTranscriptBuffer::new("m-final-boundary".into());
        let (left, _) = b.push_final_segment(0, 1_000, "left".into(), None, None, None);
        let _ = b.push_final_segment(1_000, 1_200, "ambiguous".into(), None, None, None);
        let (right, _) = b.push_final_segment(1_200, 2_000, "right".into(), None, None, None);
        b.assign_segment_speaker(&left.id, "speaker-a", "local_first_window");
        b.assign_segment_speaker(&right.id, "speaker-b", "local_first_window");

        assert_eq!(b.finalize_adjacent_unattributed_fragments(), 0);
        assert!(b.snapshot_segments()[1].speaker_id.is_none());
    }

    #[test]
    fn finalize_does_not_chain_previous_speaker_across_a_long_unassigned_turn() {
        let b = LiveTranscriptBuffer::new("m-final-no-chain".into());
        let (left, _) = b.push_final_segment(0, 1_000, "left".into(), None, None, None);
        b.assign_segment_speaker(&left.id, "speaker-a", "local_first_window");
        for (start, end) in [(1_000, 1_600), (1_600, 2_200), (2_200, 2_800)] {
            let _ = b.push_final_segment(start, end, "new turn".into(), None, None, None);
        }

        assert_eq!(b.finalize_adjacent_unattributed_fragments(), 0);
        assert!(b
            .snapshot_segments()
            .iter()
            .skip(1)
            .all(|row| row.speaker_id.is_none()));
    }

    #[test]
    fn local_first_prefers_newest_equal_overlap_evidence() {
        // LUM-0103 high-cardinality replay: rolling contexts overlap. When an
        // old window and a newer window both fully cover a final, the newer
        // observation must win; otherwise stale identity survives into the
        // persisted transcript even though the live engine has found a change.
        let b = LiveTranscriptBuffer::new("m-local-freshness".into());
        b.set_local_first(true);
        b.record_local_speaker_segment(0, 8_000, "old".into());
        b.record_local_speaker_segment(2_000, 6_000, "new".into());
        assert_eq!(b.local_speaker_at(3_000, 5_000).as_deref(), Some("new"));
        let (row, _) = b.push_final_segment(3_000, 5_000, "turn".into(), None, None, None);
        assert_eq!(row.speaker_id.as_deref(), Some("new"));

        let (_, reassigned) = b.attribute_segments_to_local_speakers_in_range(0, 8_000);
        assert_eq!(reassigned, 0, "the late final was assigned synchronously");
        let stored = b
            .snapshot_segments()
            .into_iter()
            .find(|segment| segment.id == row.id)
            .expect("committed final");
        assert_eq!(stored.speaker_id.as_deref(), Some("new"));
    }

    #[test]
    fn local_first_rewrites_only_with_stronger_automatic_boundary_evidence() {
        // The first acoustic window is provisional evidence. Two later rolling
        // windows that agree may correct it, while the aggregate prevents one
        // stale/equal window from oscillating ownership indefinitely.
        let b = LiveTranscriptBuffer::new("m-local-sticky".into());
        b.set_local_first(true);
        b.record_local_speaker_segment(0, 5_000, "first".into());
        let (row, _) = b.push_final_segment(1_000, 4_000, "turn".into(), None, None, None);
        let _ = b.attribute_segments_to_local_speakers_in_range(0, 5_000);

        b.record_local_speaker_segment(0, 5_000, "later-window".into());
        let (_, rewritten_once) = b.attribute_segments_to_local_speakers_in_range(0, 5_000);
        assert_eq!(
            rewritten_once, 0,
            "one boundary window must not churn the row"
        );
        b.record_local_speaker_segment(0, 5_000, "later-window".into());
        let (_, rewritten) = b.attribute_segments_to_local_speakers_in_range(0, 5_000);
        assert_eq!(rewritten, 1);
        let stored = b
            .snapshot_segments()
            .into_iter()
            .find(|segment| segment.id == row.id)
            .expect("committed final");
        assert_eq!(stored.speaker_id.as_deref(), Some("later-window"));
    }

    /// Giving a row its first name and changing the name on a row somebody has
    /// already read are different events, and only the second is a surprise.
    ///
    /// They shared one reason string, `local_first_window`, which is not on the
    /// frontend's `AUTO_HEAL_REASONS` allowlist — and in a session with no
    /// enrolled voice profiles, which is the default, none of the four reasons
    /// that *are* on it ever fires. So the "auto-corrected" marker, whose entire
    /// job is to make a silent relabel legible, never appeared in the ordinary
    /// case. Adding the shared string to the allowlist would have been worse:
    /// every ordinary first attribution would wear a correction badge.
    #[test]
    fn a_relabel_is_reported_differently_from_a_first_attribution() {
        let b = LiveTranscriptBuffer::new("m-relabel-reason".into());
        b.set_local_first(true);
        b.record_local_speaker_segment(0, 5_000, "first".into());
        let (row, _) = b.push_final_segment(1_000, 4_000, "turn".into(), None, None, None);

        // The row had no speaker: this is attribution working, not correcting.
        let _ = b.attribute_segments_to_local_speakers_in_range(0, 5_000);
        let reason_of = |id: &str| -> Option<String> {
            b.snapshot_segments()
                .into_iter()
                .find(|segment| segment.id == id)
                .and_then(|segment| segment.speaker_update_reason)
        };
        assert_eq!(reason_of(&row.id).as_deref(), Some(LOCAL_FIRST_WINDOW));

        // Two agreeing later windows change a name the reader can already see.
        b.record_local_speaker_segment(0, 5_000, "later-window".into());
        let _ = b.attribute_segments_to_local_speakers_in_range(0, 5_000);
        b.record_local_speaker_segment(0, 5_000, "later-window".into());
        let (_, rewritten) = b.attribute_segments_to_local_speakers_in_range(0, 5_000);

        assert_eq!(rewritten, 1);
        assert_eq!(reason_of(&row.id).as_deref(), Some(LOCAL_FIRST_RELABEL));

        // And a row this path has already corrected stays its to correct: the
        // ownership guard must accept both of its own reasons, or a second
        // change would be refused for the wrong reason.
        b.record_local_speaker_segment(0, 5_000, "final-word".into());
        let _ = b.attribute_segments_to_local_speakers_in_range(0, 5_000);
        b.record_local_speaker_segment(0, 5_000, "final-word".into());
        let (_, again) = b.attribute_segments_to_local_speakers_in_range(0, 5_000);
        assert_eq!(again, 1, "a corrected row is still this path's to correct");
    }

    #[test]
    fn local_first_repairs_a_fully_covered_non_overlapping_handoff_immediately() {
        // The audio-clock scheduler uses non-overlapping 4 s contexts at the
        // shipping cadence. A short final just after the handoff may already
        // carry the prior local assignment, but only the new context covers its
        // time span. Waiting for a second (non-existent) overlapping window
        // would leave this row on the wrong speaker forever.
        let b = LiveTranscriptBuffer::new("m-local-non-overlap".into());
        b.set_local_first(true);
        b.record_local_speaker_segment(0, 8_000, "outgoing".into());
        let (row, _) = b.push_final_segment(8_200, 8_800, "new speaker".into(), None, None, None);
        b.assign_segment_speaker(&row.id, "outgoing", "local_first_window");

        b.record_local_speaker_segment(8_000, 12_000, "incoming".into());
        let (_, reassigned) = b.attribute_segments_to_local_speakers_in_range(8_000, 12_000);

        assert_eq!(reassigned, 1);
        let stored = b
            .snapshot_segments()
            .into_iter()
            .find(|segment| segment.id == row.id)
            .expect("committed final");
        assert_eq!(stored.speaker_id.as_deref(), Some("incoming"));
    }

    /// LUM-0206 review (2026-08-12), BLOCK 2 / PROBE-C: before unresolved
    /// spans had their own store, this function's own two `.any()` scans read
    /// the sentinel as a second, competing cluster fully covering the row,
    /// which forced `safe_single_context_repair` false and vetoed exactly the
    /// repair the test above proves must happen — the row kept its stale
    /// speaker. Identical fixture to the test above but for the one added
    /// line: the outcome must not change.
    #[test]
    fn local_first_repairs_a_fully_covered_handoff_even_when_unresolved_evidence_also_covers_it() {
        let b = LiveTranscriptBuffer::new("m-local-non-overlap-unresolved".into());
        b.set_local_first(true);
        b.record_local_speaker_segment(0, 8_000, "outgoing".into());
        let (row, _) = b.push_final_segment(8_200, 8_800, "new speaker".into(), None, None, None);
        b.assign_segment_speaker(&row.id, "outgoing", "local_first_window");

        b.record_local_speaker_segment(8_000, 12_000, "incoming".into());
        // Unresolved evidence that also fully covers the row must not read as
        // a second, competing owner and veto the single-context repair.
        b.record_unresolved_local_speaker_segment(8_000, 12_000);
        let (_, reassigned) = b.attribute_segments_to_local_speakers_in_range(8_000, 12_000);

        assert_eq!(
            reassigned, 1,
            "unresolved evidence must not be read as a competing cluster that \
             vetoes a safe single-context repair"
        );
        let stored = b
            .snapshot_segments()
            .into_iter()
            .find(|segment| segment.id == row.id)
            .expect("committed final");
        assert_eq!(stored.speaker_id.as_deref(), Some("incoming"));
    }

    /// An interjection the engine attributed correctly must not be relabelled
    /// onto the speaker who holds the floor around it (owner report, 2026-08-12).
    ///
    /// The reported line — "a short interjection inside another
    /// speaker's turn" at 01:12–01:17 — was shown under the right person and then
    /// silently moved to the meeting host. Shaped here as the acoustic evidence
    /// that produces it: a precise observation inside the row's own span, then a
    /// later coarse run that swallows the interjection and both its neighbours,
    /// which is pyannote's known merged-turn failure (LUM-0192).
    ///
    /// HONEST LIMIT — read before trusting this test. With the spans below it
    /// passes whether or not the coverage rule exists, verified by disabling
    /// that rule and re-running. Under the replay-measured geometry she wins
    /// `local_speaker_evidence`'s max-overlap contest outright (2 300 ms against
    /// 1 040 ms), so the row never becomes a rewrite candidate and no guard is
    /// exercised. What this pins is that max-overlap keeps getting that right.
    ///
    /// It is NOT a reproduction of the live failure. The live run
    /// (the second reported meeting, row 73680) really did relabel this row onto the host,
    /// and a replay of that meeting's own audio through this code does not
    /// reproduce it — so the acoustic spans present when the relabel fired are
    /// not the ones below, and nobody recorded them:
    /// `LUMEN_DEBUG_SPEAKER_TIMELINE` was off during the reproduction. An
    /// earlier form of this test invented a near-tie (her 1 020 ms against his
    /// 1 040 ms) which the coverage rule does not refuse either. Until a
    /// recording with the timeline debug switch on exists, no fixture here can
    /// claim to prove D1 fixed.
    #[test]
    fn a_coarse_run_does_not_overturn_a_precise_observation_inside_the_row() {
        let b = LiveTranscriptBuffer::new("m-probe-coarse".into());
        b.set_local_first(true);
        // The engine saw the interjection itself and named it. Its span is
        // inside the row rather than equal to it: pyannote measures speech and
        // the vendor measures text, and the two edges never coincide.
        b.record_local_speaker_segment(72_400, 76_600, "interjector".into());
        let (row, _) = b.push_final_segment(
            72_000,
            77_000,
            "a brief interjection by a second speaker".into(),
            None,
            None,
            None,
        );
        let _ = b.attribute_segments_to_local_speakers_in_range(72_000, 77_000);
        let speaker_of = |id: &str| -> Option<String> {
            b.snapshot_segments()
                .into_iter()
                .find(|segment| segment.id == id)
                .and_then(|segment| segment.speaker_id)
        };
        assert_eq!(
            speaker_of(&row.id).as_deref(),
            Some("interjector"),
            "precondition: the engine got this row right first"
        );

        // One later run merges the host's speech on both sides with the
        // interjection between them.
        b.record_local_speaker_segment(68_000, 82_000, "host".into());
        let (_, reassigned) = b.attribute_segments_to_local_speakers_in_range(68_000, 82_000);

        assert_eq!(
            reassigned, 0,
            "a single coarse run that sweeps past both ends of the row must not \
             overturn an observation made inside the row"
        );
        assert_eq!(speaker_of(&row.id).as_deref(), Some("interjector"));
    }

    /// The same owner report as the test above, rebuilt with spans the engine
    /// can actually emit (LUM-0192 / D1, meeting
    /// `the second reported meeting`, row `73680..77040`).
    ///
    /// The test above defends the row with a 14 000 ms run. The embedding
    /// worker cannot produce one: it records every span as an offset inside a
    /// single acoustic context (`acoustic_start_ms = acoustic_end_ms − cadence`,
    /// `embedding_worker.rs:1110` and `:1449`), so no span outlives one context
    /// — 4 000 ms at the shipping cadence. `observed_inside_row`'s
    /// `sweeps_across` escape needs a run reaching [`MIN_EMBED_TURN_MS`] past
    /// *both* ends of the row, i.e. `row + 2400 ms`, so it is unreachable for
    /// any row longer than 1 600 ms. The reported row is 3 360 ms. The veto
    /// written for this row cannot fire on it, and the row was relabelled onto
    /// the meeting host anyway.
    ///
    /// What the engine really produced, measured on this meeting's own audio:
    /// the interjection is heard as its own run, and the *next* context hands
    /// the host the tail of her sentence (her speech runs to 77 040; the host's
    /// run starts at 76 000). Neither span sweeps. Both clusters are therefore
    /// "observed inside the row", the veto is satisfied, and plain max-overlap
    /// gives the whole row to whichever slice is larger — here the host's
    /// 1 040 ms tail against her 1 020 ms, on a 3 360 ms row that is her speech
    /// end to end.
    ///
    /// A row is not re-owned by a challenger that accounts for a third of it.
    #[test]
    fn a_challenger_holding_only_the_tail_does_not_take_the_whole_row() {
        let b = LiveTranscriptBuffer::new("m-tail-challenger".into());
        b.set_local_first(true);
        // Her run as the replay of the reported recording actually recorded it:
        // `73700..76000=<second cluster>` in the timeline dump, 2 300 ms inside the row.
        // An earlier form of this test invented `73000..74700` instead, which
        // gave her 1 020 ms of the row against the host's 1 040 ms — so the
        // fixture said the host heard MORE of her sentence than she did, and
        // any rule that weighs the two against each other had to get this row
        // wrong to pass. The spans below are measured, not reconstructed.
        b.record_local_speaker_segment(73_700, 76_000, "interjector".into());
        let (row, _) = b.push_final_segment(
            73_680,
            77_040,
            "a brief interjection by a second speaker".into(),
            None,
            None,
            None,
        );
        let _ = b.attribute_segments_to_local_speakers_in_range(72_000, 76_000);
        let speaker_of = |id: &str| -> Option<String> {
            b.snapshot_segments()
                .into_iter()
                .find(|segment| segment.id == id)
                .and_then(|segment| segment.speaker_id)
        };
        assert_eq!(
            speaker_of(&row.id).as_deref(),
            Some("interjector"),
            "precondition: the engine got this row right first"
        );

        // The next contexts see the host, but only over the row's last second —
        // the part of her sentence the segmenter gives away (`76000..77200` in
        // the same dump). 1 040 ms of the row against her 2 300 ms, twice, so
        // the rewrite hysteresis is satisfied and only the coverage rule stands
        // between her sentence and his name.
        b.record_local_speaker_segment(76_000, 77_200, "host".into());
        let (_, first) = b.attribute_segments_to_local_speakers_in_range(76_000, 80_000);
        b.record_local_speaker_segment(76_100, 77_300, "host".into());
        let (_, second) = b.attribute_segments_to_local_speakers_in_range(76_000, 80_000);

        assert_eq!(
            first + second,
            0,
            "a challenger heard over 1 040 ms of a 3 360 ms row must not take it \
             from a name the engine heard over 2 300 ms of the same row"
        );
        assert_eq!(speaker_of(&row.id).as_deref(), Some("interjector"));
    }

    fn fixed_key_for_test(value: &str) -> FixedBoundaryKey {
        FixedBoundaryKey::from_str(value).expect("bounded engine key")
    }

    /// Drive the bounded boundary planner's relabel writer over one row and one
    /// timeline, with no engine, no vendor socket and no worker thread — the
    /// production decision function, called directly.
    fn planner_relabel_for_test(
        row: (i64, i64),
        incumbent: Option<&str>,
        challenger: &str,
        spans: &[(i64, i64, &str)],
    ) -> Option<(String, String)> {
        let rows = vec![BoundaryRowProjection {
            index: 0,
            id: fixed_key_for_test("row-under-test"),
            start_ms: row.0,
            end_ms: row.1,
            speaker_id: incumbent.map(fixed_key_for_test),
            speaker_revision: 0,
        }];
        let timeline: Vec<BoundarySpanProjection> = spans
            .iter()
            .map(|(start_ms, end_ms, cluster)| BoundarySpanProjection {
                start_ms: *start_ms,
                end_ms: *end_ms,
                cluster_id: fixed_key_for_test(cluster),
            })
            .collect();
        let mut primitive_visits = 0usize;
        let cancelled = AtomicBool::new(false);
        let (deltas, count) = LiveTranscriptBuffer::plan_boundary_row_deltas(
            rows,
            &timeline,
            [Some(fixed_key_for_test(challenger)), None],
            1_700_000_000_000,
            &mut primitive_visits,
            &cancelled,
        )
        .expect("bounded planner produces a plan for one row");
        assert_eq!(
            count,
            deltas.iter().flatten().count(),
            "delta count must match the deltas actually written"
        );
        deltas.iter().flatten().next().map(|delta| {
            (
                delta
                    .replacement_speaker_id
                    .clone()
                    .expect("a row delta always names a replacement"),
                delta
                    .replacement_reason
                    .clone()
                    .expect("a row delta always carries a reason"),
            )
        })
    }

    /// The reported row shape, driven through the writer that actually runs in a
    /// live session — and that no replay fixture has ever been able to reach.
    ///
    /// Row `69360..72720`, a brief interjection inside another speaker's turn.
    /// The incumbent's two runs hold 2 447 ms of the row (72.8 %); the
    /// challenger's run holds only its last 720 ms (21.4 %). The second
    /// challenger run is a stop-time tail context, which is what lifts it to the
    /// two observations the old hysteresis asked for.
    ///
    /// Two separate reasons this used to relabel and must not:
    ///
    /// - he holds a fifth of a row she holds three quarters of;
    /// - **she is not in the planner's candidate set at all.** A boundary job
    ///   resolves at most two clusters and the row's own incumbent need not be
    ///   one of them, so this writer could move a row away from an owner it had
    ///   never scored. She is scored here regardless.
    #[test]
    fn the_boundary_planner_refuses_a_challenger_that_only_holds_the_rows_tail() {
        let relabel = planner_relabel_for_test(
            (69_360, 72_720),
            Some("A2-interjector"),
            "A1-host",
            &[
                (69_417, 71_172, "A2-interjector"),
                (71_307, 71_999, "A2-interjector"),
                (72_000, 75_999, "A1-host"),
                (72_100, 76_500, "A1-host"),
            ],
        );
        assert_eq!(
            relabel, None,
            "a challenger heard over 720 ms of a 3 360 ms row must not take it \
             from the name the engine heard over 2 447 ms of the same row — least \
             of all when that name was never in this job's candidate set"
        );
    }

    /// The acoustic shape this row's relabel turns on.
    ///
    /// A synthetic fixture, not a recording. It carries only the geometry the
    /// two writers have to agree about: a challenger whose evidence is confined
    /// to the row's last second, an incumbent heard across most of the row in
    /// two separate runs, and neighbouring runs on either side so the winner is
    /// not decided by an empty timeline. Runs are deliberately NOT in start
    /// order — start order is a property both writers must survive rather than
    /// one they may assume.
    ///
    /// The proportions come from replaying a reported capture, but nothing here
    /// reproduces a conversation: no dates, no participants, no map of who held
    /// the floor when. A test needs the shape, and the shape is all this is.
    const CHALLENGER_HOLDS_ONLY_THE_TAIL: &[(i64, i64, &str)] = &[
        (64_000, 67_999, "A1"),
        (68_000, 68_641, "A1"),
        (69_417, 71_172, "A2"),
        (71_307, 71_999, "A2"),
        (72_000, 75_999, "A1"),
        (76_000, 77_535, "A1"),
    ];

    /// The reported row shape, through both writers, through both writers.
    ///
    /// Row `the reported row`, 69 360..72 720 ms, a short interjection inside
    /// another speaker's turn It was created at
    /// capture 73 906 ms, and 5 707 ms later something rewrote its name from the
    /// interjector to the host and stamped `local_first_relabel`. That row is the
    /// whole complaint: the interjector's only row in the capture, filed under the other speaker's name.
    ///
    /// On this timeline she holds 2 447 ms of the 3 360 ms row (72.8 %) across
    /// two runs; the only trace of him inside it is the first 720 ms of the run
    /// that starts at 72 000, which is the next speaker beginning while her
    /// sentence is still being written down. Twenty-nine of the thirty-one runs
    /// are his and none of them touch her row.
    ///
    /// Both writers are driven, because nobody has ever proved which of them
    /// fired live: the replay performs zero relabels, both writers stamp the same
    /// reason string, and the timeline debug was off in the reported capture, so
    /// the database cannot tell them apart. Pinning only the guilty one is not
    /// available, so neither is allowed to do it.
    #[test]
    fn the_owners_row_survives_both_writers_on_the_timeline_measured_from_their_recording() {
        const ROW: (i64, i64) = (69_360, 72_720);

        // The fixture states the coverage it is supposed to encode, so a typo in
        // a span cannot quietly turn this into a test of some other row.
        let coverage = |cluster: &str| -> i64 {
            CHALLENGER_HOLDS_ONLY_THE_TAIL
                .iter()
                .filter(|(_, _, id)| *id == cluster)
                .map(|(start_ms, end_ms, _)| (*end_ms).min(ROW.1) - (*start_ms).max(ROW.0))
                .filter(|overlap| *overlap > 0)
                .sum()
        };
        assert_eq!(
            coverage("A2"),
            2_447,
            "the interjector's measured share of the row"
        );
        assert_eq!(coverage("A1"), 720, "the host's measured share of the row");

        // Writer 2, the bounded boundary planner — the copy that ran unguarded
        // all week, and the only one reachable from a vendor socket.
        assert_eq!(
            planner_relabel_for_test(ROW, Some("A2"), "A1", CHALLENGER_HOLDS_ONLY_THE_TAIL),
            None,
            "the boundary planner moved the owner's row onto the host's name on \
             the acoustic evidence measured from her own recording"
        );

        // Writer 1, the rolling local window, through a real buffer.
        let buffer = LiveTranscriptBuffer::new("m-reported-row".into());
        buffer.set_local_first(true);
        let (row, _) = buffer.push_final_segment(
            ROW.0,
            ROW.1,
            "a brief interjection by a second speaker".into(),
            None,
            None,
            None,
        );
        assert!(
            buffer.assign_segment_speaker(&row.id, "A2", LOCAL_FIRST_WINDOW),
            "precondition: the row starts out under the name the replay also gives it"
        );
        for (start_ms, end_ms, cluster) in CHALLENGER_HOLDS_ONLY_THE_TAIL {
            buffer.record_local_speaker_segment(*start_ms, *end_ms, (*cluster).to_string());
        }
        let _ = buffer.attribute_segments_to_local_speakers_in_range(0, 110_000);

        let stored = buffer
            .snapshot_segments()
            .into_iter()
            .find(|segment| segment.id == row.id)
            .expect("the row is still committed");
        assert_eq!(
            stored.speaker_id.as_deref(),
            Some("A2"),
            "the window writer moved the owner's row onto the host's name; she \
             holds 2 447 ms of it and he holds its last 720 ms"
        );
        assert_ne!(
            stored.speaker_update_reason.as_deref(),
            Some(LOCAL_FIRST_RELABEL),
            "no rewrite may be reported against this row at all — \
             `local_first_relabel` on the reported row is the owner's report"
        );
    }

    /// The gate that stops the two writers drifting apart again.
    ///
    /// Both are run over the same row and the same acoustic timeline and must
    /// reach the same verdict. They pick their challenger differently — the
    /// window writer weighs every cluster in the timeline, the planner sees at
    /// most the two its own job resolved — so what is asserted is the thing that
    /// reaches the reader: does the name on the row change, and to whom.
    ///
    /// Every case is a shape one of the two used to get wrong on its own.
    #[test]
    fn both_relabel_writers_reach_the_same_verdict_on_the_same_evidence() {
        struct Case {
            name: &'static str,
            row: (i64, i64),
            incumbent: &'static str,
            challenger: &'static str,
            spans: &'static [(i64, i64, &'static str)],
            relabels: bool,
            why: &'static str,
        }

        let cases = [
            Case {
                name: "clean-handoff",
                row: (8_200, 8_800),
                incumbent: "outgoing",
                challenger: "incoming",
                spans: &[(0, 8_000, "outgoing"), (8_000, 12_000, "incoming")],
                relabels: true,
                why: "one non-overlapping context covers the row end to end and the \
                      stale name holds none of it",
            },
            Case {
                name: "mostly-pause",
                row: (10_000, 14_000),
                incumbent: "host",
                challenger: "guest",
                spans: &[
                    (10_000, 10_900, "host"),
                    (11_000, 12_000, "guest"),
                    (12_000, 12_800, "guest"),
                ],
                relabels: true,
                why: "1 800 ms of real speech outranks 900 ms of bleed, even though \
                      neither reaches half a row that is mostly silence",
            },
            Case {
                name: "owners-row-tail-challenger",
                row: (73_680, 77_040),
                incumbent: "interjector",
                challenger: "host",
                spans: &[
                    (73_700, 76_000, "interjector"),
                    (76_000, 77_200, "host"),
                    (76_100, 77_300, "host"),
                ],
                relabels: false,
                why: "1 040 ms against 2 300 ms, twice — repeating a tail does not \
                      make it the row",
            },
            Case {
                name: "coarse-run-sweeps-the-row",
                row: (72_000, 77_000),
                incumbent: "interjector",
                challenger: "host",
                spans: &[(72_400, 76_600, "interjector"), (68_000, 82_000, "host")],
                relabels: false,
                why: "a run reaching a full embeddable turn past both ends of the row \
                      was decided by speech the row does not contain",
            },
            Case {
                name: "one-window-two-full-covers",
                row: (1_000, 4_000),
                incumbent: "first",
                challenger: "later-window",
                spans: &[(0, 5_000, "first"), (0, 5_000, "later-window")],
                relabels: false,
                why: "one contradictory window with a competing full cover is the \
                      ambiguous case the two-observation hysteresis exists for",
            },
            Case {
                name: "two-agreeing-windows",
                row: (1_000, 4_000),
                incumbent: "first",
                challenger: "later-window",
                spans: &[
                    (0, 5_000, "first"),
                    (0, 5_000, "later-window"),
                    (0, 5_000, "later-window"),
                ],
                relabels: true,
                why: "two agreeing later windows on equal coverage is what the \
                      hysteresis is waiting for",
            },
            Case {
                name: "incumbent-runs-out-of-start-order",
                row: (0, 4_000),
                incumbent: "incumbent",
                challenger: "challenger",
                // Sorted, the incumbent's union is 2 500 ms and the challenger's
                // 2 700 ms, so an exact reading would hand the row over. These
                // arrive out of start order, which is a shape both writers can
                // be handed — the planner appends this job's inferred spans
                // after a snapshot of the whole timeline — and neither can sort
                // inside the planner's contract. Both must refuse rather than
                // guess.
                spans: &[
                    (1_500, 2_500, "incumbent"),
                    (0, 2_000, "incumbent"),
                    (1_300, 4_000, "challenger"),
                    (1_400, 4_000, "challenger"),
                ],
                relabels: false,
                why: "start order could not be established, so the rule refuses \
                      rather than overwrite a name on a coverage figure it cannot \
                      trust",
            },
        ];

        for case in cases {
            // Writer 1: the rolling local window, through a real buffer.
            let buffer = LiveTranscriptBuffer::new(format!("m-equivalence-{}", case.name));
            buffer.set_local_first(true);
            let (row, _) = buffer.push_final_segment(
                case.row.0,
                case.row.1,
                "the row under test".into(),
                None,
                None,
                None,
            );
            assert!(
                buffer.assign_segment_speaker(&row.id, case.incumbent, LOCAL_FIRST_WINDOW),
                "{}: the row must start out showing the incumbent's name",
                case.name
            );
            for (start_ms, end_ms, cluster) in case.spans {
                buffer.record_local_speaker_segment(*start_ms, *end_ms, (*cluster).to_string());
            }
            let _ = buffer.attribute_segments_to_local_speakers_in_range(0, case.row.1 + 10_000);
            let stored = buffer
                .snapshot_segments()
                .into_iter()
                .find(|segment| segment.id == row.id)
                .expect("the row is still committed");
            let window_owner = stored.speaker_id.clone().unwrap_or_default();
            assert!(
                window_owner == case.incumbent || window_owner == case.challenger,
                "{}: the window writer moved the row to an unexpected third party: \
                 {window_owner}",
                case.name
            );
            let window_relabels = window_owner == case.challenger;

            // Writer 2: the bounded boundary planner, same row, same spans.
            let planner = planner_relabel_for_test(
                case.row,
                Some(case.incumbent),
                case.challenger,
                case.spans,
            );
            let planner_relabels = planner.is_some();

            assert_eq!(
                window_relabels, planner_relabels,
                "{}: the two relabel writers disagreed on identical evidence — \
                 window={window_relabels} planner={planner_relabels}. {}",
                case.name, case.why
            );
            assert_eq!(
                window_relabels, case.relabels,
                "{}: {}",
                case.name, case.why
            );
            if case.relabels {
                assert_eq!(
                    stored.speaker_update_reason.as_deref(),
                    Some(LOCAL_FIRST_RELABEL),
                    "{}: replacing a name a reader can already see is a correction, \
                     and must be reported as one",
                    case.name
                );
                assert_eq!(
                    planner,
                    Some((case.challenger.to_string(), LOCAL_FIRST_RELABEL.to_string())),
                    "{}: both writers must name the same replacement and the same \
                     reason",
                    case.name
                );
            }
        }
    }

    /// D2's fixture, guarded against D1's fix.
    ///
    /// One sentence used to break across two rows; on the fixed binary the
    /// three finals at 4 500 / 7 140 / 9 540 ms of meeting
    /// `the second reported meeting` all commit onto turn key
    /// one shared key. The relabel bar added for D1 reads the same acoustic
    /// timeline the turn ledger reads, so it is asserted here directly: the
    /// host holds the floor across all three finals, every rewrite pass must
    /// leave them alone, and they must stay one turn.
    #[test]
    fn the_relabel_bar_leaves_one_sentence_across_three_finals_on_one_turn() {
        let buffer = LiveTranscriptBuffer::new("m-d2-one-turn".into());
        buffer.set_local_first(true);
        let epoch = buffer.begin_vendor_epoch("speechmatics");
        buffer.record_local_speaker_segment(4_000, 8_000, "host".into());
        let opening = commit_with_turn(
            &buffer,
            &epoch,
            4_500,
            7_140,
            "So the first half of a sentence that keeps going",
            Some("S1"),
            LocalRangeEvidence::Unique("host".into()),
        );
        let middle = commit_with_turn(
            &buffer,
            &epoch,
            7_140,
            9_540,
            "and the second half of that same sentence",
            Some("S1"),
            LocalRangeEvidence::Unique("host".into()),
        );
        buffer.record_local_speaker_segment(8_000, 12_000, "host".into());
        let rest = commit_with_turn(
            &buffer,
            &epoch,
            9_540,
            12_000,
            "uh, and I might be able to do one that might be fun.",
            Some("S1"),
            LocalRangeEvidence::Unique("host".into()),
        );

        assert_eq!(opening.turn_key, middle.turn_key);
        assert_eq!(
            opening.turn_key, rest.turn_key,
            "one sentence, one turn — D2's fixture must not split again"
        );

        // Every rewrite pass over the region leaves all three finals with the
        // host. What this fixture is about is that no pass TAKES A NAME AWAY,
        // so it counts relabels rather than writes.
        //
        // The two are not the same, and since LUM-0267 this fixture shows why:
        // the middle final (7 140..9 540) commits while the only acoustic span
        // on the timeline is 4 000..8 000, which covers 860 ms of its 2 400 --
        // under the commit-time coverage floor, so the row waits instead of
        // being named on a third of itself. The sweep below names it, correctly
        // and for the first time. That is a deferred first attribution, not a
        // correction, and counting writes cannot tell them apart.
        let (_, first) = buffer.attribute_segments_to_local_speakers_in_range(4_000, 8_000);
        let (_, second) = buffer.attribute_segments_to_local_speakers_in_range(8_000, 12_000);
        assert!(
            first + second <= 1,
            "at most the one deferred first attribution, never a sweep of rewrites"
        );
        let (window_relabels, boundary_relabels) = buffer.relabel_writer_counts_for_test();
        assert_eq!(
            (window_relabels, boundary_relabels),
            (0, 0),
            "the host already owns these rows; nothing to relabel"
        );

        let stored = buffer.snapshot_segments();
        let keys: HashSet<_> = stored
            .iter()
            .filter(|row| [4_500, 7_140, 9_540].contains(&row.start_ms))
            .map(|row| row.turn_key.clone())
            .collect();
        assert_eq!(keys.len(), 1, "the three finals stayed on one turn key");
        assert!(
            stored
                .iter()
                .filter(|row| [4_500, 7_140, 9_540].contains(&row.start_ms))
                .all(|row| row.speaker_id.as_deref() == Some("host")),
            "and all three still belong to the host"
        );
    }

    #[test]
    fn local_first_attributes_a_late_short_final_from_existing_audio_context() {
        // A provider may commit word-level finals after the 0–4 s local audio
        // context has already been embedded. The final must not wait for a
        // later (non-overlapping) context, or it will remain Identifying until
        // capture stops.
        let b = LiveTranscriptBuffer::new("m-late-short-final".into());
        b.set_local_first(true);
        b.activate_audio_clock_contexts();
        b.record_local_speaker_segment(0, 4_000, "local-speaker".into());

        let (row, _) = b.push_final_segment(1_280, 3_960, "late words".into(), None, None, None);

        assert_eq!(row.speaker_id.as_deref(), Some("local-speaker"));
        assert_eq!(
            row.speaker_update_reason.as_deref(),
            Some("local_first_window")
        );
        assert_eq!(
            b.snapshot_segments()[0].speaker_id.as_deref(),
            Some("local-speaker")
        );
    }

    #[test]
    fn local_first_reattributes_only_when_enabled() {
        // LUM-0073a2: the flag defaults OFF (vendor labels win). When ON, a
        // committed final is re-pointed onto the local cluster that overlaps it,
        // ignoring the vendor's label — the core of local-first identity.
        let b = LiveTranscriptBuffer::new("m-lf".into());
        let (row, _) = b.push_final_segment(1000, 4000, "hi".into(), None, None, Some("S1"));
        let seg_id = row.id;
        let vendor_speaker = row.speaker_id.clone();
        assert!(vendor_speaker.is_some(), "vendor label seeds a cluster");
        b.record_local_speaker_segment(0, 5000, "cA".into());

        // OFF (default): no re-point.
        assert_eq!(
            b.attribute_segment_to_local_speaker(&seg_id, 1000, 4000),
            None
        );
        let seg = b.snapshot_segments().into_iter().find(|s| s.id == seg_id);
        assert_eq!(seg.and_then(|s| s.speaker_id), vendor_speaker);

        // ON: re-point to the local cluster cA and return it (for recognition).
        b.set_local_first(true);
        assert_eq!(
            b.attribute_segment_to_local_speaker(&seg_id, 1000, 4000)
                .as_deref(),
            Some("cA")
        );
        let seg = b
            .snapshot_segments()
            .into_iter()
            .find(|s| s.id == seg_id)
            .unwrap();
        assert_eq!(seg.speaker_id.as_deref(), Some("cA"));
        assert_ne!(seg.speaker_id, vendor_speaker);

        // Still resolves the cluster on a repeat (so recognition can retry), and
        // no local overlap yields None (caller keeps the vendor fallback).
        assert_eq!(
            b.attribute_segment_to_local_speaker(&seg_id, 1000, 4000)
                .as_deref(),
            Some("cA")
        );
        assert_eq!(
            b.attribute_segment_to_local_speaker(&seg_id, 20000, 21000),
            None
        );
    }

    #[test]
    fn local_context_wakeups_require_fresh_audio_and_never_rewind() {
        let b = LiveTranscriptBuffer::new("m-local-cadence".into());
        assert!(b.claim_local_context_end(200));
        assert!(
            !b.claim_local_context_end(4_199),
            "dense provider finals must not re-embed the same rolling window"
        );
        assert!(b.claim_local_context_end(4_200));
        assert!(
            !b.claim_local_context_end(800),
            "an out-of-order final must not rewind the acoustic frontier"
        );
        assert!(b.claim_local_context_end(8_200));
    }

    #[test]
    fn local_context_cadence_is_clamped_at_the_session_boundary() {
        let too_fast = LiveTranscriptBuffer::with_settings("m-fast".into(), 0.45, 1);
        assert!(too_fast.claim_local_context_end(0));
        assert!(!too_fast.claim_local_context_end(1_999));
        assert!(too_fast.claim_local_context_end(2_000));

        let too_slow = LiveTranscriptBuffer::with_settings("m-slow".into(), 0.45, 99_999);
        assert!(too_slow.claim_local_context_end(0));
        assert!(!too_slow.claim_local_context_end(7_999));
        assert!(too_slow.claim_local_context_end(8_000));
    }

    #[test]
    fn default_local_context_cadence_preserves_overlapping_observations() {
        let buffer = LiveTranscriptBuffer::new("m-default-cadence".into());
        assert!(buffer.claim_local_context_end(0));
        assert!(
            !buffer.claim_local_context_end(3_999),
            "the shipping four-second default must coalesce duplicate work"
        );
        assert!(
            buffer.claim_local_context_end(4_000),
            "the shipping default must schedule the next overlapping observation at four seconds"
        );
    }

    #[test]
    fn audio_clock_contexts_are_not_phase_shifted_by_late_vendor_finals() {
        // Audio-clock scheduling must own the frontier once live capture starts.
        // A vendor final at 40 ms used to claim that timestamp, making the next
        // 2 s window end at 2040 ms instead of the physical 2000 ms boundary.
        // That drift caused a labelled 20-speaker desktop replay to merge
        // otherwise distinct handoffs.
        let buffer = LiveTranscriptBuffer::with_settings("m-audio-clock".into(), 0.45, 2_000);
        buffer.set_local_first(true);
        buffer.activate_audio_clock_contexts();
        buffer.push_final_segment(0, 40, "late-first-token".into(), None, None, None);

        assert_eq!(
            buffer.last_local_context_end_ms.load(Ordering::Relaxed),
            i64::MIN,
            "provider finals must not claim the audio-clock frontier"
        );
        assert!(buffer.claim_local_context_end(2_000));
    }

    #[test]
    fn audio_clock_ownership_suppresses_off_grid_contexts_from_long_vendor_finals() {
        // LUM-0163. The sibling test above uses a 40 ms final. That is below
        // MIN_EMBED_TURN_MS, so it never reached the vendor arm and could not
        // observe the actual defect: the audio-clock guard sat on the *first*
        // arm of an if/else-if chain, so every final ≥ 1.2 s fell THROUGH it
        // and enqueued an off-grid 4 s context on top of the cadence grid.
        // Synthetic long-final replays previously produced redundant contexts.
        assert_eq!(
            final_acoustic_wakeup(true, true, 2_680),
            FinalAcousticWakeup::None,
            "a long vendor final must schedule no acoustic work while the audio clock owns contexts"
        );
        assert_eq!(
            final_acoustic_wakeup(true, true, 40),
            FinalAcousticWakeup::None
        );

        // Headless/legacy local-first callers (no scheduler attached) keep the
        // final-trigger fallback that guard's own comment promised them.
        assert_eq!(
            final_acoustic_wakeup(true, false, 2_680),
            FinalAcousticWakeup::LocalContextAtFinalEnd
        );
        assert_eq!(
            final_acoustic_wakeup(true, false, 40),
            FinalAcousticWakeup::LocalContextAtFinalEnd,
            "the local-context claim is duration-independent; the cadence claim dedupes it"
        );

        // Vendor mode is untouched: the duration floor still gates embedding.
        assert_eq!(
            final_acoustic_wakeup(false, false, 2_680),
            FinalAcousticWakeup::VendorTurnJob
        );
        assert_eq!(
            final_acoustic_wakeup(false, false, 1_199),
            FinalAcousticWakeup::None
        );
    }

    #[test]
    fn one_minute_of_audio_schedules_exactly_the_cadence_grid_of_contexts() {
        // LUM-0163 acceptance: pin contexts-per-minute at the REAL call site,
        // not on the pure rule, so a future change cannot silently double the
        // live embedding budget again.
        //
        // The sibling test above asserts the decision. This one asserts the
        // consequence: one minute of audio at the shipping 4 s cadence must
        // schedule 16 contexts — the LUM-0192 early seed plus the 15-context
        // un-shifted grid — on the grid, whatever the vendor's finals do.
        // Before the LUM-0163 fix this same fixture scheduled 15 + 27 = 42
        // (+180%), because every final ≥ MIN_EMBED_TURN_MS fell through the
        // audio-clock guard and added an off-grid [end−4000, end] context of
        // its own.
        //
        // Independent review A-3 (taken over into this round because the file
        // is shared): this used to hand-roll `next_grid_ms = CADENCE_MS`,
        // modelling the grid used before commit 563cfc5d (4 000, 8 000, …) that production no
        // longer produces — `LocalContextClock` now seeds a session's first
        // tick at `EARLY_FIRST_CONTEXT_MS` (2 000) and resumes the SAME
        // un-shifted grid after it (LUM-0192 cause 3's phase-shift fix), so
        // this drives the SAME clock type production uses, twice: once to
        // generate the interleaved enqueue calls below, once (fresh,
        // unconsumed by any enqueue) to derive the expected grid, so a future
        // phase change to the clock is caught here rather than silently
        // modelled apart from it.
        const CADENCE_MS: i64 = DEFAULT_LOCAL_CONTEXT_ADVANCE_MS;
        const SESSION_MS: i64 = 60_000;
        // A deterministic 2_200 ms final cadence exercises qualifying turns;
        // every generated final clears MIN_EMBED_TURN_MS.
        const FINAL_MS: i64 = 1_920;
        const FINAL_PERIOD_MS: i64 = 2_200;

        let buffer = LiveTranscriptBuffer::new("m-context-budget".into());
        buffer.set_local_first(true);
        let (sender, scheduled) = crate::speaker_engine::embedding_worker::test_job_channel();
        buffer.attach_embedding_pipeline(sender);
        // What `spawn_local_context_scheduler` does before its thread starts.
        buffer.activate_audio_clock_contexts();

        // Interleave the audio clock's grid wake-ups with the vendor's finals in
        // real time order, because the defect was an interaction between them.
        let mut clock = crate::speaker_engine::embedding_worker::LocalContextClock::new(CADENCE_MS);
        let mut finals = 0usize;
        let mut final_start_ms = 0i64;
        while final_start_ms + FINAL_MS <= SESSION_MS {
            let final_end_ms = final_start_ms + FINAL_MS;
            for due_ms in clock.due_through(final_end_ms) {
                assert!(
                    buffer.enqueue_local_context_at(due_ms),
                    "the audio clock must be able to claim its own grid point {due_ms}"
                );
            }
            buffer.push_final_segment(
                final_start_ms,
                final_end_ms,
                format!("turn {finals}"),
                None,
                None,
                None,
            );
            finals += 1;
            final_start_ms += FINAL_PERIOD_MS;
        }
        for due_ms in clock.due_through(SESSION_MS) {
            assert!(buffer.enqueue_local_context_at(due_ms));
        }

        assert!(
            finals >= 25,
            "fixture must actually exercise a dense vendor-final stream, got {finals}"
        );

        let ends: Vec<i64> = scheduled.drain().iter().map(|job| job.end_ms).collect();
        // A second, independent clock instance -- never touched by the
        // interleaving loop above -- names the expected schedule, so this
        // stays a real assertion about production's own `LocalContextClock`
        // rather than the driving loop grading its own homework.
        let grid: Vec<i64> =
            crate::speaker_engine::embedding_worker::LocalContextClock::new(CADENCE_MS)
                .due_through(SESSION_MS);
        assert_eq!(
            ends,
            grid,
            "one minute of audio must schedule exactly LocalContextClock's own grid — {} \
             contexts, in order — and nothing off it; {finals} vendor finals contributed none",
            grid.len()
        );
        assert_eq!(
            ends.len(),
            (SESSION_MS / CADENCE_MS) as usize + 1,
            "contexts per minute must equal one LUM-0192 early seed plus \
             60_000/cadence on-grid contexts ({} on-grid at the shipping \
             {CADENCE_MS} ms)",
            SESSION_MS / CADENCE_MS
        );
        // Non-overlap follows from the grid: the worker spans each context
        // [end − cadence, end] (see embedding_worker::local_context_start_ms),
        // and every on-grid pair of ends is exactly one cadence apart. That is
        // what makes the `local_speaker_evidence` tie-break unreachable on the
        // live path rather than merely unlikely. The one named exception is
        // the seed-to-first-on-grid pair itself (2 s → 4 s here): it is
        // closer than a full cadence by construction (LUM-0192 cause 3),
        // which is exactly why `claim_local_context_end` names it as the sole
        // permitted exception rather than leave
        // `[EARLY_FIRST_CONTEXT_MS, CADENCE_MS)` permanently uncovered; every
        // pair after it is unchanged.
        for pair in ends[1..].windows(2) {
            assert_eq!(pair[1] - pair[0], CADENCE_MS);
        }
    }

    #[test]
    fn claim_local_context_end_accepts_the_seed_to_first_on_grid_catch_up() {
        // LUM-0192 cause 3: `LocalContextClock` seeds a session's first
        // context off the cadence grid (2 s at the shipping 4 s default) and
        // resumes the un-shifted grid from the next tick on. The
        // seed-to-first-on-grid gap (2 s here) is narrower than the 4 s
        // cadence this gate otherwise requires; it must be accepted anyway —
        // the clock's own cursor has already moved past that value, so
        // refusing it would leave [2_000, 4_000) uncovered for the rest of
        // the session, not merely skip one tick.
        let buffer = LiveTranscriptBuffer::new("m-claim-seed-catch-up".into());
        assert!(buffer.claim_local_context_end(2_000));
        assert!(buffer.claim_local_context_end(4_000));
        assert_eq!(
            buffer.last_local_context_end_ms.load(Ordering::Relaxed),
            4_000
        );
    }

    #[test]
    fn claim_local_context_end_still_refuses_a_sub_cadence_gap_from_an_on_grid_end() {
        // The exception above is an exact-value match, not "`observed` is
        // off the cadence grid": once the frontier is itself ON the grid
        // (4_000, a multiple of the 4 s cadence), a too-close next claim
        // (6_000, only 2 s later) is refused exactly as before this fix —
        // the LUM-0163 guarantee this gate holds for every claim except the
        // one named seed transition.
        let buffer = LiveTranscriptBuffer::new("m-claim-on-grid-too-soon".into());
        assert!(buffer.claim_local_context_end(4_000));
        assert!(!buffer.claim_local_context_end(6_000));
        assert_eq!(
            buffer.last_local_context_end_ms.load(Ordering::Relaxed),
            4_000,
            "a refused claim must not move the frontier"
        );
        assert!(buffer.claim_local_context_end(8_000));
    }

    #[test]
    fn claim_local_context_end_never_rewinds_for_a_stale_or_duplicate_claim() {
        // Monotonic frontier, preserved through the seed exception: a claim
        // that does not strictly advance the frontier is refused regardless
        // of whether the observed end is the seed or already on the grid.
        let buffer = LiveTranscriptBuffer::new("m-claim-monotonic".into());
        assert!(buffer.claim_local_context_end(2_000));
        assert!(
            !buffer.claim_local_context_end(2_000),
            "duplicate of the seed"
        );
        assert!(
            !buffer.claim_local_context_end(1_000),
            "stale, before the seed"
        );
        assert!(buffer.claim_local_context_end(4_000));
        assert!(
            !buffer.claim_local_context_end(4_000),
            "duplicate of an on-grid end"
        );
        assert!(
            !buffer.claim_local_context_end(3_000),
            "stale, before the on-grid frontier"
        );
    }

    #[test]
    fn claim_local_context_end_exception_is_inert_for_an_arbitrary_off_grid_frontier() {
        // The exact-value match means only the ONE (seed, first-on-grid-end)
        // pair `LocalContextClock` can ever produce is exempt. An arbitrary
        // off-grid frontier from some other source (`final_acoustic_wakeup`'s
        // vendor-final path claims on this exact frontier while the
        // audio-clock scheduler is not yet active, and a vendor final's end
        // need not land on any cadence multiple) does not itself unlock a
        // sub-cadence next claim — only landing on the recognised seed value
        // does.
        let buffer = LiveTranscriptBuffer::new("m-claim-arbitrary-off-grid".into());
        assert!(buffer.claim_local_context_end(1_500));
        assert!(
            !buffer.claim_local_context_end(3_000),
            "1_500 is off-grid but is not the recognised seed value, so the \
             full-cadence rule still applies"
        );
        assert!(buffer.claim_local_context_end(5_500));
    }

    #[test]
    fn local_first_window_backfills_short_vendor_fragments_without_phantom_speakers() {
        // LUM-0103 native VoxConverse reproduction shape: five provider rows
        // (including 600/1020/60 ms fragments) cover three physical speakers.
        // Once rolling local evidence lands, every row in the window must move
        // off its provisional vendor cluster and the UI projection must settle
        // at exactly the three acoustic owners.
        let b = LiveTranscriptBuffer::new("m-local-window".into());
        b.set_local_first(true);

        let c1 = b
            .assign_turn_acoustically(&[1.0, 0.0, 0.0, 0.0])
            .expect("speaker 1");
        let c2 = b
            .assign_turn_acoustically(&[0.0, 1.0, 0.0, 0.0])
            .expect("speaker 2");
        let c3 = b
            .assign_turn_acoustically(&[0.0, 0.0, 1.0, 0.0])
            .expect("speaker 3");

        for (start, end, label) in [
            (0, 12_480, "V1"),
            (13_200, 13_800, "V2"),
            (14_100, 15_120, "V3"),
            (15_900, 15_960, "V4"),
            (16_200, 26_040, "V5"),
        ] {
            let _ = b.push_final_segment(start, end, label.into(), None, None, Some(label));
        }
        assert!(
            b.snapshot_speakers_for_ui().is_empty(),
            "local-first must never originate provisional provider identities"
        );

        b.record_local_speaker_segment(0, 14_270, c1.clone());
        b.record_local_speaker_segment(13_900, 15_880, c2.clone());
        b.record_local_speaker_segment(15_710, 26_060, c3.clone());
        let (owners, reassigned) = b.attribute_segments_to_local_speakers_in_range(0, 26_040);

        assert_eq!(owners.len(), 3);
        assert_eq!(reassigned, 5);
        let segments = b.snapshot_segments();
        let distinct: HashSet<_> = segments
            .iter()
            .filter_map(|segment| segment.speaker_id.as_deref())
            .collect();
        assert_eq!(distinct.len(), 3);
        assert!(segments.iter().all(|segment| {
            segment.speaker_update_reason.as_deref() == Some("local_first_window")
        }));
        assert_eq!(
            b.snapshot_speakers_for_ui().len(),
            3,
            "vendor-only clusters have no row evidence and stay hidden"
        );
    }

    #[test]
    fn local_timeline_rewrites_orphan_after_speaker_merge() {
        // LUM-0103 / local-first: engine merges remove an orphan cluster and
        // reassign existing transcript rows. The local speaker timeline must be
        // canonicalized too, or future finals overlapping an old local span can
        // resurrect the merged-away speaker id and make live assignment flicker.
        let b = LiveTranscriptBuffer::new("m-local-merge".into());
        let (r1, _) = b.push_final_segment(0, 1000, "one".into(), None, None, Some("S1"));
        let s1 = r1.speaker_id.expect("S1 cluster");
        let _ = b.observe_turn_embedding_for_label("S1", &[1.0, 0.0, 0.0, 0.0]);

        let (r2, _) = b.push_final_segment(1000, 2000, "two".into(), None, None, Some("S2"));
        let s2 = r2.speaker_id.expect("S2 cluster");
        assert_ne!(s1, s2);
        let _ = b.observe_turn_embedding_for_label("S2", &[0.98, 0.05, 0.1, 0.05]);

        b.record_local_speaker_segment(1000, 2000, s2.clone());
        assert_eq!(b.local_speaker_at(1200, 1800).as_deref(), Some(s2.as_str()));

        assert!(
            b.consolidate_speaker_clusters(),
            "same-voice sparse clusters consolidate"
        );
        assert_eq!(
            b.local_speaker_at(1200, 1800).as_deref(),
            Some(s1.as_str()),
            "local timeline span was rewritten to the canonical cluster"
        );
    }

    #[test]
    fn push_segment_with_label_creates_speaker_once() {
        let b = LiveTranscriptBuffer::new("m1".into());
        let (_, n1) = b.push_final_segment(0, 100, "a".into(), Some("en".into()), None, Some("S1"));
        let (_, n2) =
            b.push_final_segment(100, 200, "b".into(), Some("en".into()), None, Some("S1"));
        assert!(n1);
        assert!(!n2);
        assert_eq!(b.snapshot_speakers().len(), 1);
        assert_eq!(b.snapshot_segments().len(), 2);
        assert_eq!(
            b.snapshot_segments()[0].speaker_id,
            b.snapshot_segments()[1].speaker_id
        );
    }

    #[test]
    fn snapshot_segments_since_respects_cursor() {
        let b = LiveTranscriptBuffer::new("m1".into());
        let (r1, _) = b.push_final_segment(0, 100, "a".into(), Some("en".into()), None, None);
        std::thread::sleep(std::time::Duration::from_millis(2));
        let _ = b.push_final_segment(100, 200, "b".into(), Some("en".into()), None, None);
        let since = b.snapshot_segments_since(r1.created_at);
        assert_eq!(since.len(), 1);
        assert_eq!(since[0].text, "b");
    }

    #[test]
    fn segments_are_capped() {
        let b = LiveTranscriptBuffer::new("m-cap".into());
        for i in 0..(MAX_SEGMENTS_IN_MEMORY + 10) {
            let txt = format!("seg-{i}");
            let _ =
                b.push_final_segment(i as i64, i as i64 + 1, txt, Some("en".into()), None, None);
        }
        let segs = b.snapshot_segments();
        assert_eq!(segs.len(), MAX_SEGMENTS_IN_MEMORY);
        assert_eq!(segs.first().map(|s| s.text.as_str()), Some("seg-10"));
        let last_expected = format!("seg-{}", MAX_SEGMENTS_IN_MEMORY + 9);
        assert_eq!(
            segs.last().map(|s| s.text.as_str()),
            Some(last_expected.as_str())
        );
    }

    #[test]
    fn apply_name_updates_buffer_speaker() {
        let b = LiveTranscriptBuffer::new("m-live".into());
        let (row, _) =
            b.push_final_segment(0, 100, "a".into(), Some("en".into()), None, Some("S1"));
        let sid = row.speaker_id.expect("sid");
        assert_eq!(
            b.apply_speaker_name_if_in_buffer(&sid, "Pat"),
            Some("m-live".into())
        );
        let sp = b.snapshot_speakers();
        assert_eq!(sp.len(), 1);
        assert_eq!(sp[0].name.as_deref(), Some("Pat"));
        assert_eq!(sp[0].match_source, "manual");
    }

    #[test]
    fn speaker_id_by_label_returns_uuid_after_first_final() {
        let b = LiveTranscriptBuffer::new("m-lookup".into());
        assert_eq!(b.speaker_id_by_label("S1"), None);
        assert_eq!(b.speaker_id_by_label(""), None);
        let (row, _) =
            b.push_final_segment(0, 100, "hi".into(), Some("en".into()), None, Some("S1"));
        let sid = row.speaker_id.expect("speaker assigned");
        assert_eq!(b.speaker_id_by_label("S1").as_deref(), Some(sid.as_str()));
        assert_eq!(b.speaker_id_by_label("S2"), None);
    }

    #[test]
    fn recognition_touches_segments_for_resync() {
        let b = LiveTranscriptBuffer::new("m-vp".into());
        let (row, _) =
            b.push_final_segment(0, 100, "hello".into(), Some("en".into()), None, Some("S1"));
        assert!(b.apply_voice_profile_recognition_for_label(
            "S1",
            "vp-1",
            "Alice",
            RecognitionSource::PrintOverlap,
        ));
        let sp = b.snapshot_speakers();
        assert_eq!(sp[0].name.as_deref(), Some("Alice"));
        assert_eq!(sp[0].voice_profile_id.as_deref(), Some("vp-1"));
        assert_eq!(sp[0].match_source, "voice_library");
        let segs = b.snapshot_segments();
        assert_eq!(
            segs[0].speaker_update_reason.as_deref(),
            Some("voice_library_live")
        );
        assert_eq!(segs[0].speaker_id, row.speaker_id);
    }

    #[test]
    fn recognition_collision_merge_reassigns_segments() {
        // Alice spoke as S1 (recognized); label churn re-tags her as S4.
        // The wire-echo collision must fold S4's segments into S1's cluster.
        let b = LiveTranscriptBuffer::new("m-merge".into());
        let (r1, _) = b.push_final_segment(0, 100, "a".into(), None, None, Some("S1"));
        assert!(b.apply_voice_profile_recognition_for_label(
            "S1",
            "vp-alice",
            "Alice",
            RecognitionSource::WireEcho,
        ));
        let (r2, _) = b.push_final_segment(100, 200, "b".into(), None, None, Some("S4"));
        assert_ne!(r1.speaker_id, r2.speaker_id);
        assert!(b.apply_voice_profile_recognition_for_label(
            "S4",
            "vp-alice",
            "Alice",
            RecognitionSource::WireEcho,
        ));
        let segs = b.snapshot_segments();
        assert_eq!(segs[0].speaker_id, segs[1].speaker_id);
        assert_eq!(b.snapshot_speakers().len(), 1);
        // Future S4 words land on the canonical cluster — no ghost row.
        let (r3, n3) = b.push_final_segment(200, 300, "c".into(), None, None, Some("S4"));
        assert!(!n3);
        assert_eq!(r3.speaker_id, segs[0].speaker_id);
    }

    #[test]
    fn consolidation_reassigns_orphan_segments() {
        let b = LiveTranscriptBuffer::new("m-consolidate".into());
        let (r1, _) = b.push_final_segment(0, 100, "a".into(), None, None, Some("S1"));
        let s1 = r1.speaker_id.expect("s1");
        let _ = b.observe_prints_for_label("S1", &["p1".into(), "p2".into(), "p3".into()]);
        assert!(b.apply_voice_profile_recognition_for_label(
            "S1",
            "vp-alice",
            "Alice",
            RecognitionSource::PrintOverlap,
        ));
        std::thread::sleep(std::time::Duration::from_millis(2));
        let (r2, _) = b.push_final_segment(100, 200, "b".into(), None, None, Some("S3"));
        let s3 = r2.speaker_id.expect("s3");
        assert_ne!(s1, s3);
        let _ =
            b.observe_prints_for_label("S3", &["p1".into(), "p2".into(), "p3".into(), "p4".into()]);
        assert!(b.consolidate_speaker_clusters());
        let segs = b.snapshot_segments();
        assert_eq!(segs[0].speaker_id.as_deref(), Some(s1.as_str()));
        assert_eq!(segs[1].speaker_id.as_deref(), Some(s1.as_str()));
        assert_eq!(b.snapshot_speakers().len(), 1);
    }

    /// Reproduces the owner's live report (2026-08-12): "Speaker firstly
    /// identified correctly but then it auto corrected and puts under
    /// previous speaker instead of the correct / actual newly identified
    /// one."
    ///
    /// `find_consolidation_candidate` (speaker_engine/mod.rs) ranks two
    /// Anonymous clusters as tied and then keeps whichever has the EARLIER
    /// `created_at` as canonical, unconditionally — the tie-break never
    /// looks at which side has more finalized rows, more spoken duration, or
    /// more embedding observations. So when two distinct, already-correctly
    /// -attributed speakers' acoustic centroids drift across the match
    /// threshold (the ordinary false-positive risk `MIN_ACOUSTIC_COSINE_FOR_MATCH`'s
    /// own calibration doc describes), the speaker who talked SECOND is the
    /// one erased, even when they have STRICTLY MORE evidence on screen than
    /// the speaker who talked first: every one of their already-correct rows
    /// is silently rewritten to the first speaker's id and stamped with an
    /// auto-heal `speaker_update_reason`, which is exactly the reason the
    /// frontend's "auto-corrected" marker (`AUTO_HEAL_REASONS` in
    /// apps/desktop/src/lib/transcript.ts) fires on.
    #[test]
    fn consolidation_relabels_a_correctly_identified_new_speaker_to_the_previous_one() {
        let b = LiveTranscriptBuffer::new("m-heal-overwrites-correct".into());

        // Speaker 1 (becomes the "previous speaker"): one short final, and
        // just enough acoustic authority (2 folded observations) to
        // participate in consolidation at all.
        let (r1, _) = b.push_final_segment(0, 1_000, "hi".into(), None, None, Some("S1"));
        let s1 = r1.speaker_id.expect("s1 cluster");
        assert!(b
            .observe_turn_embedding_for_label("S1", &[1.0, 0.0, 0.0, 0.0])
            .is_some());
        assert!(b
            .observe_turn_embedding_for_label("S1", &[1.0, 0.0, 0.0, 0.0])
            .is_some());

        // Speaker 2 (the "actual newly identified" speaker): a new label, so
        // a fresh, distinct cluster from turn one — correctly attributed —
        // and given MORE evidence than speaker 1: three finals covering more
        // speech than speaker 1 ever produced.
        let (r2, _) = b.push_final_segment(
            1_000,
            3_500,
            "actually here is my point".into(),
            None,
            None,
            Some("S2"),
        );
        let s2 = r2.speaker_id.expect("s2 cluster");
        assert_ne!(s1, s2, "a new label must originate its own cluster");
        let _ = b.push_final_segment(
            3_500,
            6_000,
            "continuing at some length".into(),
            None,
            None,
            Some("S2"),
        );
        let _ = b.push_final_segment(
            6_000,
            8_500,
            "and finishing the thought".into(),
            None,
            None,
            Some("S2"),
        );

        // cosine([1,0,0,0], [0.6,0.8,0,0]) == 0.6: above the 0.40 match
        // threshold and above the 0.30 distinct floor, modelling two
        // centroids that drift into an acoustic false-positive match without
        // needing real audio to demonstrate the tie-break defect below.
        assert!(b
            .observe_turn_embedding_for_label("S2", &[0.6, 0.8, 0.0, 0.0])
            .is_some());
        assert!(b
            .observe_turn_embedding_for_label("S2", &[0.6, 0.8, 0.0, 0.0])
            .is_some());

        // Before consolidation: attribution is correct. Speaker 2's three
        // rows carry their own identity, distinct from speaker 1.
        let before = b.snapshot_segments();
        assert_eq!(before[1].speaker_id.as_deref(), Some(s2.as_str()));
        assert_eq!(before[2].speaker_id.as_deref(), Some(s2.as_str()));
        assert_eq!(before[3].speaker_id.as_deref(), Some(s2.as_str()));
        assert_eq!(
            b.snapshot_speakers().len(),
            2,
            "two distinct, correctly-attributed speakers before consolidation"
        );

        // The live embedding worker calls this after every turn
        // (embedding_worker.rs, "Acoustic consolidation (LUM-0070)"), so this
        // models an ordinary mid-meeting tick, not an artificial trigger.
        assert!(
            b.consolidate_speaker_clusters(),
            "the acoustic match above threshold must fire a consolidation"
        );

        let after = b.snapshot_segments();

        // EXPECTED (correct) behaviour: a merge between two already-correct
        // identities must not erase the side with as much or more evidence.
        // Speaker 2 had 3 rows / more spoken duration to speaker 1's 1 row,
        // and identical embedding authority (2 observations each), so if
        // anyone's rows move, it should be speaker 1's single "hi" — not
        // speaker 2's three already-correct rows.
        //
        // ACTUAL (defect): `find_consolidation_candidate`'s tie-break
        // (speaker_engine/mod.rs) keeps whichever Anonymous cluster has the
        // EARLIER `created_at` as canonical, full stop — it never consults
        // row count, duration, or embedding strength. Speaker 1 spoke first,
        // so speaker 1 wins regardless of speaker 2's stronger evidence, and
        // `reassign_all_segments_from_speaker` (live_transcript_buffer.rs)
        // then unconditionally rewrites every one of speaker 2's rows. This
        // assertion fails on that code today: row 2 ("actually here is my
        // point"), correctly speaker 2 before the call, comes back as
        // speaker 1 — the previous speaker — after it.
        assert_eq!(
            after[1].speaker_id.as_deref(),
            Some(s2.as_str()),
            "row 2 (\"actually here is my point\") was correctly attributed to the NEW \
             speaker {s2} and had MORE evidence than speaker {s1} (3 rows vs. 1, more \
             duration), yet after consolidate_speaker_clusters() it became {:?} — the \
             PREVIOUS speaker, whose only advantage was speaking first. This is the \
             owner's report: a speaker identified correctly gets auto-corrected onto the \
             previous speaker instead of staying the correct, newly identified one.",
            after[1].speaker_id.as_deref()
        );
        assert_eq!(
            after[2].speaker_id.as_deref(),
            Some(s2.as_str()),
            "row 3 (\"continuing at some length\") was correctly speaker {s2} and should \
             stay speaker {s2}; it became {:?} instead",
            after[2].speaker_id.as_deref()
        );
        assert_eq!(
            after[3].speaker_id.as_deref(),
            Some(s2.as_str()),
            "row 4 (\"and finishing the thought\") was correctly speaker {s2} and should \
             stay speaker {s2}; it became {:?} instead",
            after[3].speaker_id.as_deref()
        );
    }

    /// Narrower companion to the reproduction above, isolating the exact
    /// case the `find_consolidation_candidate` evidence-aware tie-break
    /// fix (speaker_engine/mod.rs) actually resolves. The test above
    /// deliberately holds both sides at IDENTICAL embedding authority (2
    /// observations each) to document the row-count/duration gap the fix
    /// does not close; this fixture instead gives the later-created,
    /// correctly-identified speaker STRICTLY MORE folded embedding
    /// observations than the earlier one — the one signal
    /// `embedding_count` can actually see — so a passing run here is real
    /// evidence the fix works, not just that the other test's assertions
    /// happen to already hold.
    #[test]
    fn consolidation_keeps_the_better_evidenced_speaker_on_an_embedding_count_tie() {
        let b = LiveTranscriptBuffer::new("m-heal-evidence-tiebreak".into());

        // Speaker 1 (previous): bare minimum acoustic authority (2 folded
        // observations, the floor for `both_authority`).
        let (r1, _) = b.push_final_segment(0, 1_000, "hi".into(), None, None, Some("S1"));
        let s1 = r1.speaker_id.expect("s1 cluster");
        assert!(b
            .observe_turn_embedding_for_label("S1", &[1.0, 0.0, 0.0, 0.0])
            .is_some());
        assert!(b
            .observe_turn_embedding_for_label("S1", &[1.0, 0.0, 0.0, 0.0])
            .is_some());

        // Speaker 2 (the newly identified speaker): a fresh cluster from
        // turn one, correctly attributed, and given MORE folded embedding
        // observations than speaker 1 (4 vs 2).
        let (r2, _) = b.push_final_segment(
            1_000,
            2_000,
            "actually here is my point".into(),
            None,
            None,
            Some("S2"),
        );
        let s2 = r2.speaker_id.expect("s2 cluster");
        assert_ne!(s1, s2, "a new label must originate its own cluster");
        for _ in 0..4 {
            assert!(b
                .observe_turn_embedding_for_label("S2", &[0.6, 0.8, 0.0, 0.0])
                .is_some());
        }

        // cosine([1,0,0,0], [0.6,0.8,0,0]) == 0.6: same acoustic near-miss
        // as the reproduction above, above the 0.40 match threshold.
        let before = b.snapshot_segments();
        assert_eq!(before[0].speaker_id.as_deref(), Some(s1.as_str()));
        assert_eq!(before[1].speaker_id.as_deref(), Some(s2.as_str()));

        assert!(
            b.consolidate_speaker_clusters(),
            "the acoustic match above threshold must fire a consolidation"
        );

        let after = b.snapshot_segments();
        assert_eq!(
            after[1].speaker_id.as_deref(),
            Some(s2.as_str()),
            "speaker 2 had strictly more folded embedding observations (4 vs 2) than \
             speaker 1, so the evidence-aware tie-break must keep speaker 2 canonical \
             instead of defaulting to whichever cluster merely existed first"
        );
        assert_eq!(
            after[0].speaker_id.as_deref(),
            Some(s2.as_str()),
            "speaker 1's single, less-evidenced row should fold into speaker 2 instead"
        );
    }

    #[test]
    fn ui_snapshot_hides_ghosts_and_shows_active_partial() {
        let b = LiveTranscriptBuffer::new("m-ui".into());
        // Proactive cluster (prints arrived ahead of any words) stays hidden.
        let _ = b.observe_prints_for_label("S9", &["p9".into()]);
        assert!(b.snapshot_speakers_for_ui().is_empty());
        // Active partial counts as evidence immediately.
        let resolved = b.observe_partial_label("S1").expect("resolved");
        let ui = b.snapshot_speakers_for_ui();
        assert_eq!(ui.len(), 1);
        assert_eq!(ui[0].id, resolved.cluster_id);
        // Final commits → evidence flows from segments instead.
        let (row, _) = b.push_final_segment(0, 100, "hi".into(), None, None, Some("S1"));
        assert_eq!(
            row.speaker_id.as_deref(),
            Some(resolved.cluster_id.as_str())
        );
        assert_eq!(b.snapshot_speakers_for_ui().len(), 1);
    }

    #[test]
    fn ui_snapshot_marks_short_single_observation_startup_voice_provisional() {
        let b = LiveTranscriptBuffer::new("m-startup-provisional".into());
        // Playback can begin several seconds after Record. The gate is relative
        // to first speech, so this still counts as the startup hypothesis.
        // The owner Soniox replay produced one 2.58 s startup final before the
        // stable cluster took over. Keep the guard above that measured shape.
        let (segment, _) =
            b.push_final_segment(3_280, 5_860, "opening words".into(), None, None, None);
        let sid = b
            .assign_turn_acoustically(&[1.0, 0.0, 0.0, 0.0])
            .expect("startup acoustic cluster");
        assert!(b.assign_segment_speaker(&segment.id, &sid, "local_first"));

        let first = b.snapshot_speakers_for_ui();
        assert_eq!(first.len(), 1);
        assert_eq!(first[0].match_source, "provisional");

        // Overlapping windows from the SAME transcript turn are not independent
        // confirmation. This is the exact warm-up split seen in the owner video.
        assert_eq!(
            b.assign_turn_acoustically(&[1.0, 0.0, 0.0, 0.0]),
            Some(sid.clone())
        );
        assert_eq!(b.snapshot_speakers_for_ui()[0].match_source, "provisional");

        // Several finalized observations confirm that this is not one wide,
        // mixed provider boundary.
        let (followup, _) =
            b.push_final_segment(6_000, 8_100, "more words".into(), None, None, None);
        assert!(b.assign_segment_speaker(&followup.id, &sid, "local_first"));
        let (third, _) = b.push_final_segment(8_100, 9_000, "confirmed".into(), None, None, None);
        assert!(b.assign_segment_speaker(&third.id, &sid, "local_first"));
        let confirmed = b.snapshot_speakers_for_ui();
        assert_eq!(confirmed[0].match_source, "unknown");
    }

    #[test]
    fn a_short_single_speaker_meeting_numbers_its_only_voice() {
        // Mirrors a live background-lane session (LUM-0192, 2026-08-21): an
        // 8 s fixture produced two finals — 2.9 s and 4.1 s, a 180 ms gap —
        // which sits under three finals, under the per-final floor, and under
        // the 8 s contiguous bar, so the meeting's only speaker read
        // "Unknown speaker" on every line forever. With no second identity in
        // the room, provisionality protects nobody: inventing an extra
        // participant or migrating rows to the wrong person both need a
        // second hypothesis to exist.
        let b = LiveTranscriptBuffer::new("m-sole-voice".into());
        let (first, _) =
            b.push_final_segment(600, 3_480, "angry with himself".into(), None, None, None);
        let sid = b
            .assign_turn_acoustically(&[1.0, 0.0, 0.0, 0.0])
            .expect("acoustic hypothesis");
        assert!(b.assign_segment_speaker(&first.id, &sid, "local_first"));
        let (second, _) = b.push_final_segment(
            3_660,
            7_800,
            "water under the bridge".into(),
            None,
            None,
            None,
        );
        assert!(b.assign_segment_speaker(&second.id, &sid, "local_first"));

        let rows = b.snapshot_speakers_for_ui();
        assert_eq!(rows.len(), 1);
        assert_eq!(
            rows[0].match_source, "unknown",
            "the only voice of a meeting with real coverage must be numbered, not provisional"
        );
    }

    #[test]
    fn sole_voice_promotion_still_needs_the_ordinary_speech_floor() {
        // A lone blip must not become a participant merely because nobody
        // else spoke: the sole-voice route reuses the existing 5 s floor.
        let b = LiveTranscriptBuffer::new("m-sole-blip".into());
        let (only, _) = b.push_final_segment(600, 3_480, "brief".into(), None, None, None);
        let sid = b
            .assign_turn_acoustically(&[1.0, 0.0, 0.0, 0.0])
            .expect("acoustic hypothesis");
        assert!(b.assign_segment_speaker(&only.id, &sid, "local_first"));
        assert_eq!(b.snapshot_speakers_for_ui()[0].match_source, "provisional");
    }

    #[test]
    fn a_sole_thin_library_name_still_earns_its_budget() {
        // The sole-voice route numbers a bare placeholder only. It must not
        // shortcut LUM-0231: printing a real person's name off one thin
        // observation is the higher-stakes claim whatever the roster size.
        let b = LiveTranscriptBuffer::new("m-sole-thin-library".into());
        b.load_profile_embeddings(vec![("vp-host".into(), vec![1.0, 0.0, 0.0, 0.0])]);
        b.load_profile_names(vec![("vp-host".into(), "Gitlab Host".into())]);
        let (first, _) =
            b.push_final_segment(600, 3_480, "hi there".into(), None, None, Some("S1"));
        assert!(first.speaker_id.is_some());
        let (second, _) =
            b.push_final_segment(3_660, 7_800, "more words".into(), None, None, Some("S1"));
        assert!(second.speaker_id.is_some());
        let _ = b.observe_turn_embedding_for_label("S1", &[1.0, 0.0, 0.0, 0.0]);
        let rec = b
            .try_acoustic_recognition_for_label("S1")
            .expect("named on the thin single observation");
        assert_eq!(rec.name, "Gitlab Host");
        assert_eq!(
            b.snapshot_speakers_for_ui()[0].match_source,
            "provisional",
            "sole-voice numbering must not shortcut a below-authority library name"
        );
    }

    /// The other side of LUM-0231, added by LUM-0245. Its rule was written for
    /// a matcher that could name the wrong enrolled person off one short
    /// embedding, and that is still the absolute-cosine fallback — which is why
    /// the test below is unchanged. It is measurably not the cohort-normalised
    /// path, and holding THAT behind a placeholder's evidence budget is what a
    /// reader experiences as "the name I enrolled shows as Unknown speaker for
    /// ten seconds".
    ///
    /// With a roster big enough to estimate a noise floor, a recognised person
    /// prints at once. The name stays revisable, and `withdraw_refuted_auto_name`
    /// takes it back if later audio stops supporting it.
    #[test]
    fn a_normalised_library_match_prints_at_once_on_a_real_roster() {
        let b = LiveTranscriptBuffer::new("m-normalised-library".into());
        // A roster large enough for the cohort path to run, and — this is the
        // part a tidier fixture gets wrong — with REAL spread among the
        // impostors. Voices that all score exactly 0.0 against the target have
        // zero standard deviation, and `cohort_z_score` correctly refuses to
        // divide by that, so a too-clean library silently falls back to the
        // absolute path and tests the wrong branch.
        let mut library = vec![("vp-host".to_string(), vec![1.0, 0.0, 0.0, 0.0])];
        for (i, v) in [
            [0.05, 0.998, 0.0, 0.0],
            [0.12, 0.0, 0.992, 0.0],
            [0.08, 0.0, 0.0, 0.996],
            [0.15, 0.7, 0.7, 0.0],
            [0.02, 0.707, 0.0, 0.707],
            [0.19, 0.0, 0.69, 0.69],
        ]
        .into_iter()
        .enumerate()
        {
            library.push((format!("vp-other-{i}"), v.to_vec()));
        }
        b.load_profile_embeddings(library);
        b.load_profile_names(vec![("vp-host".into(), "Gitlab Host".into())]);

        let (segment, _) =
            b.push_final_segment(0, 1_200, "hi there".into(), None, None, Some("S1"));
        assert!(segment.speaker_id.is_some());

        // ONE observation — nowhere near the placeholder evidence budget.
        let _ = b.observe_turn_embedding_for_label("S1", &[1.0, 0.0, 0.0, 0.0]);
        let rec = b
            .try_acoustic_recognition_for_label("S1")
            .expect("named on the thin single observation");
        assert_eq!(rec.name, "Gitlab Host");

        let ui = b.snapshot_speakers_for_ui();
        assert_eq!(ui.len(), 1);
        assert_eq!(
            ui[0].match_source, "voice_library",
            "a recognised person must not wait behind a placeholder's evidence \
             budget when the match was measured against a real roster"
        );
    }

    #[test]
    fn library_match_below_authority_stays_provisional_until_evidence_budget_is_met() {
        // LUM-0231: it used to take LESS evidence to print a real enrolled
        // person's name than a bare "Speaker N" placeholder — the LUM-0073
        // single-observation shortcut names a cluster off one short, noisy
        // embedding, and the printing gate let it straight through because
        // the row already carried a name. A below-authority library match
        // must earn the SAME evidence budget a placeholder earns before it
        // is shown, and until then it renders unattributed (provisional).
        let b = LiveTranscriptBuffer::new("m-thin-library".into());
        b.load_profile_embeddings(vec![("vp-host".into(), vec![1.0, 0.0, 0.0, 0.0])]);
        b.load_profile_names(vec![("vp-host".into(), "Gitlab Host".into())]);
        let (segment, _) =
            b.push_final_segment(0, 1_200, "hi there".into(), None, None, Some("S1"));
        assert!(segment.speaker_id.is_some());

        // ONE observation, confidently matching vp-host (cos ~1.0) — clears
        // the LUM-0073 single-obs bar and names immediately at the engine
        // layer, same as before this fix.
        let _ = b.observe_turn_embedding_for_label("S1", &[1.0, 0.0, 0.0, 0.0]);
        let rec = b
            .try_acoustic_recognition_for_label("S1")
            .expect("named on the thin single observation");
        assert_eq!(rec.name, "Gitlab Host");

        // But it must not PRINT yet: 1.2 s / one final is nowhere near the
        // evidence budget (5 s across 3 finals, or 8 s sustained).
        let ui = b.snapshot_speakers_for_ui();
        assert_eq!(ui.len(), 1);
        assert_eq!(
            ui[0].match_source, "provisional",
            "a below-authority library name must render as unattributed until \
             the evidence budget a placeholder would need is met"
        );
    }

    #[test]
    fn library_match_at_authority_prints_immediately_no_lag_regression() {
        // The regression LUM-0073 fixed, and LUM-0231 must not reintroduce:
        // once a cluster's acoustic match is at or above authority
        // (embedding_count >= 2 by the time it is named), the library name
        // keeps showing immediately — no waiting on the same evidence budget
        // a genuine placeholder needs. The below-authority provisional gate
        // is scoped to the LUM-0073 single-observation window only.
        let b = LiveTranscriptBuffer::new("m-authority-library".into());
        b.load_profile_embeddings(vec![("vp-host".into(), vec![1.0, 0.0, 0.0, 0.0])]);
        b.load_profile_names(vec![("vp-host".into(), "Gitlab Host".into())]);
        let (segment, _) =
            b.push_final_segment(0, 1_200, "hi there".into(), None, None, Some("S1"));
        assert!(segment.speaker_id.is_some());

        // TWO observations land before the first recognition attempt, so the
        // cluster is already authority-grade (not the single-obs shortcut)
        // the moment it is named — same one short final as the thin case.
        let _ = b.observe_turn_embedding_for_label("S1", &[1.0, 0.0, 0.0, 0.0]);
        let _ = b.observe_turn_embedding_for_label("S1", &[0.98, 0.05, 0.1, 0.05]);
        let rec = b
            .try_acoustic_recognition_for_label("S1")
            .expect("named at authority");
        assert_eq!(rec.name, "Gitlab Host");

        let ui = b.snapshot_speakers_for_ui();
        assert_eq!(ui.len(), 1);
        assert_eq!(
            ui[0].match_source, "voice_library",
            "a match already at authority must print immediately, exactly as before this fix"
        );
        assert_eq!(ui[0].name.as_deref(), Some("Gitlab Host"));
    }

    #[test]
    fn ui_snapshot_keeps_short_single_turn_voice_provisional_later_in_meeting() {
        let b = LiveTranscriptBuffer::new("m-later-brief".into());
        let (opening, _) =
            b.push_final_segment(1_000, 4_000, "opening speaker".into(), None, None, None);
        let opening_sid = b
            .assign_turn_acoustically(&[1.0, 0.0, 0.0, 0.0])
            .expect("opening acoustic cluster");
        assert!(b.assign_segment_speaker(&opening.id, &opening_sid, "local_first"));
        let (segment, _) =
            b.push_final_segment(8_000, 9_000, "brief reply".into(), None, None, None);
        let sid = b
            .assign_turn_acoustically(&[0.0, 1.0, 0.0, 0.0])
            .expect("later acoustic cluster");
        assert!(b.assign_segment_speaker(&segment.id, &sid, "local_first"));

        let rows = b.snapshot_speakers_for_ui();
        assert_eq!(rows.len(), 2);
        let later = rows.iter().find(|row| row.id == sid).expect("later voice");
        assert_eq!(later.match_source, "provisional");

        let (confirmation, _) =
            b.push_final_segment(12_000, 16_000, "confirmed reply".into(), None, None, None);
        assert!(b.assign_segment_speaker(&confirmation.id, &sid, "local_first"));
        let (third, _) = b.push_final_segment(16_000, 17_000, "one more".into(), None, None, None);
        assert!(b.assign_segment_speaker(&third.id, &sid, "local_first"));
        assert_eq!(
            b.assign_turn_acoustically(&[0.0, 1.0, 0.0, 0.0]),
            Some(sid.clone())
        );
        let confirmed = b.snapshot_speakers_for_ui();
        assert_eq!(
            confirmed
                .iter()
                .find(|row| row.id == sid)
                .unwrap()
                .match_source,
            "unknown"
        );
    }

    #[test]
    fn ui_snapshot_keeps_two_sparse_brief_turns_provisional() {
        let b = LiveTranscriptBuffer::new("m-brief-repeat".into());
        let embedding = [0.0, 1.0, 0.0, 0.0];
        let sid = b
            .assign_turn_acoustically(&embedding)
            .expect("brief acoustic cluster");

        for (start, end, text) in [
            (2_000, 3_500, "first brief answer"),
            (12_000, 13_500, "second brief answer"),
        ] {
            let (segment, _) = b.push_final_segment(start, end, text.into(), None, None, None);
            assert!(b.assign_segment_speaker(&segment.id, &sid, "local_first"));
            assert_eq!(b.assign_turn_acoustically(&embedding), Some(sid.clone()));
        }

        let speaker = b
            .snapshot_speakers_for_ui()
            .into_iter()
            .find(|speaker| speaker.id == sid)
            .expect("brief repeating voice");
        assert_eq!(speaker.match_source, "provisional");
        let document = crate::db::transcript_document::transcript_json_from_live_buffer(
            &b,
            "brief-repeat-test",
        )
        .expect("project brief repeat")
        .expect("brief repeat document");
        assert_eq!(document.speakers.len(), 1);
        assert_eq!(document.speakers[0].id, sid);
        assert_eq!(document.speakers[0].match_source, "provisional");
        assert!(document
            .segments
            .iter()
            .all(|segment| segment.speaker_id.as_deref() == Some(sid.as_str())));
    }

    // --- LUM-0206/LUM-0161/LUM-0103 promotion-gate corroboration (U3): a
    // cluster whose only evidence is padded windows can never reach
    // `embedding_count >= MIN_EMBEDDING_OBSERVATIONS_FOR_AUTHORITY` (padded
    // windows never teach, LUM-0192), so the escape hatch needs independent
    // evidence in place of the second observation. See
    // `record_cannot_link_corroboration` and `cluster_is_acoustically_distinct`.

    #[test]
    fn cluster_is_acoustically_distinct_requires_the_cannot_link_verdict_when_observations_stay_at_one(
    ) {
        // Two clusters, each minted from exactly ONE embedding and maximally
        // distinct from each other (orthogonal, cosine 0 — well under
        // MAX_ACOUSTIC_COSINE_FOR_DISTINCT). Identical acoustic evidence on
        // both sides; the only difference between them is whether
        // `record_cannot_link_corroboration` was called. If distinctness
        // alone were enough, both would clear the gate — which is exactly the
        // LUM-0103 over-detection this counter-check exists to catch.
        let b = LiveTranscriptBuffer::new("m-cannot-link-vs-plain".into());

        let (uncorroborated, _) =
            b.push_final_segment(0, 400, "brief, no verdict".into(), None, None, None);
        let uncorroborated_sid = b
            .assign_turn_acoustically(&[1.0, 0.0, 0.0, 0.0])
            .expect("uncorroborated cluster");
        assert!(b.assign_segment_speaker(&uncorroborated.id, &uncorroborated_sid, "local_first"));

        let (corroborated, _) = b.push_final_segment(
            8_000,
            8_400,
            "brief, cannot-link verdict".into(),
            None,
            None,
            None,
        );
        let corroborated_sid = b
            .assign_turn_acoustically(&[0.0, 1.0, 0.0, 0.0])
            .expect("corroborated cluster");
        assert!(b.assign_segment_speaker(&corroborated.id, &corroborated_sid, "local_first"));
        b.record_cannot_link_corroboration(&corroborated_sid);

        let rows = b.snapshot_speakers_for_ui();
        let find = |id: &str| {
            rows.iter()
                .find(|row| row.id == id)
                .unwrap_or_else(|| panic!("row {id} present in {rows:?}"))
        };
        assert_eq!(
            find(&uncorroborated_sid).match_source,
            "provisional",
            "one embedding and NO cannot-link verdict must stay provisional however \
             acoustically distinct the single window looks — this is the LUM-0103 counter-check"
        );
        assert_ne!(
            find(&corroborated_sid).match_source,
            "provisional",
            "a genuine cannot-link verdict must clear the gate on one embedding — the \
             independent evidence `observations >= 2` was standing in for"
        );
    }

    #[test]
    fn unresolved_local_speaker_segment_is_recorded_as_evidence_but_never_answers_as_an_identity() {
        // The embedding worker calls this instead of dropping a padded span
        // outright when neither `attribute_turn_to_known_voice` nor
        // `attribute_turn_with_cannot_link` could name the speaker.
        let b = LiveTranscriptBuffer::new("m-unresolved-span".into());
        let known_sid = b
            .assign_turn_acoustically(&[1.0, 0.0, 0.0, 0.0])
            .expect("known cluster");
        b.record_local_speaker_segment(0, 2_000, known_sid.clone());
        b.record_unresolved_local_speaker_segment(2_000, 2_800);
        b.record_local_speaker_segment(2_800, 5_000, known_sid.clone());

        // A no-op `record_unresolved_local_speaker_segment` would satisfy
        // every assertion below this pair too (LUM-0206 review, 2026-08-12) —
        // these two are the ones only a real recording can pass: the span
        // must be observable as evidence somewhere, precisely where it was
        // recorded and nowhere else, even though it must never answer an
        // identity query.
        assert!(
            b.unresolved_local_speech_at(2_000, 2_800),
            "the unresolved span itself must be observable as evidence, or \
             nothing distinguishes a real recording from a no-op"
        );
        assert!(
            !b.unresolved_local_speech_at(0, 2_000),
            "the evidence store must not report a span where none was recorded"
        );

        assert_eq!(
            b.local_speaker_at(0, 2_000),
            Some(known_sid.clone()),
            "a real span before the unresolved one must still resolve"
        );
        assert_eq!(
            b.local_speaker_at(2_800, 5_000),
            Some(known_sid.clone()),
            "a real span after the unresolved one must still resolve"
        );
        assert_eq!(
            b.local_speaker_at(2_000, 2_800),
            None,
            "an unresolved span must never be handed back as if it were a real identity"
        );
        assert_eq!(
            b.local_range_evidence(2_000, 2_800),
            LocalRangeEvidence::None,
            "an unresolved span must not read as ambiguous, nor as a unique owner"
        );
    }

    #[test]
    fn overlapping_final_revisions_do_not_inflate_speaker_evidence() {
        let b = LiveTranscriptBuffer::new("m-overlapping-finals".into());
        let embedding = [1.0, 0.0, 0.0, 0.0];
        let sid = b
            .assign_turn_acoustically(&embedding)
            .expect("acoustic hypothesis");
        // A second voice pins the roster. With only one voice in the room the
        // sole-voice route (LUM-0192) would legitimately number this cluster,
        // which is not what this test is about: it guards the evidence math
        // against overlapping revisions wherever a real roster exists.
        let other = b
            .assign_turn_acoustically(&[0.0, 1.0, 0.0, 0.0])
            .expect("second acoustic hypothesis");
        let (other_seg, _) = b.push_final_segment(20_000, 21_000, "brief".into(), None, None, None);
        assert!(b.assign_segment_speaker(&other_seg.id, &other, "local_first"));

        for text in ["draft words", "revised words", "final words"] {
            let (segment, _) = b.push_final_segment(0, 6_000, text.into(), None, None, None);
            assert!(b.assign_segment_speaker(&segment.id, &sid, "local_first"));
        }

        let rows = b.snapshot_speakers_for_ui();
        let target = rows.iter().find(|row| row.id == sid).expect("target voice");
        assert_eq!(
            target.match_source, "provisional",
            "three copies of one long time span are still one evidence run"
        );
    }

    #[test]
    fn disconnected_fragments_do_not_become_one_sustained_turn() {
        let b = LiveTranscriptBuffer::new("m-disconnected-fragments".into());
        let sid = b
            .assign_turn_acoustically(&[1.0, 0.0, 0.0, 0.0])
            .expect("acoustic hypothesis");
        // A second voice pins the roster, as above: alone in the room this
        // cluster would be numbered by the sole-voice route (LUM-0192); the
        // sustained-turn rule this test guards applies to a real roster.
        let other = b
            .assign_turn_acoustically(&[0.0, 1.0, 0.0, 0.0])
            .expect("second acoustic hypothesis");
        let (other_seg, _) = b.push_final_segment(40_000, 41_000, "brief".into(), None, None, None);
        assert!(b.assign_segment_speaker(&other_seg.id, &other, "local_first"));

        for index in 0..2 {
            let start = index * 20_000;
            let (segment, _) = b.push_final_segment(
                start,
                start + 4_100,
                format!("fragment {index}"),
                None,
                None,
                None,
            );
            assert!(b.assign_segment_speaker(&segment.id, &sid, "local_first"));
        }

        let rows = b.snapshot_speakers_for_ui();
        let target = rows.iter().find(|row| row.id == sid).expect("target voice");
        assert_eq!(
            target.match_source, "provisional",
            "8.2 seconds across two disconnected fragments is not one sustained turn"
        );
    }

    #[test]
    fn two_separate_substantial_turns_confirm_a_local_speaker() {
        let b = LiveTranscriptBuffer::new("m-two-substantial-turns".into());
        let embedding = [1.0, 0.0, 0.0, 0.0];
        let sid = b
            .assign_turn_acoustically(&embedding)
            .expect("acoustic hypothesis");

        // Exact shape from the clean ElevenLabs three-reader replay: this
        // physical speaker has two independent 7+ second turns, but the vendor
        // emits only one final per turn.
        for (start_ms, end_ms) in [(699, 7_879), (26_319, 34_040)] {
            let (segment, _) = b.push_final_segment(
                start_ms,
                end_ms,
                "substantial turn".into(),
                None,
                None,
                None,
            );
            assert!(b.assign_segment_speaker(&segment.id, &sid, "local_first"));
            assert_eq!(b.assign_turn_acoustically(&embedding), Some(sid.clone()));
        }

        let speaker = b
            .snapshot_speakers_for_ui()
            .into_iter()
            .find(|speaker| speaker.id == sid)
            .expect("speaker projection");
        assert_eq!(speaker.match_source, "unknown");
    }

    #[test]
    fn live_speaker_promotion_waits_for_boundary_corrections_to_settle() {
        let b = LiveTranscriptBuffer::new("m-settled-evidence".into());
        b.set_local_first(true);
        b.activate_audio_clock_contexts();
        assert!(b.claim_local_context_end(8_000));

        let (segment, _) =
            b.push_final_segment(0, 8_000, "long boundary run".into(), None, None, None);
        let sid = b
            .assign_turn_acoustically(&[1.0, 0.0, 0.0, 0.0])
            .expect("acoustic hypothesis");
        assert!(b.assign_segment_speaker(&segment.id, &sid, "local_first"));
        assert_eq!(
            b.snapshot_speakers_for_ui()[0].match_source,
            "provisional",
            "fresh ownership must not reserve a speaker number before two future contexts can correct it"
        );

        assert!(b.claim_local_context_end(16_000));
        assert_eq!(b.snapshot_speakers_for_ui()[0].match_source, "unknown");
    }

    #[test]
    fn live_evidence_gate_rejects_wide_sparse_phantoms() {
        let b = LiveTranscriptBuffer::new("m-wide-sparse".into());

        let cases = [
            (
                [1.0, 0.0, 0.0, 0.0],
                vec![(0, 2_100), (2_100, 4_200), (4_200, 6_300)],
                true,
            ),
            ([0.0, 1.0, 0.0, 0.0], vec![(10_000, 18_000)], true),
            (
                [0.0, 0.0, 1.0, 0.0],
                vec![(30_000, 33_400), (100_000, 103_600)],
                false,
            ),
            (
                [0.0, 0.0, 0.0, 1.0],
                (0..8)
                    .map(|index| (120_000 + index * 600, 120_600 + index * 600))
                    .collect(),
                false,
            ),
        ];

        for (embedding, spans, should_be_durable) in cases {
            let sid = b
                .assign_turn_acoustically(&embedding)
                .expect("distinct acoustic hypothesis");
            for (start_ms, end_ms) in spans {
                let (segment, _) =
                    b.push_final_segment(start_ms, end_ms, "evidence".into(), None, None, None);
                assert!(b.assign_segment_speaker(&segment.id, &sid, "local_first"));
            }
            let row = b
                .snapshot_speakers_for_ui()
                .into_iter()
                .find(|row| row.id == sid)
                .expect("speaker projection");
            assert_eq!(row.match_source != "provisional", should_be_durable);
        }
    }

    #[test]
    fn repeated_boundary_fragments_stay_provisional_until_speech_is_sustained() {
        let b = LiveTranscriptBuffer::new("m-boundary-fragments".into());
        let embedding = [1.0, 0.0, 0.0, 0.0];
        let sid = b
            .assign_turn_acoustically(&embedding)
            .expect("acoustic hypothesis");

        for index in 0..4 {
            let start = index * 1_000;
            let (segment, _) = b.push_final_segment(
                start,
                start + 900,
                format!("fragment {index}"),
                None,
                None,
                None,
            );
            assert!(b.assign_segment_speaker(&segment.id, &sid, "local_first"));
            assert_eq!(b.assign_turn_acoustically(&embedding), Some(sid.clone()));
        }

        assert_eq!(
            b.snapshot_speakers_for_ui()[0].match_source,
            "provisional",
            "repeated overlapping contexts are not independent person evidence"
        );

        let (sustained, _) =
            b.push_final_segment(4_000, 5_500, "sustained".into(), None, None, None);
        assert!(b.assign_segment_speaker(&sustained.id, &sid, "local_first"));
        assert_eq!(b.snapshot_speakers_for_ui()[0].match_source, "unknown");
    }

    #[test]
    fn eight_second_high_cardinality_turns_remain_durable() {
        let b = LiveTranscriptBuffer::new("m-high-card".into());
        for index in 0..15usize {
            let start = index as i64 * 8_000;
            let (segment, _) = b.push_final_segment(
                start,
                start + 8_000,
                format!("reader {index}"),
                None,
                None,
                None,
            );
            let mut embedding = vec![0.0; 15];
            embedding[index] = 1.0;
            let sid = b
                .assign_turn_acoustically(&embedding)
                .expect("distinct reader cluster");
            assert!(b.assign_segment_speaker(&segment.id, &sid, "local_first"));
        }

        let speakers = b.snapshot_speakers_for_ui();
        assert_eq!(speakers.len(), 15);
        assert!(
            speakers
                .iter()
                .all(|speaker| speaker.match_source != "provisional"),
            "the clean 15-reader acceptance shape must stay 15 durable people"
        );
    }

    #[test]
    fn limited_ui_snapshot_suppresses_weak_anonymous_over_detection() {
        let b = LiveTranscriptBuffer::new("m-overdetect".into());
        // Six known speakers (like named voice-library matches) are protected.
        for i in 1..=6 {
            let label = format!("S{i}");
            let (row, _) = b.push_final_segment(
                i * 1000,
                i * 1000 + 800,
                format!("known {i}"),
                Some("en".into()),
                None,
                Some(&label),
            );
            let sid = row.speaker_id.expect("known sid");
            assert_eq!(
                b.apply_speaker_name_if_in_buffer(&sid, &format!("Person {i}")),
                Some("m-overdetect".into())
            );
        }

        // S7 has real evidence; S8-S11 are short split artifacts.
        for n in 0..4 {
            let _ = b.push_final_segment(
                10_000 + n * 1000,
                10_700 + n * 1000,
                format!("real anonymous {n}"),
                Some("en".into()),
                None,
                Some("S7"),
            );
        }
        for label in ["S8", "S9", "S10", "S11"] {
            let _ = b.push_final_segment(
                20_000,
                20_250,
                format!("artifact {label}"),
                Some("en".into()),
                None,
                Some(label),
            );
        }

        let ui = b.snapshot_speakers_for_ui_limited(7);
        assert_eq!(ui.len(), 7);
        assert!(ui.iter().any(|s| s.label == "S7"));
        assert!(!ui.iter().any(|s| s.label == "S10"));
        assert!(!ui.iter().any(|s| s.label == "S11"));
    }

    #[test]
    fn limited_ui_snapshot_never_lets_provisional_fragments_evict_a_confirmed_speaker() {
        let b = LiveTranscriptBuffer::new("m-provisional-budget".into());
        let confirmed_id = b
            .assign_turn_acoustically(&[1.0, 0.0])
            .expect("confirmed acoustic cluster");
        for index in 0..3 {
            let start = index * 2_100;
            let (segment, _) = b.push_final_segment(
                start,
                start + 2_100,
                format!("confirmed {index}"),
                None,
                None,
                None,
            );
            assert!(b.assign_segment_speaker(&segment.id, &confirmed_id, "local_first"));
        }

        let provisional_id = b
            .assign_turn_acoustically(&[0.0, 1.0])
            .expect("provisional acoustic cluster");
        for index in 0..20 {
            let start = 20_000 + index * 1_000;
            let (segment, _) = b.push_final_segment(
                start,
                start + 200,
                format!("boundary {index}"),
                None,
                None,
                None,
            );
            assert!(b.assign_segment_speaker(&segment.id, &provisional_id, "local_first"));
        }

        let limited = b.snapshot_speakers_for_ui_limited(1);
        assert_eq!(limited.len(), 1);
        assert_eq!(limited[0].id, confirmed_id);
        assert_ne!(limited[0].match_source, "provisional");
    }

    #[test]
    fn redirect_label_to_existing_target_merges_clusters() {
        let b = LiveTranscriptBuffer::new("m-redirect".into());
        let (r1, _) = b.push_final_segment(0, 100, "a".into(), None, None, Some("S1"));
        let old_id = r1.speaker_id.expect("old");
        let target = SpeakerRow {
            id: "sp-target".into(),
            meeting_id: "m-redirect".into(),
            label: "M1".into(),
            name: Some("Greta".into()),
            voice_profile_id: None,
            match_source: "manual".into(),
            created_at: now_ms(),
            updated_at: None,
        };
        assert!(b.redirect_diarization_label_to_speaker("S1", target, "manual_reassign"));
        // Past segments reassigned, future words follow, orphan gone.
        let segs = b.snapshot_segments();
        assert_eq!(segs[0].speaker_id.as_deref(), Some("sp-target"));
        let (r2, _) = b.push_final_segment(100, 200, "b".into(), None, None, Some("S1"));
        assert_eq!(r2.speaker_id.as_deref(), Some("sp-target"));
        assert!(!b.contains_speaker_id(&old_id));
        let sp = b.snapshot_speakers();
        assert_eq!(sp.len(), 1);
        assert_eq!(sp[0].name.as_deref(), Some("Greta"));
        assert_eq!(sp[0].match_source, "manual");
    }

    #[test]
    fn route_future_segments_keeps_past_attribution() {
        let b = LiveTranscriptBuffer::new("m-route".into());
        let (r1, _) = b.push_final_segment(0, 100, "a".into(), None, None, Some("S1"));
        let old_id = r1.speaker_id.expect("old");
        let target = SpeakerRow {
            id: "sp-g".into(),
            meeting_id: "m-route".into(),
            label: "M1".into(),
            name: Some("G".into()),
            voice_profile_id: None,
            match_source: "manual".into(),
            created_at: now_ms(),
            updated_at: None,
        };
        b.register_manual_speaker(target.clone());
        b.route_diarization_label_for_future_segments("S1", &target);
        // Past stays, future goes to G.
        assert_eq!(
            b.snapshot_segments()[0].speaker_id.as_deref(),
            Some(old_id.as_str())
        );
        let (r2, _) = b.push_final_segment(100, 200, "b".into(), None, None, Some("S1"));
        assert_eq!(r2.speaker_id.as_deref(), Some("sp-g"));
        assert!(b.contains_speaker_id(&old_id));
    }

    #[test]
    fn assign_range_and_dominant_speaker() {
        let b = LiveTranscriptBuffer::new("m-range".into());
        let _ = b.push_final_segment(0, 100, "a".into(), None, None, Some("S1"));
        let _ = b.push_final_segment(100, 200, "b".into(), None, None, Some("S1"));
        let (r3, _) = b.push_final_segment(200, 300, "c".into(), None, None, Some("S2"));
        let s2 = r3.speaker_id.expect("s2");
        let dominant = b.dominant_speaker_id_in_range(0, 300).expect("dominant");
        assert_ne!(dominant, s2);
        let n = b.assign_speaker_for_range_restricted(
            0,
            150,
            Some(&s2),
            "manual_range",
            RangeOwnerRestriction::AnyOwner,
        );
        assert_eq!(n, 2);
        assert_eq!(
            b.dominant_speaker_id_in_range(0, 300).as_deref(),
            Some(s2.as_str())
        );
    }

    /// Correcting one row must not take a bite out of the rows either side.
    ///
    /// Speech is contiguous: on the recorded AMI Speechmatics leg, 262 of 263
    /// consecutive segment pairs satisfy `seg[i].end_ms == seg[i+1].start_ms`.
    /// A closed range therefore matched both neighbours on essentially every
    /// row, so "who spoke this line?" quietly relabelled part of the line above
    /// and the line below — and the words then jumped between rows on the next
    /// regroup, which is the LUM-0191/0202/0205 failure arriving through the
    /// one door that exists to *fix* attribution.
    #[test]
    fn correcting_one_row_leaves_the_touching_neighbours_alone() {
        let b = LiveTranscriptBuffer::new("m-boundary".into());
        // Three contiguous rows, three different speakers, no gaps anywhere.
        let _ = b.push_final_segment(0, 1_000, "before".into(), None, None, Some("S1"));
        let (mid, _) = b.push_final_segment(1_000, 2_000, "the row".into(), None, None, Some("S2"));
        let _ = b.push_final_segment(2_000, 3_000, "after".into(), None, None, Some("S3"));

        let before_id = b.snapshot_segments()[0].speaker_id.clone();
        let after_id = b.snapshot_segments()[2].speaker_id.clone();
        let corrected = mid.speaker_id.expect("mid speaker");

        // The reader clicks the middle row and names it. Its span is exactly
        // the row: [1000, 2000).
        let touched = b.assign_speaker_for_range_restricted(
            1_000,
            2_000,
            Some(&corrected),
            "manual_range",
            RangeOwnerRestriction::AnyOwner,
        );
        assert_eq!(touched, 1, "only the row the reader clicked");

        let rows = b.snapshot_segments();
        assert_eq!(rows[0].speaker_id, before_id, "the row above is untouched");
        assert_eq!(rows[2].speaker_id, after_id, "the row below is untouched");

        // And the vote that routes future speech is taken over the same span,
        // so it must not count the neighbours either.
        assert_eq!(
            b.dominant_speaker_id_in_range(1_000, 2_000).as_deref(),
            Some(corrected.as_str()),
        );
    }

    fn boundary_test_buffer(
        cadence_ms: i64,
    ) -> (
        Arc<LiveTranscriptBuffer>,
        VendorEpoch,
        crate::speaker_engine::embedding_worker::CapturedJobs,
        Arc<TurnAudioTap>,
    ) {
        let buffer = Arc::new(LiveTranscriptBuffer::with_settings(
            "m-soniox-boundary".into(),
            0.45,
            cadence_ms,
        ));
        buffer.set_local_first(true);
        let tap = Arc::new(TurnAudioTap::new(1_000, 180));
        buffer.attach_turn_tap(Arc::clone(&tap));
        let (sender, scheduled) = crate::speaker_engine::embedding_worker::test_job_channel();
        buffer.attach_embedding_pipeline(sender);
        let epoch = buffer.begin_vendor_epoch("soniox");
        assert!(buffer.activate_soniox_boundary_epoch(&epoch));
        (buffer, epoch, scheduled, tap)
    }

    #[test]
    fn boundary_direct_and_relay_confirmed_change_build_identical_job_plan() {
        let (direct, direct_epoch, direct_jobs, direct_tap) = boundary_test_buffer(4_000);
        let (relay, relay_epoch, relay_jobs, relay_tap) = boundary_test_buffer(4_000);
        direct_tap.push(&vec![0; 12_000]);
        relay_tap.push(&vec![0; 12_000]);

        for (sequence, cut) in [(2, 4_000), (2, 8_000)] {
            assert!(direct.observe_soniox_boundary(
                &direct_epoch,
                sequence,
                cut,
                BoundaryStability::Final,
            ));
            assert!(relay.observe_soniox_boundary(
                &relay_epoch,
                sequence,
                cut,
                BoundaryStability::Final,
            ));
        }

        let direct: Vec<_> = direct_jobs
            .drain_boundaries()
            .into_iter()
            .map(|job| {
                (
                    job.observation_sequence,
                    job.start_ms,
                    job.cut_ms,
                    job.end_ms,
                )
            })
            .collect();
        let relay: Vec<_> = relay_jobs
            .drain_boundaries()
            .into_iter()
            .map(|job| {
                (
                    job.observation_sequence,
                    job.start_ms,
                    job.cut_ms,
                    job.end_ms,
                )
            })
            .collect();
        assert_eq!(direct, relay);
        assert_eq!(
            direct,
            vec![(2, 2_000, 4_000, 6_000), (2, 6_000, 8_000, 10_000)]
        );
    }

    #[test]
    fn boundary_equal_response_sequence_allows_distinct_final_cuts_and_rejects_exact_replay() {
        let (buffer, epoch, scheduled, tap) = boundary_test_buffer(4_000);
        tap.push(&vec![0; 12_000]);
        assert!(buffer.observe_soniox_boundary(&epoch, 5, 4_000, BoundaryStability::Final));
        assert!(buffer.observe_soniox_boundary(&epoch, 5, 8_000, BoundaryStability::Final));
        assert!(!buffer.observe_soniox_boundary(&epoch, 5, 4_000, BoundaryStability::Final));
        assert!(!buffer.observe_soniox_boundary(&epoch, 4, 12_000, BoundaryStability::Final));

        // Equal response sequence cannot confirm the same provisional even with
        // timestamp jitter inside the 100 ms candidate tolerance.
        assert!(buffer.observe_soniox_boundary(&epoch, 6, 11_000, BoundaryStability::Provisional,));
        assert!(!buffer.observe_soniox_boundary(&epoch, 6, 11_080, BoundaryStability::Provisional,));
        assert_eq!(scheduled.drain_boundaries().len(), 2);
    }

    #[test]
    fn boundary_provisional_requires_a_strictly_newer_confirmation_response() {
        for confirmation in [BoundaryStability::Provisional, BoundaryStability::Final] {
            let (buffer, epoch, scheduled, tap) = boundary_test_buffer(4_000);
            tap.push(&vec![0; 12_000]);
            assert!(buffer.observe_soniox_boundary(
                &epoch,
                1,
                8_000,
                BoundaryStability::Provisional,
            ));
            assert!(scheduled.drain_boundaries().is_empty());
            assert!(!buffer.observe_soniox_boundary(&epoch, 1, 8_050, confirmation,));
            assert!(buffer.observe_soniox_boundary(&epoch, 2, 8_050, confirmation));
            let jobs = scheduled.drain_boundaries();
            assert_eq!(jobs.len(), 1);
            assert_eq!(jobs[0].cut_ms, 8_000);
            assert_eq!(jobs[0].observation_sequence, 2);
        }
    }

    #[test]
    fn boundary_pipeline_candidate_defer_rate_queue_and_expiry_are_distinct() {
        let (buffer, epoch, scheduled, tap) = boundary_test_buffer(4_000);
        tap.push(&vec![0; 10_000]);

        assert!(buffer.observe_soniox_boundary(&epoch, 1, 10_000, BoundaryStability::Provisional,));
        assert!(buffer.observe_soniox_boundary(&epoch, 2, 10_050, BoundaryStability::Final,));
        assert!(scheduled.drain_boundaries().is_empty());

        tap.push(&vec![0; 2_000]);
        assert_eq!(buffer.pump_ready_soniox_boundaries(tap.stream_end_ms()), 1);
        assert_eq!(scheduled.drain_boundaries().len(), 1);
        assert!(!buffer.observe_soniox_boundary(&epoch, 3, 12_000, BoundaryStability::Final,));
        assert!(buffer.observe_soniox_boundary(&epoch, 4, 12_000, BoundaryStability::Provisional,));

        tap.push(&vec![0; 12_001]);
        assert_eq!(buffer.pump_ready_soniox_boundaries(tap.stream_end_ms()), 0);
        let counts = buffer.soniox_boundary_pipeline_snapshot_for_test();
        assert_eq!(counts.candidate_recorded, 2);
        assert_eq!(counts.candidate_confirmed, 1);
        assert_eq!(counts.candidate_expired, 1);
        assert_eq!(counts.admission_rejected_rate, 1);
        assert_eq!(counts.admitted, 1);
        assert_eq!(counts.admitted_deferred, 1);
        assert_eq!(counts.deferred_expired, 0);
        assert_eq!(counts.queue_offered, 1);
        assert_eq!(counts.queue_accepted, 1);
        assert_eq!(counts.queue_dropped, 0);
        assert!(counts.valid());
    }

    #[test]
    fn boundary_pipeline_snapshot_delta_is_checked_and_fixed_width() {
        let mut before = SonioxBoundaryPipelineSnapshot::default();
        before.admitted = 2;
        let mut after = before;
        after.admitted = 5;
        after.admitted_deferred = 1;

        let delta = after
            .checked_delta_from(before)
            .expect("monotonic fixed counter snapshot");
        assert_eq!(delta.admitted, 3);
        assert_eq!(delta.admitted_deferred, 1);
        assert_eq!(delta.queue_offered, 0);

        before.admitted = 6;
        assert!(after.checked_delta_from(before).is_none());
    }

    #[test]
    fn boundary_pipeline_queue_saturation_partitions_every_admitted_offer() {
        let (buffer, epoch, scheduled, tap) = boundary_test_buffer(2_000);
        tap.push(&vec![0; 22_000]);
        for (sequence, cut_ms) in [12_000, 14_000, 16_000, 18_000, 20_000]
            .into_iter()
            .enumerate()
        {
            assert!(buffer.observe_soniox_boundary(
                &epoch,
                sequence as u64 + 1,
                cut_ms,
                BoundaryStability::Final,
            ));
        }

        assert_eq!(scheduled.drain_boundaries().len(), 4);
        let counts = buffer.soniox_boundary_pipeline_snapshot_for_test();
        assert_eq!(counts.admitted, 5);
        assert_eq!(counts.queue_offered, 5);
        assert_eq!(counts.queue_accepted, 4);
        assert_eq!(counts.queue_dropped, 1);
        assert!(counts.valid());
    }

    #[test]
    fn boundary_pipeline_lifecycle_closes_an_undispatched_admission() {
        let (buffer, epoch, scheduled, tap) = boundary_test_buffer(4_000);
        tap.push(&vec![0; 10_000]);
        assert!(buffer.observe_soniox_boundary(&epoch, 1, 10_000, BoundaryStability::Final,));
        assert!(scheduled.drain_boundaries().is_empty());

        buffer.request_soniox_boundary_stop();
        let counts = buffer.soniox_boundary_pipeline_snapshot_for_test();
        assert_eq!(counts.admitted, 1);
        assert_eq!(counts.admitted_deferred, 1);
        assert_eq!(counts.deferred_expired, 1);
        assert!(counts.valid());
    }

    #[test]
    fn boundary_same_raw_label_after_reconnect_is_neither_change_nor_confirmation() {
        let (buffer, first_epoch, scheduled, tap) = boundary_test_buffer(4_000);
        tap.push(&vec![0; 12_000]);
        assert!(buffer.observe_soniox_boundary(
            &first_epoch,
            1,
            8_000,
            BoundaryStability::Provisional,
        ));
        let second_epoch = buffer.begin_vendor_epoch("soniox");
        assert!(buffer.activate_soniox_boundary_epoch(&second_epoch));
        assert!(!buffer.observe_soniox_boundary(
            &first_epoch,
            2,
            8_000,
            BoundaryStability::Provisional,
        ));
        assert!(scheduled.drain_boundaries().is_empty());
        assert_eq!(buffer.boundary_debug_snapshot().current_records, 0);
    }

    #[test]
    fn boundary_epoch_is_not_retired_by_turn_close_endpoint_or_speaker_switch() {
        let (buffer, epoch, _scheduled, _tap) = boundary_test_buffer(4_000);
        for reason in ["endpoint", "finished", "speaker_switch"] {
            buffer.close_epoch_turns(&epoch, reason);
            assert!(buffer.is_soniox_boundary_epoch_active(&epoch));
        }
    }

    #[test]
    fn boundary_jobs_never_claim_or_phase_shift_cadence_frontier() {
        let (buffer, epoch, scheduled, tap) = boundary_test_buffer(4_000);
        tap.push(&vec![0; 8_000]);
        assert_eq!(
            buffer.last_local_context_end_ms.load(Ordering::Relaxed),
            i64::MIN
        );
        assert!(buffer.observe_soniox_boundary(&epoch, 1, 4_000, BoundaryStability::Final));
        assert_eq!(
            buffer.last_local_context_end_ms.load(Ordering::Relaxed),
            i64::MIN
        );
        assert!(buffer.enqueue_local_context_at(4_000));
        assert_eq!(scheduled.drain().len(), 1);
        assert_eq!(scheduled.drain_boundaries().len(), 1);
    }

    #[test]
    fn boundary_confirmation_rate_expiry_and_capacity_are_audio_clock_bounded() {
        let (buffer, epoch, _scheduled, tap) = boundary_test_buffer(4_000);
        tap.push(&vec![0; 20_000]);
        for index in 0..8 {
            assert!(buffer.observe_soniox_boundary(
                &epoch,
                index + 1,
                18_000 + (index as i64 * 200),
                BoundaryStability::Provisional,
            ));
        }
        assert!(!buffer.observe_soniox_boundary(&epoch, 9, 19_600, BoundaryStability::Provisional,));
        let full = buffer.boundary_debug_snapshot();
        assert_eq!(full.current_records, 8);
        assert_eq!(full.pending_high_water, 8);

        tap.push(&vec![0; 13_000]);
        buffer.pump_ready_soniox_boundaries(tap.stream_end_ms());
        let swept = buffer.boundary_debug_snapshot();
        assert_eq!(swept.current_records, 0);
        assert_eq!(swept.pending_high_water, 8);
        assert!(buffer.observe_soniox_boundary(&epoch, 10, 32_000, BoundaryStability::Provisional,));
    }

    #[test]
    fn boundary_time_validation_rejects_max_negative_far_future_stale_and_out_of_order() {
        let (buffer, epoch, _scheduled, tap) = boundary_test_buffer(4_000);
        tap.push(&vec![0; 20_000]);
        for cut in [i64::MIN, -1, 0, 7_999, 20_251, i64::MAX] {
            assert!(
                !buffer.observe_soniox_boundary(&epoch, 1, cut, BoundaryStability::Final),
                "invalid cut escaped: {cut}"
            );
        }
        assert!(buffer.observe_soniox_boundary(&epoch, 2, 16_000, BoundaryStability::Final));
        assert!(!buffer.observe_soniox_boundary(&epoch, 3, 12_000, BoundaryStability::Final,));
    }

    #[test]
    fn boundary_rate_inclusivity_is_30_15_8_at_60s_and_60_30_15_at_120s() {
        for (cadence, at_60, at_120) in [(2_000, 30, 60), (4_000, 15, 30), (8_000, 8, 15)] {
            for (duration_ms, expected) in [(60_000_i64, at_60), (120_000_i64, at_120)] {
                let (buffer, epoch, _scheduled, tap) = boundary_test_buffer(cadence);
                let cuts = (1_i64..=duration_ms).step_by(cadence as usize);
                for (index, cut) in cuts.enumerate() {
                    let target = cut.saturating_add((cadence / 2).max(1));
                    let missing = target.saturating_sub(tap.stream_end_ms()) as usize;
                    tap.push(&vec![0; missing]);
                    assert!(buffer.observe_soniox_boundary(
                        &epoch,
                        index as u64 + 1,
                        cut,
                        BoundaryStability::Final,
                    ));
                }
                assert_eq!(buffer.boundary_debug_snapshot().accepted_total, expected);
            }
        }
    }

    #[test]
    fn atomic_boundary_exactly_64_rows_commit_and_65_rejects_whole_plan() {
        let buffer = LiveTranscriptBuffer::new("atomic-row-cap".into());
        let sixty_four = buffer.atomic_boundary_fixture_for_test(64);
        let before = buffer.atomic_boundary_state_for_test();
        assert_eq!(buffer.commit_atomic_boundary_for_test(sixty_four), Ok(()));
        let after = buffer.atomic_boundary_state_for_test();
        assert_eq!(after.changed_rows - before.changed_rows, 64);

        let sixty_five = buffer.atomic_boundary_fixture_for_test(65);
        let before_reject = buffer.atomic_boundary_state_for_test();
        assert_eq!(
            buffer.commit_atomic_boundary_for_test(sixty_five),
            Err(SonioxBoundaryCommitError::TooManyRows)
        );
        assert_eq!(buffer.atomic_boundary_state_for_test(), before_reject);
    }

    #[test]
    fn segment_append_after_64_snapshot_stales_whole_plan_before_engine_or_timeline_write() {
        let buffer = LiveTranscriptBuffer::new("atomic-append-stale".into());
        let fixture = buffer.atomic_boundary_fixture_for_test(64);
        let AtomicBoundaryFixture {
            plan,
            job,
            inference,
        } = fixture;
        let _ =
            buffer.push_final_segment(3_600, 4_400, "overlapping row 65".into(), None, None, None);
        let before = buffer.atomic_boundary_state_for_test();
        assert!(matches!(
            buffer.commit_soniox_boundary_plan(plan.expect("first 64-row plan")),
            Err(SonioxBoundaryCommitError::Stale)
        ));
        assert_eq!(buffer.atomic_boundary_state_for_test(), before);
        let retry = buffer.plan_soniox_boundary_result(job, inference, 1, &AtomicBool::new(false));
        assert!(matches!(retry, Err(SonioxBoundaryCommitError::TooManyRows)));
        assert_eq!(buffer.atomic_boundary_state_for_test(), before);
    }

    #[test]
    fn sealed_boundary_commit_is_zero_allocation_and_fixed_operation_bounded() {
        let buffer = LiveTranscriptBuffer::new("atomic-zero-allocation".into());
        let plan = buffer.atomic_boundary_fixture_for_test(64);
        // Exclude the test-only pause seam's platform mutex lazy init; the
        // production build compiles every pause call to a no-op.
        pause_atomic_commit_for_test(buffer.meeting_id(), usize::MAX);
        let (result, allocations) = boundary_commit_allocations::measure(|| {
            buffer.commit_atomic_boundary_receipt_for_test(plan)
        });
        let receipt = result.expect("sealed commit");
        assert_eq!(
            allocations,
            0,
            "sealed commit must not allocate: {:?}",
            (receipt.allocation_marks, receipt.engine_allocation_marks)
        );
        assert!(receipt.operation_count <= 2);
        assert_eq!(receipt.row_swaps, 64);
        assert_eq!(receipt.attempt, 0);
        assert_eq!(buffer.atomic_boundary_state_for_test().timeline, 1);
    }

    #[test]
    fn max_boundary_planner_truthfully_bounds_span_visits_owned_bytes_and_read_lock_allocations() {
        let buffer = LiveTranscriptBuffer::new("atomic-max-planner-accounting".into());
        let (job, inference) = buffer.atomic_boundary_max_planner_fixture_for_test();
        let cancelled = AtomicBool::new(false);
        let ((result, planner_metrics), allocation_metrics) =
            boundary_commit_allocations::measure_detailed(|| {
                boundary_planner_test_metrics::measure(|| {
                    buffer.plan_soniox_boundary_result(job, inference, 0, &cancelled)
                })
            });

        let lock_free = planner_metrics.engine_lock_allocations == 0
            && planner_metrics.engine_lock_deallocations == 0
            && planner_metrics.row_lock_allocations == 0
            && planner_metrics.row_lock_deallocations == 0
            && planner_metrics.timeline_lock_allocations == 0
            && planner_metrics.timeline_lock_deallocations == 0;
        let (reported_visits, reported_bytes, bounded_or_pre_rejected) = match &result {
            Ok(plan) => (
                plan.primitive_visits,
                plan.planner_bytes,
                plan.primitive_visits >= planner_metrics.span_visits
                    && plan.primitive_visits <= MAX_SONIOX_BOUNDARY_PLANNER_VISITS
                    && plan.planner_bytes <= MAX_SONIOX_BOUNDARY_PLANNER_BYTES
                    && plan.planner_bytes >= allocation_metrics.peak_live_bytes
                    && allocation_metrics.peak_live_bytes <= MAX_SONIOX_BOUNDARY_PLANNER_BYTES,
            ),
            Err(SonioxBoundaryCommitError::Capacity) => (
                0,
                0,
                planner_metrics.span_visits <= MAX_SONIOX_BOUNDARY_PLANNER_VISITS,
            ),
            Err(other) => panic!("unexpected max-shape planner error: {other:?}"),
        };
        assert!(allocation_metrics.allocations > 0);
        assert!(allocation_metrics.deallocations <= allocation_metrics.allocations);
        assert!(
            lock_free && bounded_or_pre_rejected,
            "max planner metrics: planner={planner_metrics:?} allocations={allocation_metrics:?} reported_visits={reported_visits} reported_bytes={reported_bytes}"
        );
    }

    #[test]
    fn incoming_library_max_boundary_planner_accounts_full_peak_and_all_read_locks() {
        let buffer = LiveTranscriptBuffer::new("atomic-library-planner-accounting".into());
        let (job, inference) = buffer.atomic_boundary_max_planner_fixture_for_test();
        let mut a = vec![0.0; 256];
        a[0] = 1.0;
        let mut c = vec![0.0; 256];
        c[0] = 0.6;
        c[1] = 0.8;
        buffer.load_profile_embeddings(vec![("a".into(), a), ("c".into(), c)]);
        let cancelled = AtomicBool::new(false);
        let ((result, planner_metrics), allocation_metrics) =
            boundary_commit_allocations::measure_detailed(|| {
                boundary_planner_test_metrics::measure(|| {
                    buffer.plan_soniox_boundary_result(
                        job.clone(),
                        inference.clone(),
                        0,
                        &cancelled,
                    )
                })
            });

        let lock_free = planner_metrics.engine_lock_allocations == 0
            && planner_metrics.engine_lock_deallocations == 0
            && planner_metrics.row_lock_allocations == 0
            && planner_metrics.row_lock_deallocations == 0
            && planner_metrics.timeline_lock_allocations == 0
            && planner_metrics.timeline_lock_deallocations == 0;
        let (reported_visits, reported_bytes, bounded_or_pre_rejected) = match &result {
            Ok(plan) => (
                plan.primitive_visits,
                plan.planner_bytes,
                plan.primitive_visits >= planner_metrics.span_visits
                    && plan.primitive_visits <= MAX_SONIOX_BOUNDARY_PLANNER_VISITS
                    && plan.planner_bytes <= MAX_SONIOX_BOUNDARY_PLANNER_BYTES
                    && plan.planner_bytes >= allocation_metrics.peak_live_bytes
                    && allocation_metrics.peak_live_bytes <= MAX_SONIOX_BOUNDARY_PLANNER_BYTES,
            ),
            Err(SonioxBoundaryCommitError::Capacity) => (
                0,
                0,
                planner_metrics.span_visits <= MAX_SONIOX_BOUNDARY_PLANNER_VISITS,
            ),
            Err(other) => panic!("unexpected max-shape planner error: {other:?}"),
        };
        assert!(allocation_metrics.allocations > 0);
        assert!(
            allocation_metrics.deallocations <= allocation_metrics.allocations,
            "{allocation_metrics:?} error={:?}",
            result.as_ref().err()
        );
        assert!(
            lock_free && bounded_or_pre_rejected,
            "max planner metrics: planner={planner_metrics:?} allocations={allocation_metrics:?} reported_visits={reported_visits} reported_bytes={reported_bytes}"
        );
    }

    #[test]
    fn stop_and_commit_have_one_atomic_winner_at_every_fixed_operation() {
        for pause_after in 0..=67 {
            let buffer = Arc::new(LiveTranscriptBuffer::new(format!(
                "atomic-stop-{pause_after}"
            )));
            let plan = buffer.atomic_boundary_fixture_for_test(64);
            let before = buffer.atomic_boundary_state_for_test();
            let barrier = buffer.install_atomic_commit_pause_for_test(pause_after);
            let committing = Arc::clone(&buffer);
            let worker =
                std::thread::spawn(move || committing.commit_atomic_boundary_for_test(plan));
            barrier.wait_until_entered();
            let stopping = Arc::clone(&buffer);
            let stop = std::thread::spawn(move || stopping.request_soniox_boundary_stop());
            barrier.release();
            let result = worker.join().expect("commit thread");
            stop.join().expect("stop thread");
            let after = buffer.atomic_boundary_state_for_test();
            match result {
                Ok(()) => assert_eq!(after.changed_rows - before.changed_rows, 64),
                Err(SonioxBoundaryCommitError::Stopped | SonioxBoundaryCommitError::Stale) => {
                    assert_eq!(after, before)
                }
                other => panic!("unexpected commit result: {other:?}"),
            }
        }
    }

    #[test]
    fn content_timeline_and_cross_state_epochs_are_checked_and_nonwrapping() {
        let buffer = LiveTranscriptBuffer::new("atomic-revision-families".into());
        let initial = buffer.atomic_boundary_revisions_for_test();
        buffer.bump_segments_content_revision_for_test();
        buffer.bump_timeline_content_revision_for_test();
        let advanced = buffer.atomic_boundary_revisions_for_test();
        assert_eq!(advanced.segments, initial.segments + 1);
        assert_eq!(advanced.timeline, initial.timeline + 1);
        assert_eq!(advanced.transition & 1, 0);
        buffer.exhaust_atomic_boundary_revisions_for_test();
        assert!(!buffer.bump_segments_content_revision_for_test());
        assert!(!buffer.bump_timeline_content_revision_for_test());
        assert!(!buffer.begin_speaker_state_transition_for_test());
    }

    #[test]
    fn vendor_epoch_overflow_closes_boundary_admission_without_reusing_sequence() {
        let buffer = LiveTranscriptBuffer::new("atomic-epoch-overflow".into());
        let active = buffer.begin_vendor_epoch("soniox");
        assert!(buffer.activate_soniox_boundary_epoch(&active));
        buffer.exhaust_vendor_epoch_sequence_for_test();
        let terminal = buffer.begin_vendor_epoch("soniox");
        assert_eq!(terminal.sequence, u64::MAX);
        assert!(!buffer.is_soniox_boundary_epoch_active(&active));
        assert!(!buffer.activate_soniox_boundary_epoch(&terminal));
        let replay = buffer.begin_vendor_epoch("soniox");
        assert_eq!(replay.sequence, u64::MAX);
        assert!(!buffer.activate_soniox_boundary_epoch(&replay));
    }

    // Test 1: the mechanism using ONLY code that predates 65bbcef by weeks
    // (ordinary two-observation promotion via `assign_turn_acoustically`).
    #[test]
    fn a_name_survives_the_merge_that_takes_its_cluster_away() {
        // The one-way promotion rule stops a name being withdrawn while a
        // cluster lives. This pins the other door, found by independent review:
        // a merge moves the rows onto a different cluster, so if the standing
        // does not travel with them the reader watches a named speaker become
        // "Unknown speaker" again.
        //
        // Red before the fix: the row lands on a survivor that never qualified,
        // `match_source` recomputes to "provisional", and the caption reads
        // Unknown. Delete either carry-over in `apply_merge_effect` and this
        // goes red again.
        let b = LiveTranscriptBuffer::new("m-promotion-survives-merge".into());

        let other = b
            .assign_turn_acoustically(&[0.0, 1.0, 0.0])
            .expect("other cluster");
        let (other_seg, _) =
            b.push_final_segment(0, 6_000, "other speaker".into(), None, None, None);
        assert!(b.assign_segment_speaker(&other_seg.id, &other, "local_first"));

        let named = b
            .assign_turn_acoustically(&[1.0, 0.0, 0.0])
            .expect("named cluster");
        assert_eq!(
            b.assign_turn_acoustically(&[1.0, 0.0, 0.0]),
            Some(named.clone()),
            "second identical observation folds in, so this cluster earns a name"
        );
        let (row, _) = b.push_final_segment(
            35_000,
            36_800,
            "these words were named".into(),
            None,
            None,
            None,
        );
        assert!(b.assign_segment_speaker(&row.id, &named, "local_first"));

        let before = b.snapshot_speakers_for_ui();
        let before_named = before
            .iter()
            .find(|r| r.id == named)
            .unwrap_or_else(|| panic!("named row present in {before:?}"));
        assert_eq!(
            before_named.match_source, "unknown",
            "precondition: this cluster is promoted and reads as a real speaker"
        );

        // The merge the review found: the promoted cluster is the orphan, and a
        // cluster that never qualified is the survivor.
        let survivor = b
            .assign_turn_acoustically(&[0.0, 0.0, 1.0])
            .expect("survivor cluster");
        b.apply_merge_effect(&MergeEffect {
            orphan_id: named.clone(),
            canonical_id: survivor.clone(),
            reason: "acoustic_relabel_heal".into(),
        });

        let after = b.snapshot_segments();
        let moved = after
            .iter()
            .find(|r| r.id == row.id)
            .unwrap_or_else(|| panic!("row still present in {after:?}"));
        assert_eq!(
            moved.speaker_id.as_deref(),
            Some(survivor.as_str()),
            "precondition: the merge really did move the row to the survivor"
        );

        let speakers = b.snapshot_speakers_for_ui();
        let survivor_row = speakers
            .iter()
            .find(|r| r.id == survivor)
            .unwrap_or_else(|| panic!("survivor present in {speakers:?}"));
        assert_ne!(
            survivor_row.match_source, "provisional",
            "words that have already been shown under a name must never go back to \
             \"Unknown speaker\" just because a merge moved them to another cluster"
        );
    }

    /// LUM-0265: this lost its `#[test]` at some point and stopped running.
    /// Nothing failed, because nothing was executing it.
    #[test]
    fn a_named_speaker_keeps_its_name_when_a_later_cluster_lands_in_the_gray_zone() {
        let b = LiveTranscriptBuffer::new("m-scratch-promotion-revocation".into());

        let other = b
            .assign_turn_acoustically(&[0.0, 1.0, 0.0])
            .expect("other cluster");
        let (other_seg, _) =
            b.push_final_segment(0, 6_000, "other speaker".into(), None, None, None);
        assert!(b.assign_segment_speaker(&other_seg.id, &other, "local_first"));

        let target = b
            .assign_turn_acoustically(&[1.0, 0.0, 0.0])
            .expect("target cluster");
        assert_eq!(
            b.assign_turn_acoustically(&[1.0, 0.0, 0.0]),
            Some(target.clone()),
            "second identical observation folds into the same cluster (authority-grade)"
        );
        let (row, _) = b.push_final_segment(
            35_000,
            36_800,
            "Simplification of symbols you could think of.".into(),
            None,
            None,
            None,
        );
        assert!(b.assign_segment_speaker(&row.id, &target, "local_first"));

        let first = b.snapshot_speakers_for_ui();
        let first_target = first
            .iter()
            .find(|r| r.id == target)
            .unwrap_or_else(|| panic!("target row present in {first:?}"));
        assert_eq!(
            first_target.match_source, "unknown",
            "distinct from the only other voice so far -> promoted, rendered as Speaker N"
        );

        // gates.rs's own gray-zone fixture (merge_veto_silent_in_the_unsure_band):
        // cosine to `target` ~0.38 — above MAX_ACOUSTIC_COSINE_FOR_DISTINCT (0.30)
        // so it destroys distinctness, below MIN_ACOUSTIC_COSINE_FOR_MATCH (0.40)
        // so it does NOT fold into `target` — it originates its own new cluster.
        let later = b
            .assign_turn_acoustically(&[0.38, 0.0, 0.92496])
            .expect("later unrelated cluster");
        assert_ne!(later, target);
        assert_ne!(later, other);
        let (later_seg, _) =
            b.push_final_segment(60_000, 61_000, "a third voice".into(), None, None, None);
        assert!(b.assign_segment_speaker(&later_seg.id, &later, "local_first"));

        let second = b.snapshot_speakers_for_ui();
        let second_target = second
            .iter()
            .find(|r| r.id == target)
            .unwrap_or_else(|| panic!("target row present in {second:?}"));
        assert_ne!(
            second_target.match_source, "provisional",
            "target's OWN evidence never changed; only a later, unrelated cluster appeared \
             elsewhere in the meeting; a name already rendered on screen must not be revoked \
             to Unknown speaker"
        );
    }

    // Test 2: the SAME revocation reaching a population that could not have
    // been promoted at all before 65bbcef (single observation, minted
    // through the cannot-link door 4907eb3 opened).
    #[test]
    fn a_brief_speakers_name_also_survives_a_later_gray_zone_cluster() {
        let b = LiveTranscriptBuffer::new("m-scratch-promotion-revocation-cannot-link".into());

        let other = b
            .assign_turn_acoustically(&[0.0, 1.0, 0.0])
            .expect("other cluster");
        let (other_seg, _) =
            b.push_final_segment(0, 6_000, "other speaker".into(), None, None, None);
        assert!(b.assign_segment_speaker(&other_seg.id, &other, "local_first"));

        let target = b
            .attribute_turn_with_cannot_link(&[1.0, 0.0, 0.0], Some(false))
            .expect("cannot-link cluster");
        b.record_cannot_link_corroboration(&target);
        let (row, _) =
            b.push_final_segment(35_000, 36_800, "brief remark".into(), None, None, None);
        assert!(b.assign_segment_speaker(&row.id, &target, "local_first"));

        let first = b.snapshot_speakers_for_ui();
        let first_target = first
            .iter()
            .find(|r| r.id == target)
            .unwrap_or_else(|| panic!("target row present in {first:?}"));
        assert_ne!(
            first_target.match_source, "provisional",
            "segmenter corroboration alone must promote a one-observation cluster (65bbcef)"
        );

        let later = b
            .assign_turn_acoustically(&[0.38, 0.0, 0.92496])
            .expect("later unrelated cluster");
        assert_ne!(later, target);
        assert_ne!(later, other);
        let (later_seg, _) =
            b.push_final_segment(60_000, 61_000, "a third voice".into(), None, None, None);
        assert!(b.assign_segment_speaker(&later_seg.id, &later, "local_first"));

        let second = b.snapshot_speakers_for_ui();
        let second_target = second
            .iter()
            .find(|r| r.id == target)
            .unwrap_or_else(|| panic!("target row present in {second:?}"));
        assert_ne!(
            second_target.match_source, "provisional",
            "the exact same revocation now also reaches a class of cluster that, before \
             65bbcef, could never have been promoted in the first place"
        );
    }

    // Test 3: the one-way promoted set must never manufacture a promotion
    // for a cluster that has not, on any snapshot, genuinely cleared the
    // (untouched) evidence/distinctness gate. Complement to the two
    // reproductions above — monotonic promotion must never regress into
    // "every local hypothesis becomes permanent the moment it is observed
    // once"; only a real qualification may ever be remembered.
    #[test]
    fn one_way_promotion_never_grants_a_verdict_that_was_never_earned() {
        let b = LiveTranscriptBuffer::new("m-scratch-promotion-never-earned".into());

        let other = b
            .assign_turn_acoustically(&[0.0, 1.0, 0.0])
            .expect("other cluster");
        let (other_seg, _) =
            b.push_final_segment(0, 6_000, "other speaker".into(), None, None, None);
        assert!(b.assign_segment_speaker(&other_seg.id, &other, "local_first"));

        // Same gray-zone fixture the reproductions above use, but relative to
        // `other` from the very first observation: cosine ~0.38 is above
        // MAX_ACOUSTIC_COSINE_FOR_DISTINCT (0.30), so `weak` is never
        // acoustically distinct, and below MIN_ACOUSTIC_COSINE_FOR_MATCH
        // (0.40), so it still originates its own cluster instead of folding
        // into `other`.
        let weak = b
            .assign_turn_acoustically(&[0.92496, 0.38, 0.0])
            .expect("weak cluster");
        assert_ne!(weak, other);
        // One short final: never enough duration or repeat-final evidence to
        // confirm this cluster on its own merits either.
        let (weak_seg, _) = b.push_final_segment(10_000, 10_500, "hi".into(), None, None, None);
        assert!(b.assign_segment_speaker(&weak_seg.id, &weak, "local_first"));

        let first = b.snapshot_speakers_for_ui();
        let first_weak = first
            .iter()
            .find(|r| r.id == weak)
            .unwrap_or_else(|| panic!("weak row present in {first:?}"));
        assert_eq!(
            first_weak.match_source, "provisional",
            "weak has neither duration/repeat evidence nor acoustic distinctness -> \
             correctly Unknown speaker on its very first snapshot"
        );

        // A later, unrelated cluster and a second snapshot: exactly the
        // conditions the promotion-revocation defect exploits for a cluster
        // that WAS genuinely promoted. `weak` never was, so none of this may
        // grant it a promotion it did not earn.
        let later = b
            .assign_turn_acoustically(&[0.0, 0.0, 1.0])
            .expect("later unrelated cluster");
        assert_ne!(later, weak);
        assert_ne!(later, other);
        let (later_seg, _) =
            b.push_final_segment(60_000, 61_000, "a third voice".into(), None, None, None);
        assert!(b.assign_segment_speaker(&later_seg.id, &later, "local_first"));

        let second = b.snapshot_speakers_for_ui();
        let second_weak = second
            .iter()
            .find(|r| r.id == weak)
            .unwrap_or_else(|| panic!("weak row present in {second:?}"));
        assert_eq!(
            second_weak.match_source, "provisional",
            "the one-way promoted set must never manufacture a promotion for a cluster \
             that has not, on any snapshot, genuinely cleared the evidence or distinctness \
             gate — this only prevents LOSING a qualification, it must never GRANT one"
        );
    }
}

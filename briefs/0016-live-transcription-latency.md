# Brief 0016 — Live transcription latency

> **Status:** Implemented (branch `perf/live-transcription-scaling`)
> **Owner:** Numan Ibn Mazid
> **Tracks:** PERF / DESKTOP / TRANSCRIPTION

## Problem

Live captions in the Echo tab felt laggy. The symptoms compounded along two
axes:

1. **Meeting length**: captions felt progressively slower the longer a
   session ran — a 60-minute meeting was visibly more sluggish at the end
   than at the start.
2. **Speech speed**: faster talkers made the lag worse, with captions
   appearing to “catch up” between sentences rather than tracking word by
   word.

Backend transcription is **Speechmatics realtime** (locked in by the user;
brief 0003). The Speechmatics server-side `max_delay = 0.7 s` floor on
finals is what it is — we cannot push below it without trading off
accuracy. Everything else in the pipeline is fair game.

## Diagnosis

We mapped the full pipeline end to end. Two distinct classes of bottleneck
emerged:

### Class A — Per-event work that scales with N (meeting length)

Every Speechmatics partial event was forced through O(N) JS work, where N
is the number of finalised segments in the meeting:

- **A1.** `LiveTranscriptPartialLayer` called `mergePartialIntoSentences`
  twice on every partial (once to compute `tail`, once to compute
  `prefixCount`). Each call did `[...finalSentences.slice(0, -1), …]` —
  an O(N) array copy. At 3–10 partials/sec on a long meeting this was the
  dominant frontend cost (Speechmatics emits partials as words are
  recognised, so fast speech *also* drove up the partial cadence —
  scaling A1's cost by a second factor).
- **A2.** `LiveTranscript` re-ran `groupIntoSentences(finalSegments)`,
  `speakerOrder`, and `maxTranscriptSpanMs` on **every** final landing.
  Each is O(N). Over a 60-minute meeting at ~1 final/sec the total work
  is O(N²) — captions getting slower the longer the meeting runs.
- **A3.** `useTranscript`'s `transcript-segment` listener did
  `setFinals(prev => [...prev, payload])` — an O(N) array spread per
  final. Same O(N²) accumulation as A2.

### Class B — Per-event work that's small but compounds at high cadence

- **B1.** `LiveTranscriptPartialLayer` re-rendered the whole tail subtree
  (PartialLayer → LiveBody → PartialTail → StreamingTailRow →
  SentenceRow) on every Speechmatics partial — 5–10 React reconciliations
  per second on fast speech, each ~1–5 ms.
- **B2.** Speechmatics's realtime API re-emits identical partial bodies on
  its internal cadence whenever no new word has been recognised; those
  cost an IPC payload + a React render the frontend already short-circuits.

### Class C — Audio path latency (lower bound on capture-to-wire delay)

- **C1.** The mixer drained exactly one 20 ms chunk per tick. Bursty
  inputs — WASAPI loopback callbacks on Windows are often 40–100 ms,
  but even macOS WKWebView occasionally bursts after a hot path stall —
  accumulated audio in `mic_buf` / `sys_buf`. A 5-chunk backlog took 5
  ticks (= 100 ms) to clear, adding pure latency.
- **C2.** Mixer and Speechmatics send-loop both ran on independent 20 ms
  tickers. Worst-case the send tick fired *just before* the mixer
  produced a chunk, then waited a full 20 ms for the next tick. Avg
  ~10 ms / worst ~20 ms of pure alignment lag between the mixer's push
  and the WebSocket's send.

## Solution

Two rounds of changes, all on branch `perf/live-transcription-scaling`.

### Round 1 — kill the O(N) hot paths

#### R1.1 — O(1) partial tail decision

`apps/desktop/src/lib/transcriptTailView.ts`,
`apps/desktop/src/components/LiveTranscriptPartialLayer.tsx`

Rewrote `resolveTailViewState` to compute the merge/append decision and
the merged tail text directly from the last final sentence + the partial,
without touching the prefix. Replaced the second `mergePartialIntoSentences`
call inside `LiveTranscriptPartialLayer` with an O(1) check on
`tail.kind`. Cuts per-partial work from O(N) × 2 to O(1).

#### R1.2 — Incremental sentence grouping

`apps/desktop/src/lib/transcript.ts`,
`apps/desktop/src/components/LiveTranscript.tsx`

Added `appendSegmentsToSentences(prev, newSegments)` — extends a
pre-grouped sentence list with newly-arrived segments, preserving the
same continuation rules as `groupIntoSentences` but only walking the
appended tail.

`LiveTranscript` now keeps a ref-based cache of the last
`(finalSegments, sentences)` pair. When `finalSegments` is a pure append
(the dominant case — `transcript-segment` events always append in
`useTranscript`), it groups only the new tail and reuses the prefix
sentences. Falls back to full `groupIntoSentences` only when the array
shrinks or differs in the middle (in-place delta patches, fresh
snapshots, meeting swaps). Converts per-final O(N) work to O(1)
amortised.

Also skipped the sort branch in live-tail mode — finals from Speechmatics
already arrive chronologically, and the sort allocated a fresh array
O(N log N) per final for the same result.

#### R1.3 — Server-side partial deduplication

`apps/desktop/src-tauri/src/transcription/speechmatics.rs`
(`recv_messages_loop`)

Track the last-emitted partial text + speaker. When Speechmatics re-emits
an identical body (heartbeat-style duplicates), drop it in Rust instead
of paying the IPC + frontend cost only to short-circuit at
`setPartial`'s structural-skip check. Saves ~30–50% of partial IPC
volume during fast speech.

### Round 2 — kill the per-event React work and the audio-path slack

#### R2.1 — Mixer multi-chunk drain

`apps/desktop/src-tauri/src/audio/mixer.rs`

Replaced the one-chunk-per-tick drain with a per-wake loop that drains
every accumulated chunk in `mic_buf` / `sys_buf` (capped at 50 chunks =
1 second of catch-up). Steady state at real-time pace produces exactly
one chunk per tick — no change in behaviour. Bursty inputs (Windows
loopback, post-stall recoveries) clear in a single tick instead of
dribbling out 20 ms at a time.

#### R2.2 — Notify-driven send loop

`apps/desktop/src-tauri/src/audio/buffer.rs`,
`apps/desktop/src-tauri/src/transcription/speechmatics.rs`
(`send_audio_loop`)

Added a `tokio::sync::Notify` to `AudioRingBuffer`. The mixer's `push`
calls `notify_one()` after writing samples; the Speechmatics send loop
awaits `wait_for_push()` instead of a fixed 20 ms ticker. A
`SAFETY_WAKE_MS = 200` ms timeout still drives backlog management
(`trim_to_max_samples`, `skip_to_live`) during long silences and keeps
stop-signal handling responsive.

Eliminates the avg ~10 ms / worst ~20 ms mixer-vs-send alignment lag.

#### R2.3 — Imperative partial text patch (frontend hot path)

`apps/desktop/src/hooks/useTranscript.ts`,
`apps/desktop/src/components/LiveTranscriptPartialLayer.tsx`,
`apps/desktop/src/components/LiveTranscriptPartialTail.tsx`

The most invasive change. Bypassed React reconciliation entirely for the
in-flight partial text by splitting partial updates into two channels:

- **`partialStructureSnapshot`** — partial reference frozen at the last
  structural change (id / speaker / appear / disappear). `useTranscriptPartial`
  now returns this. React-side consumers (LiveTranscriptPartialLayer +
  its subtree) only re-render when the row's identity actually changes,
  which is rare.
- **`partialTextListeners`** — imperative subscribers fired on every
  partial event with `(text, speakerId)`. Exported as
  `subscribeToPartialText(meetingId, cb)`. Consumers patch the DOM
  directly without going through React.

`LiveTranscriptPartialTail` now:
- Renders its row structure once per structural change.
- Subscribes to `subscribeToPartialText` and patches `textSpanRef`'s
  `textContent` on every partial event (via `patchTailTextContent` —
  append-only when possible).
- Holds the truly-latest text in `latestPartialTextRef`, so the rare
  React re-render that *does* fire (e.g. a final landing while a
  partial is in flight, which changes `baseText` from the prefix's
  perspective) patches the DOM with the latest text rather than the
  stale value frozen in `partialStructureSnapshot`.

`LiveTranscriptPartialLayer` also subscribes to the imperative channel
to keep `followLiveTail` firing on text-only growth (the structural-
change-only `useLayoutEffect` would otherwise miss the in-flight tail
extending past the viewport's bottom edge).

Backward compatibility: `useTranscript` (used by `TranscriptOverlay`)
keeps the old "fire on every partial" behaviour via `subscribers`, so
the overlay still updates inline. The bypass is opt-in via the new
`useTranscriptPartial` / `subscribeToPartialText` pair.

## Effect

Approximate per-partial / per-final cost on a 60-min meeting (~3000
finals, 5 partials/sec at moderate speech):

|                                     | Before        | After R1     | After R2      |
|-------------------------------------|---------------|--------------|---------------|
| Per-partial frontend work           | 2× O(N) copy  | O(1) tail    | O(1) DOM patch (no React render) |
| Per-final frontend work             | O(N) grouping | O(1) append  | unchanged     |
| Mixer-to-WS audio lag (worst case)  | 100+ ms       | unchanged    | ~5 ms         |
| Speechmatics partial IPC volume     | 100%          | ~50-70%      | unchanged     |

The Speechmatics server's `max_delay = 0.7 s` floor on finals is the
dominant remaining latency component, by design.

## Validation

- 362/362 frontend tests pass (`pnpm exec vitest run` from repo root).
- 202/202 Rust tests pass (`cargo test --bin lumen` under
  `apps/desktop/src-tauri`).
- `tsc --noEmit` clean; `biome check` clean on all changed files.
- Rust changes compile cleanly; no new clippy warnings in changed files.
- Added unit tests:
  - `appendSegmentsToSentences` round-trips against `groupIntoSentences`
    (incremental builds the same result as a full re-group).
  - `appendSegmentsToSentences` does not mutate the previous tail
    sentence in place.

## Files touched

### Round 1
- `apps/desktop/src/lib/transcriptTailView.ts`
- `apps/desktop/src/components/LiveTranscriptPartialLayer.tsx`
- `apps/desktop/src/lib/transcript.ts`
- `apps/desktop/src/components/LiveTranscript.tsx`
- `apps/desktop/src/lib/transcript.test.ts` (new tests)
- `apps/desktop/src-tauri/src/transcription/speechmatics.rs`

### Round 2
- `apps/desktop/src-tauri/src/audio/mixer.rs`
- `apps/desktop/src-tauri/src/audio/buffer.rs`
- `apps/desktop/src-tauri/src/transcription/speechmatics.rs`
- `apps/desktop/src/hooks/useTranscript.ts`
- `apps/desktop/src/components/LiveTranscriptPartialLayer.tsx`
- `apps/desktop/src/components/LiveTranscriptPartialTail.tsx`
- `apps/desktop/src/components/LiveTranscript.tsx`

## How to apply (vocabulary / patterns to reuse)

- For any future React subtree that needs to update at high cadence
  (>10 Hz) without re-rendering its tree, follow the
  `partialStructureSnapshot` + `subscribeToPartialText` split: React
  state for *identity*, imperative subscribers for *content*. Hold the
  truly-latest content in a ref so unrelated React re-renders never
  regress the DOM.
- For any tokio-thread-to-non-tokio-thread "wake me when new data is
  ready" hand-off, prefer `tokio::sync::Notify` over a fixed ticker.
  `notify_one()` is non-blocking from any thread.
- For O(N²) accumulation patterns (per-final work over the full
  transcript), prefer maintaining an incremental derived state — cache
  the previous input by reference identity and only re-process the
  appended tail. Fall back to a full rebuild only when the input
  array's middle changed (in-place patches, fresh snapshots).

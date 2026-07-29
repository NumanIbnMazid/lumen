# W7 — realtime-audio-engineer (session 5, 2026-07-29)

Scope: kickoff `waiting` branch, stop-path wedge bound, uplink root-cause
instrumentation, latency distribution. Files touched are confined to the
ownership set (`transcription/**`, `live_transcript_buffer.rs`,
`ipc/transcription.rs`, `ipc/recording.rs`, `audio/mixer.rs`, new tests).

Evidence tiers used below, strongest first:
**T1** real user data · **T2** labelled corpus with timing truth ·
**T3** native replay through the real pipeline · **T4** unit test · **T5** source
reading / arithmetic only.

---

## FINDING 1 (NEW, P0) — the restored stop bound does NOT bound a socket that wedges *before* Stop

Tier: **T5 source + T3 native replay** (replay added, see below).

Session 4 restored an unconditional bound inside `flush_and_finalize`
(`transcription/soniox.rs:754-759`). That bound only covers the **stop-time
flush**. It does not cover the identical wedge one statement earlier, in the
ordinary send loop:

- `send_audio_loop` (`soniox.rs:609-612` `ws_tx.feed(...).await`, `:620`
  `ws_tx.flush().await`) has **no timeout**. A peer that stops reading collapses
  the TCP window; the write pends indefinitely.
- While pended, the loop never reaches `if *stop_signal.borrow()`
  (`soniox.rs:523`), so `flush_and_finalize` — and therefore its timeout — is
  **never entered**.
- `receive_loop` is in its `drain_deadline == None` arm (`soniox.rs:950-964`),
  which has no timer; it awaits `finalize_sent.changed()` (never fires, because
  only `flush_and_finalize` fires it) or `ws_rx.next()` (a silent-but-open peer
  never yields).
- So neither arm of `stream_once`'s `select!` (`soniox.rs:434-471`) can complete
  → `stream_with_reconnect` never returns → `rt.block_on` never returns → the
  streamer thread never exits → `stop_and_join` blocks on `h.join()` forever
  (`transcription/mod.rs:294-298`) → `active_backend` is never cleared →
  `try_begin_kickoff` refuses **every later recording for the life of the
  process**.

This is exactly the B5 failure mode session 4 believed it had closed, moved from
the stop path to the run path. User-visible signature is identical to the
owner's original report: recording works, captions never start again.

It also makes `KICKOFF_RETRY_BUDGET_MS`'s derivation from
`soniox::WORST_CASE_STOP_HOLD_MS` an **arithmetic hope rather than an enforced
bound** — nothing in the code enforced that the stop hold is ever ≤ that value.

**Fix applied** (see below): a third, independent arm in `stream_once` that arms
an absolute `WORST_CASE_STOP_HOLD_MS` deadline the moment Stop is observed and
drops both loop futures when it expires. That converts the constant the kickoff
budget is derived from into a bound the runtime actually enforces.

---

(working notes continue; this file is appended to
`docs/project/handoffs/agent-findings-2026-07-28.md` as work proceeds)

---

## RESULT 1 — both stop bounds now proven at native tier (T3)

New file `apps/desktop/src-tauri/src/transcription/stop_wedge_injector.rs`
(registered `transcription/mod.rs`). A real loopback WebSocket peer completes the
handshake and then **stops reading** — the wedge is produced by the OS collapsing
the TCP window, not by a fake sink.

`cargo test --bin lumen stop_wedge_injector -- --nocapture --test-threads=1`
→ **`test result: ok. 3 passed; 0 failed`** (38.40 s)

```
[stop-wedge] flush_and_finalize returned in 10.00s (budget 10.00s);
             dropped 258.80s; signals ["soniox_stop_flush_wedged"]
[run-wedge]  stop_and_join returned in 25.25s (bound 25.25s);
             vendor read 32000 bytes before stalling;
             wire clock Some(25000)ms / Some(800000) bytes; tap clock Some(26000)ms;
             signals ["soniox_no_committed_lines", "soniox_stop_hold_exceeded"]
```

- **"Stopping can no longer hang" is now TESTED, both ways.** The
  `soniox_stop_flush_wedged` path — which the QA live run explicitly recorded as
  never exercised — is exercised, and the restored bound holds to the millisecond
  of its budget.
- **`stop_and_join` returns in 25.25 s = exactly `WORST_CASE_STOP_HOLD_MS`**, and
  `active_backend` is cleared. Before the FINDING-1 fix this case did not return
  at all; the test is written with an outer timeout so a regression fails in
  finite time rather than hanging the suite.
- The **wire clock lagging the tap clock by 1.00 s** (25.000 s accepted by the
  socket vs 26.000 s taken from the ring) is the new LUM-0090 B3 instrument doing
  the job the ticket has wanted since 2026-07-28 — see RESULT 2.

## RESULT 2 — the byte counter at the socket write now exists and is persisted (T4+T3)

`live_common.rs`: `UplinkDrainMeter::record_send` is replaced by
`record_feed(bytes, audio_ms, blocked)` + `record_flush(blocked)`. The wire clock
(`audio_ms_sent`, `bytes_written`) advances **only after `Sink::flush` returns
Ok**, i.e. once the bytes are in the kernel socket buffer. A pended write leaves
it stationary instead of optimistically advanced.

- `live_common.rs:269 audio_ms_sent is never used` — the abandoned instrument
  session 4 flagged — **is now read by production** (`soniox.rs` send loop) and
  the dead-code warning is gone.
- New durable evidence on `TranscriptStreamEvidence`: `uplink_wire_audio_ms`,
  `uplink_wire_bytes`. `sent_audio_ms − uplink_wire_audio_ms` is exactly the
  audio taken from the ring and never delivered, so the next real failure is
  attributable from the persisted transcript document without the rotated log.
- The stall log now also names the wire clock and the pending (fed-but-unflushed)
  audio.
- Applied to `soniox.rs` (incident vendor) and `relay.rs`. **NOT** applied to
  `speechmatics.rs`, which keeps its own pre-`live_common` copy of the send loop
  — named as a gap, not silently skipped.

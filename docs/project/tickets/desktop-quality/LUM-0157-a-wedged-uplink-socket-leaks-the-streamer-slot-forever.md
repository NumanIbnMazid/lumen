# LUM-0157 — A vendor socket that wedges before Stop leaks the streamer slot for the life of the process

**Status:** In Progress
**Track:** desktop-quality
**Priority:** P0
**Owner:** realtime-audio-engineer
**Created:** 2026-07-29
**Updated:** 2026-07-29
**Issue:** #198
**Related:** LUM-0090, LUM-0144, LUM-0151

## Problem

Session 4 restored an unconditional time bound on the Soniox stop path after the
LUM-0090 work had deleted it (`transcription/soniox.rs`, `flush_and_finalize`
wrapped in `tokio::time::timeout(stop_flush_budget(...))`). That bound covers a
socket that wedges **after** Stop. It does not cover the identical wedge one
statement earlier, and that gap has the same consequence:

- `send_audio_loop`'s `ws_tx.feed(...).await` and `ws_tx.flush().await` have no
  timeout. A peer that stops reading collapses the TCP receive window and the
  write pends indefinitely under zero-window probing.
- While pended, the loop never reaches its `if *stop_signal.borrow()` check, so
  `flush_and_finalize` — and therefore its timeout — is **never entered** and
  `finalize_sent` is never armed.
- `receive_loop` is then in its `drain_deadline == None` arm, which has no timer
  at all: it awaits `finalize_sent.changed()` (never fires) or `ws_rx.next()` (a
  silent-but-open peer never yields).
- Neither arm of `stream_once`'s `select!` can complete →
  `stream_with_reconnect` never returns → `rt.block_on` never returns → the
  streamer thread never exits → `TranscriptionHandle::stop_and_join` blocks on
  `h.join()` **forever** → `active_backend` is never cleared →
  `try_begin_kickoff` refuses **every later recording for the life of the
  process**.

`ipc/recording.rs`'s `ASR_DRAIN_TIMEOUT = 30 s` does not save this: it bounds the
*finalize* worker's wait, not the join, so the user-visible stop completes while
the slot stays held. The presentation is therefore identical to the owner's
2026-07-28 report — recording works, captions never start again — and the loud
kick-off retry added this round then fails on every subsequent attempt.

Second-order defect: `ipc/transcription.rs::KICKOFF_RETRY_BUDGET_MS` is
*derived* from `soniox::WORST_CASE_STOP_HOLD_MS` with a compile-time assert. That
derivation was an arithmetic claim about a value nothing in the runtime
guaranteed. A hold longer than the constant was reachable, and unbounded.

## Fix

`transcription/soniox.rs`, `stream_once`: a third, independent `select!` arm that
arms an absolute `WORST_CASE_STOP_HOLD_MS` deadline the moment Stop is observed
and drops both loop futures when it expires — cancelling any pended socket write,
aborting the receiver, marking the stream `soniox_stop_hold_exceeded`, and
returning `StreamExit::Stopped` so the slot is released.

This makes `WORST_CASE_STOP_HOLD_MS` a bound the runtime **enforces** rather than
one the arithmetic merely asserts, which is what the kick-off retry budget needs
in order to be derivable from it at all.

## Acceptance criteria

- [x] A wedged socket before Stop still releases the streamer slot, proven at
      native-replay tier against a real loopback peer that stops reading.
      Measured: `stop_and_join returned in 25.25s (bound 25.25s)`,
      `active_backend` cleared, signal `soniox_stop_hold_exceeded`.
- [x] The stop-time flush wedge — never exercised before — is exercised and its
      restored bound holds. Measured: `flush_and_finalize returned in 10.00s
      (budget 10.00s)`, `<fin>` barrier armed on the wedged path,
      `soniox_stop_flush_wedged` recorded, 258.80 s of undelivered audio typed
      rather than silent.
- [x] The kick-off retry budget's derivation is asserted against the real
      constants (last attempt lands strictly after the vendor's stop hold), not
      against mirrored literals.
- [x] `cargo check --all-targets` clean; no new dead-code warnings.
- [ ] Verified in the running app against a real wedged vendor. **Not done** —
      inducing a real vendor-side zero-window stall from the desktop is not
      something this round could arrange; the loopback peer is the closest
      faithful reproduction and it drives the real `start_soniox` /
      `stop_and_join` pair.

## Evidence

`apps/desktop/src-tauri/src/transcription/stop_wedge_injector.rs` (new).
`cargo test --bin lumen transcription::stop_wedge_injector -- --nocapture`
→ `test result: ok. 4 passed; 0 failed; 0 ignored` (41.87 s).

## Still open (carried, not fixed here)

**Producer-side ring cap is still absent.** `MAX_FRAMES_PER_WAKE` bounds feed
*count*, not duration, so during a wedge the ring keeps growing between wakes at
the capture rate (48 kHz mono i16 ≈ 96 KB/s ≈ 5.8 MB per wedged minute). The
session-level harm is now bounded — the wedge cannot outlive Stop by more than
`WORST_CASE_STOP_HOLD_MS` — but growth during recording is bounded only by
meeting length. Audio is never lost from the WAV (`audio/mixer.rs` writes the
WAV *before* pushing the ring), so this is memory pressure and caption lag, not
data loss. The structural fix is a capacity bound in `AudioRingBuffer::push`
(`audio/buffer.rs`), which is outside this agent's file ownership; the proposed
diff is recorded in `docs/project/handoffs/agent-findings-2026-07-28.md`.

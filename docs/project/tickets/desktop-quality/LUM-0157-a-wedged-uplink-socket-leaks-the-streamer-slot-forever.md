# LUM-0157 — A vendor socket that wedges before Stop leaks the streamer slot for the life of the process

**Status:** In Progress
**Track:** desktop-quality
**Priority:** P0
**Owner:** realtime-audio-engineer
**Created:** 2026-07-29
**Updated:** 2026-07-30
**Issue:** #198
**Related:** LUM-0090, LUM-0144, LUM-0151

## Problem

The Soniox stop path originally bounded only `flush_and_finalize`. That covers a
socket that wedges **after** Stop, but not a write already pending when Stop is
pressed. The same failure class also existed in Speechmatics, ElevenLabs, and
the managed relay:

- connect, config, feed, flush, or final-control awaits could outlive the
  recording;
- a receive-side close could cancel a send future after it removed PCM from
  the ring but before a successful flush, erasing the loss duration;
- a producer could enforce the ring ceiling before any send loop started, but
  no terminal path transferred those drops to durable stream evidence;
- the relay retried a connected single-use ticket after a post-upgrade error.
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
the slot stays held. The presentation is therefore: recording works, captions
never start again, and the loud
kick-off retry added this round then fails on every subsequent attempt.

Second-order defect: `ipc/transcription.rs::KICKOFF_RETRY_BUDGET_MS` is
*derived* from `soniox::WORST_CASE_STOP_HOLD_MS` with a compile-time assert. That
derivation was an arithmetic claim about a value nothing in the runtime
guaranteed. A hold longer than the constant was reachable, and unbounded.

## Fix

- `AudioRingBuffer::push` enforces the absolute 10-second PCM ceiling. Every
  backend configures it before starting and terminal accounting persists both
  producer-shed and still-retained audio.
- Speechmatics, ElevenLabs, Soniox, and relay connect/write/finalization awaits
  are stop-aware and time-bounded.
- A shared pending-sample counter is owned outside each send future. PCM is
  added immediately after ring drain and cleared only after a successful
  socket flush; receive-first cancellation therefore records exact typed loss.
- Speechmatics Stop is sender-owned: tail PCM and `EndOfStream` go first, then
  the receiver gets a bounded window for `EndOfTranscript`.
- Sender failures abort silent receivers immediately. Provider-final waits run
  only after a successful user Stop.
- ElevenLabs final-commit and final-flush failures after a successful tail send
  mark the transcript incomplete before the receiver is aborted.
- Relay post-connect errors are terminal and never retry the consumed ticket.
- Managed Soniox and ElevenLabs re-grant waits can release the streamer as soon
  as Stop is observed, even though the detached HTTP task may finish later.

## Acceptance criteria

- [x] A wedged socket before Stop releases the streamer slot, proven through
      the real Soniox handle against a loopback peer that stops reading.
- [x] The stop-time flush wedge — never exercised before — is exercised and its
      restored bound holds; the `<fin>` barrier is armed and undelivered PCM is
      typed rather than silent.
- [x] The kick-off retry budget's derivation is asserted against the real
      constants (last attempt lands strictly after the vendor's stop hold), not
      against mirrored literals.
- [x] Real-loopback zero-window regressions cover Speechmatics, ElevenLabs,
      Soniox, and relay: retained PCM never exceeds 10 seconds, write failure is
      bounded, and drained audio loss is durable.
- [x] A healthy Speechmatics Stop proves tail audio precedes `EndOfStream` and
      the terminal transcript plus `EndOfTranscript` arrive before slot release.
- [x] Every route cancels a TCP peer that accepts but never upgrades, releases
      its backend slot, and accounts both producer-shed and retained PCM.
- [x] Relay Stop before `ready` is prompt and typed; a post-connect relay error
      produces exactly one server accept for the single-use ticket.
- [x] ElevenLabs tail audio can succeed and then have its final commit rejected
      without presenting a complete transcript; a synthetic sink regression
      isolates that exact ordering.
- [x] `cargo check --all-targets` clean; no new dead-code warnings.
- [ ] Verified in the running app against a real wedged vendor. **Not done** —
      inducing a real vendor-side zero-window stall from the desktop is not
      something this round could arrange; the loopback peer is the closest
      faithful reproduction and it drives the real `start_soniox` /
      `stop_and_join` pair.

## Evidence

`apps/desktop/src-tauri/src/transcription/stop_wedge_injector.rs` and
`socket_test_support.rs`.
`cargo test --bin lumen transcription::stop_wedge_injector -- --nocapture`
→ 9/9 passed. Focused vendor-module suites and the four shared zero-window
regressions also pass.

## Still open (carried, not fixed here)

The real-vendor desktop matrix remains open. Loopback faults prove the client
contract without relying on an external provider incident, but do not replace
managed/direct live acceptance for every configured vendor.

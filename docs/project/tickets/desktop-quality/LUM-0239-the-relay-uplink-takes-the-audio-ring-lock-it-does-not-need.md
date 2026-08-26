# LUM-0239 — The relay uplink takes the audio ring lock it does not need

**Status:** In Progress
**Track:** desktop-quality
**Priority:** P2
**Type:** chore
**Owner:** Unassigned
**Created:** 2026-08-22
**Updated:** 2026-08-22
**Issue:** #301
**Related:** LUM-0222 (flaky-test triage), LUM-0192

## What is actually wrong

`send_audio_loop` in `apps/desktop/src-tauri/src/transcription/relay.rs` acquires the audio ring's
**synchronous** mutex eleven times per loop iteration. Five of those move audio
(`try_drain_chunk`, :613). Six do no work at all — `ring.len()` at :525, :551, :574, :588, :680 and
`skip_to_live` at :558. Soniox reads the length once into a local instead
(`let mut queued_samples = ring.len();`, `soniox.rs:743`).

Relay also puts 20 ms of audio in each wire frame (`RELAY_WIRE_BATCH_MS` 100 / `FRAME_MS` 20 = 5
frames per iteration) where the other adapters carry 100 ms, so it pays roughly five times the
contended-lock traffic per byte sent.

This is avoidable lock traffic on the live audio ring, on the managed-routing uplink path. It is an
efficiency defect.

## What is NOT wrong, stated because this ticket was nearly filed as the opposite

**The relay sender is bounded and does return on a stalled socket.** An earlier reading of the
failing test called this a production hang that freezes live captions. That was wrong and is
withdrawn. Measured, with only the test's own budget raised to 240 s: 4/4 pass at 33.97 / 36.03 /
35.66 / 36.06 s, with `result.is_err()`, `dropped_audio_ms > 0` and a `relay_uplink_*` degradation
signal all holding. Every bounded socket await in a full run costs under 0.4 s combined.

## Why the test fails, and why it looked flaky

`transcription::relay::tests::stalled_real_socket_is_bounded_and_records_drained_audio_loss`
allows `UPLINK_WRITE_TIMEOUT` (3 s) + 12 s. The sender needs ~35 s to get there, because the test's
own producer starves it:

- `saturate_ring` (`socket_test_support.rs:135-149`) loops `ring.push(1 s of PCM)` then
  `yield_now()`, which yields the **task**, not the OS thread, so it re-acquires the ring mutex
  almost immediately. `push` holds that mutex across a 16,000-element extend plus a
  16,000-element drain, in an unoptimised test build.
- A `sample` profile of the running test put **3418 of 3420** in-poll samples on the ring mutex
  (2281 at relay.rs:613), and exactly 1 in `ws_tx.flush`. Wall-clock accumulators agree: socket
  awaits 0.09 s and 0.36 s over two ~30 s runs, against 17.22 s and 18.66 s inside
  `try_drain_chunk`.
- Because the lock is synchronous, nothing is awaiting, so no `tokio::time::timeout` can bound it —
  and with both of the two workers parked, the timer wheel is not serviced either, which is why the
  test's own 15 s timeout was once observed firing 6.9 s late, at 21.90 s.

**It fails on an idle machine and passes on a busy one** — 8/8 passing at load average ~40, ~4.15 s
each. An idle machine runs the two workers truly in parallel and maximises the mutex ping-pong. That
inversion is why earlier sessions recorded it as "a flake that passes in isolation": they ran it
while the machine was loaded.

**It is not a regression.** It fails 3/3 at commit `fc2022bf`, which introduced it, and 3/3 at
commit `4f2a007e`, the last one to touch `relay.rs`.

## Scope

1. Cache the ring length in `send_audio_loop` instead of re-acquiring the mutex for it, following
   the Soniox precedent. Production behaviour must be unchanged: the same audio is sent, the same
   shedding and drop accounting happen, the same degradation signals are recorded.
2. Stop the test harness's producer from barging. `saturate_ring` keeps the ring saturated so the
   sender never runs out of work; it does not need to spin. Replacing `yield_now()` with a 1 ms
   sleep still pushes about 1000x realtime and, measured, keeps the ring pinned at its
   160,000-sample hard limit for the whole run — the test premise is preserved exactly, while the
   test goes back to measuring what its name says it measures.

## Out of scope

- Changing `UPLINK_WRITE_TIMEOUT`, the test's budget, or any assertion in the test. The bound is
  correct and the assertions are the point.
- `AudioRingBuffer`'s own locking strategy. Making it lock-free is a larger change with a larger
  blast radius, and this ticket does not need it.

## Acceptance

- The test passes on an **idle** machine, repeatedly, within its unmodified 15 s budget, with every
  existing assertion intact.
- The three sibling adapters' equivalents still pass.
- `cargo test --bin lumen -- --test-threads=1` is green.
- No production behaviour change: the diff to `send_audio_loop` is bookkeeping only.

## Verification

- `cargo test --bin lumen stalled_real_socket_is_bounded -- --test-threads=1`, three times, idle.
- Full single-threaded bin suite; `cargo fmt --check`; `cargo clippy --bin lumen`.

## Notes

- 2026-08-22 — Opened from a measured diagnosis (workflow `relay-uplink-bound`: three read-only
  readers, one measurement agent owning an idle machine, one diagnosis, three adversarial refuters,
  all three returning "survives"). Full evidence in the run's
  `findings/` and in the diagnosis recorded on this ticket.

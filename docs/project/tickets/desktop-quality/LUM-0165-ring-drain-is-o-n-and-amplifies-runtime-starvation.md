# LUM-0165 — The audio ring drain is O(ring length) and amplifies the starvation it suffers from

**Status:** In Progress
**Track:** desktop-quality
**Priority:** P2
**Owner:** Unassigned
**Created:** 2026-07-29
**Updated:** 2026-07-29
**Landed:**
**Related:** LUM-0090 (the ~1/5-realtime uplink tap), LUM-0157, decision 0001; `docs/project/handoffs/session6/W14-mandate-sweep.md` Item C

## Problem

`AudioRingBuffer::try_drain_chunk` (`apps/desktop/src-tauri/src/audio/buffer.rs:66-78`) is
`buf.drain(..chunk_samples).collect()` on a **`Vec`**. `Vec::drain` **memmoves the entire
remaining tail when the drain guard drops**, so each call is **O(ring length)**, not O(chunk).

Cost at the owner's own measured peak backlog of **149.92 s**:

| | |
| --- | ---: |
| ring contents at peak | 7.2 M samples |
| memmoved **per 100 ms frame drained** | **14.4 MB** |
| frames drained per wake (`MAX_FRAMES_PER_WAKE`) | 10 |
| **memmoved per wake** | **~144 MB** |

…and it happens on the **single thread the uplink shares with the receive loop**
(`soniox.rs:158-164`; `receive_loop` is spawned onto the same runtime at `:416`).

**This is a positive feedback loop.** A deep ring makes draining dramatically more expensive →
the runtime is starved further → the ring deepens.

## Why this matters more than it did last week

Session 6 established by **native replay** that **runtime head-of-line blocking on the shared
current-thread runtime is a *sufficient* cause of a sub-realtime uplink tap** — 0.52x with the
socket entirely willing, against a socket-backpressure arm that separates 74x one way and
infinitely the other. That is no longer a hypothesis.

This defect is an **amplifier of exactly that mechanism**, and it is the cheapest thing on the
file to remove: **it involves no loss policy and no product decision.** By contrast the
producer-side ring cap (assessed the same session, deliberately not implemented) requires a
typed-loss plumb across three files plus a product call on the cap value, because a naive cap in
`push` would introduce **silent** audio loss — worse than the unbounded growth it fixes.

**So this is the better first move on `buffer.rs`.**

## Status of the claim

**This is a LEAD, not a measurement.** It is arithmetic on the data structure plus the owner's
recorded peak backlog. **Nobody has measured the actual time spent in `drain` during a
degraded session.** It is stated as a lead deliberately; do not promote it to a cause without a
measurement.

## Goals

- Draining a chunk costs O(chunk), not O(ring).
- No change to what audio is kept or dropped — this is a data-structure change only.

## Non-goals

- The producer-side ring cap. Separate, needs a product decision, and must type its loss.
- Anything that changes shedding policy or `dropped_audio_ms` accounting.

## Implementation plan

- `apps/desktop/src-tauri/src/audio/buffer.rs` — replace the `Vec` with a `VecDeque`, or keep
  the `Vec` and add a head cursor with periodic compaction. `VecDeque` is the smaller change;
  the cursor avoids the non-contiguous-slice friction at the drain site. Pick after reading the
  call sites — the drained chunk is handed to `pcm16le_bytes(&samples, native_rate)`, which
  wants a contiguous slice.
- Add a test asserting drain cost does not scale with ring depth — e.g. that draining one chunk
  from a deep ring touches a bounded number of samples. **Assert the invariant, not a wall-clock
  time**, or the test will be flaky on a loaded machine.

## Data model / migrations

None.

## Acceptance criteria

- [ ] Draining one chunk from a deep ring is O(chunk).
- [ ] Audio in and audio out are byte-identical to today for the same input — **no sample is
      gained or lost by this change.**
- [ ] A test pins the invariant and is shown red against the current implementation.

## Verification

- [ ] `cargo test` in `apps/desktop/src-tauri`, read from the **`test result:`** line.
- [ ] **Native replay through the real uplink path.** The reproduced head-of-line-blocking
      harness is the right vehicle: it must use
      `#[tokio::test(flavor = "current_thread")]` — **every pre-existing uplink harness in
      `soniox.rs` uses `multi_thread`, which is exactly why none of them could ever reproduce a
      concurrency failure that only happens when the send loop has no spare worker.** A harness
      whose concurrency shape differs from production cannot reproduce a concurrency bug.
- [ ] Zero new dead-code warnings; the baseline set is exactly four
      (`db/mod.rs:5898`, `session_chat_ai.rs:250`, `:551`, `:556`), compared as a **set** with
      `grep -E "is never (used|read|constructed)"`.

## Risks / edge cases

- `VecDeque` gives a non-contiguous slice; the drain site currently hands a contiguous `Vec` to
  the resampler. Do not silently introduce a copy that reinstates the same O(n) cost.
- This sits on the shared primitive used by **all four** backends, so a mistake here is not
  contained to Soniox.

## Notes / updates

- 2026-07-29 — Found while assessing the producer-side ring cap, not by looking for it. Nothing
  committed; status stays In Progress per LUM-0147.

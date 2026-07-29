# W36 — LUM-0163 / LUM-0165 / LUM-0166 (session 8)

Agent: realtime-audio-engineer (W36). Branch `feat/lum-0119-speaker-harness`, HEAD `cb3637d`.
**Read-only git throughout — no stash/checkout/reset/commit/clean.** Nothing committed.
**`~/.lumen` was not modified.** All three tickets stay **In Progress**.

Baseline captured at start:

- Dead-code SET (4, unchanged from the record; line numbers moved with the working tree):
  - `session_chat_ai.rs:250` — function `build_system_prompt` is never used
  - `session_chat_ai.rs:560` — variant `Session` is never constructed
  - `session_chat_ai.rs:565` — function `complete_chat_raw` is never used
  - `db/mod.rs:6363` — method `flush_live_transcript_buffer` is never used
- `~/.lumen` inventory (206 entries, depth 2) snapshotted read-only for an end-of-run diff.

**LUM-0162 re-verified cheaply before trusting a Rust run.** `runtime_paths.rs::lumen_data_dir()`
checks the replay quartet first, then `is_test_process()` → `temp_dir()/lumen-test-root-<pid>`,
then the real root. The `deps/`-parent detector plus `cfg!(test)` is memoised in a `OnceLock`.
Three tests in it assert the redirect fires and is writable. A bare `cargo test` is safe.

**Standing hazard for anyone reading these gate numbers: the tree is shared and live.** Another
agent was editing `assemblyai_gateway_recap.rs` during this run; `cargo check` failed with 2–8
errors from *their* in-flight edits across a 3-minute window before going clean. Every number
below was taken from a compiling tree, but totals are not solely attributable to my change.

---

## LUM-0163 — off-grid context duplication

**Prior state (W22, session 7):** the fix was already applied to the working tree — the
`if / else if` chain replaced by the pure `final_acoustic_wakeup(local_first,
audio_clock_contexts_active, duration_ms)` rule, plus one regression test. Its native-replay
evidence (owner's two real meetings, `subfloor_probe` extended with `LUMEN_W8_CONTEXTS`) is
recorded in the ticket and I did not re-derive it.

**What was still open:** acceptance criterion 3 — *"The context count per minute of audio is
asserted, so a future change cannot silently double it again"* — had no test. The existing
regression test asserts the *decision*; nothing asserted the *consequence*.

### Changed

- `apps/desktop/src-tauri/src/speaker_engine/embedding_worker.rs:405-447` — new `#[cfg(test)]`
  `test_job_channel() -> (EmbeddingJobSender, CapturedJobs)`. A sender with no worker behind it,
  so a test can count what the live buffer enqueues. Queue depth is `JOB_QUEUE_CAP * 64`
  deliberately: `enqueue` is `try_send` and drops silently when full, so a production-sized queue
  would let a regression that *doubles* the context count still read as the expected count once
  it saturated — the test would go green on the bug.
- `apps/desktop/src-tauri/src/live_transcript_buffer.rs:3048-3136` — new test
  `one_minute_of_audio_schedules_exactly_the_cadence_grid_of_contexts`. Drives the **real call
  site** (`push_final_segment` + `enqueue_local_context_at`) on a `LiveTranscriptBuffer` with
  `local_first` and the audio clock active, interleaving the 4 s grid with 27 vendor finals of
  1 920 ms (the owner's measured median on `a6ee2513`) at 2 200 ms spacing.
- `apps/desktop/src-tauri/src/live_transcript_buffer.rs:904-926` — `local_speaker_evidence` doc
  extended to state the tie-break honestly (below).

### Red/green — measured, not argued

Temporarily reverting `final_acoustic_wakeup` to the pre-fix `if local_first &&
!audio_clock_contexts_active {…} else if duration >= MIN_EMBED_TURN_MS {…}` shape and running the
new test:

```
left:  [1920, 4000, 4120, 6320, 8000, 8520, 10720, 12000, 12920, 15120, 16000, 17320, 19520,
        20000, 21720, 23920, 24000, 26120, 28000, 28320, 30520, 32000, 32720, 34920, 36000,
        37120, 39320, 40000, 41520, 43720, 44000, 45920, 48000, 48120, 50320, 52000, 52520,
        54720, 56000, 56920, 59120, 60000]
right: [4000, 8000, 12000, 16000, 20000, 24000, 28000, 32000, 36000, 40000, 44000, 48000,
        52000, 56000, 60000]
```

**42 contexts vs 15 — +180%**, and the pre-fix list is visibly off-grid and self-overlapping.
The fix was restored immediately afterwards and the test is green.

### Tie-break (acceptance criterion 2)

Not claimed impossible, because it is not. Documented instead, with the residual named:
`local_speaker_evidence` resolves an equal-coverage tie to the **latest recorded** entry. On the
grid that is unreachable — consecutive ends are exactly one cadence apart and each context spans
`[end − cadence, end]`. **One** deliberate overlap survives: the stop-time tail in
`drain_embedding_pipeline` enqueues at the audio end without `claim_local_context_end`, and is
applied through the priority queue *after* the FIFO grid work, so it is the newest entry and wins
— the freshest evidence for the final turn, which is why it is scheduled. One context per
session, at a known position, not a race. Pre-fix, 83.3% of the live timeline overlapped
something else and "latest recorded" meant *whichever async embedding job finished last*.

### Evidence tier

**Tier 1 (reproduced against the owner's real meeting data)** — carried from W22 and not
re-derived: +135% / +77% recomputed from the owner's persisted rows, and both worlds replayed
through the production seam on the owner's decrypted audio (0.0% vs 83.3% / 66.9% self-overlap;
"rows only the grid can name" = 0).
**My addition is tier 4 (unit)**, but at the real call site and shown red.

### Unverified

- **Native replay + WER before/after was NOT run.** The ticket asks for it because a
  duration-threshold change on an adjacent path was unit-green and regressed WER 0.0253 → 0.0823.
  I did not run it: it needs a live vendor session, and the W22 replay artefacts (`w8/*-dump.json`,
  the decrypted WAVs) are gone from `/tmp`. The argument that this change cannot move WER — it
  only decides acoustic work *after* `push_final_segment` has already committed the text — is an
  argument, not a measurement. **This criterion is unmet.**
- Which cluster wins a contested row may still differ between the two worlds; that needs online
  clustering, which the probe does not do (W22's own limit, unchanged).

---

## LUM-0165 — ring drain is O(n)

**Prior state (W24, session 7):** `VecDeque` already applied; the ticket's magnitude claim
already refuted by microbenchmark; the ticket's own Verification item — a
`#[tokio::test(flavor = "current_thread")]` native replay arm — explicitly flagged **not done**.

### Changed

- `apps/desktop/src-tauri/src/audio/buffer.rs:137-143,145-181` — `tail_addr` helper and
  `front_drain_does_not_relocate_the_ring_tail`. Asserts the **invariant, not a wall-clock time**
  (the ticket's own instruction): the address of the ring's last sample is unchanged across a
  front drain. `Vec::drain(..n)` memmoves every remaining element down by `n`; `VecDeque`
  advances the head.
- `apps/desktop/src-tauri/src/audio/buffer.rs:183-217` —
  `every_sample_pushed_is_drained_exactly_once_and_in_order`, covering acceptance criterion 2
  ("no sample is gained or lost"), with uneven push batches so pushes and drains interleave
  off-boundary the way 20 ms mixer ticks do against 100 ms frames.
- `apps/desktop/src-tauri/src/transcription/soniox.rs:1932-2019` — new
  `#[tokio::test(flavor = "current_thread")]`
  `a_deep_ring_is_drained_faster_than_realtime_through_the_real_uplink`, reusing the existing
  `run_stall_arm` (real `send_audio_loop`, real loopback socket, production runtime topology).

### Red/green on the unit invariant — measured

Reverting `AudioRingBuffer::samples` to `Vec<i16>`:

```
assertion `left == right` failed: draining 1600 samples relocated the tail of a
160000-sample ring, so the call cost O(ring length), not O(chunk)
  left: 35120059774
 right: 35120062974
```

Exactly 3 200 bytes = 1 600 samples × 2. The two behaviour tests
(`every_sample_pushed_…`, `skip_to_live_keeps_tail`, `tap_clock_tracks_…`) stayed green under
both forms, which is correct — they are conservation tests, not structure tests.

### Native replay — and it produced a NEGATIVE result

```
[ring] SHALLOW: wire 5.00s wall 5.00s drain 1.00x | DEEP(300s): wire 252.00s wall 5.06s drain 49.80x
```

Greedy vendor, no hog, so socket backpressure and head-of-line blocking are excluded by
construction; the only difference between arms is ring depth at start. Then I re-ran the same
arm with the ring reverted to `Vec` — the O(ring-length) drain this ticket is about:

| ring type | preload | drain rate |
|---|---:|---:|
| `VecDeque` | 300 s | **49.80x** |
| `Vec` | 300 s | **49.72x** |
| `Vec` | 900 s | **49.89x** |

**No end-to-end difference at any depth the harness can reach — 30× and 90× the shipped 10 s
ceiling.** The ~50x is a *structural* ceiling, not a drain measurement: the feeder pushes every
20 ms, `Notify` stores at most one permit, and each wake sends at most `MAX_FRAMES_PER_WAKE`
(10) × 100 ms = 1 s of audio → 50 wakes/s × 1 s = 50x. Even moving hundreds of MB per wake, the
`Vec` drain fits inside the 20 ms budget.

**So the replay arm is deliberately NOT red against the pre-fix code, and that is its finding.**
It is the end-to-end confirmation of W24's refutation: **"amplifies runtime starvation" in this
ticket's title is not supported**, now at the tier the ticket itself demanded rather than by
microbenchmark. The reproduced sufficient cause of the ~1/5-realtime tap remains head-of-line
blocking on the shared current-thread runtime (sibling test, 74x separation); this change does
not touch it. What the new arm pins going forward is the catch-up ceiling itself.

I also corrected my own first draft of that test, which asserted "this arm was not runnable
before the fix" on the strength of the sibling SOCKET arm's comment. **I measured it and it is
false in this arm's regime.** The claim is removed.

### Evidence tier

**Tier 3 (native replay through the real pipeline)** for the end-to-end depth-independence
result; **tier 4 (unit)** for the O(chunk) invariant, shown red.

### Unverified

- The sibling **SOCKET arm regime is not covered**. Slow vendor + blocked socket gives ~10× the
  wall time at sustained depth, so it pays the old drain far more times; its comment about a
  300 s preload never finishing is about *that* shape. I did not re-run it, so I left the comment
  standing rather than refute it from a different-shaped arm.
- `push` cost before the change was never measured (W24's own note); "small in absolute terms"
  still stands rather than "no regression".

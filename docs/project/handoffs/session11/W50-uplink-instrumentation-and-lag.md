# W50 — uplink instrumentation on the blind vendor paths, and a real lag distribution

Agent: realtime-audio-engineer, session 11, 2026-07-29.
Owns `apps/desktop/src-tauri/src/transcription/**` exclusively this round.
**Written incrementally — if this file ends mid-section the run was killed.**

## Isolation record

Every edit and every `cargo` invocation ran inside a **private** APFS clone at
`<scratchpad>/w50-clone`. Nothing under the owner's `apps/desktop/src-tauri/src/`
was touched. `~/.lumen` never written; re-verified mid-run: `lumen.db` mode 0600,
size 66985984, mtime Jul 29 18:45:43, `~/.lumen/tmp` = 128 files, and
`find ~/.lumen -newermt '-20 minutes'` empty.

> ⚠ **The shared clone at `<scratchpad>/clone` is not a safe workspace.** I applied
> edits to `speechmatics.rs` and `elevenlabs.rs` there, verified them on disk, and
> minutes later both files were back to their pristine repo contents while
> `relay.rs` kept its edits. A later checksum pass showed that `clone` is also
> **stale** relative to the owner's worktree — its `soniox.rs` was missing ~65
> lines and its `live_transcript_buffer.rs` ~46 lines that are present in the
> repo. Something outside this agent writes that directory. I moved to a private
> `cp -cR` copy, re-synced its sources from the repo with `rsync` (repo → clone,
> never the reverse), and re-applied everything through an idempotent patch
> script (`<scratchpad>/w50/patch.py`) so a clobber costs one command, not a
> re-derivation. **Anyone else using `<scratchpad>/clone` this session should
> re-verify their own files are still there.**

Ports: mock vendors bound explicitly in the 8871-8874 band, each checked free
with `lsof` before binding and released at exit. 8787/1420/1440/1450 never
touched. No git state-changing command was run.

---

## 1. The blindness is confirmed, and it is worse than "two files have no call sites"

Verified by direct read of each send loop, not by grep count alone.

| path | ring depth | socket-blocked | wire clock | iteration split | per-wake drain cap | decision-0001 ring bound |
|---|---|---|---|---|---|---|
| `soniox.rs` (direct) | yes `:634,:686` | yes `:681` | yes `:682` | **yes** `:695,:705` | `MAX_FRAMES_PER_WAKE` 10 × 100 ms = 1 s | yes `:610` |
| `relay.rs` (managed) | yes `:469,:533` | yes `:522` | yes `:529` | **NO** | `wire_batch_frames` 5 × 20 ms = 100 ms | yes `:431` |
| `speechmatics.rs` | **NO** | **NO** | **NO** | **NO** | `UPLINK_FLUSH_BATCHES` 2 × 100 ms = 200 ms | **NO** |
| `elevenlabs.rs` | **NO** | **NO** | **NO** | **NO** | **none — drains whole backlog** | **NO** |

`speechmatics.rs::send_audio_loop` (`:693-808`) and `elevenlabs.rs::send_audio_loop`
(`:392-466`) do not construct an `UplinkDrainMeter` at all. They were not "missing
a few call sites"; there was no meter to call. Their only `LiveTranscriptBuffer`
write on the uplink was `record_dropped_audio`, and on Speechmatics only inside
the skip-to-live branch — which is **off by default** ("completeness is the
default"), so on the shipped default config Speechmatics persisted *nothing at
all* about its uplink.

This matters exactly as the task states: Speechmatics is the seed default and the
no-grant fallback.

### Three adjacent defects found while reading (reported, not fixed — see §5)

- **ElevenLabs has no per-wake drain cap.** `backlog_frames = queued_samples /
  frame_samples` with no `.min(...)` (`elevenlabs.rs:439`). This is the precise
  pattern `soniox.rs:637-643` documents as measured-harmful: "a pass blocked on a
  slow socket can span tens of seconds — during which the ring grows unchecked.
  The native replay measured a 15 s peak against a 10 s ceiling from exactly this."
- **ElevenLabs flushes per frame.** It uses `ws_tx.send(...)` (feed **and** flush)
  per 100 ms frame (`:445-448`) — the pattern `speechmatics.rs:769-774` documents
  as having "allowed capture to outrun the uplink" on Speechmatics.
- **Neither Speechmatics nor ElevenLabs applies the decision-0001 ring bound**
  (`should_shed_uplink`). Only `soniox.rs:610` and `relay.rs:431` do. With
  skip-to-live off (the default), the backlog branch on both of these paths is a
  `log::warn!` and nothing else — the ring is unbounded on the consumer side.

---

## 2. What was added (items 1 and 2 of the task)

All four send loops now write the same five things with the same meanings.
Applied by `<scratchpad>/w50/patch.py` (idempotent, anchor-checked, fails loud).

| field | soniox | speechmatics | elevenlabs | relay |
|---|---|---|---|---|
| `record_uplink_backlog_ms` | was | **added** | **added** | was |
| `record_uplink_send_blocked_ms` | was | **added** | **added** | was |
| `record_uplink_wire` | was | **added** | **added** | was |
| `record_uplink_iteration` | was | **added** | **added** | **added** |
| stall + drain warn logs | was | **added** | **added** | **added** |

Semantics held identical across vendors, deliberately:

- **Audio milliseconds are counted at the CAPTURE rate** on every path
  (`samples_to_ms(samples.len(), native_rate)`), while **bytes are counted at the
  wire** (16 kHz after resampling). They intentionally do not share a rate; this
  matches Soniox, which was the only prior definition.
- **The wire clock advances only after `flush`/`send` returns `Ok`.** A flush that
  never returns leaves it stationary rather than optimistically advanced — that
  stationarity is the property that makes `sent_audio_ms − uplink_wire_audio_ms`
  diagnostic after the fact.
- **ElevenLabs' byte counter is the base64-JSON envelope, not the raw PCM**,
  because the envelope is what the socket actually accepts. Its `record_flush` is
  called with `Duration::ZERO` because `Sink::send` already feeds *and* flushes,
  so the whole wait was charged once at the feed — no double count.
- **`record_uplink_iteration` is gated on "this iteration had audio waiting"** on
  every path, matching the existing contract in `live_transcript_buffer.rs:547`.
  On Speechmatics the gate is `send_now > 0` (the *capped* intent), because that
  is the analogue of Soniox's already-capped `backlog_frames` — gating on the raw
  ring depth would have made `uplink_stall_iterations` count a different thing on
  the two vendors.

### Relay's iteration split needed one thing the other vendors did not

The relay sender is **deliberately paced** (`advance_pacer`, `next_send_at`). A
naive `close_iteration` would have charged that intentional sleep to
`uplink_stall_starved_ms`, so "starved" would have meant *"paced normally"* on the
relay and *"runnable but not scheduled"* everywhere else. The pacer wait is now
measured separately and subtracted before the split is recorded, and the relay
also re-anchors the meter on its idle path and on both early-`continue` paths so
a silence is never charged to the next busy iteration.

### The 100 ms threshold question — decided, with the reason

**Decision: relay's stall threshold is 2 s, the same as every other vendor. The
100 ms figure is not a stall threshold and should not become one.**

Two reasons, in order of weight:

1. **100 ms is the designed steady state on that path, not a fault.**
   `RELAY_WIRE_BATCH_MS / FRAME_MS` = 5 frames = 100 ms is a *wire-coalescing*
   decision (one flush per 100 ms instead of one per 20 ms). Because the relay
   also paces, gaps at or above 100 ms occur on essentially every healthy
   iteration. A 100 ms threshold would fire constantly and the log would carry no
   signal — the opposite of the LUM-0166 intent.
2. **A per-vendor threshold makes an identical symptom read differently in two
   logs.** The threshold gates a *log line only*; the persisted evidence is
   ungated on every path. That asymmetry is the whole point — a gated sample is
   how this project's retracted "median 5.0 s, n=6" was produced.

**But the question surfaced something more important than the threshold.** The
number that actually bounds the relay is not the batch size, it is
`RELAY_RECOVERY_SPEED = 1.2` combined with the pacer. Derivation from the code:
each iteration sends at most 5 frames (100 ms of audio) and advances the pacer by
`5 × (20 ms / 1.2)` = 83.3 ms, so sustained relay throughput is capped at
**1.2× realtime**. Consequences:

| path | sustained drain ceiling | time to clear a backlog of B |
|---|---|---|
| `soniox.rs` | ~50× realtime (10 frames/wake × 50 notify wakes/s) | ≈ B/49 |
| `speechmatics.rs` | ~10× realtime (2 frames/wake × 50 wakes/s) | ≈ B/9 |
| `elevenlabs.rs` | unbounded (no per-wake cap) | ≈ 0 |
| `relay.rs` | **1.2× realtime** | **B / 0.2 = 5 × B** |

So on the managed path a 10 s backlog needs **50 s** to clear, and a 35 s backlog
— the value in the owner's own incident log — would need **175 s**. That is an
order of magnitude slower than any direct vendor, and it is *deliberate*
(`relay.rs:56-58`: a multi-second burst is "what Soniox rejects or turns into
stale captions"). I am **not** changing it: the trade-off is real and the fix
belongs server-side, not in a constant bump. But it should be a known, written
number rather than an emergent one, and it is a strong candidate explanation for
"managed sessions feel laggier to recover" if that is ever reported.
**Caveat: this ceiling is derived from the code and from the relay run in §3; it
is not measured against a real backlogged relay session.**

---

## 3. The measurement (item 3)

**Tier achieved: native replay on real user audio.** Not "real user data" in the
strongest sense — see §4 for exactly what is missing and why.

Harness: `apps/desktop/src-tauri/src/transcription/uplink_lag_replay.rs`
(`#[cfg(test)]`, `#[ignore]`d, realtime-paced).

- Audio: the owner's real meeting `a6ee2513` (48 kHz mono, 2215 s), decrypted
  read-only into the scratchpad by an earlier session. Originals never touched,
  never copied into the repo.
- Fed **file-as-mic at realtime 20 ms cadence from a separate OS thread** — the
  mixer's topology.
- The **real production `send_audio_loop`** for each vendor, on a
  `current_thread` runtime (production's shape, `soniox.rs:158`), over a **real
  loopback WebSocket**, with the **real resampler** running (48 kHz source →
  16 kHz wire).
- The mock vendor is **greedy** — it accepts everything immediately. Greedy on
  purpose: a pacing mock makes the result a property of the mock's own deficit,
  which is precisely the trap that produced session 5's retracted
  "latency grows linearly" curve. With a greedy peer, everything above the
  framing floor is Lumen's.

### How lag is timed, and the instrument's floor

Latency is stamped **at the far end of the socket**. The mock records
`Instant::now()` on arrival and decodes how much audio the message carried; the
feeder records the wall time of every 20 ms push. Pairing them gives, per frame:

- **`capture→wire (oldest)`** — wait of the *first* sample in the message. This is
  what a user waiting for that word experiences, and it **includes frame
  assembly**, which is real lag.
- **`capture→wire (newest)`** — wait of the *last* sample. This is pipeline
  overhead with batching removed.

**Stated floor, per the task's requirement:** there is **no gate and no
threshold** — every accepted frame is a sample. The `oldest` column has an
inherent floor of one frame interval (100 ms for Soniox/Speechmatics/ElevenLabs,
20 ms for relay) because a frame cannot be sent before it is full. Resolution is
1 ms. This is the opposite of the old gauge, which discarded everything below
2,000 ms.

### Results

(populated as each run completes — 600 s per vendor, sequential)

---

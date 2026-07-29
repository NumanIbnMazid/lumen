# W43 — Is the uplink issue closeable as "self-diagnosing"? + speaker-commit hold

Branch `feat/lum-0119-speaker-harness`, HEAD `cb3637d`. Read-only git only.
**Status: BOTH COMPLETE.**
* **Q1 — is the uplink issue closeable as "self-diagnosing"? NO.** Three independent
  gaps; keep it open.
* **Q2 — is a speaker-embedding commit a multi-second synchronous hold? NO, REFUTED.**
  Worst measured hold **0.159 ms** against a 1000 ms threshold (native replay, real
  ONNX embedder + segmenter, real AMI meeting, 1.00x realtime, n=572).

Evidence tiers: Q1 = exhaustive code trace (every hop read, every call site enumerated);
Q2 = native replay on the real code path, which is the strongest tier available without
a real recurrence on the owner's machine.

**Hazard honoured:** the owner has a live `tauri dev` watcher; any write under
`apps/desktop/src-tauri/src/` relaunches his app. All Q1 work was read-only. Q2
measurement is being done in an isolated git worktree, not in his checkout.

---

# Q1 — VERDICT: **NO. The uplink issue is NOT closeable as "self-diagnosing".**

The record's claim is false in three independent ways. Any one of them alone would
sink it.

## What "the five chain fields" are

Defined in `docs/project/handoffs/session6/W14-mandate-sweep.md:265`:
`sent_audio_ms`, `uplink_backlog_peak_ms`, `uplink_send_blocked_ms`,
`uplink_wire_audio_ms`, `uplink_wire_bytes`.

Note immediately: **these five are not the fields that settle the question.** The
record itself (`core-hardening-handoff.md:1107+`, and
`live_transcript_buffer.rs:127-152`) says both surviving causes produce *identical*
tap/wire evidence. The discriminator is the LUM-0166 quartet —
`uplink_stall_blocked_ms`, `uplink_stall_starved_ms`, `uplink_stall_peak_ms`,
`uplink_stall_iterations`. So "all five chain fields persist" and "the next occurrence
self-diagnoses" are two different claims, and the second needs nine fields, not five.

## There are FOUR live paths, not two

`ipc/transcription.rs:754-861` dispatches the managed grant:

| path | dispatch | streamer |
|---|---|---|
| Relay (`LiveGrant::Relay`) | `ipc/transcription.rs:755-774` | `relay.rs` |
| Direct Soniox | `ipc/transcription.rs:776-801` | `soniox.rs` |
| Direct ElevenLabs | `ipc/transcription.rs:803-827` | `elevenlabs.rs` |
| Direct Speechmatics (**and the no-grant fallback**) | `ipc/transcription.rs:829-860` | `speechmatics.rs` |

Plus the BYO-key non-managed dispatch at `ipc/transcription.rs:899-985`, which reaches
the same three direct streamers.

**Which one do managed users actually get?** `apps/api/src/app.ts:793-795` reads
`authMode` from the vendor seed. In `packages/ai-providers/src/vendor-seed.ts`, all
three *active* live-STT vendors are `temp-token` → **`LiveGrant::Direct`**:
speechmatics `:27`, soniox `:66`, elevenlabs `:129`. Every `server-proxy` vendor
(deepgram `:53`, gladia `:79`, google `:91`, azure `:103`, aws `:115`) is
`status: 'benchmark-only'` and has no desktop live adapter at all.

**Stronger still — the relay path appears to be unreachable today.** `authMode` is read
from the **hardcoded** `defaultVendorSeed(at)` (`app.ts:794-795`), not from the stored
routing policy, so no admin setting can turn an `active` live vendor into a relay one.
And the relay's only implemented upstream is Soniox
(`apps/api/src/relay/live-relay.ts:227-236`); every other `server-proxy` vendor hits
`no relay upstream for vendor …` (`:211`). So the relay is selected only if routing
points `stt.live` at a vendor that then cannot be served. Soniox itself moved to
`temp-token`/direct (`vendor-seed.ts:66`, note: *"direct WebSocket with scoped
temporary key"*). **The LUM-0166 relay wire-clock fix is therefore correct code on a
path that today serves nobody, while the default path serves everybody with no
instrument at all.** I could not probe the owner's live API to see the stored policy —
that is his running process on 8787 — so this is derived from the shipped seed, which
is the only input `authMode` has.

⚠ **This refutes a load-bearing line in the record.** `relay.rs:523-528` and the
handoff both call the relay "the path most users are on". On the default seed, the
relay path is the one **no** live vendor routes to, and the default/fallback vendor is
**direct Speechmatics** — which, as the table below shows, records *none* of the five.
(Caveat, stated plainly: a stored routing policy in the owner's API DB could override
the seed. I did not probe `127.0.0.1:8787` — that is his live API and out of bounds.
`GET /admin/routing` would settle it in one call.)

## Per-field, per-path persistence table (file:line for every hop)

Shared hops, identical for all four paths:

* in-memory → snapshot: `live_transcript_buffer.rs:755-780` (`stream_evidence_snapshot`)
* snapshot → document: `db/transcript_document.rs:614` (`stream_evidence: Some(...)`)
* document → DB: `db/mod.rs:6398-6404` → `db/transcript_document.rs:942-979` →
  `upsert_transcript_document_row` `:855-930`; JSON gzipped at `:876`, stored in
  `transcript_document.content` (BLOB)
* production trigger: **`ipc/recording.rs:437-443`**, `flush_live_transcript_buffer_with_source`
* readback: `db/transcript_document.rs:1051-1082`
  (`transcript_document_stream_evidence`), consumed at `post_meeting.rs:754`

| field | in-memory writer | Soniox direct | Relay | Speechmatics direct | ElevenLabs direct |
|---|---|---|---|---|---|
| `sent_audio_ms` | `ltb.rs:767` (from tap) | ✅ ring-level | ✅ ring-level | ✅ ring-level | ✅ ring-level |
| `uplink_backlog_peak_ms` | `ltb.rs:496-506` | ✅ `soniox.rs:634`, `:686` | ✅ `relay.rs:469`, `:533` | ❌ **none** | ❌ **none** |
| `uplink_send_blocked_ms` | `ltb.rs:510-521` | ✅ `soniox.rs:681` | ✅ `relay.rs:522` | ❌ **none** | ❌ **none** |
| `uplink_wire_audio_ms` | `ltb.rs:530-541` | ✅ `soniox.rs:682-685` | ✅ `relay.rs:529-532` | ❌ **none** | ❌ **none** |
| `uplink_wire_bytes` | `ltb.rs:530-541` | ✅ `soniox.rs:682-685` | ✅ `relay.rs:529-532` | ❌ **none** | ❌ **none** |
| **`uplink_stall_blocked_ms`** | `ltb.rs:550-566` | ✅ `soniox.rs:703-710` | ❌ **none** | ❌ **none** | ❌ **none** |
| **`uplink_stall_starved_ms`** | `ltb.rs:550-566` | ✅ `soniox.rs:703-710` | ❌ **none** | ❌ **none** | ❌ **none** |
| **`uplink_stall_peak_ms`** | `ltb.rs:550-566` | ✅ `soniox.rs:703-710` | ❌ **none** | ❌ **none** | ❌ **none** |
| **`uplink_stall_iterations`** | `ltb.rs:550-566` | ✅ `soniox.rs:703-710` | ❌ **none** | ❌ **none** | ❌ **none** |

(`ltb.rs` = `apps/desktop/src-tauri/src/live_transcript_buffer.rs`.)

`sent_audio_ms` is the only path-independent field: the tap is fed inside the ring
itself (`audio/buffer.rs:52-56`, called from `try_drain_chunk:100` and `drain_all:108`),
attached once at `audio/mod.rs:295-296`, so every streamer gets it for free.

### Finding 1 — the relay `record_uplink_wire` fix IS real (record confirmed)

`relay.rs:529-532` calls `buffer.record_uplink_wire(meter.audio_ms_sent() as i64,
meter.bytes_written() as i64)`, guarded by `if let Some(buffer)` at `:521`, inside the
post-flush block (`ws_tx.flush()` at `:512`, `meter.record_flush` at `:514`). The
accounting point is correct — `record_flush` (`live_common.rs:236`) only runs after the
flush returned `Ok`. It reaches persistence through the shared hops above. **Confirmed
fixed, not a paper fix.** One caveat: it sits inside `if backlog_frames > 0 { … if
sent_frames == 0 { continue; } … }` (`relay.rs:471`, `:504`), so a relay session that
never successfully drains a frame leaves all four relay-side fields NULL — which is the
*dead-session* case, and is indistinguishable from "the code was never called".

### Finding 2 — the discriminator is Soniox-direct ONLY

`record_uplink_iteration` (`live_transcript_buffer.rs:550-566`) has exactly **one**
production call site in the entire tree: `soniox.rs:703-710`. `UplinkDrainMeter::
close_iteration` (`live_common.rs:272-280`) likewise has one caller: `soniox.rs:695`.
`relay.rs` has an `UplinkDrainMeter` and uses `record_feed`/`record_flush`/`blocked_ms`
— but never closes an iteration, so the blocked-vs-starved split is never computed.

Consequence: on **three of the four paths**, the field pair that the record calls
"**the** socket-vs-runtime discriminator" is permanently NULL. A managed relay session that stalls
produces the exact evidence the record already declared insufficient — "audio read from
the ring, wire clock flat" — and cannot be attributed.

### Finding 3 — a DEAD session persists NOTHING, which is the case that needs it most

`db/transcript_document.rs:535`:

```rust
if speakers.is_empty() && segments.is_empty() {
    return Ok(None);
}
```

`transcript_json_from_live_buffer_with_budget` returns `None`, so
`flush_live_transcript_buffer_with_source` early-returns at `db/mod.rs:6400-6403`
without writing a document. Then `ipc/recording.rs:449-453` runs
`sync_transcript_document_snapshot`, which for an empty relational transcript takes the
branch at `db/transcript_document.rs:1024-1037` and **DELETEs the `transcript_document`
row**.

So a session that produced zero lines — precisely the owner's 2026-07-28 sessions 1–3,
"`Transcription produced no usable lines`" — writes **zero of nine fields**, on every
path including Soniox. The instrument is switched off exactly in the failure mode it
was built for. This is not a subtle gap: it is the difference between *delayed* (some
lines, evidence kept) and *dead/stalled* (no lines, evidence discarded), and the record
explicitly says telling those apart is the point.

### Finding 4 — nothing is queryable; readback needs gunzip

`transcript_document.content` is `gzip(serde_json(TranscriptJson))`
(`db/transcript_document.rs:873-876`). There is **no column** per field. The only
in-tree reader is `transcript_document_stream_evidence` (`:1051-1082`). "Readable
column" in the task's sense does not exist; "readable from the DB with a decoder" does.
That is workable but should not be described as self-serve.

## Answer to Q1

**NO.** The issue must stay open. To be closeable as self-diagnosing it needs, at
minimum:

1. `close_iteration` + `record_uplink_iteration` in `relay.rs` (≈6 lines, mirrors
   `soniox.rs:695` and `:703-710`).
2. The same five-plus-four instrument in `speechmatics.rs::send_audio_loop`
   (`speechmatics.rs:693-790`) and `elevenlabs.rs` — Speechmatics is the seed default
   and the no-grant fallback and currently records nothing but `record_dropped_audio`
   (`speechmatics.rs:737`, `elevenlabs.rs:421`).
3. A zero-segment session must still persist its stream evidence
   (`db/transcript_document.rs:535` and the delete at `:1024-1037`).

Until (3) lands in particular, a *recurrence of the owner's actual failure* still
self-diagnoses to nothing.

### The exact shape of fix (1), for whoever picks it up

`relay.rs` already owns an `UplinkDrainMeter`; it only never closes an iteration.
Mirroring `soniox.rs:646`/`:695`/`:703-710`: accumulate a `blocked_this_iteration`
across the feed loop (`relay.rs:492-503`) and the flush (`:512-514`), then after the
send block call `meter.close_iteration(blocked_this_iteration)` and, when
`backlog_frames > 0`, `buffer.record_uplink_iteration(gap.total_ms, gap.blocked_ms)`.
One caveat specific to relay: it is **pacer-limited** (`advance_pacer:93-105`), so an
idle-by-design wait between paced sends must not be scored as starvation. The
`backlog_frames > 0` guard is necessary but probably not sufficient there — the honest
version subtracts the deliberate `sleep_until(next_send_at)` at `relay.rs:474-484` from
`total`. Getting that wrong would manufacture a false RUNTIME verdict on every healthy
relay session, which is worse than the current NULL.

### One record correction, verified

The handoff attributes the owner's 2026-07-28 backlog to Soniox via the log line
`lossless uplink backlog`. That string exists today only in `speechmatics.rs:761` and
`elevenlabs.rs:434` — but `git show 510e286^:.../soniox.rs` line 445 shows Soniox did
emit `[soniox] lossless uplink backlog` at that time; it was removed in `510e286`. So
the attribution stands and the failing path was the *fully instrumented* one. Good news
for that one session; it does not rescue the other three paths.

---

# Q2 — synchronous hold of a speaker-embedding commit

## The structural answer, before any timing (tier: code trace)

**The embedding does not run on the runtime thread at all.**
`EmbeddingJobSender::enqueue` (`speaker_engine/embedding_worker.rs:321-329`) is
`try_send` on a bounded `sync_channel`, dropping the job when full. Its own doc
comment at `:312-313` says so: *"`try_send` so the transcript hot path can never
block on embedding backpressure."* The ONNX embedder and the pyannote segmenter are
loaded and run inside `worker_loop` on a dedicated OS thread
(`spawn_embedding_worker:461-477`, `std::thread::Builder ... "lumen-speaker-embedder"`).

So the only ways `push_final_segment_with_lexical_evidence` can hold the thread for
seconds are (a) its own work, or (b) **lock contention with that worker thread**. The
contention surfaces are real and worth naming:

* `ltb.rs:1203` `self.segments.write()` vs the worker's `assign_segment_speaker` /
  `record_local_speaker_segment`
* `ltb.rs:1133` `record_commit_latency_chain` → `tap.stream_end_ms()`, which takes the
  **same tap mutex** the worker holds inside `TurnAudioTap::extract_range_ms`
  (`speaker_engine/turn_audio.rs:75-81`) and that `AudioRingBuffer::feed_tap` also
  needs (`turn_audio.rs:52-64`)
* `ltb.rs:1176` / `:1182` / `:1244` engine lock vs the worker's
  `consolidate_local_first_speaker_clusters` / `try_acoustic_recognition_for_cluster`
  (`embedding_worker.rs` ~`:783-862`)

## Method (tier: native replay on the real code path)

Isolated copy of the tree at `…/scratchpad/w43` (NOT the owner's checkout — his
`tauri dev` watcher must not see a source write). New `#[cfg(test)]` module
`w43_commit_hold.rs`:

* **one** thread plays the current-thread runtime: it feeds the `TurnAudioTap` (which
  in production happens inside `try_drain_chunk` on that same thread) *and* commits
  finals, timing each synchronous call separately
* real `spawn_embedding_worker` + real `spawn_local_context_scheduler`, real ResNet34
  embedder and real pyannote segmenter from `~/.lumen/models` (read-only — the model
  path resolves via `dirs::home_dir()` in `embedder.rs:56`, bypassing the test
  redirect, and both files already exist so nothing is downloaded or written)
* `set_local_first(true)` — the compiled production default (`audio/mod.rs:271-279`)
* input: real 4-speaker AMI meeting `ES2002a.Mix-Headset.wav`, 1272.6 s @ 16 kHz, fed
  at **1.00x realtime**
* commit cadence 2200 ms, matching the owner's real Soniox session (1002 finals /
  37.2 min)

### Control arm — buffer's own cost, acoustic pipeline detached

```
[w43-control] 1260.0s audio in 0.1s wall (unpaced), commits=572
[w43] CONTROL commit hold (no acoustic worker): n=572 total=0.002s p50=0.002ms
      p90=0.006ms p99=0.015ms max=0.552ms over_1s=0 over_100ms=0
test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 962 filtered out
```

The commit's own synchronous work is **microseconds**. Whatever the loaded arm shows
is contention, not computation.

### Loaded arm — REAL embedder + segmenter, real AMI meeting, 1.00x realtime

```
[w43] done: 1260.0s audio in 1260.0s wall | commits=572 clusters=18 lines=572
      status=AcousticDiagnostics { worker_started: true, embedder_loaded: true,
      segmenter_loaded: true, turns_embedded: 254, extract_misses: 0, ... voices_loaded: 0 }
[w43] COMMIT hold (push_final_segment_with_lexical_evidence): n=572 total=0.032s
      p50=0.047ms p90=0.084ms p99=0.102ms max=0.159ms over_1s=0 over_100ms=0
[w43] TAP push hold (ring drain -> tap, same thread): n=12600 total=0.378s
      p50=0.022ms p90=0.057ms p99=0.098ms max=0.290ms over_1s=0 over_100ms=0
[w43] VERDICT max commit hold 0.2ms vs the 1000ms head-of-line threshold
test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 962 filtered out;
             finished in 1261.75s
```

Harness sanity: pacing held exactly (1260.0 s audio in 1260.0 s wall), both ONNX models
loaded, 254 turns actually embedded, `extract_misses: 0` — the acoustic engine was
genuinely working, not idling.

## Q2 VERDICT: the candidate is REFUTED, not merely weakened

**Worst observed synchronous hold of a live commit under real acoustic load: 0.159 ms.
The head-of-line threshold is 1000 ms. That is a factor of ~6,300.** The contention
premium over the detached control (0.552 ms max, though 0.002 ms p50 unpaced) is real
but is measured in tens of microseconds, not seconds.

The mechanism is architectural, not accidental: `EmbeddingJobSender::enqueue` is
`try_send`, so the ONNX embed, the pyannote segmentation, the clustering and the
consolidation all happen on `lumen-speaker-embedder`, never on the runtime thread. The
commit only ever pays for lock *acquisition*, and the worker's lock holds are short.

### I tried to break this result. Four attacks, and what survives

1. **Wrong sample rate.** Production's tap is 48 kHz (`mixer.rs:54 MIXED_RATE`); AMI is
   16 kHz, so `extract_range_ms` copies 3x less inside the tap mutex. Scaling the worst
   case by 3 gives ~0.5 ms. Margin still >2,000x. *(Not measured — a 48 kHz fixture is
   staged at `…/scratchpad/ES2002a-48k.wav` if anyone wants the direct number.)*
2. **Too few clusters.** 18 here vs 74 in the owner's real meeting.
   `consolidate_local_first` is an O(k²) cosine sweep over 256-dim centroids on the
   worker thread; 74²/2 ≈ 2.7k cosines is still sub-millisecond, and it is the
   *worker's* hold, which the commit only sees if it collides.
3. **No voice library.** `voices_loaded: 0`, whereas production calls
   `seed_acoustic_voice_library` (`ipc/transcription.rs:748`).
   `apply_acoustic_recognition` is O(V) cosines; even V=1000 is ~1 ms on the worker.
4. **Burst commits.** Real: one WebSocket frame can commit N finals with no `await`
   (`soniox.rs:1179`/`:1183`/`:1199`). At 0.159 ms each, a 50-final catch-up burst is
   ~8 ms — under Soniox's 1 s budget and still under relay's 100 ms.

None of these move the number by four orders of magnitude. **Do not open a ticket for
"speaker-embedding commit blocks the uplink". It does not.**

### What this means for the head-of-line hypothesis

Head-of-line blocking remains a *reproduced sufficient* cause (session 6's 74x arm
separation stands). What has now been **removed** is the only named candidate for the
multi-second synchronous hold that would trigger it in production. The hypothesis is
now a mechanism with no known trigger. The next honest move is not another guess — it
is to close the instrument gaps in Q1 so the next real occurrence names its own cause.
Note the ordering consequence: **Q1's fixes are now the whole of the remaining work on
this ticket**, and the Q2 lead that was ranked #6 in the session-6 plan should be struck.

## Three structural facts found while building this, all verified in code

1. **All FOUR vendor paths run on a `new_current_thread` runtime**, not just Soniox:
   `soniox.rs:158`, `relay.rs:141`, `speechmatics.rs:234`, `elevenlabs.rs:114`. The
   head-of-line mechanism is universal. The instrument that detects it exists on one.

2. **The 1 s absorption budget is Soniox-specific.** `MAX_FRAMES_PER_WAKE = 10`
   (`soniox.rs:110`) × `SONIOX_UPLINK_BATCH_MS = 100` (`soniox.rs:66`) = 1000 ms, which
   is where the record's "hold must exceed 1 s" prediction comes from. The relay path's
   equivalent is `wire_batch_frames = RELAY_WIRE_BATCH_MS / FRAME_MS = 100/20 = 5`
   frames × 20 ms = **100 ms** (`relay.rs:64`, `:393`, `:488`). Its tolerance for a
   synchronous hold is therefore **10x smaller than Soniox's**, and it is the path with
   no stall instrument. The record's threshold should not be quoted as a system-wide
   constant.

3. **One WebSocket message can commit many finals with no `await` between them.**
   `flush_segment` is called inside `for tok in tokens` (`soniox.rs:1179`, `:1183`,
   `:1199`) with no yield point, so the thread is held for the *sum* of the commits in
   one frame, not one commit. Any per-commit number below must be multiplied by the
   burst size to get the real hold — which matters most exactly during a catch-up
   burst after a stall.

4. **LUM-0165 is already fixed in the working tree; the board is stale.**
   `AudioRingBuffer` now holds `Mutex<VecDeque<i16>>` and `try_drain_chunk`
   (`audio/buffer.rs:90-103`) front-drains, with a doc comment carrying its own
   measurements (900 s ring: 1873.8 ms → 105.3 ms full drain). `status-board.md:227`
   still describes it as an un-started `Vec::drain` O(n) lead and still calls it "the
   cheapest move on this file". It is done (uncommitted). Do not re-do it, and do not
   quote its "~144 MB of memmove per wake" — the same doc comment retracts that as
   arithmetic on a 149.92 s backlog the shipped 10 s ceiling makes unreachable.

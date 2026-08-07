# LUM-0210 — Lumen transcribes with no vendor and no network

**Status:** Ready
**Issue:** #266
**Track:** desktop-quality
**Priority:** P1
**Type:** feature
**Owner:** Unassigned
**Created:** 2026-08-08
**Updated:** 2026-08-08
**Related:** LUM-0055 (embedding-space unification — owns `ort` + the embedder), LUM-0066
(acoustic-first clustering — owns the local timeline this vendor depends on), LUM-0056
(multilingual bakeoff — the gate that decides `active` vs `benchmark-only`), LUM-0061 /
LUM-0062 (vendor routing + managed selection — the surfaces this vendor must appear on),
LUM-0074 (DER gate), LUM-0204–LUM-0209 (in-flight speaker/caption work in the exact files
this ticket edits — see §12 Sequencing)

---

## 1. Problem and user impact

Every live transcript Lumen produces today requires a network round trip to a paid vendor.
Three consequences, in the order users feel them:

1. **No network, no product.** On a plane, on hotel wifi, in a building with a locked-down
   network, or during a vendor outage, Record produces nothing. There is no degraded mode;
   there is an error.
2. **Privacy is a promise, not a property.** Speaker identity is already computed on-device
   (`speaker_engine`), and recordings are encrypted at rest. But the audio itself still
   leaves the machine for transcription. For legal, medical, and regulated-industry buyers,
   "the audio never leaves your laptop" is the question they actually ask, and today the
   answer is no. Our own competitive notes record a rival gating on-device transcription
   behind their Enterprise tier
   (`docs/project/redesign/competitive-feature-deep-dive.md:357`).
3. **Every minute transcribed costs money.** Live STT is the single largest variable cost
   in the product. A local engine has zero marginal cost, which changes what the free tier
   can afford to be.

There is a fourth, quieter consequence: we currently have no floor under vendor failure.
`CapabilityRoute.fallbackVendorIds` chains one paid vendor to another, so a correlated
outage or an expired credential takes down every option at once. A local engine is the only
fallback that cannot fail for a reason outside this machine.

**What good looks like:** the user turns off wifi, hits Record, and gets a live transcript
with speaker labels. The vendor indicator says the engine is on-device. Nothing else about
the flow changes.

---

## 2. Decision record: why not RealtimeSTT

The prompt that opened this work asked about integrating
[RealtimeSTT](https://github.com/KoljaB/RealtimeSTT) as a new vendor. This section records
why we are building the same capability on a different engine, so nobody re-litigates it
from scratch in six months.

**Status:** accepted, 2026-08-08. Supersedes nothing.

### Context

Lumen desktop is Tauri + Rust and ships no Python. It already runs neural inference
in-process: `ort = "=2.0.0-rc.10"` (ONNX Runtime, a C++ inference engine with Rust
bindings) in `apps/desktop/src-tauri/Cargo.toml`, with two models downloaded and verified
at runtime from the sherpa-onnx model zoo — a WeSpeaker embedding network
(`speaker_engine/embedder.rs:37`) and pyannote segmentation
(`speaker_engine/segmentation.rs:44`). The download-verify-cache path, the 80-mel filterbank
front end (`speaker_engine/fbank.rs`), and the ONNX session pattern all already exist.

### Decision

Build the local STT engine as a Rust ONNX transducer running in-process, using the
sherpa-onnx model zoo we already depend on. No Python, no sidecar, no separate process.

### Alternatives considered

**Alternative 1: RealtimeSTT as a Tauri sidecar.**

- Pros: MIT licensed, ~10k stars, actively maintained, batteries included (voice activity
  detection, wake words, ten engine backends). Would be quick to prototype outside the app.
- Cons: needs a bundled Python 3.11+ interpreter plus torch plus model weights as a
  sidecar binary. Per-platform wheels, macOS notarization of an entire embedded runtime,
  and a multi-hundred-megabyte to multi-gigabyte installer. The alternative — asking users
  to install and run its FastAPI server themselves — is not a shippable desktop product.
- **Why not:** the blocker is not packaging, it is word timestamps. Its
  `AudioToTextRecorder` API exposes no per-word start/end times (verified against the
  constructor and method surface in `RealtimeSTT/audio_recorder.py`). Section 5 explains
  why that single missing field breaks speaker attribution for a vendor with no
  diarization. faster-whisper underneath can produce word timings, so this would mean
  forking or patching the wrapper's realtime path — carrying a fork of a Python library,
  inside a Python runtime we do not otherwise need, to get a field a Rust transducer gives
  us for free.

**Alternative 2: whisper-rs (Rust bindings to whisper.cpp).**

- Pros: self-contained, no Python, supports word timings, very widely deployed, one
  dependency.
- Cons: Whisper is an encoder-decoder model designed for 30-second windows. Streaming it
  means overlapping-window hacks with re-decode churn, which is exactly the caption-reflow
  failure LUM-0191 and LUM-0203 exist to prevent. Bengali quality is materially weaker than
  Speechmatics or Soniox.
- **Why not:** not rejected outright. Kept as the Phase 0 comparison arm (§6) because its
  punctuation and casing are far better than a bare transducer's, and it may win for
  batch (`stt.batch`) even if it loses for live.

**Alternative 3: do nothing, keep three cloud vendors.**

- Pros: zero work.
- **Why not:** leaves all four problems in §1 unaddressed, and leaves vendor failover with
  no floor.

### Consequences

**Positive.** Offline transcription. Zero marginal cost. A fallback that cannot fail for a
network reason. Combined with the existing on-device speaker engine, a genuinely
zero-egress meeting path. Reuses `ort`, the model cache, and the fbank front end we already
maintain.

**Negative.** We own a decoder loop, which is real code with real bugs, rather than calling
a vendor API. CPU on the user's machine becomes a product constraint (§8). Bare transducer
models emit no punctuation or casing, which degrades recap quality unless a punctuation
model is added (§7, Phase 5). Bengali, our differentiating language, will almost certainly
be worse than Speechmatics — this vendor cannot be the Bengali primary.

**Risks.** The largest is CPU contention: the speaker embedder already runs ONNX sessions
during a meeting, and a second ONNX workload competing for the same cores can starve the
audio capture thread. Mitigation is an explicit shared thread budget, specified in §8.

---

## 3. Scope

**In scope.**

- A new live STT backend, vendor id `local`, selectable in desktop settings.
- Model lifecycle: download, checksum verification, cache, version tag, deletion.
- Word-level timestamps from the decoder, wired into the existing speaker split.
- Vendor registry, routing, dashboard listing, and a zero-cost rate card.
- A new `local` auth mode in the shared contracts.
- Automatic fallback to `local` when a network vendor fails.
- Batch (`stt.batch`) reuse of the same engine for post-meeting repair, behind a flag.

**Out of scope.**

- Making `local` the default for any user. Default stays Speechmatics.
- Bengali parity with cloud vendors. Explicitly not a goal; §11 records this as accepted.
- Wake words, voice commands, or any RealtimeSTT feature beyond transcription.
- Local LLM recap. `llm.recap` and `llm.chat` stay cloud-routed.
- GPU acceleration beyond whatever ONNX Runtime's default execution providers give us.
- Replacing the existing on-device speaker engine. This ticket consumes it, unchanged.

---

## 4. How this fits the existing live transcription flow

The current path, verified in code:

```
cpal capture ──► AudioRingBuffer (i16, native rate)
                      │  try_drain_chunk(n)          audio/buffer.rs:137
                      ▼
              <vendor streamer thread>               transcription/{speechmatics,soniox,elevenlabs}.rs
                      │  resample → 16 kHz → WebSocket → vendor → JSON back
                      ▼
              SegmentEvent / PartialEvent            transcription/live_common.rs:446
                      │  via OrderedEmitter (single thread, total order)
                      ▼
              Tauri events ──► LiveTranscriptBuffer ──► React live transcript
```

The local engine replaces exactly one box, the middle one. Everything upstream and
downstream is untouched:

```
              <local streamer thread>                transcription/local.rs        NEW
                      │  resample → 16 kHz f32 → fbank → ONNX transducer → tokens+frames
                      ▼
              SegmentEvent / PartialEvent            unchanged shape
```

This is the whole architectural claim of the ticket: `SegmentEvent` and `PartialEvent` are
already vendor-neutral, and `OrderedEmitter` already guarantees ordering for any producer.
A local engine is a streamer that happens not to open a socket.

**Concrete integration points**, each one an existing extension point:

| # | Point | File | Change |
|---|---|---|---|
| 1 | Streamer | `transcription/local.rs` | New module: `LocalStreamer::new` + `run(app, meeting_id, ring, native_rate, language, db, live_buffer, rx)`, matching the signature every other streamer already uses |
| 2 | Handle | `transcription/mod.rs:74` | `start_local<R: tauri::Runtime>(...)`, sets `active_backend = "local"`, emits `transcription-backend-changed` |
| 3 | Module decl | `transcription/mod.rs:6` | `pub mod local;` |
| 4 | Dispatch | `ipc/transcription.rs:906` | New branch, before the Speechmatics default. Note it takes **no API key**, so the `let Some(key) = ... else { return Ok(None) }` guard every other branch uses does not apply |
| 5 | Allowlist | `ipc/settings.rs:738` | `SUPPORTED_LIVE_BACKENDS: [&str; 4] = ["speechmatics", "soniox", "elevenlabs", "local"]` |
| 6 | Settings UI | `pages/Settings.tsx:642` | New `<option value="local">`, and the narrowing cast on line 647 must accept it. **No API key field** — this is the first backend with no credential input, so the conditional key blocks (lines 661, 678) simply do not render. Replaced by a model status block (§7 Phase 4) |
| 7 | Indicator | `components/VendorIndicator.tsx` | Display name and idle-state string (`Settings.tsx:222` currently hardcodes a Speechmatics-only ternary) |

**What deliberately does not change:** `configure_ring_hard_limit`, `OrderedEmitter`,
`LiveTranscriptBuffer`, the transcript document schema, export, or any React component
below the event listener. If a diff in this ticket touches those, that is a signal the
design drifted.

---

## 5. How this fits speaker identification

This is the part that determines whether the feature is good or embarrassing, so it gets
its own section.

### The existing mechanism

Lumen has two independent sources of speaker information:

- **Vendor diarization.** Speechmatics returns speaker labels (`S1`, `S2`) on the wire.
  `SpeakerEngine` maps those labels to clusters through its `alias_index`
  (`speaker_engine/mod.rs`).
- **The local acoustic timeline.** `embedding_worker` runs pyannote segmentation plus
  WeSpeaker embeddings over the captured audio and writes time-stamped cluster
  observations. `LiveTranscriptBuffer::local_speaker_at(start_ms, end_ms)`
  (`live_transcript_buffer.rs:922`) answers "who was speaking during this window?".

**ElevenLabs already proves a no-diarization vendor works.** Its module says so directly
(`transcription/elevenlabs.rs:15`: "diarization, so segments carry no speaker label"), and
`split_committed_segment_by_speaker` (`elevenlabs.rs:1229`) compensates: it walks each word
in a committed segment, asks `local_speaker_at(word.start_ms, word.end_ms)` who owned that
instant, and cuts a new turn wherever the answer changes.

The local engine is in exactly this bucket: no diarization, word timings, local timeline
does the attribution.

### Why word timestamps are load-bearing

Without per-word times, `split_committed_segment_by_speaker` has one window for the whole
utterance and can only assign one speaker to it. A twenty-second stretch where three people
talk becomes one row under whoever the timeline happened to favour. That is precisely the
failure class LUM-0205 (words under Unknown), LUM-0207 (monologue shattering), and
LUM-0202 (late attribution moving words) exist to fix. Shipping a vendor that cannot avoid
it structurally would be moving backwards.

A transducer gives us these for free. Each emitted token carries the encoder frame index at
which it fired; frame index times frame shift is a timestamp (§8 has the arithmetic).

### Required refactor

`split_committed_segment_by_speaker` is currently a private `fn` inside `elevenlabs.rs`.
Two vendors now need it.

- **Move** it, and the `partial_bounds_and_speaker` helper (`elevenlabs.rs:1056`), into
  `transcription/live_common.rs` as `pub(crate)`.
- **Do not** re-implement it in `local.rs`. Two copies of speaker-split logic will diverge,
  and the divergence will be invisible until a user reports it.
- The move must be **behaviour-preserving and separately verifiable**: land it as its own
  commit with the existing ElevenLabs tests green *before* any local-engine code exists, so
  a later regression is bisectable to the right change.

### The payoff

Local STT + pyannote segmentation + WeSpeaker embeddings = a complete meeting, transcript
and speaker identity both, with zero bytes leaving the machine. Every piece except the STT
decoder already ships.

### The contention risk

The embedder already holds ONNX sessions and runs during the meeting. Adding a second
continuous ONNX workload on the same cores can starve both, and starving `embedding_worker`
degrades speaker attribution — the exact quality the run in flight is trying to raise. §8
specifies the thread budget that prevents this. Treat any regression in the LUM-0074 DER
gate as a blocking failure of this ticket, not a pre-existing flake.

---

## 6. Phase 0 — the spike that must pass before Phase 1 starts

Two unknowns are load-bearing and neither is verified. Phase 0 is timeboxed and its output
is numbers, not code.

**Open question A: which decoder binding.** Two ways to run a streaming transducer:

- **A1: `ort` directly.** Reuses the dependency we already ship. Means writing the
  transducer decode loop ourselves: encoder state carry-over between chunks, greedy or
  modified-beam search, endpoint detection.
- **A2: sherpa-onnx C API through Rust bindings.** Far less code, full decoder including
  endpointing, but adds a C++ toolchain dependency to every platform build, which affects
  CI and release packaging.

**The crate landscape for A2 has not been verified in this session.** Confirm the binding
exists, is maintained, its license is compatible, and how it builds on macOS arm64 and
Windows before committing. If A2 is clean, prefer it — the decode loop is the least
differentiated code in this ticket. If it drags a fragile build in, take A1.

**Open question B: which model, and is it good enough.** Run the LUM-0056 bakeoff harness
against candidates and report word error rate, real-time factor, and word-timestamp
accuracy:

- a streaming zipformer transducer (English, and the multilingual variant),
- whisper.cpp via whisper-rs, as the Alternative 2 comparison arm,
- Speechmatics as the reference ceiling.

**Phase 0 exit criteria — all four, or the ticket goes back to the owner:**

| Gate | Threshold | Why |
|---|---|---|
| Word error rate, English | within 25% relative of Speechmatics on the LUM-0056 fixtures | below this it is not a usable fallback, only a demo |
| Real-time factor | < 0.3 on a 4-core CPU with 2 decode threads | §8 explains the headroom this leaves |
| Word timestamps | present, monotonic, within ±120 ms of forced alignment | §5 — the whole design depends on this |
| DER, local timeline | no regression vs the LUM-0074 gate with the decoder running | proves §5's contention risk is contained |

Record the numbers in this ticket. A failed gate is a legitimate outcome and should be
written up, not worked around.

---

## 7. Implementation plan

Phases land independently. Each is separately reviewable and separately revertible.

### Phase 1 — model lifecycle

**New:** `apps/desktop/src-tauri/src/transcription/local/model.rs`

Copy the shape of `speaker_engine/segmentation.rs:139-215`, which already solves this
exactly: constants for file name, URL, SHA-256, and version tag; `model_path()` returning
`Option<PathBuf>`; `ensure_model_available()` doing an atomic download.

- Download to `<file>.part`, verify SHA-256, then rename. Never leave a half file where a
  loader will find it.
- Cache under the existing `~/.lumen` model directory. One subdirectory per model tag so
  two versions can coexist during a rollout.
- A `MODEL_TAG` constant, surfaced to the admin dashboard (§9) so support can ask "which
  model version?" and get an answer.
- Reuse the existing `tar` + `bzip2-rs` decode path if the artifact is a tarball, as
  pyannote's is.
- Never download during a meeting. Fetch on settings selection, or on app idle. §10 covers
  what happens when the user hits Record anyway.

### Phase 2 — decoder core

**New:** `apps/desktop/src-tauri/src/transcription/local/decoder.rs`

A pure, synchronous, testable unit. No Tauri, no database, no threads. Feed it 16 kHz
mono f32 and it yields timestamped tokens.

```rust
/// One decoded token with the encoder frame it fired on.
pub(crate) struct TimedToken {
    pub text: String,
    pub frame: u32,
    pub is_word_start: bool,   // BPE piece boundary
}

pub(crate) struct LocalDecoder { /* ort sessions + carried state */ }

impl LocalDecoder {
    pub(crate) fn load(model_dir: &Path, threads: usize) -> Result<Self, LocalSttError>;
    /// Accepts an arbitrary-length chunk; buffers internally to the model's frame size.
    pub(crate) fn accept(&mut self, pcm16k: &[f32]) -> Result<Vec<TimedToken>, LocalSttError>;
    /// Flush at end of stream. Emits whatever is still pending.
    pub(crate) fn finish(&mut self) -> Result<Vec<TimedToken>, LocalSttError>;
    pub(crate) fn reset(&mut self);
}
```

Rust guidance for this module:

- Errors as a `thiserror` enum (`LocalSttError`), matching the existing
  `TranscriptionError` convention in `transcription/mod.rs:42`. No `anyhow` — this is
  library-shaped code inside the app.
- **No `unwrap()` on any path reachable from audio.** A panic here kills the streamer
  thread mid-meeting and the user loses the transcript. Every ONNX call returns `Result`.
- Encoder state is owned by the struct, not passed around. `reset()` on session start
  makes the "stale state leaks into the next meeting" bug unrepresentable — the same class
  of bug `configure_ring_hard_limit` guards against for the ring
  (`transcription/mod.rs:33-40`).
- Model states as an enum (`Loading`, `Ready`, `Failed { reason }`), matched exhaustively.
  No wildcard arms.
- `LocalDecoder` is `Send` but not `Sync`. One decoder, one thread, enforced by the type.

### Phase 3 — streamer

**New:** `apps/desktop/src-tauri/src/transcription/local.rs`

Mirrors `elevenlabs.rs` structurally so a reader who knows one knows both.

1. Drain the ring with `try_drain_chunk` (`audio/buffer.rs:137`), same as every vendor.
2. Resample native rate to 16 kHz mono f32.
3. Feed `LocalDecoder::accept`.
4. Assemble tokens into words, words into partials and segments.
5. Emit `PartialEvent` on a cadence, `SegmentEvent` on endpoint.
6. Split committed segments by speaker using the helper lifted to `live_common.rs` (§5).
7. On `rx.recv()`, flush with `finish()`, emit the tail, return so `stop_and_join` completes.

Threading: **two** threads, not one. A decode thread that owns `LocalDecoder`, and the
existing streamer thread that owns ring draining and emission, joined by a bounded
`mpsc::sync_channel`. Bounded is the point: if decode falls behind, the channel applies
backpressure instead of growing without limit. §10 covers what the streamer does when it
does fall behind.

### Phase 4 — desktop wiring

Points 2 through 7 in the §4 table. Plus:

- **Settings model status block.** Where other backends show an API key field, `local`
  shows model state: not downloaded (with a Download button and the size), downloading
  (progress), ready (with the version tag), or failed (with the reason and a Retry).
- Follow `.rules/lumen-theming.mdc` for anything visual.
- **Quota.** `ipc/transcription.rs` calls `cloud::quota::begin_live_session` and
  `cloud::usage::mark_live_stt_started` on the managed path. A local session consumes no
  vendor minutes and must not decrement a paid quota. Decide explicitly whether it is
  metered at zero or excluded entirely, and write the decision here.
- **Managed release gate.** `ipc/transcription.rs:876` returns
  `managed_sign_in_required_message()` for the BYO path in managed builds. Whether `local`
  is usable without sign-in is a **product decision, not an engineering one** — it is the
  difference between "works on a plane" and "works on a plane if you logged in first".
  Escalate to the owner; do not pick a default.

### Phase 5 — contracts, dashboard, billing

Covered in §9.

### Phase 6 — batch and punctuation (behind a flag, ship last)

- Reuse the decoder for `stt.batch` in `speechmatics_batch.rs`'s sibling position, so
  post-meeting repair also works offline.
- **Punctuation and casing.** A bare transducer emits neither, which reads badly and
  measurably hurts LLM recap quality. sherpa-onnx publishes punctuation-restoration ONNX
  models; add one as an optional post-pass. If Phase 0 chose whisper-rs instead, this phase
  is unnecessary — Whisper punctuates natively. Decide at the end of Phase 0.

---

## 8. Data structures, algorithms, and performance budget

### Timestamp derivation

The arithmetic that makes §5 work:

```
frame_shift_ms   = 10                       (fbank hop)
subsampling      = 4                        (zipformer encoder)
ms_per_enc_frame = 10 × 4 = 40
word_start_ms    = first_token_frame × 40 + stream_offset_ms
word_end_ms      = last_token_frame  × 40 + ms_per_enc_frame + stream_offset_ms
```

40 ms resolution. The `local_speaker_at` windows are far coarser than that, so timestamp
precision is not the limiting factor in speaker attribution. `stream_offset_ms` must be
carried across chunk boundaries and is a prime source of off-by-one drift over a long
meeting — assert monotonicity in tests over a synthetic 60-minute stream.

### Complexity of each stage

| Stage | Complexity | Notes |
|---|---|---|
| Ring drain | O(n) in samples | existing, `VecDeque` under a `Mutex` |
| Resample to 16 kHz | O(n) | precompute the polyphase filter bank once at construction, not per chunk |
| Fbank | O(n log n) | FFT-dominated; reuse `speaker_engine/fbank.rs` rather than adding a second mel implementation |
| Encoder forward | O(T × d²) | the cost centre; d is model width, fixed at model choice |
| Greedy transducer decode | O(T × U) worst case | cap symbols emitted per frame (conventionally 3) to bound it at O(T) in practice |
| Token → word assembly | O(U) | single pass over BPE pieces, merging on the word-start flag |
| Speaker split | see below | |

### One real optimization worth doing

`split_committed_segment_by_speaker` calls `local_speaker_at` once per word, and
`local_speaker_at` linearly scans the timeline deque (`live_transcript_buffer.rs:922-942`).
For W words and T timeline windows that is **O(W × T)**.

Both sequences are sorted by time. A two-pointer merge scan gives **O(W + T)**.

At today's segment sizes this is not a bottleneck, which is exactly why it should be fixed
as a **separate, optional, benchmark-justified change and not smuggled into this ticket**.
It is recorded here so the next person to profile the commit path does not rediscover it
from scratch. Do not change attribution behaviour while changing its complexity.

### Thread budget

The contention risk from §5, made concrete. On an N-core machine:

| Consumer | Threads | Why |
|---|---|---|
| Audio capture (cpal) | 1, realtime priority | starving this drops audio, which is unrecoverable |
| Local STT decode | `clamp(N/2 - 1, 1, 4)` | the tunable knob |
| Speaker embedder | existing budget, unchanged | never reduce it — DER is the more valuable signal |
| UI + everything else | remainder | |

**Set `intra_op_num_threads` explicitly on every ONNX session.** ONNX Runtime's default is
to grab every core, and two sessions each grabbing every core is the starvation failure.
This applies to the decoder's sessions and is worth auditing on the embedder's too.

### Budget targets

| Metric | Target | Failure meaning |
|---|---|---|
| Real-time factor | < 0.3 | at 1.0 the machine cannot keep up and backlog grows without bound |
| Partial cadence | 250–400 ms | faster reflows captions (LUM-0191); slower feels dead |
| Resident memory | < 400 MB for the decoder | above this, low-RAM laptops swap mid-meeting |
| Model download | one-time, size stated in the UI before it starts | |
| First-token latency after Record | < 1.5 s including model load | load the model at settings-selection time, not at Record |

---

## 9. Dashboard, registry, and billing

The owner asked specifically how this appears in the dashboard. Every item below is a
concrete edit.

### 9.1 Vendor registry entry

`packages/ai-providers/src/vendor-seed.ts`, appended to `SEED`:

```ts
{
  id: 'local',
  displayName: 'On-device (Lumen Local)',
  status: 'benchmark-only',        // → 'active' only when Phase 0 gates pass
  capabilities: ['stt.live', 'stt.batch'],
  regions: [],
  languages: [],                    // populated from Phase 0 measurements, not from claims
  supportsBengali: false,
  supportsCodeSwitching: false,
  authMode: 'local',                // NEW — see 9.2
  trainsOnCustomerData: false,      // true statement: audio never leaves the device
  notes:
    'On-device streaming transducer via ONNX Runtime. No network, no vendor cost. ' +
    'No diarization — speaker attribution uses the local acoustic timeline. ' +
    'Language coverage and WER pending LUM-0210 Phase 0.',
},
```

The file's own honesty rule (`vendor-seed.ts:5-8`) requires `benchmark-only` and empty
`languages` until measured. Follow it. Do not seed this `active`.

### 9.2 New auth mode — the one breaking contract change

`packages/shared-contracts/src/vendor-routing.ts:69` currently has:

```ts
export const VENDOR_AUTH_MODES = ['server-proxy', 'temp-token'] as const;
```

A local engine has no credential at all, so neither value is truthful. Add `'local'`.

**This is the highest-blast-radius change in the ticket.** Every exhaustive switch on
`VendorAuthMode` must be found and handled. Known consumers, all requiring inspection:

- `apps/api/src/providers/live-provisioning.ts` — must return "nothing to provision" for
  `local`, not fall through to a proxy or token path.
- `apps/api/src/relay/live-relay.ts` — a `local` vendor must never reach the audio relay.
- `apps/dashboard/src/pages/VendorRoutingPage.tsx` — the vendor form's auth-mode selector.
- `packages/ai-providers/src/routing.ts` — `resolveVendorChain`, `resolveAdapter`.

Grep for `authMode` and `VENDOR_AUTH_MODES` before writing code, and add a test that
`local` never produces a provisioning call.

### 9.3 Routing

Once `active`, `local` becomes selectable on `VendorRoutingPage` for `stt.live` and
`stt.batch`. `validateRoutingPolicy` (`vendor-seed.ts:146`) already enforces the three
rules that matter (vendor exists, is `active`, advertises the capability), so no validator
change is needed.

**The recommended default policy once gates pass:** `local` as the **last fallback** on
`stt.live`, after the paid vendors. That gives every user an offline floor without changing
anyone's primary. Privacy-tier users can promote it to primary via a `planSlug` selector,
which is what `VendorRouteSelector` (`vendor-routing.ts:105`) is for.

### 9.4 Billing

- Rate card: `provider: 'local'`, `sku: 'local_rt'`, `unit: 'hour'`, `unitCostUsd: 0`,
  `source: 'manual'`.
- **Verify the zero does not break the math.** `packages/billing-core/src/vendor-pricing.ts`
  and the margin preview compute ratios; a zero denominator or a divide-by-cost produces
  `Infinity` or `NaN` and poisons the dashboard. Add an explicit zero-cost test.
- `VendorChangeSideEffectPreview` (`vendor-routing.ts:209`) should report
  `rateCardsResolved: true` and a **positive** margin delta when switching to `local`. If
  it reports `requiresPricingVerification: true` for a zero-cost vendor, that is a bug in
  the preview, not a reason to skip the card.
- The price-drift monitor must skip `local`. There is no pricing page to reconcile against,
  and a scheduled job that alerts forever on an unreconcilable vendor trains operators to
  ignore alerts.

### 9.5 Observability

- Local sessions make **no API calls**, so they produce no rows in the API-call
  observability panel (LUM-0028). A meeting with no vendor calls must render as "on-device",
  not as a gap or an error.
- Add a `local` channel to the vendor breakdown showing minutes transcribed at zero cost.
  That number is the ROI of this ticket and the owner should be able to see it.
- Surface `MODEL_TAG` and the measured real-time factor in the admin vendor detail view, so
  a support conversation about "transcription is slow" has data.

---

## 10. Edge cases

Grouped by where they bite. Each needs a test or an explicit written decision that it is
accepted.

### Model lifecycle

| # | Case | Required behaviour |
|---|---|---|
| E1 | Record pressed, model never downloaded | Refuse to start, clear message, offer download. **Never** silently fall back to a cloud vendor — the user chose on-device, possibly for legal reasons. Silently sending audio to a vendor would be a privacy incident. |
| E2 | Download interrupted (network drop, quit) | `.part` file discarded on next attempt. Never load a partial file. |
| E3 | SHA-256 mismatch | Delete, do not load, report corruption. Precedent: `SEG_MODEL_SHA256`. |
| E4 | Disk full mid-download | Fail cleanly, remove `.part`, state the space needed. |
| E5 | Model directory deleted while app runs | Loaded session continues (weights are in memory); next start re-downloads. |
| E6 | Two app instances download concurrently | Lock file or atomic rename. Two writers to one path corrupts the cache. |
| E7 | Model upgrade lands mid-meeting | Never swap during a session. Finish on the loaded version. |

### Runtime and machine

| # | Case | Required behaviour |
|---|---|---|
| E8 | Machine too slow, RTF > 1 | Backlog grows. Reuse the existing `BacklogWarningGate` and `UplinkDrainMeter` (`live_common.rs:197,228`) — but the message must say CPU, not network. Degrade to a smaller model or warn; never silently drop audio. |
| E9 | Thermal throttling mid-meeting | Same path as E8. RTF is measured continuously, not once at start. |
| E10 | Laptop sleeps and wakes | Timestamp continuity. `stream_offset_ms` must not jump. Test explicitly — this is where §8's drift bug will surface. |
| E11 | Audio device changes mid-meeting | Native rate may change; resampler must be rebuilt, not reused. |
| E12 | ONNX Runtime execution provider unavailable (no CoreML, no DirectML) | Fall back to CPU silently. Log which provider is active. |
| E13 | Rosetta / x86 build on Apple Silicon | Detect and warn; RTF will miss target. |
| E14 | Very low RAM machine | Refuse to load with a clear message rather than triggering the OOM killer. |

### Transcription correctness

| # | Case | Required behaviour |
|---|---|---|
| E15 | Silence-only audio | Emit nothing. Never emit empty segments — LUM-0204 (room tone becomes a participant) is the cautionary case. |
| E16 | Single uninterrupted 10-minute utterance | Must still split into readable rows via the LUM-0207 rules, not one wall of text. |
| E17 | Model has no timestamp for a token | Interpolate from neighbours; never emit `start_ms == end_ms == 0`, which would collapse the speaker split. |
| E18 | Non-monotonic timestamps from decoder | Clamp to monotonic, log once. Downstream code assumes ordering. |
| E19 | Language mismatch (English model, Bengali speech) | Output is garbage. Detect via mean token confidence and warn. Do **not** silently produce nonsense. |
| E20 | `language = auto` | The model likely cannot detect. Either use the multilingual variant or state plainly in the UI that `local` needs an explicit language. |
| E21 | Code-switching mid-sentence | Accepted degradation. Record it; do not claim `supportsCodeSwitching`. |

### Session and vendor lifecycle

| # | Case | Required behaviour |
|---|---|---|
| E22 | Vendor switched mid-session | Existing `stop_and_join` contract. Add `local` to the `stop_wedge_injector` tests (`transcription/stop_wedge_injector.rs`) — this is the harness that proves a streamer slot cannot leak. |
| E23 | App quits mid-decode | `finish()` must complete or be abandoned within the existing stop timeout. A decode thread that will not join wedges quit. |
| E24 | Double Record click | `try_begin_kickoff` (`transcription/mod.rs:93`) already covers this. Add a `local` case to `kickoff_latch_tests`. |
| E25 | Network vendor fails, falls back to `local` | Transcript must continue with no duplicated or lost words across the handover. The highest-value test in the ticket, and the hardest. |
| E26 | `local` selected but routing policy says otherwise | Explicit user choice in desktop settings wins over policy, or it does not — pick one and document it. Ambiguity here is a support nightmare. |

### Speaker identity

| # | Case | Required behaviour |
|---|---|---|
| E27 | Local timeline empty (embedder still warming) | Words carry `speaker_id: None` and get attributed later. This is LUM-0205's exact defect — verify the fix holds for this vendor too. |
| E28 | Decoder starves the embedder | The §8 thread budget prevents it. Guard with the LUM-0074 DER gate; a regression blocks the ticket. |
| E29 | Speaker changes mid-word | Existing `is_boundary_neutral` logic in the split (`elevenlabs.rs:1277`) handles it. Do not reimplement. |
| E30 | Fully offline meeting, no cloud sync | Speaker profiles are local. Sync reconciles later. Verify no code path assumes a network vendor label exists. |

### Platform and privacy

| # | Case | Required behaviour |
|---|---|---|
| E31 | Managed release build, user not signed in | Owner decision (§7 Phase 4). Do not guess. |
| E32 | Model download blocked by corporate proxy | Clear message; offer a manual model-path override for air-gapped installs. |
| E33 | Antivirus quarantines the ONNX file | Detect missing-after-verify and re-verify on load, not only on download. |
| E34 | User expects "on-device" to mean no telemetry either | Confirm no transcript text reaches any telemetry path. `stable_stream_signal` (`live_common.rs`) already bounds error strings; verify nothing else leaks. |

---

## 11. Acceptance criteria

1. With wifi off, pressing Record produces a live transcript with speaker labels, and the
   vendor indicator shows the on-device engine.
2. `SUPPORTED_LIVE_BACKENDS` contains `local`, and an unknown backend still falls back to
   Speechmatics (`ipc/settings.rs:742`).
3. Committed segments from `local` carry per-word timestamps, and multi-speaker segments
   split into per-speaker rows through the shared helper in `live_common.rs`.
4. `split_committed_segment_by_speaker` exists in exactly one place in the codebase.
5. The LUM-0074 DER gate does not regress with the decoder running.
6. `local` appears in the dashboard vendor registry, is selectable for `stt.live` once
   `active`, and its zero-cost rate card produces a finite, positive margin delta.
7. No `local` session produces a provisioning call, a relay connection, or an outbound
   request carrying audio. Asserted by test, not by inspection.
8. Every edge case in §10 has a test or a written accepted-risk decision in this ticket.
9. Phase 0 numbers are recorded here, including any failed gate.
10. Bengali is **not** claimed. `supportsBengali` stays `false` unless measurement says
    otherwise.

---

## 12. Verification plan

Run in this tree, and record real output. A check passes only if its command ran here and
succeeded.

```bash
cargo test --manifest-path apps/desktop/src-tauri/Cargo.toml
pnpm test
pnpm ci:parity
```

Specific suites:

- `transcription::local` unit tests — decoder determinism, timestamp monotonicity over a
  synthetic 60-minute stream, `reset()` clearing state between sessions.
- `live_common` tests for the moved speaker-split helper, with the **existing ElevenLabs
  cases passing unchanged**. This is the regression guard for §5's refactor.
- `stop_wedge_injector` and `kickoff_latch_tests` extended to cover `local` (E22, E24).
- `contracts.test.ts` for the `local` auth mode.
- Billing tests for zero-cost rate-card math (9.4).
- LUM-0056 bakeoff harness for WER and RTF; LUM-0074 gate for DER.
- Live desktop verification per `docs/guides/11-LIVE-DESKTOP-TESTING.md` and
  `.plumbline/project/50-desktop-navigation.md`, read from disk before the first native
  action. Includes the wifi-off path, which cannot be proven any other way.

If hosted CI cannot run at all (billing or quota), follow `.rules/blocked-verification.mdc`.
That is an infrastructure block, not a code failure, and the owner authorizes any merge
under it.

### Sequencing — read before starting

LUM-0204 through LUM-0209 are **in flight right now** and modify
`transcription/elevenlabs.rs`, `live_transcript_buffer.rs`, `speaker_engine/`, and the
caption-grouping libraries. Those are the same files §5's refactor touches.

**Do not start Phase 3 or the `live_common.rs` refactor until that work is merged to
`main`.** Starting earlier guarantees conflicts in the most delicate code in the app, and
makes any speaker regression impossible to attribute to the right change. Phases 0, 1, and
2 are independent and can proceed in parallel — the decoder core touches nothing those
tickets own.

---

## 13. Rollout

1. Ship behind a setting, `benchmark-only`, not routable. Internal use only.
2. Phase 0 numbers recorded. If gates pass, flip to `active` and add as **last fallback**
   on `stt.live`. No user's primary changes.
3. Offer as primary to privacy-tier plans via a `planSlug` selector.
4. Never a silent default. On-device transcription is a deliberate user choice with a real
   accuracy trade-off, and it should always be one they made.

No migration. No schema change. Existing transcripts are unaffected.

---

## 14. Risks

| Risk | Severity | Mitigation |
|---|---|---|
| Accuracy well below cloud vendors, feature is a demo | High | Phase 0 gates, and a willingness to stop |
| CPU contention degrades speaker identity | High | §8 thread budget; LUM-0074 DER gate as a blocker |
| Decoder loop is more work than estimated | Medium | Phase 0 open question A; prefer bindings over hand-rolling |
| No punctuation degrades recap quality | Medium | Phase 6 punctuation model, or whisper-rs |
| Bengali unusable on-device | Medium | Accepted and documented. `local` is not the Bengali path |
| Model download size deters users | Low | State the size before download; offer a smaller variant |
| Auth-mode contract change breaks a consumer | Medium | Grep every `authMode` consumer before writing code (9.2) |

---

## 15. Capabilities selected (2026-08-08)

Per `.rules/PROCESS.md` §4, recorded at ticket creation:

- **`writing-for-humans`** (skill) — mandatory for owner-facing prose; this ticket is read
  by the owner, not only by agents.
- **`ecc:architecture-decision-records`** (skill) — §2 is a real decision with rejected
  alternatives. ADR structure keeps the RealtimeSTT rejection auditable instead of
  conversational.
- **`ecc:rust-patterns`** (skill) — the decoder and streamer are the bulk of the work.
  Informed the `thiserror` choice, the no-`unwrap()`-on-the-audio-path rule, the
  state-as-enum modelling, and the bounded-channel backpressure design in Phase 3.

Deliberately not loaded: no subagents spawned (the ticket is a single authored artifact,
and `.plumbline/core/30-orchestration.md` prefers the smallest sufficient tier); no
workflow (no fan-out to justify it).

**Not yet created:** a Plumbline run. Implementation has not been authorized, and two runs
are already open with owner-attention items pending. Create the run at Phase 0 kickoff:

```bash
plumb run new local-stt-vendor --goal "<what finished looks like>" --ticket LUM-0210
```

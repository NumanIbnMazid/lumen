# LUM-0211 — Moonshine on-device transcription vendor (no vendor, no network, streaming)

**Status:** Draft
**Issue:** #267
**Track:** desktop-quality
**Priority:** P1
**Type:** feature
**Owner:** Unassigned
**Created:** 2026-08-08
**Updated:** 2026-08-08
**Related:** LUM-0210 (sibling local STT engine — same offline goal, different engine), LUM-0055 (embedding-space unification — owns `ort` + the embedder), LUM-0066 (acoustic-first clustering — owns the local timeline this vendor depends on), LUM-0056 (multilingual bakeoff — the gate that decides `active` vs `benchmark-only`), LUM-0061 / LUM-0062 (vendor routing + managed selection), LUM-0074 (DER gate), LUM-0204–LUM-0209 (in-flight speaker/caption work in the exact files this ticket edits — see §12 Sequencing)

---

## 1. Problem and user impact

Same problem as LUM-0210. Every live transcript today needs a paid vendor over the network. Three consequences users feel, plus one operators feel:

1. **No network, no product.** Plane, hotel wifi, locked-down corporate network, or a vendor outage → Record produces an error, not a transcript. There is no degraded mode.
2. **Privacy is a promise, not a property.** Speaker identity is already on-device (`speaker_engine`) and recordings are encrypted at rest, but audio still leaves the laptop for transcription. For legal, medical, and regulated buyers the question "does audio never leave this machine?" is the buying question; today the answer is no.
3. **Every minute costs money.** Live STT is the largest variable cost. An on-device engine has zero marginal cost and changes what the free tier can offer.
4. **No floor under vendor failure.** `CapabilityRoute.fallbackVendorIds` chains one paid vendor to another, so a correlated outage or expired credential takes down every option. A local engine is the only fallback that cannot fail for a reason outside this machine.

**What good looks like:** wifi off, hit Record, get a live transcript with speaker labels. The vendor indicator says Moonshine on-device. Nothing else about the flow changes. This is the same outcome as LUM-0210; the engine is different.

Why a second ticket for the same outcome: LUM-0210 bets on a Rust ONNX transducer from the sherpa-onnx zoo (zipformer) running directly in `ort`. Moonshine is a separate bet — a full C++ streaming toolkit (VAD + streaming encoder + decoder + optional diarization) that also runs on ONNX Runtime, but through its own `libmoonshine` core rather than raw `ort` sessions. It has different accuracy/latency/size trade-offs, different language coverage and licensing, and a different integration shape. The product needs one offline engine; the bakeoff needs two candidates. This ticket scopes Moonshine as a full vendor so the choice is measured, not assumed.

---

## 2. Decision record: why Moonshine is worth a ticket

**Status:** proposed, 2026-08-08. Does not supersede LUM-0210; it is a sibling.

### Context

Lumen desktop is Tauri + Rust and already runs `ort = "=2.0.0-rc.10"` in-process for two models (WeSpeaker embeddings and pyannote segmentation) with the download-verify-cache, 80-mel front end, and ONNX session pattern all already built. LUM-0210 extends that by adding a transducer decoder directly in `ort`.

[Moonshine Voice](https://github.com/moonshine-ai/moonshine/tree/main) is a separate open-source toolkit from Useful Sensors for exactly this job — live, on-device, streaming transcription:

- Code is MIT (`LICENSE` Section 1). English STT models are MIT. Non-English STT models are under the [Moonshine Community License](https://github.com/moonshine-ai/moonshine/blob/main/LICENSE) — free for research/non-commercial and for commercial use only under $1M annual revenue, otherwise a commercial license is required.
- Streaming models are the headline: Tiny Streaming (34M params, 12.00% WER), Small Streaming (123M, 7.84% WER), Medium Streaming (245M, 6.65% WER) on the Hugging Face OpenASR Leaderboard average across 8 datasets. Medium Streaming beats Whisper Large v3 (7.44% WER, 1.5B params) at 1/6 the size.
- Latency is streaming-native, not 30-second windowed: Tiny Streaming 34 ms, Small 73 ms, Medium 107 ms on a MacBook Pro; 69/165/269 ms on Linux x86; 237/527/802 ms on a Raspberry Pi 5. Whisper Small is 1940 ms / 3425 ms on the same boxes — Moonshine is 5–50× faster for live.
- Storage is a C++ core (`core/`) built on ONNX Runtime (`.ort` flatbuffer models), with prebuilt `libmoonshine` for Linux/macOS/Windows/iOS/Android, plus Python/Swift/Java bindings. The API is `Transcriber` + `Stream` + `TranscriptEvent` (LineStarted / LineUpdated / LineTextChanged / LineCompleted, plus optional LineSpeakersChanged).
- Word-level timestamps are optional but real: `transcript_word_t { text, start, end, confidence }` per word, populated when the `word_timestamps` option is true or when `identify_speakers` is true. That requires the extra `decoder_with_attention.ort` / `decoder_kv_with_attention.ort` artifact, which roughly doubles the download.
- Built-in diarization exists (a C++ port of pyannote community-1, `cpp-annote`, with VBx clustering) behind `identify_speakers`; it emits `speaker_span_t` per line and can revise spans on completed lines as more audio arrives. Lumen already ships its own diarization via `speaker_engine`; we do not need Moonshine's, but we must decide to not use it and keep the local timeline as the speaker source.

### Decision

Scope Moonshine as a full vendor (`id: "moonshine"`) behind the same Rust ONNX execution story as LUM-0210 — streaming, word timestamps, speaker split via `local_speaker_at`, vendor registry, routing, dashboard, zero-cost billing, fallback-last — but implemented as an FFI binding to `libmoonshine` rather than as raw `ort` sessions. Run its Phase 0 bakeoff side-by-side with LUM-0210's zipformer so the data picks the ship candidate (or the fallback chain).

### Alternatives considered

**Alternative 1: Treat Moonshine as the only local engine and drop LUM-0210.**

- Pros: one engine to build.
- Cons: couples the offline bet to a C++ sidecar with a non-MIT tail for non-English models. If Moonshine's Community License blocks Lumen's commercial non-English path, or if its word-timestamp accuracy or streaming stability under Lumen's ring/OrderedEmitter contract disappoints, there is no fallback. Zipformer (LUM-0210) is the pure-Rust-`ort` hedge.
- Why not: keep both through Phase 0; let WER/RTF/timestamp accuracy/DER decide.

**Alternative 2: Load Moonshine .ort files directly in Rust `ort` and reimplement its streaming loop without libmoonshine.**

- Pros: no C++ toolchain, reuses LUM-0210's `ort` pattern.
- Cons: `.ort` is an ORT flatbuffer, but the frontend is a learned convolutional frontend (not `speaker_engine/fbank.rs`), and the streaming encoder/decoder state caching, VAD segmentation, and the attention-based word-alignment decoder are non-trivial to re-derive from the C++ (`moonshine-streaming-model.cpp`, `word-alignment.cpp`). This would be a fork of Moonshine's core without upstream fixes, and would still need to track their prebuilt ORT version.
- Why not: carry the core as a library; don't reimplement it.

**Alternative 3: Keep LUM-0210 only, ignore Moonshine.**

- Pros: less work.
- Cons: ignores a streaming-native engine that is measurably faster than Whisper-family baselines and has a cleaner live API than windowed Whisper, with word timestamps and small-model options (down to 26M/34M) that fit constrained laptops. For a product constraint that is CPU budget (§8), latency at Small (73 ms) vs zipformer unknown is decision-relevant data.

### Consequences

**Positive.** A streaming-native candidate with strong English accuracy at small sizes, MIT for English, batteries-included but disable-able VAD and optional diarization, and word timestamps available without forking a wrapper. Reuses ONNX Runtime, so the execution-provider story (CoreML on macOS, NNAPI on Android) is familiar.

**Negative.** We own an FFI boundary to a C++ library (build, notarization, prebuilt-binary verification, per-platform packaging) — the same class of cost LUM-0210 §6 A2 flagged for sherpa-onnx, but larger. Non-English models are not MIT — they cannot be the multilingual path without a commercial arrangement (§11). Word timestamps cost an extra download that must be measured for size and latency.

**Risks.** Thread contention is shared with LUM-0210: Moonshine's decode plus `embedding_worker`'s pyannote/WeSpeaker sessions contend for cores. The `identify_speakers` mode's mutable spans (revising completed lines) conflicts with Lumen's transcript stability contract (LUM-0202, LUM-0207) if enabled. Mitigation: keep Moonshine's diarization off and use `local_speaker_at`; gate on the LUM-0074 DER gate.

---

## 3. Scope

**In scope.**

- A new live STT backend, vendor id `moonshine`, selectable in desktop settings, alongside (not instead of) `local` (LUM-0210).
- Model lifecycle via Moonshine's manifest API (`moonshine_get_stt_dependencies`): download, per-file checksum verification, atomic cache, version tag, deletion. No hardcoded URLs.
- Streaming transcription with word-level timestamps from Moonshine's attention decoder, wired into the same speaker-split helper as LUM-0210.
- Vendor registry, routing, dashboard listing, and a zero-cost rate card.
- A new `local`-family auth mode reuse (`authMode: 'local'` from LUM-0210 — Moonshine also has no credential; do not add a second mode unless contracts demand it).
- Automatic fallback to `moonshine` when a network vendor fails (last in chain, after `local` if both are active).
- Batch (`stt.batch`) reuse of the same engine behind a flag.

**Out of scope.**

- Making `moonshine` (or `local`) the default for any user. Default stays Speechmatics.
- Bengali / non-English parity on Moonshine's Community-licensed models. Explicitly not a goal unless a commercial license is secured; §11 records this as accepted. English-only is the bakeoff target.
- Wake words, voice commands, intent recognition (`DialogFlow`), TTS, or any Moonshine feature beyond transcription.
- Local LLM recap. `llm.recap` and `llm.chat` stay cloud-routed.
- Enabling Moonshine's built-in `identify_speakers` diarization. Consumed as `false`; Lumen's `speaker_engine` remains the speaker source.
- GPU acceleration beyond ORT's default execution providers.
- Shipping non-English Moonshine models under the Community License to commercial users.

---

## 4. How this fits the existing live transcription flow

Current path (same as LUM-0210 §4):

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

Moonshine replaces the middle box with a local streaming call:

```
              <moonshine streamer thread>            transcription/moonshine.rs        NEW
                      │  resample → 16 kHz f32 → libmoonshine Stream → lines+words+timing
                      ▼
              SegmentEvent / PartialEvent            unchanged shape
```

Architectural claim is identical to LUM-0210: `SegmentEvent` / `PartialEvent` are vendor-neutral and `OrderedEmitter` guarantees order for any producer. A local engine is a streamer that happens not to open a socket.

**Concrete integration points** — mirrors LUM-0210's table, with Moonshine-specific notes:

| # | Point | File | Change |
|---|---|---|---|
| 1 | Streamer | `transcription/moonshine.rs` | New module: `MoonshineStreamer::new` + `run(app, meeting_id, ring, native_rate, language, db, live_buffer, rx)`, same signature as every other streamer. Internally owns a Moonshine transcriber handle + stream handle, feeds `transcribe_stream_chunk` or `add_audio` equivalent. |
| 2 | Handle | `transcription/mod.rs:74` | `start_moonshine<R: tauri::Runtime>(...)`, sets `active_backend = "moonshine"`, emits `transcription-backend-changed` |
| 3 | Module decl | `transcription/mod.rs:6` | `pub mod moonshine;` plus `pub mod moonshine_sys;` or `moonshine::ffi` for the C bindings |
| 4 | Dispatch | `ipc/transcription.rs:906` | New branch before the Speechmatics default. Takes **no API key**, so the `let Some(key) = ... else { return Ok(None) }` guard does not apply — same as `local` |
| 5 | Allowlist | `ipc/settings.rs:738` | `SUPPORTED_LIVE_BACKENDS: [&str; 5] = ["speechmatics", "soniox", "elevenlabs", "local", "moonshine"]` |
| 6 | Settings UI | `pages/Settings.tsx:642` | New `<option value="moonshine">On-device — Moonshine</option>`. Narrowing cast on line 647 must accept it. No API key field; replaced by a model status block (§7 Phase 4) showing per-architecture size, download progress, version, and word-timestamp asset status |
| 7 | Indicator | `components/VendorIndicator.tsx` | Display name "On-device — Moonshine" and idle-state string (currently a Speechmatics-only ternary at `Settings.tsx:222`) |
| 8 | Model deps | `Cargo.toml` / `build.rs` | Link `libmoonshine` (vendored prebuilt in `core/third-party/onnxruntime` style or via `moonshine-c-api` crate if published). Provide `MOONSHINE_LIB_PATH` / `MOONSHINE_LIB_STATIC` toggles; do not require Python at build time |

**What deliberately does not change:** `configure_ring_hard_limit`, `OrderedEmitter`, `LiveTranscriptBuffer`, transcript document schema, export, or any React component below the event listener. If a diff touches those, the design drifted.

---

## 5. How this fits speaker identification

Same mechanism as LUM-0210 §5 — two independent speaker sources, one local:

- **Vendor diarization.** Speechmatics returns `S1`/`S2` labels. `SpeakerEngine` maps via `alias_index`.
- **Local acoustic timeline.** `embedding_worker` writes time-stamped cluster observations; `LiveTranscriptBuffer::local_speaker_at(start_ms, end_ms)` answers who spoke in a window.

**ElevenLabs already proves a no-diarization vendor works.** `split_committed_segment_by_speaker` walks each word, asks `local_speaker_at(word.start_ms, word.end_ms)` who owned that instant, and cuts a new turn where the answer changes. A local engine with word timestamps but no diarization is exactly this bucket.

Moonshine adds a twist: it can be a diarization vendor if we turn it on (`identify_speakers: true`), in which case each `transcript_line_t` carries `speaker_spans` plus `start_char`/`end_char` ranges and revises completed lines as VBx re-clusters (default `diarization_cluster_window_sec = 120`). Enabling that would fight Lumen's transcript stability fixes (LUM-0202, LUM-0207) and duplicate `speaker_engine`. So for this ticket:

- **Do not enable `identify_speakers`.** Run Moonshine with `identify_speakers = false`.
- **Do enable `word_timestamps = true`.** Each word then carries `transcript_word_t { text, start, end, confidence }` with absolute seconds from stream start. Those feed `split_committed_segment_by_speaker` exactly as the transducer's token-frame timestamps do in LUM-0210.
- **Still ignore Moonshine's `speaker_spans`.** Even if someone turns the flag on in a spike, the committed path must not read them — the local timeline is the source of truth.

### Why word timestamps are load-bearing (same as LUM-0210)

Without per-word times, `split_committed_segment_by_speaker` has one window for the whole utterance and can only assign one speaker. A 20-second stretch with three talkers becomes one row under whoever the timeline favoured — the exact failure class of LUM-0205/LUM-0207/LUM-0202.

Moonshine gives these via `transcript_line_t.words[]` when `word_timestamps` is true. They are in seconds, not encoder frames, so the 40 ms derivation in LUM-0210 §8 does not apply; instead `word.start * 1000` is `start_ms`.

### Required refactor (shared with LUM-0210)

`split_committed_segment_by_speaker` and `partial_bounds_and_speaker` are private in `elevenlabs.rs`. Two (now three) vendors need them.

- Move them into `transcription/live_common.rs` as `pub(crate)`.
- Do not reimplement in `moonshine.rs`.
- Land as a separately verifiable, behaviour-preserving commit with ElevenLabs tests green before any Moonshine code — shared with LUM-0210's sequencing. If LUM-0210 lands first, this ticket reuses the moved helper; if this ticket lands first, it does the move.

### The payoff and the contention risk

Moonshine + pyannote segmentation + WeSpeaker embeddings = a second complete meeting path with zero egress, but with Moonshine's lower RTF at Small/Medium. The contention risk is identical: Moonshine's ONNX sessions compete with the embedder for cores. The §8 thread budget and the LUM-0074 DER gate are blocking.

---

## 6. Phase 0 — the spike that must pass before Phase 1 starts

Two unknowns are load-bearing and neither is assumed. Phase 0 is timeboxed and its output is numbers, not code.

**Open question A: which FFI shape and how it builds.**

Two ways to link `libmoonshine`:

- **A1: Vendored prebuilt `libmoonshine` + `bindgen`/`cc` sys crate (`moonshine-sys`).** Use the release tarballs (`core/third-party/onnxruntime/lib/*` pattern) and the `moonshine-c-api.h` header. No CMake run at build time. Means checking in or downloading prebuilt `.so`/`.dylib`/`.dll` per platform/arch and verifying checksums, plus handling notarization and `rpath` (see `core/CMakeLists.txt:213`).
- **A2: Build `core/` from source via CMake in `build.rs`.** Always matches the pinned header, but drags a C++20 toolchain, ORT, `kaldi-native-fbank`, `kissfft`, Eigen (MPL-2 subset) into every CI job and every contributor's laptop.

**Verify before committing:** that a `moonshine-sys` crate exists or can be created with a stable `MOONSHINE_HEADER_VERSION` (currently 30000), that `moonshine_get_stt_dependencies` / `moonshine_load_transcriber_from_files` / `moonshine_transcribe_*` link on macOS arm64 and Windows x86_64 in CI, and that the license of `core/third-party` is compatible. If A1 is clean, prefer it; the decode loop is the least differentiated code. If prebuilts are fragile, take A2 behind a feature flag.

**Open question B: which model, and is it good enough.** Run the LUM-0056 bakeoff harness against:

- Moonshine Tiny Streaming (34M), Small Streaming (123M), Medium Streaming (245M) — English, with `word_timestamps = true` (so the attention decoder is included) and with `identify_speakers = false`.
- LUM-0210's zipformer streaming transducer as the sibling local baseline.
- Whisper via whisper-rs as the second baseline if useful (LUM-0210 Alternative 2).
- Speechmatics as the reference ceiling.

Report WER, RTF, word-timestamp accuracy, model download size, and resident memory.

**Phase 0 exit criteria — all five, or the ticket goes back to the owner:**

| Gate | Threshold | Why |
|---|---|---|
| WER, English | within 30% relative of Speechmatics on LUM-0056 fixtures, and within 15% of LUM-0210's zipformer at the same size tier | below this it is not a usable fallback; the second threshold checks whether Moonshine beats the sibling local |
| RTF | < 0.3 on a 4-core CPU with 2 decode threads, and P50 latency < 150 ms per phrase on MacBook Pro | §8 headroom; Moonshine's published 34–107 ms suggests this should pass at Tiny/Small |
| Word timestamps | present, monotonic, within ±120 ms of forced alignment, and available with `word_timestamps=true` without `identify_speakers` | §5 — design depends on it; the extra attention decoder must actually ship |
| DER, local timeline | no regression vs LUM-0074 gate with the decoder + `embedding_worker` both running | proves contention is contained |
| Build & license | `libmoonshine` links on macOS arm64 + Windows + Linux x86_64 in CI, and English path is MIT-clean (no Community-licensed artifact required) | blocks commercial shippability |

Record the numbers in this ticket. A failed gate is a legitimate outcome.

---

## 7. Implementation plan

Phases land independently. Each is separately reviewable and revertible.

### Phase 1 — model lifecycle

**New:** `apps/desktop/src-tauri/src/transcription/moonshine/model.rs`

Do not hardcode URLs. Use Moonshine's own manifest:

1. Call `moonshine_get_stt_dependencies(language, options)` where `options` encodes `model_arch` (0=TINY, 1=BASE, 2=TINY_STREAMING, 3=BASE_STREAMING, 4=SMALL_STREAMING, 5=MEDIUM_STREAMING), `word_timestamps=true`, and no `identify_speakers`. It returns JSON `{ groups: [{ base_url, files: [{ name, url, size, checksum, checksum_type }] }] }`.
2. Download each `url` to `<name>.part`, verify `checksum` (`crc32c` per Moonshine's catalog), then atomic rename. Never leave a half file where the loader will find it.
3. Cache under `~/.lumen/models/moonshine/<language>-<arch>/` (e.g. `en-medium_streaming/`). One subdirectory per tag so two versions can coexist. Keep the manifest JSON beside it as the version record.
4. Expose `MODEL_TAG` = `<language>-<arch>` + `MOONSHINE_HEADER_VERSION` + manifest `checksum` prefix, surfaced to the admin dashboard (§9) so support can ask which model.
5. Never download during a meeting. Fetch on settings selection or app idle. §10 covers Record-while-missing.

Reuse the existing `speaker_engine/segmentation.rs:139-215` pattern for atomic download, bzip2/tar handling is not needed — Moonshine artifacts are individual `.ort`/`.bin`/`.json` files, not tarballs.

### Phase 2 — decoder core (FFI wrapper)

**New:** `apps/desktop/src-tauri/src/transcription/moonshine/decoder.rs` and `apps/desktop/src-tauri/src/transcription/moonshine/sys.rs`

A pure, synchronous, testable unit. No Tauri, no DB, no threads. Owns the handle; feeds PCM; yields timestamped words.

```rust
pub struct MoonshineWord {
    pub text: String,
    pub start_ms: u32,
    pub end_ms: u32,
    pub confidence: f32,
}

pub struct MoonshineDecoder { /* handle: i32, stream_handle: i32, _lib: LibHandle */ }

impl MoonshineDecoder {
    pub fn load(model_dir: &Path, opts: MoonshineOpts) -> Result<Self, MoonshineError>;
    pub fn start_stream(&mut self) -> Result<(), MoonshineError>;
    /// Feed 16 kHz mono f32, any length; returns newly completed/updated words since last call.
    pub fn accept(&mut self, pcm16k: &[f32]) -> Result<Vec<MoonshineWord>, MoonshineError>;
    /// Called on cadence (e.g. every 250 ms) or at end of stream; drains the transcript.
    pub fn poll(&mut self) -> Result<Vec<MoonshineWord>, MoonshineError>;
    pub fn finish(&mut self) -> Result<Vec<MoonshineWord>, MoonshineError>;
    pub fn reset(&mut self);
}
```

`MoonshineOpts` mirrors the C options we actually use: `word_timestamps: bool = true`, `identify_speakers: bool = false`, `ort_providers: Option<String>` (default CPU; `CoreML,CPU` on macOS if measured to help), plus passthrough for `vad_threshold` if the bakeoff says to tune it.

Rust guidance:

- Errors as `thiserror` (`MoonshineError`), matching `TranscriptionError` in `transcription/mod.rs:42`. Map negative handle codes via `moonshine_error_to_string`. No `anyhow`.
- **No `unwrap()` on any audio path.** A panic kills the streamer thread mid-meeting.
- Handle lifecycle is RAII: `Drop` calls `moonshine_free_transcriber`. `MoonshineDecoder` is `Send` but not `Sync`.
- Validate FFI struct sizes at startup — Moonshine's Python binding does this (`TranscriptWordC` 24, `SpeakerSpanC` 40, `TranscriptLineC` 88, `TranscriptC` 16 on LP64) to avoid SIGSEGV on header drift.
- Model states as enum (`NotDownloaded`, `Loading`, `Ready`, `Failed { reason }`), matched exhaustively.

### Phase 3 — streamer

**New:** `apps/desktop/src-tauri/src/transcription/moonshine.rs`

Mirrors `elevenlabs.rs` and LUM-0210's `local.rs` structurally:

1. Drain the ring with `try_drain_chunk`.
2. Resample native rate → 16 kHz mono f32 (precomputed polyphase, not per chunk).
3. `decoder.accept` + `decoder.poll` on a cadence (250–400 ms).
4. Assemble words into partials and segments. Moonshine's C API already segments into `transcript_line_t` (a phrase is a "line" with `text`, `start_time`, `duration`, `is_complete`); we map each `transcript_line_t` to one `SegmentEvent` and use `has_text_changed` / `is_new` to decide partial vs commit.
5. Emit `PartialEvent` / `SegmentEvent` through `OrderedEmitter`.
6. Split committed segments by speaker via `live_common::split_committed_segment_by_speaker` using `MoonshineWord.start_ms` / `end_ms` — same helper as LUM-0210.
7. On `rx.recv()`, `finish()`, emit tail, return for `stop_and_join`.

Threading: **one** Moonshine stream per meeting. Moonshine's own docs say calculations on a single transcriber are serialized, so a single decode thread owning the handle is sufficient. If RTF misses target, revisit with a second decode thread and a bounded `mpsc::sync_channel` like LUM-0210 Phase 3 — but measure first. Bounded backpressure still applies; if decode falls behind, §10's CPU-degraded path fires.

### Phase 4 — desktop wiring

Points 2-7 in §4 table, plus:

- **Settings model status block.** For `moonshine`, show: not downloaded (with size per architecture — Tiny Streaming ~40 MB, Small ~130 MB, Medium ~250 MB including attention decoder — plus Download button), downloading (per-file progress from the manifest), ready (with `MODEL_TAG` and header version), or failed (reason + Retry). Follow `.rules/lumen-theming.mdc`.
- **No API key UI.** Like `local`, `moonshine` has no credential input.
- **Quota.** A moonshine session consumes no vendor minutes. Decide explicitly whether it is metered at zero or excluded; write the decision here. Do not decrement paid quota.
- **Managed release gate.** Same owner decision as LUM-0210: whether `moonshine` works without sign-in on managed builds. Escalate; do not pick a default.
- **Language selector.** Moonshine's catalog is English-strong; non-English models exist but are Community-licensed. The UI must not offer a Moonshine language that would require a Community model without an explicit commercial license flag. For v1, offer `en` only; gate others behind a license check.

### Phase 5 — contracts, dashboard, billing

Covered in §9.

### Phase 6 — batch and polish (behind a flag, ship last)

- Reuse the same Moonshine handle for `stt.batch` (whole-utterance `moonshine_transcribe_without_streaming`) so post-meeting repair also works offline.
- Punctuation/casing: Moonshine punctuates already; if the bakeoff shows it is weaker than Speechmatics, add an optional punctuation post-pass or keep LUM-0210's sherpa-onnx punctuation model as a shared post-pass — but do not block Phase 1-5 on it.
- If both `local` and `moonshine` are `active`, define the fallback order: recommended `local` → `moonshine` as last two, or `moonshine` → `local` if Moonshine's RTF/WER wins at the chosen size tier. Record the decision.

---

## 8. Data structures, algorithms, and performance budget

### Timestamp derivation

Unlike LUM-0210's transducer frame math (`word_start_ms = frame * 40 + offset`), Moonshine returns seconds directly:

```
word.start : float seconds, absolute from stream start
word.end   : float seconds
word_start_ms = (word.start * 1000.0).round() as u32
word_end_ms   = (word.end   * 1000.0).round() as u32
line.start_time / duration are also in seconds
```

Assert monotonicity (`start <= end` and non-decreasing across words) over a synthetic 60-minute stream — the drift bug LUM-0210 §8 warns about appears here as floating-point accumulation rather than `stream_offset_ms` drift.

### Complexity of each stage

| Stage | Complexity | Notes |
|---|---|---|
| Ring drain | O(n) in samples | existing, `VecDeque` under `Mutex` |
| Resample to 16 kHz | O(n) | precompute polyphase once |
| Moonshine VAD + frontend | O(n) | convolutional frontend (not mel fbank); C++ internal |
| Encoder + adapter + KV cache | O(T × d²) | cost centre; d is model width (34M/123M/245M). KV cache makes incremental cost sub-linear for streaming |
| Attention word-alignment decoder | O(T × U) | only when `word_timestamps=true`; doubles download and adds latency — measure in Phase 0 |
| Token → word already done | O(U) | Moonshine returns words, not BPE pieces |
| Speaker split | O(W + T) after the two-pointer fix noted in LUM-0210 §8 | do not reintroduce O(W×T) |

### Thread budget (same contention story as LUM-0210)

On an N-core machine:

| Consumer | Threads | Why |
|---|---|---|
| Audio capture (cpal) | 1, realtime priority | starving this drops audio unrecoverably |
| Moonshine decode | `clamp(N/2 - 1, 1, 4)` | tunable; Moonshine's `ort_providers` and `update_interval` (default 0.5 s) are the knobs |
| Speaker embedder | existing budget, unchanged | never reduce — DER is more valuable |
| UI + rest | remainder | |

**Set `intra_op_num_threads` / `ort_providers` explicitly.** ORT's default grabs every core; two sessions each grabbing every core starves capture. Moonshine exposes `ort_providers` (e.g. `"CoreML,CPU"` on macOS) — default to `CPU` and measure CoreML before enabling. Audit the embedder's session too.

### Budget targets

| Metric | Target | Failure meaning |
|---|---|---|
| RTF | < 0.3 | at 1.0 backlog grows without bound |
| Partial cadence | 250–400 ms | faster reflows captions (LUM-0191); slower feels dead |
| Resident memory | < 600 MB for Medium Streaming with attention decoder | Tiny/Small should be < 250/400 MB; above this laptops swap |
| Model download | one-time, size stated before download: Tiny ~40 MB, Small ~130 MB, Medium ~260 MB (with word-timestamp decoder) | user-visible |
| First-token latency after Record | < 1.0 s including stream start (Moonshine's published 34–107 ms per phrase suggests this is reachable) | load model at settings time, not at Record |

---

## 9. Dashboard, registry, and billing

Every item below is a concrete edit, mirroring LUM-0210 §9 but for a second offline vendor.

### 9.1 Vendor registry entry

`packages/ai-providers/src/vendor-seed.ts`, appended to `SEED`:

```ts
{
  id: 'moonshine',
  displayName: 'On-device — Moonshine',
  status: 'benchmark-only',        // → 'active' only when Phase 0 gates pass
  capabilities: ['stt.live', 'stt.batch'],
  regions: [],
  languages: ['en'],               // English only for v1; Community-licensed languages stay out until licensed
  supportsBengali: false,
  supportsCodeSwitching: false,
  authMode: 'local',               // reuses the 'local' mode added by LUM-0210; no credential
  trainsOnCustomerData: false,
  notes:
    'On-device streaming via Moonshine Voice core (ONNX Runtime). No network, no vendor cost. '
    + 'Word timestamps via optional attention decoder; speaker attribution uses Lumen local acoustic timeline, '
    + 'not Moonshine diarization. Non-English Moonshine models are Community-licensed and not shipped. '
    + 'See LUM-0211 Phase 0 for WER/RTF and Word-timestamp accuracy.',
},
```

Honesty rule (`vendor-seed.ts:5-8`) requires `benchmark-only` and only measured `languages` until measured. Do not seed `active`. If LUM-0210 has not yet added `authMode: 'local'`, this ticket adds it (see 9.2).

### 9.2 Auth mode — reuses LUM-0210's breaking change

`packages/shared-contracts/src/vendor-routing.ts:69` currently has `['server-proxy', 'temp-token']`. LUM-0210 adds `'local'`; this ticket reuses it. No new value is needed — Moonshine also has no credential. If LUM-0210 has not landed, this ticket owns the addition, with the same blast radius:

- `apps/api/src/providers/live-provisioning.ts` — return "nothing to provision" for `moonshine`.
- `apps/api/src/relay/live-relay.ts` — never reach the relay.
- `apps/dashboard/src/pages/VendorRoutingPage.tsx` — auth-mode selector.
- `packages/ai-providers/src/routing.ts` — `resolveVendorChain`, `resolveAdapter`.

Grep for `authMode` / `VENDOR_AUTH_MODES` and add a test that `moonshine` never produces a provisioning call.

### 9.3 Routing

Once `active`, `moonshine` is selectable on `VendorRoutingPage` for `stt.live` and `stt.batch`. `validateRoutingPolicy` already enforces exists + active + capability.

**Recommended default policy once gates pass:** `moonshine` as **last fallback** alongside `local` on `stt.live`, after paid vendors. That gives every user an offline floor without changing anyone's primary. Order `speechmatics → soniox → local → moonshine` by default, or swap the last two if Moonshine's bakeoff wins at the chosen tier — record the decision. Privacy-tier plans can promote either offline engine to primary via `planSlug`.

### 9.4 Billing

- Rate card: `provider: 'moonshine'`, `sku: 'moonshine_rt'`, `unit: 'hour'`, `unitCostUsd: 0`, `source: 'manual'`.
- Verify zero does not break math: `packages/billing-core/src/vendor-pricing.ts` and margin preview must not divide by cost. Add zero-cost test for `moonshine` specifically (the `local` card in LUM-0210 covers the same bug class; keep both).
- `VendorChangeSideEffectPreview` should report `rateCardsResolved: true` and a positive margin delta.
- Price-drift monitor must skip `moonshine`.
- If both `local` and `moonshine` rate cards exist, the vendor breakdown should show two zero-cost channels so the ROI of "offline minutes" is attributable per engine.

### 9.5 Observability

- Local sessions make no API calls, so the API-call panel (LUM-0028) must render "on-device — Moonshine" not a gap.
- Add a `moonshine` channel to the vendor breakdown (minutes at zero cost).
- Surface `MODEL_TAG` (language + arch + header version + trimmed checksum) and measured RTF + P50 latency in the admin vendor detail view.

---

## 10. Edge cases

Grouped by where they bite. Each needs a test or an explicit written accepted-risk decision. Mirrors LUM-0210 but calls out Moonshine-specific behavior.

### Model lifecycle

| # | Case | Required behaviour |
|---|---|---|
| E1 | Record pressed, model never downloaded | Refuse to start, clear message, offer download per arch. **Never** silently fall back to a cloud vendor — privacy incident if the user chose on-device. |
| E2 | Download interrupted | `.part` file discarded on next attempt. Never load a partial `.ort`. |
| E3 | Checksum mismatch (`crc32c` from manifest) | Delete, do not load, report corruption. |
| E4 | Disk full mid-download | Fail cleanly, remove `.part`, state space needed per arch size. |
| E5 | Model directory deleted while app runs | Loaded session continues (weights in memory); next start re-downloads. |
| E6 | Two app instances download concurrently | Lock file or atomic rename per file. |
| E7 | Model upgrade lands mid-meeting | Never swap during a session. Finish on loaded version. |
| E8 | Word-timestamp decoder missing but `word_timestamps=true` | Refuse to start or start without timestamps with an explicit warning in logs and a non-blocking UI notice; do not silently degrade speaker attribution (which needs timestamps). Prefer refuse. |
| E9 | Manifest fetch fails (offline first run) | Clear offline message; offer manual path override (`modelsFrom(path)`) for air-gapped installs. |

### Runtime and machine

| # | Case | Required behaviour |
|---|---|---|
| E10 | Machine too slow, RTF > 1 | Backlog grows. Reuse `BacklogWarningGate` / `UplinkDrainMeter` but message must say CPU, not network. Warn; never silently drop audio. Offer to switch Tiny→Small downgrade is not applicable — offer Tiny if on Medium. |
| E11 | Thermal throttling mid-meeting | Same as E10, RTF measured continuously. |
| E12 | Laptop sleeps and wakes | Timestamp continuity — `word.start` is absolute from stream start, so sleep must not inject a gap. Test explicitly. |
| E13 | Audio device changes mid-meeting | Native rate may change; resampler rebuilt, Moonshine stream fed at 16 kHz regardless. |
| E14 | ONNX execution provider unavailable | Fall back to CPU silently. Log which provider is active (`CoreML` vs `CPU`). |
| E15 | Rosetta / x86 on Apple Silicon | Detect and warn; RTF will miss target. |
| E16 | Very low RAM | Refuse to load Medium with a clear message suggesting Tiny; do not OOM. |
| E17 | Moonshine handle fails to load (`MOONSHINE_ERROR_INVALID_HANDLE`) | Map via `moonshine_error_to_string`, surface to settings block, do not crash streamer thread. |

### Transcription correctness

| # | Case | Required behaviour |
|---|---|---|
| E18 | Silence-only audio | Emit nothing. Never emit empty segments — LUM-0204 cautionary case. Moonshine's VAD should suppress; verify. |
| E19 | Single 10-minute utterance | Must still split into readable rows via LUM-0207 rules, not one wall of text. Moonshine's `transcript_line_t` may already be phrase-segmented; still enforce Lumen's row cap. |
| E20 | Model has no word timestamp for a token | Interpolate from neighbours; never emit `start==end==0`, which collapses speaker split. |
| E21 | Non-monotonic timestamps | Clamp to monotonic, log once. Downstream assumes ordering. |
| E22 | Language mismatch (English model, Bengali speech) | Garbage output. Detect via mean confidence and warn. Do not silently produce nonsense. |
| E23 | `language = auto` | Moonshine has language-specific models, not auto-detect for STT. State in UI that `moonshine` needs an explicit language (v1: `en`). |
| E24 | Code-switching mid-sentence | Accepted degradation. Do not claim `supportsCodeSwitching`. |
| E25 | `is_complete == false` line held open for > 60 s | Must still emit partials; do not wait for completion to show anything. |
| E26 | `have_speakers_changed` fires for a completed line | Must be ignored — we run with `identify_speakers=false`, so this should never fire. If it does, log and ignore; do not revise committed transcript rows. |

### Session and vendor lifecycle

| # | Case | Required behaviour |
|---|---|---|
| E27 | Vendor switched mid-session | Existing `stop_and_join` contract. Add `moonshine` to `stop_wedge_injector` tests — streamer slot must not leak. |
| E28 | App quits mid-decode | `finish()` must complete or be abandoned within existing stop timeout; decode thread must join. |
| E29 | Double Record click | `try_begin_kickoff` covers; add `moonshine` case to `kickoff_latch_tests`. |
| E30 | Network vendor fails, falls back to `moonshine` | No duplicated or lost words across handover — highest-value, hardest test. Requires a shared handover harness with `local`. |
| E31 | `moonshine` selected but routing policy says otherwise | Explicit user choice in desktop settings wins or not — pick one and document. |
| E32 | libmoonshine version skew (header 30000 vs prebuilt .so) | Fail fast with `moonshine_error_to_string`; surface header vs lib mismatch (Python binding checks struct sizes for this reason). |

### Speaker identity

| # | Case | Required behaviour |
|---|---|---|
| E33 | Local timeline empty (embedder warming) | Words get `speaker_id: None` and are attributed later — verify LUM-0205 fix holds for this vendor. |
| E34 | Moonshine's `identify_speakers` accidentally enabled via options merge | Guard: options merge must forcibly set `identify_speakers=false` after user options, not before. Test that `speaker_spans` is always null/empty. |
| E35 | Decoder starves the embedder | §8 budget; LUM-0074 gate blocks. |
| E36 | Speaker changes mid-word | `is_boundary_neutral` logic in the shared split handles it. |

### Platform and privacy

| # | Case | Required behaviour |
|---|---|---|
| E37 | Managed build, user not signed in | Owner decision — same as LUM-0210. Do not guess. |
| E38 | Download blocked by corporate proxy | Clear message; manual path override. |
| E39 | Antivirus quarantines .ort file | Re-verify on load, not only on download. |
| E40 | User expects "on-device" to mean no telemetry | No transcript text in telemetry; `stable_stream_signal` bounds error strings; verify no other leak. |
| E41 | Community-licensed model offered to commercial user | The settings UI must not allow selecting a non-English Moonshine model without a commercial license flag. Enforcement is in the dashboard (vendor registry `languages` empty) and in desktop (selector only shows `en`). |

---

## 11. Acceptance criteria

1. With wifi off, pressing Record with `moonshine` selected produces a live transcript with speaker labels, and the vendor indicator shows "On-device — Moonshine".
2. `SUPPORTED_LIVE_BACKENDS` contains `moonshine` (and `local` if LUM-0210 has landed), and unknown backend still falls back to Speechmatics.
3. Committed segments from `moonshine` carry per-word timestamps (`words[]` with `start`/`end`), and multi-speaker segments split into per-speaker rows through `live_common::split_committed_segment_by_speaker` — the same helper LUM-0210 uses.
4. `split_committed_segment_by_speaker` exists in exactly one place; no copy in `moonshine.rs`.
5. LUM-0074 DER gate does not regress with Moonshine running.
6. `moonshine` appears in the dashboard vendor registry as `benchmark-only` until Phase 0 passes, then is selectable for `stt.live` when `active`; its zero-cost rate card produces a finite, positive margin delta and does not require pricing verification.
7. No `moonshine` session produces a provisioning call, relay connection, or outbound audio request — asserted by test.
8. Every edge case in §10 has a test or a written accepted-risk decision here.
9. Phase 0 numbers are recorded here, including any failed gate and the download-size/RTF penalty of `word_timestamps=true`.
10. `supportsBengali` stays `false`; `languages` is `["en"]` only. Non-English Community models are not claimed or shipped.
11. `word_timestamps` is demonstrably true without `identify_speakers`, and `speaker_spans` is always empty — the local timeline owns attribution.
12. `moonshine_get_stt_dependencies` manifest is the source of truth for file list; no hardcoded model URLs.

---

## 12. Verification plan

Run in this tree; a check passes only if its command ran here and succeeded.

```bash
cargo test --manifest-path apps/desktop/src-tauri/Cargo.toml
pnpm test
pnpm ci:parity
```

Specific suites:

- `transcription::moonshine` unit tests — handle lifecycle, `start_stream` / `accept` / `poll` / `finish` / `reset`, word monotonicity over a synthetic 60-minute stream, and that `identify_speakers` cannot be smuggled in via options.
- `transcription::moonshine::model` tests — manifest fetch, per-file `crc32c` verification, `.part` atomicity, concurrent-lock behaviour.
- `live_common` tests for the moved speaker-split helper, with **existing ElevenLabs cases passing unchanged** — the regression guard for both `local` and `moonshine`.
- `stop_wedge_injector` and `kickoff_latch_tests` extended to cover `moonshine` (E27, E29).
- `contracts.test.ts` for the `moonshine` vendor and `local` auth mode.
- Billing tests for zero-cost `moonshine_rt` card (9.4) — no NaN/Infinity, margin delta positive.
- LUM-0056 bakeoff harness for WER/RTF/timestamp accuracy across Tiny/Small/Medium Streaming; LUM-0074 gate for DER with Moonshine running.
- FFI smoke: `moonshine_get_version` / `moonshine_get_stt_catalog` / `moonshine_get_stt_dependencies("en", word_timestamps=true)` returns the attention-decoder file; handle open/close with `MOONSHINE_HEADER_VERSION=30000`.
- Live desktop verification per `docs/guides/11-LIVE-DESKTOP-TESTING.md` and `.plumbline/project/50-desktop-navigation.md`, read from disk before the first native action — includes the wifi-off path and the mid-session fallback handover (E30).

If hosted CI cannot run at all (billing/quota), follow `.rules/blocked-verification.mdc`.

### Sequencing — read before starting

LUM-0210 and this ticket propose the same files (`transcription/elevenlabs.rs`, `live_transcript_buffer.rs`, `speaker_engine/`, the caption-grouping libs, `vendor-seed.ts`, `vendor-routing.ts`). Two options:

- **If LUM-0210 lands first:** this ticket reuses its `live_common.rs` helper move, its `'local'` auth mode, and its `SUPPORTED_LIVE_BACKENDS` extension; Phase 3 and the FFI wiring wait for that merge.
- **If this ticket lands first:** it owns the `live_common.rs` move and the `'local'` auth mode; LUM-0210 rebases onto it.

Either way, **do not start Phase 3 or the `live_common.rs` refactor in both tickets in parallel.** Exactly one of them does the shared move, behind a single commit that the other's tests prove green. Phases 0, 1, and 2 are independent and can proceed in parallel.

Do not start Phase 3 until LUM-0204–LUM-0209 are merged to `main` — same reason as LUM-0210 §12.

---

## 13. Rollout

1. Ship behind a setting, `benchmark-only`, not routable. Internal use only. No model auto-download on install — on-demand via settings.
2. Phase 0 numbers recorded. If gates pass, flip to `active` and add as **last fallback** on `stt.live` alongside `local`. No user's primary changes. If both locals are active, order is the bakeoff winner last to maximise the fallback value — record the order.
3. Offer as primary to privacy-tier plans via `planSlug` selector (either `local` or `moonshine`; let the plan choose).
4. Never a silent default. On-device is a deliberate user choice with an accuracy trade-off.
5. For air-gapped / managed fleets, document the manual `modelsFrom(path)` override and the per-arch download size so IT can pre-stage the `.ort` files.

No migration. No schema change. Existing transcripts unaffected.

---

## 14. Risks

| Risk | Severity | Mitigation |
|---|---|---|
| English WER well below cloud vendors at the shippable size tier | High | Phase 0 gates; willingness to keep `benchmark-only` |
| Word-timestamp extra download doubles size and adds latency, failing the size or RTF gate | High | Bakeoff measures with/without attention decoder; offer Tiny if Medium fails |
| Non-English Community License blocks commercial multilingual use | High | Scope v1 to `en` only; commercial license is a separate negotiation, not assumed |
| FFI adds C++ toolchain / prebuilt-binary fragility (notarization, rpath, per-arch CI) | Medium | Phase 0 question A; prefer vendored prebuilts with checksum verification; keep `local` (pure `ort`) as the fallback local |
| CPU contention degrades DER | High | §8 budget; LUM-0074 gate is blocking |
| Mutable `speaker_spans` from `identify_speakers` leaks into committed transcript | Medium | Forcibly disable `identify_speakers`; assert `words` is the only per-line variable data |
| libmoonshine header/lib version skew crashes with SIGSEGV (struct size drift) | Medium | Validate `MOONSHINE_HEADER_VERSION` and struct sizes at startup (same checks as Python binding) |
| Punctuation/casing reads badly and hurts recap quality | Medium | Moonshine already punctuates better than a bare transducer; still measure recap quality in bakeoff |
| Model download size deters users | Low | State size before download; offer Tiny; manual path for managed fleets |

---

## 15. Capabilities selected (2026-08-08)

Per `.rules/PROCESS.md` §4, recorded at ticket creation:

- **`writing-for-humans`** — owner-facing prose; this ticket is read by the owner, not only by agents.
- **`ecc:architecture-decision-records`** — §2 is a real decision with rejected alternatives (Moonshine vs zipformer vs whisper-rs vs RealtimeSTT carry), kept auditable.
- **`ecc:rust-patterns`** — FFI boundary, handle RAII, `thiserror`, no-`unwrap()` on the audio path, `Send`-not-`Sync`, bounded channel/backpressure, exhaustive model-state enum.
- **`brand`** — vendor naming ("On-device — Moonshine") and the distinction from "On-device (Lumen Local)" must be consistent in `VendorIndicator`, settings, and dashboard copy.

Deliberately not loaded: subagents (single authored artifact, smallest sufficient tier per `.plumbline/core/30-orchestration.md`); workflow fan-out (no parallel implementation yet).

**Not yet created:** a Plumbline run. Implementation has not been authorized and LUM-0210's run is not yet open. Create at Phase 0 kickoff for the chosen engine:

```bash
plumb run new moonshine-vendor --goal "Lumen transcribes on-device via Moonshine with no vendor and no network, speaker labels intact" --ticket LUM-0211
```

If LUM-0210's `local-stt-vendor` run is already active, coordinate sequencing per §12 rather than opening a second concurrent run on the same files.

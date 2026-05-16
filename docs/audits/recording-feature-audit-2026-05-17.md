# Audit: recording feature + pipeline (full feature pass)

**Date:** 2026-05-17
**Base:** `main` @ `705aedadb5078df45a8c47821a55e84837738e8b`
**Scope:** End-to-end recording surface on `main` (not a single-PR diff)
**Auditor:** Automated pass against `docs/guides/06-FEATURE_AUDIT.md`, 5 parallel sub-audits

---

## Audit scope & intent

This audit covers the **end-to-end recording feature** — from device-level audio capture through encryption and playback. In-scope layers:

- **Audio capture & mix** (`audio/{buffer,loopback,mic,mixer,mod,system}.rs`, `pipeline/mod.rs`) — cross-platform mic + system-audio capture, resampling, AGC, WAV writing.
- **STT & persistence** (`transcription/{mod,speechmatics}.rs`, `live_transcript_buffer.rs`, `batch_transcript_persist.rs`, `speechmatics_batch.rs`, `meeting_abort.rs`, `recording_cleanup.rs`, `playback_http.rs`) — live + batch Speechmatics, live RAM buffer, post-stop finalize, encrypted playback HTTP server.
- **IPC boundary** (`ipc/{recording,pipeline,transcription}.rs` ~1,900 LOC) — every Tauri command that starts/stops/queries a recording.
- **Frontend** (`RecordingInputControls.tsx`, `LiveTranscript.tsx`, `TranscriptOverlay.tsx`, `useRecording.ts`, `useTranscript.ts`, `useSpeakers.ts`, `useHtmlMediaClock.ts`, `Home.tsx`, recording-relevant portions of `SessionDetail.tsx`).
- **Sidecar Python** (`apps/sidecar/lumen_ai/api/{transcribe,diarize}.py`, `main.py`, providers/prompts) — pyannote diarization + (currently unmounted) faster-whisper transcribe.

Briefs read for intent: 0002 (recording engine), 0003 (live transcription), 0005 (system audio), 0007 (whisper-rs-live), 0008 (voxtral), 0010 (speaker identification), 0011 (long-session responsiveness), 0012 (windows live recording responsiveness), 0013 (summary timestamp citations).

---

## Verdict

**Ship-blocking issues present.** 4 Critical and 30 High findings span (a) two cross-platform soundness/race bugs in audio capture that can corrupt the recorded WAV or invoke UB on Linux, (b) an IPC security gap (`prepare_playback`) that lets the renderer ask the backend to decrypt arbitrary local paths, (c) a Speechmatics live stream with no reconnect that silently kills captions for the rest of any session that hits a network blip, (d) a multi-second freeze re-introduced into Audio Playback (`wav_duration_ms` synchronous decode on the IPC thread — undoes brief 0011), and (e) several finalize / state-machine bugs that leave the DB half-finalised or the UI mis-bound after rapid stop/start. The frontend has solid bones (the `useRecording` singleton, transcript virtualization, two-phase stop) but accumulates a leaked event listener and runs 10 Hz heartbeat-driven re-renders down into `LiveTranscript`.

---

## Counts

| Severity | Count |
|----------|-------|
| Critical | 4 |
| High | 30 |
| Medium | 47 |
| Low | 18 |
| Nit | 2 |
| **Total** | **101** |

By section: A (Audio) 18 · B (STT/persist) 25 · C (IPC) 21 · D (Frontend) 23 · E (Sidecar) 14.

Note on volume: the guide cautions that >40 findings usually means over-reporting. This audit covers ~11K LOC across five layers and 9 briefs, so the count reflects scope, not nitpicking. Trivial findings are aggregated (A18, B25, C21, D23) rather than expanded individually.

---

## Suggested fix order

Roughly: data-loss & UB first → security → ship-perf regressions → long-tail.

1. **A1, A2** — audio writer-finalize race + unsound `unsafe impl Send` on Linux. Cross-platform soundness; everything else is downstream.
2. **B1, C2** — `prepare_playback` arbitrary-path decrypt (same bug from two angles). Either delete the command or gate by `meeting_id`.
3. **B2** — `wav_duration_ms` synchronous full-WAV walk on the IPC thread. One-line fix (header-only), undoes brief 0011 regression.
4. **B4, C1, C9** — finalize-path partial-DB-write cluster: orphan rows on `AlreadyRecording`, half-finalised meetings on per-step failure, unencrypted WAV if spawn fails. Treat the three `finish_*` calls as a single transactional unit.
5. **B3, B11** — Speechmatics live: no reconnect/backoff and no handshake timeout. The biggest user-visible STT reliability gap.
6. **B5** — `stop_recording` 8-s join leaks ASR worker threads and emits stale events. Combine with C3.
7. **C3, D4, D5** — `recording-stopped` event ordering + stale event listener + duplicate stop-timer race. Cluster of state-machine bugs on rapid stop/start.
8. **D1** — leaked `transcript-documents-updated` listener (one-line cleanup; high impact on long sessions).
9. **D7, D16, B6** — long-session perf cluster: 10 Hz prop drilling down to `LiveTranscript`, unstable `getRowHeight` ref, unbounded live-buffer snapshot clone. Tied together by brief 0011.
10. **B8** — batch enhance regresses `voice_profile_id` linkage (data quality, brief 0010).
11. **A3, A4, A5** — audio failure modes that look like success: WASAPI worker silent exit, mic init returns Ok on failure, no hot-unplug recovery.
12. **A6** — WASAPI `bytemuck_cast` alignment/format UB on Windows-on-ARM and non-float-shared formats.
13. **A8, A9** — mixer halts when one source stalls + wall-clock drift; together they explain "WAV shorter than reported duration" symptoms.
14. **A11, A12** — resampler aliasing + drop-newest cap (audio quality regressions).
15. **B10, B19, C4** — playback HTTP: full byte-range buffering, leaked media tokens, JSON `number[]` IPC fallback.
16. **E2, E4** — sidecar diarize: unlocked cache + no input validation.
17. **D13, D21** — accessibility: no `aria-live` on live transcript and overlay; overlay `select-none` blocks copy.
18. Remaining Medium findings can ship as a batch follow-up. Low/Nit clusters (A18, B25, C21, D23, E13/E14) batched.

---

## Cross-cutting themes

These show up across multiple sections — addressing them once removes a class of findings.

- **`eprintln!` vs `log::*`.** Recording/finalize/Speechmatics paths still print to stderr (`recording.rs:220-294`, `speechmatics.rs:117/532`, sidecar warnings). On Windows there is no terminal. Add a project-wide lint or sweep to use `log::error!`/`warn!` with a meeting-id correlation field. (A18, B14, B20, C14, E7)
- **PII in logs.** Transcript text, emails, and (in some auth failure modes) API keys flow into formatted error strings. Establish a `redact_pii()` helper and use at every log site that interpolates a free-form error. (B20, C14, F17-style)
- **`unwrap()` on `std::sync::Mutex`.** Audio + IPC layers panic on poisoned locks; a single audio-thread panic can cascade into every subsequent IPC command. Use `parking_lot` or `.unwrap_or_else(|p| p.into_inner())`. (A18, C15)
- **`meeting_id` / IDs not validated at IPC entry.** Every command accepts arbitrary strings; some land in URL builders without percent-encoding. Add `validate_meeting_id(&str)` (UUID shape) at every command entry and use `urlencoding::encode` where strings enter URLs. (C7, C10)
- **Idempotency + correlation IDs.** Stop/start, summary, and finalize commands lack idempotency markers and per-invocation correlation IDs. Hard to triage interleaved-IPC bug reports. (C5, C11, C16)
- **No reconnect / no backoff in network calls.** Speechmatics live stream, Speechmatics batch polling, sidecar diarize all have either fixed-interval polling or no reconnect. Standardise on bounded exponential backoff + jitter + Retry-After. (B3, B11, B13, B18)
- **Per-frame allocations on real-time / hot paths.** Mixer Vec growth, i16→f32 reallocations, `StreamResampler::push_and_resample` per-call `Vec`, full-snapshot clones on every poll. Adopt a "no malloc in audio callback / no per-poll deep clone" convention. (A7, A14, B6, B21)
- **Event ordering: emit-before-durable.** `recording-stopped` fires before ASR worker quiesces (C3); `settings-changed` fires before queue enqueue (F48-style); heartbeat events fire after stop (C11). Audit every `app.emit(...)` site for ordering vs. state writes.

---

## Findings

Numbered A1…A18, B1…B25, C1…C21, D1…D23, E1…E14. Within each section, sorted Critical → Nit.

### Section A — Audio capture + mixer

#### A1 [Critical] System audio loopback writer-finalize race on stop
- **Category:** Concurrency
- **Location:** `apps/desktop/src-tauri/src/audio/mod.rs:257-276`, `audio/system.rs:212-216` (macOS Drop), `audio/system.rs:441-513` (Linux Drop is implicit on `_stream`)
- **Problem:** `stop_capture` does `drop(active.system_audio)` then immediately joins mic threads + calls `active.mixer.stop()`. On macOS, `SCStream::stop_capture()` is fire-and-forget — the SCK delivery thread may still be inside `did_output_sample_buffer` calling `self.mixer.push_system(...)` after Drop returns. On Linux, `cpal::Stream` Drop similarly returns before all in-flight callback invocations finish on some backends. `Mixer::stop()` sets `stop_flag` but the worker thread can still be executing `drain_one_chunk` → `state.writer.lock().unwrap().as_mut()` after the orchestrator calls `writer.finalize()` on line 276. The `Option`-take pattern prevents double-finalize, but the brief window between `mixer.stop()` returning and `writer.take()` is racy. The historical `[lumen] audio device... writer Arc still held` panic comment at `audio/mod.rs:140` shows this class has bitten before.
- **Impact:** Intermittent corrupt WAV trailers / dropped final samples on long sessions, especially on Windows where WASAPI bursts can stack.
- **Recommendation:** Move `writer.take()` + `finalize()` into the mixer's `stop()` path so the worker is provably done with the writer before any external code touches it; or insert an explicit barrier (mixer joins → take writer → finalize) that doesn't share the writer's `Arc<Mutex<Option<…>>>` with any thread that could still push.
- **Effort:** M

#### A2 [Critical] Unsound `unsafe impl Send` on Linux `SystemAudioHandle`
- **Category:** Concurrency / Safety
- **Location:** `apps/desktop/src-tauri/src/audio/system.rs:428-435`
- **Problem:** `cpal::Stream` is intentionally `!Send` on ALSA because the ALSA PCM handle has thread affinity. The code unconditionally `unsafe impl Send for Handle {}` justifying that the handle "is only ever stored inside the recording mutex and dropped on the same flow that created it." That is *not* enforced by the type system: `Mutex<Option<ActiveRecording>>` lets another worker thread acquire the guard and run Drop on the inner `Handle` from a foreign thread, calling into ALSA. `SystemAudioHandle(Box<dyn StopImpl + Send>)` is held in `ActiveRecording` (`audio/mod.rs:56`) — Tauri's state machinery routinely moves it across threads.
- **Impact:** UB on Linux: ALSA snd_pcm_t is not safe to drop from a foreign thread. Manifests as crashes, hangs, or audio subsystem lock-up on PulseAudio/PipeWire when stop is invoked from a different IPC worker than the one that started capture.
- **Recommendation:** Don't `unsafe impl Send` on the raw `cpal::Stream`. Use the same `mpsc + JoinHandle` thread-owner pattern that the Windows backend already uses (`audio/system.rs:288-302`): the stream lives entirely on its spawn thread; Drop sends a stop signal and joins.
- **Effort:** M

#### A3 [High] Windows WASAPI worker swallows fatal errors silently
- **Category:** Errors / Observability
- **Location:** `apps/desktop/src-tauri/src/audio/system.rs:311-321, 408-410`
- **Problem:** `wasapi_loop` returns `Result<(), Box<dyn Error>>` but the thread's only error sink is `eprintln!`. If `initialize_mta`, `get_default_device`, or `initialize_client` fails (e.g. user changes default render device, BT speaker disconnects), `try_start` has already returned `Ok(handle)` and `system_audio_warning` is `None` — UI shows "system audio active" but the loopback thread silently exited. No probe back to the mixer (`has_system` stays true; mixer keeps gating ticks waiting for system samples that will never arrive — see A8).
- **Impact:** Silent partial recordings on Windows: user sees indicator, but only mic was captured.
- **Recommendation:** Signal failure back via a `oneshot` / `set_has_system(false)` + `system_audio_warning` mutator on `RecordingHandle`, then emit `system-audio-live-changed`. Minimum: do device acquisition synchronously on the IPC thread before spawning the worker so init errors surface as `try_start` failure.
- **Effort:** M

#### A4 [High] Mic stream init failures are invisible to the caller
- **Category:** Errors / UX
- **Location:** `apps/desktop/src-tauri/src/audio/mic.rs:86-162`
- **Problem:** `start_stream` always returns a `StreamHandle` even when `default_input_device()` returns `None`, `default_input_config` errors, or `build_stream_*` fails. Thread `return`s after `eprintln!`. The `stop_tx` channel is wired but never receives anything from a non-functional stream, so the join silently completes; `RecordingHandle::start` thinks the mic is recording when it isn't.
- **Impact:** User clicks record on a machine with a borked input device → 60-min session → empty WAV → no transcript → no error.
- **Recommendation:** Make `start_stream` return `Result<StreamHandle, AudioError>`; bubble up `device == None`, `default_input_config` errors, and `build_input_stream` errors. `RecordingHandle::start` should refuse to start when both mic and system are non-functional.
- **Effort:** S

#### A5 [High] No recovery from mic device hot-unplug mid-session
- **Category:** Errors / Correctness
- **Location:** `apps/desktop/src-tauri/src/audio/mic.rs:180, 200` (error callbacks), `audio/mod.rs:51-65`
- **Problem:** cpal error callback is `|e| eprintln!("[lumen] mic stream error: {e}")`. On macOS/Windows, unplugging the active mic emits a stream error and cpal stops delivering samples without dropping the stream. There is no reaction: the spawn thread blocks on `stop_rx.recv()` indefinitely, the mixer spins with `mic_chunk.is_empty()`, and the user sees a flat-line level meter with no warning. macOS default-input change does not auto-route to the new device.
- **Impact:** Long sessions silently die when a USB headset is bumped or a BT mic disconnects. Session keeps "recording" but captures only system-audio side (or nothing).
- **Recommendation:** Forward stream errors through a channel; flag the recording as degraded and either (a) attempt reopen on the new default or (b) surface a warning via heartbeat so UI can show "Microphone disconnected".
- **Effort:** M

#### A6 [High] WASAPI loopback `bytemuck_cast` unsound under alignment / partial reads / non-float subformat
- **Category:** Security / Correctness
- **Location:** `apps/desktop/src-tauri/src/audio/system.rs:391, 412-416`
- **Problem:** `bytemuck_cast` does `unsafe { from_raw_parts(data.as_ptr() as *const f32, len) }` on a `Vec<u8>`. `Vec<u8>` from `vec![0u8; nbytes]` is only 1-byte-aligned; on x86_64 misaligned f32 loads happen to work but are UB by Rust rules (and ARM64 will fault). Also assumes `data.len() % 4 == 0`; partial buffers (device format change to non-f32) truncate. No assertion that `mix_format.get_subformat()` is float32 — WASAPI can negotiate `KSDATAFORMAT_SUBTYPE_PCM` (i16/i24) when shared-mode autoconvert interacts with default endpoints.
- **Impact:** Garbage system audio (interpreting i16 as f32) on users whose default render endpoint negotiates non-float shared format. Possible UB on Windows-on-ARM.
- **Recommendation:** Use `bytemuck::cast_slice` with a properly-aligned buffer (`vec![0.0f32; nbytes / 4]` cast to `&mut [u8]` for the read), and assert/handle `mix_format.get_subformat()` explicitly.
- **Effort:** S

#### A7 [High] Mixer `Vec<f32>` queues mutate-extend under a `Mutex` from the real-time callback
- **Category:** Performance / Concurrency
- **Location:** `apps/desktop/src-tauri/src/audio/mixer.rs:54-72, 109-123, 140-150`
- **Problem:** Mic / system / SCK callbacks run on RT-priority threads. They allocate (`extend` may reallocate when `VecDeque` capacity grows), take a `std::sync::Mutex`, and may contend with the mixer worker (which itself locks at line 357). Real-time audio best practice forbids blocking syscalls / mutex acquisition in the audio callback. The "no malloc in the real-time path" requirement is violated by VecDeque growth and the i16-from-f32 conversion in `mic.rs:195` building a fresh `Vec<f32>` per callback.
- **Impact:** Top candidate for brief 0012 (Windows long-session responsiveness) symptoms — audio dropouts under load, mutex contention with the 20 ms mixer tick. Capacity is preallocated but the per-callback allocations on mic.rs:195, system.rs:152-169 (macOS SCK), and system.rs:392-402 (WASAPI mono mix) all alloc per callback.
- **Recommendation:** Replace per-source `Mutex<VecDeque>` with `rtrb`/`ringbuf` (lock-free SPSC ring buffer) preallocated to `MAX_BUFFER_SAMPLES`. Move i16→f32 and stereo→mono into reusable thread-local scratch buffers (mic path already does for the resampler — extend the pattern).
- **Effort:** L

#### A8 [High] Mixer halts when `has_system=true` and system source never delivers
- **Category:** Correctness
- **Location:** `apps/desktop/src-tauri/src/audio/mixer.rs:235-242, 199-209`
- **Problem:** `drain_one_chunk` early-returns `false` when **both** chunks are empty. If SCK/WASAPI failed silently (A3) and `has_system` is still true, `sys_chunk` is always empty. The check `mic_chunk.is_empty() && sys_chunk.is_empty()` returns false correctly only if mic is producing; if mic also stalls for a tick, the mixer skips writing a 20 ms frame even though it should emit silence to maintain WAV timestamp continuity. Brief 0005 explicitly contracted "if one side stalls, mixer substitutes silence rather than blocking" — that contract is not honoured: the tick is skipped entirely, so cumulative WAV duration drifts behind wall-clock.
- **Impact:** WAV file shorter than `duration_ms` reported by `RecordingHandle`; live transcript timestamps drift relative to recorded audio. Compounds over long sessions, breaks `seekToWord` accuracy in Echo.
- **Recommendation:** Always emit `TICK_SAMPLES` of audio per tick (zero-padded for absent sources) once at least one source has ever delivered. Track elapsed wall time vs. samples emitted; emit catch-up silence on missed ticks.
- **Effort:** M

#### A9 [Medium] Mixer tick wall-clock driven, drifts on suspend / GC stalls
- **Category:** Correctness / Concurrency
- **Location:** `apps/desktop/src-tauri/src/audio/mixer.rs:176-220`
- **Problem:** `next += tick` keeps ticking even when OS suspends the thread. After 30-s hibernation the worker wakes and tries to catch up by running ~1500 immediate iterations, each draining at most 320 samples — but source queues are capped at 4 s (`MAX_BUFFER_SAMPLES`), so catch-up only writes 4 s of audio for what should have been 30 s of silence/data. Combined with A8, WAV is short by ~26 s with no markers.
- **Impact:** Recordings spanning sleep / long GC pauses end up with silently dropped seconds.
- **Recommendation:** Use a monotonic sample-count clock. On catch-up, cap at ~5 ticks then re-anchor `next = Instant::now() + tick`.
- **Effort:** S

#### A10 [Medium] AGC and de-echo carry thread-local state across recordings (fragile)
- **Category:** Correctness
- **Location:** `apps/desktop/src-tauri/src/audio/mixer.rs:91-94`, `audio/mic.rs:15-17`
- **Problem:** `MIC_RESAMPLER` is `thread_local`; safe today because the mic thread is spawned fresh per `start_stream`, but the name `lumen-mic` is reused — if cpal/tokio ever pools mic threads, residual `pending` samples from a prior recording would prepend to the next. Fragile coupling.
- **Impact:** Today: none. With small refactor that pools threads: leaked samples across recordings.
- **Recommendation:** Reset `MIC_RESAMPLER` slot on `start_stream` entry or move it from `thread_local` to a `Mixer`-owned state.
- **Effort:** S

#### A11 [Medium] Linear-interpolation resampler aliases above 8 kHz
- **Category:** Correctness (audio quality)
- **Location:** `apps/desktop/src-tauri/src/audio/mixer.rs:432-463`, `audio/mod.rs:429-451`
- **Problem:** Both `StreamResampler` and standalone `resample_to_16k` do unfiltered linear interpolation 48 kHz → 16 kHz. Without anti-alias low-pass, content above 8 kHz folds into the audible band — audible as "tinny" sibilants in transcribed audio and reduced ASR accuracy on consonants.
- **Impact:** Audible aliasing in recorded WAV playback; minor ASR accuracy hit on high-pitched voices.
- **Recommendation:** Pre-filter with a biquad low-pass at ~7.5 kHz before downsampling, or adopt `rubato`. Minimum: document the trade-off.
- **Effort:** M

#### A12 [Medium] `enforce_queue_cap` drops newest samples — corrupting recent audio
- **Category:** Correctness
- **Location:** `apps/desktop/src-tauri/src/audio/mixer.rs:41-45, 478-485`
- **Problem:** Comment claims "Drop newest excess samples … keeps drain front continuous." Trade-off is backwards: when the mixer falls behind (heavy DB write), the producer keeps pushing fresh samples; capping by newest throws away the user's *most recent* speech while the mixer processes 4-s-old audio. Symptom is "delayed transcript that lags real-time then jumps," not a click.
- **Impact:** Under pressure, live transcript falls behind real conversation; recent words silently truncated rather than oldest backlog.
- **Recommendation:** Drop from the front (`pop_front`) when over cap, emit a `samples_dropped` observable counter for alarming.
- **Effort:** S

#### A13 [Medium] Writer mutex held while iterating per-sample writes; disk-full swallowed silently
- **Category:** Performance / Concurrency
- **Location:** `apps/desktop/src-tauri/src/audio/mixer.rs:288-292`
- **Problem:** `state.writer.lock().unwrap().as_mut()` held across `for &s in i16_mixed.iter() { let _ = w.write_sample(s); }` — 320 calls per tick, each touching BufWriter state. Same mutex contends with `stop_capture` at `audio/mod.rs:271`. Write errors are `let _ =`'d, hiding disk-full.
- **Impact:** Disk-full or remount during recording produces zero observable error; WAV silently truncated.
- **Recommendation:** Capture first write error per tick, surface via heartbeat (`recording-degraded` event). Consider `write_all_samples` batching if hound exposes it.
- **Effort:** S

#### A14 [Medium] `StreamResampler::push_and_resample` allocates fresh `Vec` every callback
- **Category:** Performance
- **Location:** `apps/desktop/src-tauri/src/audio/mixer.rs:432-463`
- **Problem:** Returns `Vec<f32>` by value with no `with_capacity`. At 48 kHz → 16 kHz with 480-sample callbacks, allocates ~160-element Vecs at the callback rate (~100 Hz). On the *callback thread*, contributing to A7.
- **Impact:** Allocator pressure on Windows audio callbacks where brief 0012 already calls out responsiveness issues.
- **Recommendation:** Take `&mut Vec<f32>` for output; or pre-size with `Vec::with_capacity((chunk.len() * 16_000) / native_rate + 1)`.
- **Effort:** S

#### A15 [Medium] `audio_level` mixer-RMS confuses mute UX
- **Category:** UX / Correctness
- **Location:** `apps/desktop/src-tauri/src/audio/mod.rs:338-346`, `audio/mixer.rs:276-279`
- **Problem:** Level meter reads mixed RMS, including system audio. When mic is muted, mic samples are zero-padded, but system audio keeps producing — meter shows activity when user thinks they're muted. Doc-comment acknowledges this but UX is bad: a user toggling mute to verify silence sees non-zero level and panics.
- **Impact:** Confusing mute UX; users believe mute isn't working.
- **Recommendation:** Expose separate `mic_rms` and `system_rms`; render mic meter as primary, with secondary "system audio active" indicator.
- **Effort:** S

#### A16 [Medium] `loopback.rs` is a misleading dead stub
- **Category:** Architecture / Docs
- **Location:** `apps/desktop/src-tauri/src/audio/loopback.rs` (entire file)
- **Problem:** `audio::loopback::system_audio_rms()` is a `#[allow(dead_code)]` stub returning `0.0`, never called anywhere (zero callers outside the file). Brief 0005 task #3 said to *replace* it with the real impl — instead, the real impl went into `audio/system.rs` and `loopback.rs` was left orphaned with its Phase-1b stub comment.
- **Impact:** New contributors look for the impl in `loopback.rs`, find a stub, get confused. Module surface includes a non-functional `pub` item.
- **Recommendation:** Delete `audio/loopback.rs` and the `pub mod loopback;` declaration in `audio/mod.rs:2`.
- **Effort:** S

#### A17 [Medium] Test coverage gaps on critical paths
- **Category:** Testing
- **Location:** `apps/desktop/src-tauri/src/audio/mixer.rs:475-530` (existing tests), entire `system.rs` / `mic.rs` (no tests)
- **Problem:** Mixer has 2 tests, resampler 1. Zero coverage: `mix_to_mono_f32`, AGC silence-drift, `duplicate_mic_suppression`, `soft_clip`, two-source mix with one source stalled, `Mixer::stop` draining, macOS SCK channel-layout branches (planar/interleaved/mono — particularly subtle).
- **Impact:** Refactoring the mixer is high-risk; regressions caught only by manual smoke recording.
- **Recommendation:** Table-driven tests for SCK channel layouts (synthetic f32 slices), AGC silence-drift, mix-to-mono averaging, start→push→stop happy path against a `SharedWriter` backed by `Cursor`.
- **Effort:** M

#### A18 [Low] Aggregated nits
- **Category:** Standards
- **Items:**
  - `audio/buffer.rs:17,22,32,36,40` — five `.unwrap()` on `Mutex` lock. Poisoned mic-buffer mutex panics the recording thread.
  - `audio/mic.rs:30` — `.expect("resampler slot")` on a slot we *just* initialized — unreachable but noisy.
  - `audio/mic.rs:195` — i16→f32 uses `i16::MAX as f32` (32767), but `audio/mod.rs:431` correctly uses `32_768.0`. DC bias / asymmetry; align both sites.
  - `audio/mod.rs:91-93` — `sample_rate()` always returns `MIXED_RATE` (16k); name suggests "native device sample rate." Rename to `output_sample_rate()`.
  - `audio/mod.rs:67-73` — `RecordingHandle::muted: AtomicBool` duplicates `mic_muted` inside `MixerState`; one source of truth.
  - `audio/system.rs:144-150` — `total_channels = total_buffers` for planar assumes one channel per buffer; verify `b.number_channels == 1`.
  - `audio/mod.rs:34-37` — `#[error("io error: {0}")] Io(#[from] std::io::Error)` loses path context at `mod.rs:121`.
  - `pipeline/mod.rs` content is a summary notification helper, not an audio pipeline — misleading module name; consider renaming to `notifications`.
- **Effort:** S (each)

### Section B — STT + buffers + persistence + cleanup + playback

#### B1 [Critical] `prepare_playback` decrypts any caller-supplied path with no validation
- **Category:** Security
- **Location:** `apps/desktop/src-tauri/src/ipc/pipeline.rs:844-852`
- **Problem:** `prepare_playback` accepts arbitrary `encrypted_path: String` from the renderer and passes it straight to `crypto::decrypt_to_temp` (which `fs::metadata` + `fs::read` + AES-GCM-decrypt). No check that the path belongs to a known meeting, lives under `~/.lumen/recordings`, or that the caller owns the meeting. `get_meeting_playback_path` resolves correctly via DB lookup (`pipeline.rs:855-944`); the playback HTTP server guards reads via `validated_playback_plaintext_path` (`pipeline.rs:83-104`). `prepare_playback` bypasses both.
- **Impact:** Compromised renderer (XSS in TipTap recap, malicious plugin) can ask backend to read arbitrary files. Decryption will fail for non-Lumen files, but the leak vector (which paths exist, sizes, error text) and unconditional `fs::read` (entire file into memory) are real footguns. Defeats careful cross-device gating.
- **Recommendation:** Resolve the encrypted path from `meeting_id` via `db.get_meeting_recording_playback_info()` instead of trusting the caller. If the second arg must stay, canonicalise and require it to start with `resolved_recordings_directory()`. Consider deleting outright — `get_meeting_playback_path` already serves the need (and `grep` shows no frontend caller for `prepare_playback`).
- **Effort:** S

#### B2 [Critical] `wav_duration_ms` decodes whole WAV synchronously on the IPC pool — re-introduces brief 0011's freeze
- **Category:** Perf / Concurrency
- **Location:** `apps/desktop/src-tauri/src/playback_http.rs:71-91`
- **Problem:** `register_media` calls `wav_duration_ms`, which `hound::WavReader::open(...)` and uses `reader.len()` — hound walks WAV chunks, decoding headers and (for `len()`) sample-counting through every data chunk. For a 60-min stereo 48 kHz session this is significant I/O. `register_media` is exposed as `register_playback_media_url` (`playback_http.rs:211-214`) on the sync IPC pool — exactly the freeze pattern brief 0011 was created to eliminate.
- **Impact:** Opening Audio Playback on a long session re-introduces multi-second UI freeze right after brief 0011's fix. On Windows WebView2, this is the "Preparing audio…" hang users perceive.
- **Recommendation:** Compute duration from the WAV header only — first 44 bytes, parse `fmt`/`data` chunk size, divide. Or cache duration on first `GET /playback/{token}` instead of registration. Or move to an async command running the probe on a thread.
- **Effort:** S

#### B3 [High] Speechmatics live stream has no WebSocket reconnect or backoff
- **Category:** Errors / Cross-layer
- **Location:** `apps/desktop/src-tauri/src/transcription/speechmatics.rs:169-340`
- **Problem:** Single `connect_async` at start. Any transient failure (`Some(Err(_))` on the WS, `None` on the rx, send error) breaks out of `stream_loop` and returns to `SpeechmaticsStreamer::run`, which logs `[lumen] Speechmatics: …` and emits a one-shot `transcription-error` event. No retry, no backoff, no buffer of unsent audio.
- **Impact:** 60-min meeting that hits a 1-s Wi-Fi blip produces zero live captions for the rest of the session, silently. Audio is still captured (batch ASR recovers later), but the user thinks live transcription is broken. Blast radius: the entire live experience for the rest of that meeting.
- **Recommendation:** Wrap the audio-pump + `ws_rx.next()` loop in an inner reconnect helper. On drop while `!stopping`, sleep with capped exponential backoff (500ms → 8s), redial with fresh handshake, resume from ring buffer. Emit `transcription-reconnecting`/`transcription-reconnected` so the overlay can show degraded state. Cap total reconnect window to ~5 min.
- **Effort:** M

#### B4 [High] Stop-finalize swallows DB errors after partial flush, leaving inconsistent meeting state
- **Category:** Errors / DB
- **Location:** `apps/desktop/src-tauri/src/ipc/recording.rs:243-300`
- **Problem:** Inside `lumen-stop-finalize`, every fallible call uses `if let Err(e) = … { eprintln!(...) }` and presses on:
  - `flush_live_transcript_buffer` failure → continues into `replay_pending_speaker_results` (writes into a transcript table that was *not* persisted);
  - `sync_transcript_document_snapshot` failure → continues into encryption + `finish_recording` + `finish_meeting` so meeting is marked complete with no transcript document;
  - `finish_recording` failure → still calls `finish_meeting` and `auto_title_meeting`, producing a meeting marked completed with no recording row.
- **Impact:** Users see "Stopped" but DB ends half-finalised; cloud push fires for inconsistent rows; recording can be unreplayable. Errors go to stderr only — `RecordingFinalizeFailedEvent` only emitted on encrypt failure.
- **Recommendation:** Bail out (and emit `recording-finalize-failed`) as soon as any pre-encrypt DB write fails. Treat the three `finish_*` writes as a single transactional unit (`finalize_meeting_after_recording` helper that wraps them in one `transaction()`); surface error to UI even if user already left the Pulse window.
- **Effort:** M

#### B5 [High] `stop_recording` 8-second join timeout leaks Speechmatics worker thread
- **Category:** Concurrency / Errors
- **Location:** `apps/desktop/src-tauri/src/ipc/recording.rs:209-227`, `transcription/mod.rs:104-115`
- **Problem:** Phase 1 spawns `lumen-asr-stop-join` to call `TranscriptionHandle::stop_and_join`, waits up to 8 s on a `mpsc::Receiver`. On timeout IPC returns and UI flips, but the spawned join thread is still blocked on `JoinHandle::join()`, and the Speechmatics thread is still inside `rt.block_on(stream_loop(...))`. Next `start_recording` allocates a new `TranscriptionHandle::stop_tx`; the old worker keeps its `stop_rx`. Phase 2 starts using the live-buffer concurrently with the stale worker that's still flushing AddTranscript payloads into it.
- **Impact:** Threads + WebSocket connections + tokio runtimes leak on any Speechmatics teardown >8 s (large `EndOfStream` flushes on slow networks). Subsequent meetings receive stray `transcript-segment` events for the previous meeting. Compounds over long sessions.
- **Recommendation:** Make `stop_and_join` itself cancel-after-N-seconds via shared `AtomicBool`/`Notify` that aborts the WS loop. Drop stale join handles in a registry the next `start_speechmatics` can sweep. Add `app.emit("transcription-error", "stop-join-timeout")` on the timeout branch.
- **Effort:** M

#### B6 [High] `LiveTranscriptBuffer.segments` grows unbounded per recording with no back-pressure
- **Category:** Perf (brief 0011)
- **Location:** `apps/desktop/src-tauri/src/live_transcript_buffer.rs:15-101`, `ipc/transcription.rs:79-84`
- **Problem:** Every final Speechmatics segment is `push`ed into `RwLock<Vec<TranscriptSegmentRow>>`. IPC `get_transcript_segments` (used by the Transcript tab) returns `buf.snapshot_segments()` which `clone`s the entire `Vec` every poll (`useTranscript` adaptive poll = 500 ms while recording, brief 0011). For a 2-hour, 2000-sentence session: full transcript copy twice/sec — every `text: String` cloned — inside an `RwLock` read guard that conflicts with each new `push_final_segment` write.
- **Impact:** RAM grows linearly (~80 MB+ for very long sessions); transcript-tab open path remains O(N) per poll despite brief 0011's `get_transcript_segments_since`. Long sessions can re-introduce the freeze the brief tried to eliminate.
- **Recommendation:** Make `snapshot_segments_since(cursor_ms)` the only path the IPC uses while recording (delta variant exists at `ipc/transcription.rs:96-107`). For initial paint, paginate or send compressed delta. Track text via `Arc<str>` to avoid per-poll deep-clone. Consider ring buffer spilling to temp file beyond N MB.
- **Effort:** M

#### B7 [High] `apply_speaker_name_if_in_buffer` writes nothing to DB and reports success
- **Category:** Correctness / Cross-layer
- **Location:** `apps/desktop/src-tauri/src/live_transcript_buffer.rs:151-169`, `ipc/pipeline.rs:336-400`
- **Problem:** `assign_speaker_name` calls `db.update_speaker_name`; if speaker is not yet in DB it returns `Ok(0 rows updated)` (rusqlite doesn't error on zero rows), then falls through to `live_buffer_containing_speaker` and applies the name in RAM only. If buffer is later flushed via `flush_live_transcript_buffer`, the speaker rebuild includes the in-buffer name. But the *intermediate* path between this IPC and finalize emits `speaker-updated` with a name that exists only in RAM. App crash or meeting trashed before finalize → name silently lost.
- **Impact:** User renames a speaker mid-recording, sees it appear, app crashes — rename gone with no warning.
- **Recommendation:** Either persist a pending-rename queue replayed at finalize alongside `replay_pending_speaker_results`, or eagerly persist the speaker row + name into SQLite (early upsert). Have `db.update_speaker_name` return whether a row was affected.
- **Effort:** M

#### B8 [High] `clear_and_apply_transcript_document_with_rebuild` clears speakers that batch re-uses by id
- **Category:** Correctness / DB
- **Location:** `apps/desktop/src-tauri/src/db/mod.rs:4315-4347`, `db/materialised_view.rs:42-90`, `batch_transcript_persist.rs:80-216`
- **Problem:** `apply_transcript_document_in_transaction` issues `DELETE FROM speaker_embedding WHERE speaker_id IN (SELECT id FROM speaker WHERE meeting_id = ?1)` and `DELETE FROM speaker WHERE meeting_id = ?1` before re-inserting. The batch path pre-reads `db.get_speakers(meeting_id)` and reuses `id`s. The delete is unconditional, so FK-referencing rows in `voice_embedding` / `voice_profile_speaker` are wiped. Re-INSERT recreates the same `id` but only rows the materialised-view rebuilder writes (speaker, embedding) come back; `voice_embedding` linkage falls through `upsert_latest_voice_embedding_tx` only when the doc has `embedding_b64`, which batch persist sets to `None`.
- **Impact:** Running batch enhance on a meeting with manually-confirmed voice-profile match drops the voice-profile linkage row (regresses `match_source` from `manual` to `speechmatics_batch`). User sees carefully-named speakers regress after "Enhance transcript". Observable today.
- **Recommendation:** Preserve `voice_profile_id` and `match_source` from pre-clear snapshot when source_tag would override them; in materialised-view path, only DELETE columns being replaced (consider `INSERT … ON CONFLICT(id) DO UPDATE`). Regression test that `voice_profile_id` survives batch enhance.
- **Effort:** M

#### B9 [High] `replay_pending_speaker_results` runs after flush but doesn't check `should_abort_post_processing`
- **Category:** Correctness / Concurrency
- **Location:** `apps/desktop/src-tauri/src/ipc/recording.rs:243-255`, `transcription/speechmatics.rs:411-419`, `meeting_abort.rs:10-14`
- **Problem:** Stop-finalize always replays pending SpeakersResult payloads against the DB, with no check whether the meeting was trashed between Phase 1 and Phase 2. Batch transcription checks `should_abort_post_processing` (`batch_transcript_persist.rs:68-70`); the stop path does not. DB writes (`upsert_voice_profile_by_name`, `insert_voice_profile_identifier`, `link_speaker_to_voice_profile`) happen for a trashed meeting and can promote a voice-profile from a transcript the user wanted gone.
- **Impact:** Deleting a meeting before encryption finishes leaks speaker identifiers into the user's voice library, defeating brief 0010's privacy story.
- **Recommendation:** Gate every step in the finalize worker on `meeting_is_active_not_trashed`. Abort early and skip emission of `recording-finalized` for trashed meetings.
- **Effort:** S

#### B10 [High] `handle_request` reads entire byte-range into memory before responding
- **Category:** Perf / Cross-layer
- **Location:** `apps/desktop/src-tauri/src/playback_http.rs:93-172`
- **Problem:** `handle_request` allocates `vec![0u8; content_len as usize]` and `read_exact`s it, then `Response::from_data(bytes)`. WebView2's `<audio>` will commonly request the full file in one open range, especially when seeking on a long session (range "bytes=0-" of 600 MB WAV materialises a 600 MB `Vec`). Even smaller ranges copy into a Cursor-backed Response with no streaming.
- **Impact:** 60-min stereo WAV (~660 MB plain) inflates Tauri process memory enormously on seek-bar click — easy OOM on 8 GB Macs. Brief 0011's "Audio Playback interactive ≤ 200 ms" is at risk for playback phase.
- **Recommendation:** Cap per-range read at e.g. 4 MB; if client requested more, clamp `end_inclusive = start + 4 MB - 1`. Browsers issue follow-up ranges. Or switch to streaming via tiny_http's `Read`-based response.
- **Effort:** S

#### B11 [High] Speechmatics handshake loop blocks forever on `ws_rx.next()` with no timeout
- **Category:** Errors / Concurrency
- **Location:** `apps/desktop/src-tauri/src/transcription/speechmatics.rs:226-244`
- **Problem:** After `StartRecognition` send, code loops on `ws_rx.next().await` waiting for `RecognitionStarted`. Stop channel not selected; no `tokio::time::timeout` wrapper. If Speechmatics' server accepts TCP/TLS upgrade but never replies with `RecognitionStarted` (silent half-open, key rate-limited and queued), the worker thread is wedged forever, audio piles into the ring buffer, `stop_and_join` hits the 8-s timeout (B5) and leaks.
- **Impact:** Bad/expired API key produces no error event in many failure modes; user sees a frozen "no captions" state then a stop hang.
- **Recommendation:** Wrap handshake loop in `tokio::time::timeout(Duration::from_secs(10), …)`. Also `select!` on `stop_rx.try_recv()` via interval so a user stop during handshake terminates the worker. Error-event the handshake timeout.
- **Effort:** S

#### B12 [Medium] `should_abort_post_processing` returns `true` on any DB error, masking real failures
- **Category:** Errors
- **Location:** `apps/desktop/src-tauri/src/meeting_abort.rs:10-14`
- **Problem:** `db.meeting_is_active_not_trashed(meeting_id).map(|active| !active).unwrap_or(true)`. Locked SQLite, corrupted DB, or any rusqlite error folds into "abort" semantics. Batch transcript persist + Speechmatics batch wait loops then return `POST_PROCESSING_ABORTED_MSG` with the abort message, which IPC treats as user-initiated cancellation (`post-processing-cancelled`) — not an error.
- **Impact:** Transient DB lock during stop finalize cancels the entire enhance run with `cancelled` UI event; user thinks they pressed cancel.
- **Recommendation:** Differentiate `Err(_)` from `Ok(false)`: log + return `false` (don't abort) on DB errors. At minimum, log the rusqlite error before unwrapping to `true`.
- **Effort:** S

#### B13 [Medium] Speechmatics batch `wait_done` polls every 900 ms with no backoff and no jitter
- **Category:** Perf / Errors
- **Location:** `apps/desktop/src-tauri/src/speechmatics_batch.rs:275-297`
- **Problem:** Fixed 900 ms polling for up to 1 hour = up to 4000 status calls per job. No Retry-After honoring, no jittered backoff. Errors from `job_status` short-circuit with no retry — a single transient 502 kills the entire batch run.
- **Impact:** Inflated API call count (cost + rate-limit risk). Single 5xx aborts the recap pipeline depending on batch output; user has to restart recap and re-pay for batch.
- **Recommendation:** Exponential backoff (1s → 30s) with jitter; treat 5xx + network errors as retryable with bounded attempts. Honor `Retry-After`. Cap total wait via wall time.
- **Effort:** S

#### B14 [Medium] Speechmatics live `emit_segment` ignores DB insert errors silently
- **Category:** Errors / Observability
- **Location:** `apps/desktop/src-tauri/src/transcription/speechmatics.rs:486-534`
- **Problem:** Non-live-buffer branch: `db.insert_transcript_segment_streaming_no_sync` failure → `eprintln!(...)` and continues. Corresponding `transcript-segment` event is *not* emitted, UI silently misses a segment. Speaker assignment errors dropped via `if let Ok((...))` with no log.
- **Impact:** Single segment loss when SQLite mutex contended or disk briefly full; user can't tell why transcript skips a sentence.
- **Recommendation:** Use `log::warn!`/`error!`. Emit `transcription-segment-write-failed` warning event the UI can surface as a small badge.
- **Effort:** S

#### B15 [Medium] Batch persist O(B × (L + S)) on the SQLite write thread
- **Category:** Perf
- **Location:** `apps/desktop/src-tauri/src/batch_transcript_persist.rs:113-165`
- **Problem:** For every batch segment: `reusable_speaker_ids.retain(|id| id != &sid)` (O(N) over VecDeque) + `best_speaker_id_by_live_overlap` (O(L) over live segments). For a 2-hour meeting: millions of operations on the SQLite-write thread, holding the meeting's connection mutex via the surrounding transaction.
- **Impact:** Batch enhance blocks global SQLite mutex for seconds on long sessions; other DB readers (heartbeat, transcript tab) stall.
- **Recommendation:** Interval tree over `live_segments` (or sorted Vec + binary-search scan); `reusable_speaker_ids` as `HashSet<String>` for O(1) removal. Move heavy compute outside the transaction — compute the speaker plan in a pure pass, then brief transaction to apply it.
- **Effort:** M

#### B16 [Medium] `safe_meeting_tmp_prefix` collision allows cross-meeting cleanup
- **Category:** Correctness / Security
- **Location:** `apps/desktop/src-tauri/src/recording_cleanup.rs:7-54`
- **Problem:** `safe_meeting_tmp_prefix` replaces every non-alphanumeric / non-`-_` char with `_` and truncates to 160 chars. `m/a/b` and `m_a_b` produce the same prefix; cleanup for one deletes the other's decrypts. UUIDs avoid this today, but `purge_expired_trash` iterates user-controlled ids; legacy/imported ids might overlap.
- **Impact:** Cross-meeting tmp file deletion during purge while another meeting is being played back — playback fails ("file missing").
- **Recommendation:** Reject any meeting id not matching `^[A-Za-z0-9_-]+$` (UUID v4 always matches), or use a SHA-1 truncated hash as prefix.
- **Effort:** S

#### B17 [Medium] Speechmatics `au1` batch region silently routes live to EU RT (cross-region routing)
- **Category:** Cross-layer / Privacy
- **Location:** `apps/desktop/src-tauri/src/transcription/speechmatics.rs:34-45`
- **Problem:** `realtime_ws_host_for_batch_region` maps `au1` → `eu.rt.speechmatics.com` because Speechmatics' RT pool lists only EU + US. A user who selects `au1` in Settings (data-residency, latency) gets live audio shipped to Frankfurt with no UI warning.
- **Impact:** Data-residency violation for AU customers; surprise latency.
- **Recommendation:** On region mismatch, emit a one-time `transcription-region-mismatch` warning event on stream start. Mention in Settings when user selects `au1`. Or fail closed with an actionable error if data-residency matters.
- **Effort:** S

#### B18 [Medium] `wait_done` HTTP calls don't honour abort — abort callback alone won't unblock
- **Category:** Concurrency
- **Location:** `apps/desktop/src-tauri/src/speechmatics_batch.rs:275-297`, `ipc/pipeline.rs:539-547`
- **Problem:** `wait_done` calls `std::thread::sleep(Duration::from_millis(900))` and checks abort only between polls. `job_status` / `fetch_job_json` themselves don't honour the abort flag — they run to their 15-min pool timeout. User trashes a meeting while a poll is in flight → worker stuck up to 15 min.
- **Impact:** Background threads accumulate after rapid trash/restart cycles.
- **Recommendation:** Switch to async + `tokio::select!` with the abort signal so HTTP calls themselves can be cancelled.
- **Effort:** M

#### B19 [Medium] `register_media` token registry leaks every WAV ever played back
- **Category:** Perf / Security
- **Location:** `apps/desktop/src-tauri/src/playback_http.rs:21-22, 71-84`
- **Problem:** `MEDIA_REGISTRY: Mutex<HashMap<String, PathBuf>>` grows monotonically — every `register_playback_media_url` (one per Audio Playback open) adds a UUID token mapped to the decrypt path. Nothing removes entries; tokens for closed tabs remain valid for the process life. A leaked token URL means anyone learning it can fetch the WAV from loopback.
- **Impact:** Long sessions hold thousands of stale entries; old, possibly-deleted decrypt paths leak. Token reuse violates least-privilege.
- **Recommendation:** Time-box entries (expire 1h after issuance or 5min after last access); evict on `recording-stopped`/`recording-finalized`/`playback-closed`. Or per-meeting deterministic token tied to encrypted-file mtime.
- **Effort:** S

#### B20 [Medium] PII (transcript text, API keys) printed to stderr in multiple error paths
- **Category:** Observability / Privacy
- **Location:** `apps/desktop/src-tauri/src/transcription/speechmatics.rs:117, 532`, `ipc/recording.rs:244-294`
- **Problem:** `eprintln!("[lumen] insert_transcript_segment: {e}")` echoes the rusqlite error, which can include parameter snippets for failed inserts. Speechmatics raw `reason` propagated as `String` and surfaces in user-visible `transcription-error` events with no scrubbing. `[lumen] Speechmatics: {e}` may include the API key in some tungstenite errors on 401.
- **Impact:** Transcript text can land in Console.app / Event Viewer logs collected by crash-reporting tools. API keys could leak on auth failures.
- **Recommendation:** Switch `eprintln!` to `log::warn!`/`error!`; redact transcript text and API keys before formatting.
- **Effort:** S

#### B21 [Medium] `live_buffer.queue_speakers_result` clones entire `Value` with no bound
- **Category:** Perf
- **Location:** `apps/desktop/src-tauri/src/transcription/speechmatics.rs:362-365`, `live_transcript_buffer.rs:102-108`
- **Problem:** Every `SpeakersResult` payload is `v.clone()`-ed into a `Mutex<Vec<Value>>` with no de-dup or cap. Speechmatics emits cumulative speaker lists, so each subsequent SpeakersResult typically supersedes — keeping all of them is wasted memory. Drained only at finalize.
- **Impact:** Long sessions with many speakers accumulate growing payloads.
- **Recommendation:** Keep only the latest (`Mutex<Option<Value>>`) or de-dup by speaker label; or cap to N=64 FIFO.
- **Effort:** S

#### B22 [Medium] `snapshot_segments_since` test relies on `sleep(2ms)` and can flake
- **Category:** Testing
- **Location:** `apps/desktop/src-tauri/src/live_transcript_buffer.rs:202-212`
- **Problem:** Pushes two segments separated by `sleep(Duration::from_millis(2))`, asserts only one returned. `now_ms()` is ms-resolution — loaded CI runner two pushes can land in the same ms.
- **Impact:** Intermittent CI failures.
- **Recommendation:** Inject a clock or pass `created_at` explicitly to `push_final_segment` so tests can deterministically set timestamps.
- **Effort:** S

#### B23 [Low] `register_media` returns duration 0 for empty WAV instead of error
- **Category:** Correctness / UX
- **Location:** `apps/desktop/src-tauri/src/playback_http.rs:86-91, 244-258`
- **Problem:** `wav_duration_ms` does `frames.saturating_mul(1000) / rate` — for header-only WAV, returns 0. UI clock shows `0:00` while `<audio>` refuses to play.
- **Impact:** "Preparing audio…" replaced by broken player with no error when an interrupted recording produces a header-only WAV.
- **Recommendation:** Return `Err("recording has zero audio frames")` when `frames == 0`; surface as `PlaybackFailedEvent`.
- **Effort:** S

#### B24 [Low] `parse_bytes_range` rejects suffix ranges like `bytes=-500`
- **Category:** Correctness / Standards
- **Location:** `apps/desktop/src-tauri/src/playback_http.rs:184-200`
- **Problem:** RFC 7233 allows `bytes=-N` (last N bytes). Current parser requires both halves of `start-end` so `bytes=-500` returns `None`, falling back to full-200.
- **Impact:** Edge-case incompatibility with clients that probe suffix ranges; non-issue today.
- **Recommendation:** Support suffix ranges or document the limitation.
- **Effort:** S

#### B25 [Low / Aggregated Nits]
- **Items:**
  - `transcription/mod.rs:117-129` — `stop()` (non-join) spawns a thread that just does `h.join().ok()`; redundant once `stop_and_join` exists.
  - `transcription/speechmatics.rs:565-583` — `pcm_to_bytes` slow path does per-sample `flat_map` allocations; merge with `pcm_i16_to_bytes`.
  - `transcription/speechmatics.rs:343-354` — `build_speechmatics_enrollments` swallows DB error into `unwrap_or_default()`; user gets unenrolled diarization silently.
  - `batch_transcript_persist.rs:74-78` — F23 comment is stale; surrounding code still snapshots `live_segments` outside the transaction, can disagree with what gets cleared if a writer races.
  - `playback_http.rs:43-46` — `SERVER_PORT.set(port).map_err(...)` runs after early-return on `is_some()`; second `set` can't happen — remove dead branch.
  - `playback_http.rs:75-83` — `register_media` doesn't handle re-registering the same `path`; two tokens for one file (harmless but wasteful).
- **Effort:** S total

### Section C — IPC boundary

#### C1 [High] `start_recording` writes DB rows before audio engine starts; orphan rows on `AlreadyRecording` or device-open failure
- **Category:** Correctness / DB
- **Location:** `apps/desktop/src-tauri/src/ipc/recording.rs:99-111`
- **Problem:** `db.insert_meeting()` and `db.insert_recording()` run *before* `handle.start(...)`. If `start` returns `AudioError::AlreadyRecording` (double-click race; `audio/mod.rs:108-111`) or fails to open mic / create the recordings dir, the IPC returns `Err`, the frontend wipes its `meetingId`, but DB holds a `meeting` row in status `recording` and a `recording` row in status `recording` that never flips to `done`. `insert_meeting`/`insert_recording` also call `sync_enqueue_row_push_conn`, so orphan rows are pushed to Turso and surface on every other device as phantom "in-progress" sessions.
- **Impact:** Cross-device sessions list polluted with ghost meetings, indefinite `status='recording'` rows. Worst on Windows where double-clicking the record affordance is easy.
- **Recommendation:** Call `handle.start(...)` first; only insert DB rows once audio capture is confirmed running. Or wrap in a compensating `try` that deletes the just-inserted rows on failure (and emits a tombstone push so peers see deletion).
- **Effort:** S

#### C2 [High] `prepare_playback` is a back-door for arbitrary-path decrypt
- **Category:** Security
- **Location:** `apps/desktop/src-tauri/src/ipc/pipeline.rs:844-852`; registered at `main.rs:44,718`
- **Problem:** Duplicate of B1 viewed from the IPC angle. Zero validation on `encrypted_path` or `meeting_id` (UUID shape) before forwarding to `decrypt_to_temp`. Worth re-emphasising: the command is **dead code from the frontend** (`grep` shows no `invoke('prepare_playback')` caller; `get_meeting_playback_path` is used instead), so the entire attack surface is gratuitous.
- **Impact:** Path probing, resource exhaustion, future foothold for chained renderer compromise.
- **Recommendation:** Delete `prepare_playback` (preferred). If kept, require the path to come from a `recording.encrypted_path` lookup keyed on supplied `meeting_id`.
- **Effort:** S

#### C3 [High] `stop_recording` emits `recording-stopped` before Speechmatics worker join → status flicker + partial transcript loss window
- **Category:** Concurrency / Errors
- **Location:** `apps/desktop/src-tauri/src/ipc/recording.rs:200-227, 232-301`
- **Problem:** Sequence: (a) `stop_capture` halts audio, (b) `set_recording_active(false)` + `app.emit("recording-stopped", …)`, (c) spawn `lumen-asr-stop-join`, wait up to 8s for `trx.stop_and_join()`, (d) spawn finalize thread. Frontend (`useRecording.ts:208-229`) reacts to `recording-stopped` immediately by setting `meetingId = null`, then `stopping → stopped → idle`. But Speechmatics is still flushing `transcript-segment`/`transcript-partial` events while the worker drains, and those events fire against a UI where `meetingId` has been nulled — silently dropped by `useTranscript`'s `payload.meeting_id !== meetingId` guard. End-of-meeting trailing words vanish even though captured.
- **Impact:** Tail-of-meeting words occasionally missing from displayed live transcript on long sessions; subtle data-quality bug hard to reproduce.
- **Recommendation:** Move `app.emit("recording-stopped", …)` *after* `done_rx.recv_timeout` returns (or after finalize thread spawns), so frontend transcript window stays bound until Speechmatics has quiesced.
- **Effort:** S

#### C4 [High] `read_playback_wav` returns `Vec<u8>` over IPC — JSON `number[]` ~3× memory blow-up
- **Category:** Performance / Standards
- **Location:** `apps/desktop/src-tauri/src/ipc/pipeline.rs:106-122`; caller `apps/desktop/src/lib/playbackPath.ts:50`
- **Problem:** Tauri v2 serialises `Vec<u8>` command returns via serde-json (= JSON array of numbers, `[82,73,70,70,...]`), not binary `ArrayBuffer`. 48 MiB WAV becomes ~144 MiB of JSON text, then `JSON.parse` produces a 48 M-element `number[]` that TS copies into `Uint8Array`. On Windows WebView2 this blocks the renderer for seconds.
- **Impact:** Fallback playback path slow and memory-heavy; on lower-end Windows machines the blob-URL fallback can hang or crash the renderer.
- **Recommendation:** Return `tauri::ipc::Response::new(bytes)` (Tauri v2 binary response API) so WebView receives a raw `ArrayBuffer`.
- **Effort:** S

#### C5 [Medium] `start_recording` heartbeat is a leaked `std::thread` with no abort and no panic guard
- **Category:** Concurrency / Resource leaks
- **Location:** `apps/desktop/src-tauri/src/ipc/recording.rs:117-137`
- **Problem:** 10 Hz heartbeat is plain `std::thread::spawn` polling `rh.is_active()` (mutex acquire) every 100 ms. No `JoinHandle` retained, no cancellation channel, no shutdown on app exit. `app.emit` panic aborts the process. 10 mutex acquisitions/s contend with the audio mixer thread. `.ok()` after `spawn` swallows spawn errors.
- **Impact:** Continuous lock contention; untracked thread on shutdown; silent failure mode.
- **Recommendation:** Log on spawn failure. Use `Arc<AtomicBool>` flipped in `stop_capture` instead of querying `is_active()`. Consider `tauri::async_runtime::spawn` with `tokio::time::interval`.
- **Effort:** M

#### C6 [Medium] `assign_speaker_name` does three `db.get_speaker` reads with no transaction — TOCTOU on concurrent renames
- **Category:** Concurrency / DB
- **Location:** `apps/desktop/src-tauri/src/ipc/pipeline.rs:329-401`
- **Problem:** Eight separate DB ops with no wrapping transaction. A second `assign_speaker_name` (or `merge_voice_profiles`) interleaved can rotate `speaker.meeting_id` and the emit at line 390 routes the refresh to the wrong session tab. The existing `log::warn!` at 384-388 acknowledges this race but doesn't prevent misrouted emit.
- **Impact:** Rare cross-tab refresh-storm during heavy speaker-management use, especially during cross-device sync replay.
- **Recommendation:** Expose `update_speaker_name_and_link(speaker_id, name) -> Option<SpeakerRow>` DB method that runs the whole flow in one transaction.
- **Effort:** M

#### C7 [Medium] `meeting_id` / `encrypted_path` interpolated into URLs without percent-encoding
- **Category:** Security / Correctness
- **Location:** `apps/desktop/src-tauri/src/ipc/recording.rs:366-369`; `ipc/transcription.rs:122`
- **Problem:** `format!("/?pulse=true&meetingId={id}")` and `format!("/?overlay=true&meeting_id={meeting_id}")`. `meeting_id` comes straight from WebView. Today UUIDs, but IPC trust boundary doesn't enforce — `meeting_id = "abc&malicious=1#/admin"` injects extra query params or moves the URL fragment.
- **Impact:** Defence-in-depth gap; not currently exploitable but trivially preventable.
- **Recommendation:** Validate UUID shape at IPC entry; `urlencoding::encode(&meeting_id)` when building URL.
- **Effort:** S

#### C8 [Medium] `get_meeting_playback_path` mutates DB inside a read command, error dropped
- **Category:** Architecture / Errors
- **Location:** `apps/desktop/src-tauri/src/ipc/pipeline.rs:903-906`
- **Problem:** Command named `get_*` performs `UPDATE` against `recording.origin_device_id` whenever a local ciphertext exists but DB's `origin_device_id` points elsewhere. Result dropped (`let _ = ...`), so failure leaves the row drifted forever. Violates the implicit read-only contract of `get_*`.
- **Impact:** Stale `origin_device_id` silently never repaired if UPDATE fails; user sees incorrect "audio on another device" classification until the next playback attempt succeeds.
- **Recommendation:** Split repoint into a separate IPC command or move into playback-availability assessment with proper error logging.
- **Effort:** S

#### C9 [Medium] `stop_recording` spawn failure leaves WAV unencrypted, no event emitted
- **Category:** Errors / Resource leaks
- **Location:** `apps/desktop/src-tauri/src/ipc/recording.rs:233-301`
- **Problem:** If `Builder::spawn` for `lumen-stop-finalize` returns `Err`, the function returns an error string — but by then `stop_capture` already moved the WAV into the local `capture` variable owned by the failed spawn closure. On error path, `capture` is dropped, no encryption runs, no event fires, DB row stays in `recording` forever, and the plaintext WAV sits on disk unencrypted.
- **Impact:** Unencrypted PII on disk; data-loss UX with no signal.
- **Recommendation:** Move finalize into a dedicated worker pool or, on spawn failure, synchronously encrypt + emit the failure event before returning.
- **Effort:** M

#### C10 [Medium] Meeting-id fully attacker-controlled at every IPC entry; no shape validation
- **Category:** Security / Correctness
- **Location:** Many in `ipc/pipeline.rs` and `ipc/transcription.rs`
- **Problem:** Every command takes `meeting_id: String` and trusts it. Values flow into SQL (parameterised — OK), into `decrypt_to_temp` as a filename prefix (sanitised inside crypto — OK), into `format!(...)` URLs (NOT sanitised — see C7). No central guard. Buggy frontend that passes `""` or `"undefined"` runs commands with empty-string queries that silently return nothing.
- **Impact:** Silent no-op results from regression bugs; cheap fuzzing surface.
- **Recommendation:** `validate_meeting_id(&str) -> Result<&str, String>` helper (UUID shape + non-empty) called at every entry. Same for `speaker_id`, `voice_profile_id`.
- **Effort:** S–M

#### C11 [Medium] Heartbeat thread emits `recording-state` after `stop_capture` until next 100 ms tick
- **Category:** Correctness / Event ordering
- **Location:** `apps/desktop/src-tauri/src/ipc/recording.rs:121-136, 195-202`
- **Problem:** `stop_capture` flips `inner = None`, but the heartbeat can still be mid-`emit(...)` when `recording-stopped` lands. Pulse window event handlers may not guard against this. `is_paused`/`is_muted` accessors take the mutex after it's cleared, return `false` — flip a Pulse "paused" indicator at the moment Stop is pressed.
- **Impact:** Minor UI flash on stop; brittle if any other listener subscribes.
- **Recommendation:** Tie heartbeat to an explicit `Arc<AtomicBool>` shutdown flag set inside `stop_capture` before audio threads stop. Coalesce: skip emit if `duration_ms == previous`.
- **Effort:** S

#### C12 [Medium] `set_capture_system_audio_live` returns misleading "not recording" error when idle
- **Category:** Errors / Cross-layer
- **Location:** `apps/desktop/src-tauri/src/ipc/recording.rs:164-179`; `audio/mod.rs:208-209`
- **Problem:** `handle.set_capture_system_audio(enabled)` returns `Err(AudioError::NotRecording)` when no active session; IPC propagates `e.to_string() = "not recording"` to WebView with no contextual framing. Frontend treats this as error toast when the user toggles "Capture system audio" outside a session.
- **Impact:** Confusing error toasts when toggling the setting outside a session.
- **Recommendation:** In IPC, treat `NotRecording` as `Ok((false, None))` (live setting only applies while recording); or return a structured `{state: 'no-op'}` so frontend can ignore.
- **Effort:** S

#### C13 [Medium] `run_meeting_followup` silently no-ops on in-flight summary
- **Category:** Errors / Observability
- **Location:** `apps/desktop/src-tauri/src/ipc/pipeline.rs:576-584`
- **Problem:** When a summary is already running, returns `Ok(())` with no event. Caller (`useRecording.ts:237-243`, invoked from `recording-finalized`) interprets as success — but if the in-flight job was launched by user clicking "Generate Summary" first, the followup won't actually run. Compare `generate_summary` at 459-460 which returns an *error* string for the same condition — inconsistent contract.
- **Impact:** Confusing UI states ("nothing happens" after finalize); inconsistent IPC contract.
- **Recommendation:** Emit `summarization-skipped-deduped` event (or return discriminated result). Align dedupe behaviour between `generate_summary` and `run_meeting_followup`.
- **Effort:** S

#### C14 [Low] `eprintln!` instead of `log::error!` on critical paths
- **Category:** Observability
- **Location:** `ipc/recording.rs:220-226, 245, 250, 254, 261, 277, 280, 283`; `ipc/pipeline.rs:558, 642, 1024`
- **Problem:** Critical finalize errors go to stderr. No correlation IDs, partial DB-finalize failures leave meeting in inconsistent status with no actionable signal in user-uploadable logs.
- **Impact:** Hard-to-debug user reports — diagnostic data exists in user's stderr, not in `~/.lumen/logs/*`.
- **Recommendation:** Replace `eprintln!` with `log::error!("[stop_finalize] meeting_id={meeting_id} step=flush_live_transcript err={e}")`. Treat any `finish_*` failure as cascading.
- **Effort:** S–M

#### C15 [Low] `unwrap()` on mutex acquisitions — one poisoned `Mutex` kills every subsequent IPC command
- **Category:** Errors / Concurrency
- **Location:** Multiple `audio/mod.rs` sites called from every recording IPC
- **Problem:** Every `RecordingHandle` method does `self.inner.lock().unwrap()`. Panic while holding the mutex (e.g. `Mixer::stop` during finalize on Windows) poisons it; every subsequent recording IPC panics → cryptic "IPC handler panicked" modal.
- **Impact:** Cascading failures after a single audio-thread panic; recovery only via app restart.
- **Recommendation:** Replace `.unwrap()` with `.unwrap_or_else(|p| p.into_inner())`, or use `parking_lot::Mutex`. At IPC level, wrap `handle.start(...).map_err(...)` so a panic doesn't crash the handler.
- **Effort:** M

#### C16 [Low] IPC commands lack idempotency / correlation IDs
- **Category:** Observability / Concurrency
- **Location:** `apps/desktop/src-tauri/src/ipc/recording.rs:188-307`; `ipc/transcription.rs:68-71`
- **Problem:** TS guards against double-stop with `stoppingInFlight`, but a second window (Pulse) or hot-reload can race. First call moves `inner = None`, second `stop_capture` returns `Err(AudioError::NotRecording)` — frontend gets a generic error. No correlation ID, interleaved logs impossible to disentangle.
- **Impact:** Confusing diagnostics when two windows race; misleading error when user does a legitimate action.
- **Recommendation:** Idempotency check at top of `stop_recording`: if no active capture and no `post_stop_live`, return `Ok(...)` with a structured "already_stopped" discriminator. Log every command entry with a UUID correlation field.
- **Effort:** M

#### C17 [Low] Overly-broad `pub` exports
- **Category:** Architecture / Standards
- **Location:** Many in `ipc/pipeline.rs`, `ipc/recording.rs`, `ipc/transcription.rs`
- **Problem:** Tauri's `generate_handler![...]` macro doesn't require `pub` — `pub(crate)` is sufficient. Today every command and helper type (`PlaybackFailedEvent`, `MeetingPlaybackPathResponse`, `StartResponse`, etc.) is fully `pub`.
- **Impact:** Larger blast radius for refactors; harder to add cross-cutting IPC middleware.
- **Recommendation:** Downgrade IPC functions and helper types to `pub(crate)`. Keep `pub` only for items verified consumed outside `ipc::*`.
- **Effort:** S

#### C18 [Low] `get_transcript_segments_since` doesn't clamp negative cursors
- **Category:** Correctness / Cross-layer
- **Location:** `apps/desktop/src-tauri/src/ipc/transcription.rs:95-107`
- **Problem:** No server-side validation that `cursor_ms >= 0`; a negative cursor silently returns all rows — defeating the brief-0012 perf fix.
- **Impact:** Edge case but defeats the perf protection this command was added for.
- **Recommendation:** Clamp `cursor_ms = cursor_ms.max(0)` on entry.
- **Effort:** S

#### C19 [Low] `playback-progress` events emitted with no listener consuming them
- **Category:** Cross-layer / UX
- **Location:** Frontend `apps/desktop/src/lib/playbackPath.ts:33-37` vs Rust `ipc/pipeline.rs:993-1000`
- **Problem:** Rust emits `playback-progress` events ~100×/decrypt; no TS type, no listener in audited hooks. If the Audio Playback panel was supposed to show real percentage, the wire-up is missing.
- **Impact:** Wasted IPC bandwidth; missed UX (decrypt progress not shown).
- **Recommendation:** Wire the event into Audio Playback or drop `on_progress` callback path until there's a UI for it.
- **Effort:** S

#### C20 [Low] `confirm_speaker_match` / `unlink_speaker_from_voice_profile` / `delete_voice_profile` / `merge_voice_profiles` swallow `get_speaker` errors
- **Category:** Errors
- **Location:** `apps/desktop/src-tauri/src/ipc/pipeline.rs:411, 802, 807, 810`
- **Problem:** Pattern `if let Ok(Some(speaker)) = db.get_speaker(&speaker_id)` silently drops `Err(_)`. If DB read fails (transient lock conflict), command returns `Ok(())` without emitting `speaker-updated` — frontend never refreshes, user sees stale state.
- **Impact:** Rare UI desync where speaker change appears not to take effect until manual refresh.
- **Recommendation:** Replace with `match` + `log::warn!` on error arm; emit `speaker-updated` with meeting_id from the function argument as fallback signal.
- **Effort:** S

#### C21 [Nit] Aggregated nits
- **Items:**
  - `ipc/pipeline.rs:18-19` `SUMMARY_IN_FLIGHT` is `Mutex<HashSet<String>>`; `parking_lot::Mutex` or `DashSet` avoids poison risk.
  - `ipc/pipeline.rs:73-75` `emit_playback_failed` is one-line indirection.
  - `ipc/transcription.rs:14-15` `_language` / `_model` accepted but discarded; remove or document as reserved.
  - `ipc/transcription.rs:27-32` user-facing error string mixes voice ("AssemblyAI" vs lowercased terms elsewhere).
  - `ipc/recording.rs:75-78` `list_audio_input_devices` no fallback if cpal enumeration panics.
  - `ipc/recording.rs:343-351` `resize_pulse_window` accepts arbitrary `f64` width/height; clamp to sane bounds.
  - `ipc/pipeline.rs:106` `MAX_IN_MEMORY_PLAYBACK_BYTES = 48 MiB` magic number; document.
  - `ipc/mod.rs:1-14` no module-level doc on the IPC contract.
- **Effort:** S total

### Section D — Frontend (recording UI + hooks)

#### D1 [High] `transcript-documents-updated` Tauri listener leaked on every effect run
- **Category:** Concurrency / Memory leak
- **Location:** `apps/desktop/src/hooks/useTranscript.ts:235-241`
- **Problem:** The listener for `transcript-documents-updated` is registered, but the resolved `fn` (the `UnlistenFn`) is only invoked when `cancelled` is already true at resolution time. It is never stored in a local `unlisten…` variable and never called from the effect's cleanup, unlike the four sibling listeners. Every time `meetingId` or `isActive` changes (tab switch between Echo `isActive=true` and Audio Playback `isActive=false` on a live session, route changes, StrictMode double-effects), a new global listener is attached and the previous one is never removed.
- **Impact:** Long-running sessions accumulate listeners that all fire on every cloud-pull tick, each calling `refetchSnapshotNow()` (full `get_transcript_segments` IPC + full re-normalize + full re-render). N navigations → N SQLite reads and N React commits per pull.
- **Recommendation:** Mirror the sibling pattern — `let unlistenDocsUpdated: (() => void) | null = null;`, assign in `.then(fn => { if (cancelled) fn(); else unlistenDocsUpdated = fn; })`, call `unlistenDocsUpdated?.()` in cleanup.
- **Effort:** S

#### D2 [High] `start()` action wipes user-visible errors on failure
- **Category:** Errors / UX
- **Location:** `apps/desktop/src/hooks/useRecording.ts:415-416, 432-433, 451-452`
- **Problem:** Every catch in `start`/`stop` calls `presentAppError(e)` AND `setState((s) => ({ ...s, status: 'idle', error: null }))`. The `error: null` clears whatever was already in the store — including the most-recent `transcription-error` event or `recording-finalize-failed` message — so the inline Home error banner is reset by the very act of attempting a start that failed.
- **Impact:** Mic permission denied / device disconnect surfaces in a toast, but the Home banner clears immediately, defeating the `dismissError` flow. The banner is dead UI in practice for start failures.
- **Recommendation:** Replace `error: null` with a thoughtful policy — preserve `error` from prior state, or set `error: humanizeError(e)` and rely solely on the banner. Pick one channel.
- **Effort:** S

#### D3 [High] `useRecording.stop()` swallows failure when `stop_recording` returns not-ok
- **Category:** Errors / State machine
- **Location:** `apps/desktop/src/hooks/useRecording.ts:432-435`
- **Problem:** If `sr.ok === false` after `stop_recording`, code resets to `idle` with `error: null` and returns without calling `close_overlay_window` or `hide_pulse_window`. Overlay and Pulse remain visible, no error indication.
- **Impact:** Stuck overlay/Pulse windows after stop failure.
- **Recommendation:** Still close the overlay and Pulse windows in the not-ok branch (defensive); either set a sticky `error` field or skip the `error: null` reset.
- **Effort:** S

#### D4 [High] Race: stale `recording-stopped` callback flips active recording back to idle
- **Category:** Concurrency / Race
- **Location:** `apps/desktop/src/hooks/useRecording.ts:208-229`, `pages/SessionDetail.tsx:148-158`
- **Problem:** `recording-stopped` handler matches on status alone, not on meeting id from payload. User stops Meeting A and immediately starts Meeting B; late `recording-stopped` for A arrives *after* B's `start_recording` flipped status back to `recording` — handler wipes `meetingId`, `transcriptionBackend`, etc. Rust keeps recording but frontend thinks nothing is active. The 1.2s `meetingIdPollTimer` recovers, but for ~1s Sidebar/SparkButton shows "Record" instead of "Recording".
- **Impact:** Cross-meeting interleaving silently drops UI's bind to the live meeting.
- **Recommendation:** `recording-stopped` payload is already a string — ignore the event if current `meetingId` is not the payload id.
- **Effort:** S

#### D5 [High] Duplicate `setTimeout(idle)` race in stop path
- **Category:** Concurrency / State machine
- **Location:** `apps/desktop/src/hooks/useRecording.ts:208-229, 437-449`
- **Problem:** Both `stop()` action and `recording-stopped` listener call `setState({ status: 'stopped' })` and schedule a `setTimeout(..., 1500)` to transition `stopped → idle`. On success, both fire — two timers racing, two `setState` writes. New `start_recording` inside the 1.5s window can be overridden by either late callback (the guard `s.status === 'stopped'` does not protect against the second `start` having flipped status).
- **Impact:** Same symptom as D4: status briefly flips to `idle` after a fast restart.
- **Recommendation:** Skip action-side timer (let event handler own it), or track most-recent stop id and only transition if status is still `'stopped'` AND `meetingId == null`.
- **Effort:** S

#### D6 [High] `useHtmlMediaClock` runs rAF even when audio is paused
- **Category:** Perf
- **Location:** `apps/desktop/src/hooks/useHtmlMediaClock.ts:70-80`
- **Problem:** rAF loop runs unconditionally as long as `element` is mounted, regardless of `paused`. On paused `<audio>` it triggers `sync()` 60×/s — each call reads `currentTime`/`duration` and runs the setState short-circuit. Combined with `timeupdate`/`pause`/`play` listeners that already call `sync()`, the rAF loop is pure waste during pause.
- **Impact:** Continuous wakeups on the main thread on long open sessions. On Windows WebView2 contributes to fan-on idle behavior in brief 0011.
- **Recommendation:** Gate the rAF loop on `!element.paused` — start it on `play`/`playing`, stop on `pause`/`ended`/`seeked`.
- **Effort:** S

#### D7 [High] `SessionDetail` Echo tab passes 10 Hz `elapsedMs` to `LiveTranscript`, defeating optimization
- **Category:** Perf
- **Location:** `apps/desktop/src/pages/SessionDetail.tsx:109, 484-490, 495, 503`
- **Problem:** `SessionDetail` uses `useRecording()` (ticker variant) so it re-renders 10×/s while the active meeting records. `elapsedMs` is forwarded into `EchoTab`, `MarginsTab`, `PlaybackTab` on every heartbeat. `EchoTab` only uses it via `recordingElapsedMs={isLive ? elapsedMs : null}` to derive `isFollowingLiveRecording` inside `LiveTranscript`, which only needs *finite-or-not*. Whole `LiveTranscript` (and its `useMemo` deps) reconciles per heartbeat needlessly.
- **Impact:** Forced 10 Hz reconcile of `LiveTranscript`, `EchoTab`, `MarginsTab`, `PlaybackTab` during live recording. On long sessions (10k+ segments per brief 0011) this is the dominant source of UI lag.
- **Recommendation:** In `SessionDetail`, use `useRecordingStable()` for `meetingId`/`status`; pull `elapsedMs` only inside components that *display* the live ticker (small leaf calling `useRecording()` directly). Change `LiveTranscript`'s prop contract to `isFollowingLiveRecording: boolean`.
- **Effort:** M

#### D8 [Medium] Scroll-handler `setScrollTopPx` runs before suppression check
- **Category:** Correctness
- **Location:** `apps/desktop/src/components/LiveTranscript.tsx:732-748`
- **Problem:** `handleScroll` schedules to rAF; inside rAF checks suppression flag. But `setScrollTopPx(el.scrollTop)` is called *before* the suppression check (line 739), so the virtualizer reads a `scrollTopPx` written by a programmatic scroll.
- **Impact:** On rapid playback-driven scroll-to-active-line, visible window briefly clamps to wrong region; "jump-to-bottom" pill flickers for one frame.
- **Recommendation:** Move `setScrollTopPx` after the suppression check.
- **Effort:** S

#### D9 [Medium] `useTranscript` partial coalescer race on rapid meeting switch
- **Category:** Concurrency
- **Location:** `apps/desktop/src/hooks/useTranscript.ts:204-219`
- **Problem:** `partialCoalescer` captures `applyPartial` which calls `setSegments(...)` for whichever meeting the closure was created against. Coalescer schedules to future rAF; if user switches meetings between `enqueue` and rAF flush, queued partial fires against the *new* meeting.
- **Impact:** Brief ghost partial line in the new meeting's transcript after a rapid switch. Self-corrects but flashes visibly.
- **Recommendation:** Have coalescer's apply re-validate `payload.meeting_id === meetingId`.
- **Effort:** S

#### D10 [Medium] `useTranscript` partial events bypass `seenIdsRef` guard
- **Category:** Correctness
- **Location:** `apps/desktop/src/hooks/useTranscript.ts:204-219`
- **Problem:** `transcript-partial` doesn't check `seenIdsRef.current.has(payload.id)` before enqueueing. If Rust ever re-uses a finalized segment id for a partial-style follow-up (e.g. correction), the partial path mutates the segment via `applyPartialUpdate`. Contract dependency on Rust never reusing finalized ids in `transcript-partial`.
- **Impact:** Needs verification — depends on Rust event semantics. If Rust emits a partial sharing an id with a finalized segment, UI silently replaces finalized text.
- **Recommendation:** Document the contract; add defensive guard `if (seenIdsRef.current.has(payload.id)) return;` in the partial listener.
- **Effort:** S

#### D11 [Medium] `useSpeakers` `load()` pattern is fragile across rapid navigation
- **Category:** Concurrency
- **Location:** `apps/desktop/src/hooks/useSpeakers.ts:46-77`
- **Problem:** `cancelled` flag pattern looks safe today but is fragile. The same shape was the root cause of analogous bugs across the codebase.
- **Impact:** Low risk today; called out for proactive hardening.
- **Recommendation:** Switch to `useSyncExternalStore` singleton (as in `useRecording.ts`) so every consumer (Echo header, Live transcript, Overlay, Pulse) shares one subscription.
- **Effort:** M

#### D12 [Medium] `useTranscript` polling interval doesn't pause when page hidden
- **Category:** Perf
- **Location:** `apps/desktop/src/hooks/useTranscript.ts:138-153`
- **Problem:** `setInterval(pollDelta, intervalMs)` fires every 500ms while `isActive: true` regardless of visibility. Handler does early-return if hidden, but interval is never paused. Per brief 0011 this is one of the dominant idle wakeups when Pulse + main window both exist.
- **Impact:** Empty IPC, but a wake every 500ms × N open transcript surfaces.
- **Recommendation:** Wrap interval start/stop in `visibilitychange` — `clearInterval` when hidden, restart on visible.
- **Effort:** S

#### D13 [Medium] Live transcript has no `aria-live` region — screen readers receive no streaming updates
- **Category:** Accessibility
- **Location:** `apps/desktop/src/components/LiveTranscript.tsx:871-1102`, `TranscriptOverlay.tsx:87-145`
- **Problem:** Transcript scroll container is `<div>` with no `aria-live`, `aria-relevant`, `aria-busy`, or role. New sentences and partial growth silently injected, not announced to assistive tech.
- **Impact:** Screen-reader user cannot follow a live recording without manual DOM navigation.
- **Recommendation:** Add `aria-live="polite"`, `aria-relevant="additions"` to a region wrapping newly-appended sentences (or a hidden live-region mirroring completed sentences to avoid spam). Provide an opt-in/out setting.
- **Effort:** M

#### D14 [Medium] `RecordingInputControls` mic device list never refreshes
- **Category:** UX / Errors
- **Location:** `apps/desktop/src/components/RecordingInputControls.tsx:107-111`
- **Problem:** `list_audio_input_devices` invoked once on mount. Plug/unplug a USB mic or switch BT after sidebar mounts — dropdown stays stale until full reload. No `devicechange` listener on `navigator.mediaDevices`, no Tauri-side device-changed subscription.
- **Impact:** User selects phantom device, hits Record, fails with no inline messaging (errors go through `invokeWithFeedback`'s toast only).
- **Recommendation:** Subscribe to `navigator.mediaDevices.addEventListener('devicechange', refresh)`; or refetch on dropdown focus.
- **Effort:** S

#### D15 [Medium] `PlaybackTab` keyboard shortcuts (Space/Arrow) are global and steal focus
- **Category:** UX / Accessibility
- **Location:** `apps/desktop/src/pages/SessionDetail.tsx:1294-1311`
- **Problem:** Keydown listener attaches to `window` and only skips when target is `INPUT` or `TEXTAREA`. Buttons, `<select>`, custom focusable elements lose Space (normally button activation; `preventDefault` blocks it). Listener mounts unconditionally.
- **Impact:** Space triggers Play/Pause even when user intended to toggle a focused checkbox or button anywhere on the page. Arrow keys jump audio instead of changing `<select>` option.
- **Recommendation:** Skip if `target.matches('button, select, [contenteditable], [role="textbox"]')`; or only listen when focus is on the audio surface.
- **Effort:** S

#### D16 [Medium] `LiveTranscript` `getRowHeight` identity changes per render → O(N) virtual-window recompute
- **Category:** Perf
- **Location:** `apps/desktop/src/components/LiveTranscript.tsx:434-442`
- **Problem:** `getRowHeight` is `useCallback` with `[sentences]` dep, so identity changes on any partial/segment arrival. Because it's in `virtualWindow`'s `useMemo` deps (line 466), every transcript update forces full virtual-window recompute even when neither `scrollTopPx`, `viewportPx`, nor `heightCacheVersion` changed meaningfully. On 10k-sentence list this re-runs the per-row top accumulator loop.
- **Impact:** Compounds with D7 — every Rust heartbeat causes `getRowHeight` ref to change → virtualizer does O(N) work.
- **Recommendation:** Make `getRowHeight` read from `sentencesRef.current[index]?.id` (ref kept in sync via `useLayoutEffect`) so identity is stable. Or thread the sentence id array as primitive deps.
- **Effort:** M

#### D17 [Medium] Shell-height `useLayoutEffect` ignores DPI / font-size changes
- **Category:** Perf / UX
- **Location:** `apps/desktop/src/components/LiveTranscript.tsx:42-63`
- **Problem:** `computeLiveTranscriptShellHeightPx()` calls `getComputedStyle(document.documentElement).fontSize` on every resize. The `useLayoutEffect` only listens to `window.resize` — not font-size changes, theme switches changing root font size, or zoom (Cmd-+ on Tauri WebView doesn't always fire `resize`).
- **Impact:** Tab switching `column-fill` (Echo) → `viewport` (Audio Playback) on the same page causes shell-height flip and scroll mis-anchor.
- **Recommendation:** Cache rem value (rare to change), or observe `document.documentElement` via ResizeObserver.
- **Effort:** S

#### D18 [Medium] `applySnapshot` replaces `seenIdsRef` Set instead of merging
- **Category:** Correctness / Perf
- **Location:** `apps/desktop/src/hooks/useTranscript.ts:96-127`
- **Problem:** `applySnapshot` rebuilds `seenIdsRef.current = seen` (replaces ref). Under StrictMode dev double-invoke, the first effect adds ids, second `applySnapshot` overrides with fresh set. Partial event firing between IPC issuance and resolution: partial's id is added, then snapshot replaces the Set without it — partial line reappears as a duplicate when its real segment lands.
- **Impact:** Race-window duplicate transcript line on the very first sentence. Rare in production WebView but observed in dev.
- **Recommendation:** Merge new snapshot ids into existing Set instead of replacing. Same for cloud-sync `applySnapshot` clone at lines 277-285.
- **Effort:** S

#### D19 [Medium] `PlaybackTab` 90-s decrypt timeout shows generic error with no retry CTA
- **Category:** UX / Errors
- **Location:** `apps/desktop/src/pages/SessionDetail.tsx:1053-1071`
- **Problem:** On decrypt timeout, `setPlaybackUnavailable` is filled with generic message; `PlaybackUnavailable` default branch (lines 1732-1770) has no retry CTA — only static text. `retryLoadPlaybackAfterError` exists but is wired only to `<audio onError>` (line 1426).
- **Impact:** Spurious decrypt stall leaves user no path forward except reloading.
- **Recommendation:** Pass `onRetry` through `PlaybackUnavailable`; expose "Try again" button for generic/`playback_timeout` cases.
- **Effort:** S

#### D20 [Low] `formatTime`/`formatClock` ignore hours
- **Category:** UX / i18n
- **Location:** `LiveTranscript.tsx:115-119`, `TranscriptOverlay.tsx:10-14`, `SessionDetail.tsx:1320-1325`, `SparkButton.tsx:23-28`
- **Problem:** `${m.toString().padStart(2, '0')}` — minutes count past 59 (1h → "60:00"). Brief 0011 targets long sessions. Also English-only with no `Intl.DurationFormat`.
- **Impact:** Long meetings (>60min) display awkward timestamps everywhere.
- **Recommendation:** Single shared helper emitting `H:MM:SS` past 60 minutes.
- **Effort:** S

#### D21 [Low] `TranscriptOverlay` lacks `aria-live`, `lang`, hardcodes color, locks selection
- **Category:** Accessibility / UX
- **Location:** `apps/desktop/src/components/TranscriptOverlay.tsx:45-46, 88-142, 148-150`
- **Problem:** Sets `select-none` on root — user cannot copy live captions. No `aria-live` or `lang` (captions may be any language per `settings.transcriptionLanguage`). Hardcoded `#0d0d14` for bottom fade ignores theme tokens — breaks in light/cream themes.
- **Impact:** Captions unreadable/unselectable for power users; bottom fade looks wrong on non-dark themes.
- **Recommendation:** Drop `select-none` (or opt-in per setting), add `aria-live="polite"`, replace hardcoded gradient with `var(--lumen-bg-deep)`.
- **Effort:** S

#### D22 [Low] `Home.tsx` error banner uses `lumen-status-live-*` (red) tokens for non-live errors
- **Category:** UX / Theming
- **Location:** `apps/desktop/src/pages/Home.tsx:18-57`
- **Problem:** Home error banner pulls colors from `--lumen-status-live-*` (the "recording is live" red palette), not `--lumen-status-error-*` / `--lumen-status-warn-*`. Mixes "live recording" and "error" visual languages.
- **Impact:** Visual ambiguity — banner looks identical to a "recording is live" pill.
- **Recommendation:** Switch to an error/warn token set.
- **Effort:** S

#### D23 [Low] Aggregated UI nits
- **Items:**
  - `LiveTranscript.tsx:1141` `new Date(...).toLocaleString()` with implicit locale — use `Intl.DateTimeFormat(navigator.language, …)`.
  - `LiveTranscript.tsx:1132-1144` `buildSpeakerMetaTitle` joins lines with `\n` for `title=` — most browsers show single line.
  - `LiveTranscript.tsx:802-810` `handleWheel` — consider `{ passive: true }` registration.
  - `RecordingInputControls.tsx:24` `RECAP_PANEL_STORAGE_KEY` reads `localStorage` in `useState` initializer — breaks SSR/test environments.
  - `SessionDetail.tsx:113-122` `activeTab` derives from `window.location.pathname` at render time instead of `useLocation().pathname`.
  - `SessionDetail.tsx:148-158` listens for `recording-stopped` globally even on read-only / trashed sessions.
- **Effort:** S total

### Section E — Sidecar Python (transcription / diarization)

#### E1 [High] Dead `/transcribe` module imports a removed dependency
- **Category:** Correctness / Architecture
- **Location:** `apps/sidecar/lumen_ai/api/transcribe.py:53`, `api/__init__.py:1-21`, `pyproject.toml:8`
- **Problem:** Brief 0007 moved live ASR into the Rust host and dropped `faster-whisper` from `pyproject.toml`. `api/__init__.py` correctly omits `transcribe` from the router, but the entire 150-line `transcribe.py` is still imported-on-call dead code with `from faster_whisper import WhisperModel` that would raise `ImportError`. No `router.include_router(_transcribe.router)`, no caller in the desktop tree, no test. The file pretends to be live (constructs `APIRouter`, pydantic models, etc.).
- **Impact:** Future-developer confusion; risk someone re-includes the router and ships a broken endpoint. PyInstaller still scans the file when freezing.
- **Recommendation:** Delete `transcribe.py` (brief 0007 §7 greenlights this), or replace with a single comment + stub. Minimum: drop the `from faster_whisper import WhisperModel` so file is importable.
- **Effort:** S

#### E2 [High] `/diarize` global pipeline/embedder caches are unlocked and unkeyed by token
- **Category:** Concurrency / Correctness
- **Location:** `apps/sidecar/lumen_ai/api/diarize.py:16-45`
- **Problem:** `_pipeline` and `_embedder` are bare module globals checked with `if _pipeline is None:` outside any lock, unlike `transcribe.py:28-64` which uses `_models_lock`. Two concurrent first requests (FastAPI runs sync `def` routes on 40-thread pool) can both pass the `None` check and race to download/load a ~1 GB pyannote model in parallel — duplicate HF fetches, doubled memory peak, possible `HfHub` lockfile collisions. Cache is keyed only by "exists or not", not by `hf_token` — if user rotates `hf_token`, cached pipeline silently keeps the old credential.
- **Impact:** First-request race wastes memory and bandwidth; token rotation has no effect without sidecar restart (silent staleness).
- **Recommendation:** Add `threading.Lock` with double-checked locking (mirror `transcribe._get_model`). Key cache by `hf_token` (or invalidate when token argument differs).
- **Effort:** S

#### E3 [High] `/diarize` returns HTTP 500 for client-side error (missing file)
- **Category:** Errors / Cross-layer contract
- **Location:** `apps/sidecar/lumen_ai/api/diarize.py:67-68`
- **Problem:** `raise HTTPException(status_code=500, detail=f"audio_path does not exist: {req.audio_path}")` reports a malformed-request condition as a server error, and **echoes the user-supplied path back into the response body**. Test at `test_diarize.py:60-68` even codifies this with `assert resp.status_code in (422, 500)`.
- **Impact:** Wrong status breaks retry/telemetry heuristics in the Rust client (5xx is usually retried, 4xx is not). Path echo is minor info disclosure.
- **Recommendation:** Use `400` with a generic detail like `"audio file not found"`. Tighten test to `assert resp.status_code == 400`.
- **Effort:** S

#### E4 [High] No input validation or size limits on `/diarize`
- **Category:** Security
- **Location:** `apps/sidecar/lumen_ai/api/diarize.py:48-75`, `main.py:51-72`
- **Problem:** `audio_path` accepted verbatim and handed to `pipeline(req.audio_path)`, which (via torchaudio/ffmpeg) decodes anything on the local filesystem the sidecar process can read — no allowlist (e.g. "must live under user's Lumen data dir"), no extension check, no symlink resolution, no length limit (24-h WAV would tie up pyannote for many minutes). No `uvicorn` body-size limit, no `max_workers`, no `num_speakers` upper bound. Bind is loopback-only (good), but trusts any local process — malicious browser extension can hit it via DNS rebinding.
- **Impact:** Local-process abuse / DoS via giant audio jobs; pyannote could read arbitrary local files the user owns.
- **Recommendation:** Validate `audio_path` is under a configurable allowed root, resolve symlinks, reject non-`.wav`. Bound `num_speakers` (e.g. 1..32). Cap audio duration via `soundfile`/`wave` probe before invoking pyannote.
- **Effort:** M

#### E5 [Medium] Broad `except Exception` swallows speaker-embedding failures
- **Category:** Errors / Observability
- **Location:** `apps/sidecar/lumen_ai/api/diarize.py:89-118`
- **Problem:** Entire embedding loop wrapped in `except Exception as e:` with just `logger.warning(...)`. Response returns `200 OK` with `speaker_embeddings={}`, indistinguishable from "no segments had stable enough turns". Rust caller cannot tell "this meeting genuinely has no embeddings" from "embedder crashed silently".
- **Impact:** Silent degradation of brief 0010's cross-meeting voice-profile matching.
- **Recommendation:** Narrow catch to expected failures (e.g. `ImportError`, `RuntimeError`). Re-raise everything else, or surface `speaker_embeddings_error` on the response.
- **Effort:** S

#### E6 [Medium] Unbounded input validation in (still-bundled) `/transcribe`
- **Category:** Security / Correctness
- **Location:** `apps/sidecar/lumen_ai/api/transcribe.py:72-108`
- **Problem:** Even though unmounted (E1), the code path has gaps that land in production the moment someone re-enables it: (a) `req.sample_rate: int` used as divisor with no positive check — `0` → ZeroDivisionError; (b) `np.frombuffer(raw, dtype="<i2")` raises `ValueError` if `len(raw)` is odd; (c) `audio_b64` unbounded — 1 GB base64 → 750 MB bytes + 1.5 GB float32; (d) `req.model` forwarded verbatim to `WhisperModel(name)` — accepts any HuggingFace repo id; (e) `req.language` not validated.
- **Impact:** If re-enabled, trivial OOM / arbitrary-model-download / 500-on-malformed-input.
- **Recommendation:** Delete (see E1) or add pydantic validators: `sample_rate: PositiveInt`, `model: Literal[...]`, `language: Optional[Literal[...]]`, byte-length cap.
- **Effort:** S (alongside E1)

#### E7 [Medium] `logger.warning` used for informational lifecycle events
- **Category:** Observability / Standards
- **Location:** `diarize.py:26,33,118`, `transcribe.py:56,63,140-148`
- **Problem:** Every log line — model-load start, model-load success, per-request stats — uses `logger.warning`. The only legitimate warning is the swallowed-exception path. Makes "warning rate" useless as health signal.
- **Impact:** Alerting can't be set on warn-rate; useful info-level milestones drown out.
- **Recommendation:** Use `logger.info` for model load + per-request stats; reserve `warning` for actual abnormal conditions.
- **Effort:** S

#### E8 [Medium] Dead modules `lumen_ai/prompts/load.py` and `providers/`
- **Category:** Architecture / Standards
- **Location:** `apps/sidecar/lumen_ai/prompts/load.py:1-34`, `providers/__init__.py:1-2`
- **Problem:** `grep` for any importer returns only the files themselves. The recap/summarize feature moved to the AssemblyAI gateway in the Rust host. Pure dead code, silently bundled by PyInstaller.
- **Impact:** Bundle bloat, developer confusion, fake test surface.
- **Recommendation:** Delete `lumen_ai/prompts/` and `lumen_ai/providers/`. Brief 0007 §7 greenlights "drop unused providers from sidecar".
- **Effort:** S

#### E9 [Medium] `/diarize` runs blocking pyannote on FastAPI's sync threadpool with no concurrency guard
- **Category:** Concurrency / Performance
- **Location:** `apps/sidecar/lumen_ai/api/diarize.py:65-75`, `main.py:66-72`
- **Problem:** `def diarize` is sync → FastAPI dispatches to default 40-thread pool. Pyannote/torch inference is GPU-bound; two concurrent jobs will thrash the model and double VRAM. Uvicorn configured with no `workers=1` or `limit_concurrency`. `pipeline(...)` is not documented thread-safe — concurrent calls share the same `_pipeline` instance.
- **Impact:** Concurrent batch transcripts (user re-runs diarization on two meetings) can OOM GPU or produce non-deterministic outputs.
- **Recommendation:** Declare route `async def` and dispatch pyannote via `run_in_threadpool` behind `asyncio.Semaphore(1)`, or wrap sync body in a module `threading.Lock`. Document the chosen contract.
- **Effort:** S

#### E10 [Medium] Sidecar startup silently ignores `LUMEN_MODEL_DIR` when `HF_HOME` already set
- **Category:** Correctness
- **Location:** `apps/sidecar/lumen_ai/main.py:16-18`
- **Problem:** Uses `os.environ.setdefault` for `HF_HOME` and `HF_HUB_CACHE`. If user (or shell) already exported either, the Rust-managed pyannote-model dir is silently ignored and pyannote downloads a *second* ~1 GB cache. No log line documents resolved values.
- **Impact:** Disk-space surprise and "why did it download again" support tickets.
- **Recommendation:** Log resolved `HF_HOME`/`HF_HUB_CACHE` at startup. Optionally use unconditional assignment when `LUMEN_MODEL_DIR` is set.
- **Effort:** S

#### E11 [Low] Health endpoint returns no version/build info
- **Category:** Observability / Cross-layer
- **Location:** `apps/sidecar/lumen_ai/api/__init__.py:14-17`
- **Problem:** `/health` returns only `{"status": "ok"}`. Rust `check_sidecar_health` (`main.rs:99-108`) parses as JSON. No sidecar version, no model-load readiness, no `torch.cuda.is_available()` — useful diagnostics for users reporting "transcript missing speakers".
- **Impact:** Support diagnostics blind to sidecar internals.
- **Recommendation:** Return `{"status": "ok", "version": lumen_ai.__version__, "torch_cuda": bool(torch.cuda.is_available()), "pyannote_loaded": _pipeline is not None}`. Update Rust deserializer.
- **Effort:** S

#### E12 [Low] Loose test assertion masks `/diarize` status-code contract
- **Category:** Testing
- **Location:** `apps/sidecar/tests/test_diarize.py:60-68`
- **Problem:** `assert resp.status_code in (422, 500)` — test author wasn't sure whether to treat missing file as Pydantic validation or `HTTPException`. Today only 500 is returned (E3); test never asserts actual contract.
- **Impact:** Cross-layer contract drift between sidecar and Rust client goes undetected.
- **Recommendation:** After fixing E3, tighten to `assert resp.status_code == 400`. Add tests for `num_speakers` bounds, `speaker_embeddings` happy path, broad-`except` path of E5.
- **Effort:** S

#### E13 [Low] `transcribe.py` minor inconsistencies (in dead code)
- **Category:** Standards / Aggregated nits
- **Location:** `apps/sidecar/lumen_ai/api/transcribe.py:47-64, 107-108, 147`
- **Problem:** (a) Double-checked locking outside lock relies on dict-write atomicity — fine, but inconsistent with `_get_pipeline` in `diarize.py`; (b) `info.language if result else "—"` is misleading; (c) two-space `…` ellipsis is a stylistic outlier.
- **Impact:** Minor consistency/readability. None at runtime today (unmounted).
- **Recommendation:** Address with E1.
- **Effort:** S

#### E14 [Nit] Mixed `from __future__ import annotations` adoption
- **Category:** Standards
- **Location:** `apps/sidecar/lumen_ai/main.py:1-23`, `api/__init__.py:1-21`, `providers/__init__.py:1`, `prompts/__init__.py:1`
- **Problem:** Half the modules begin with `from __future__ import annotations`, the other half don't. Project pins Python `==3.11.*` so neither matters at runtime, but inconsistency complicates a bump to a strict typing checker.
- **Impact:** Cosmetic.
- **Recommendation:** Adopt one convention project-wide.
- **Effort:** S

---

## Out of scope

- **AssemblyAI gateway recap path** (`assemblyai_gateway_recap.rs`) and the summary-template feature surface — already audited in `summary-template-feature-audit-2026-05-17.md`.
- **Cloud sync push/pull** (`sync/**`) and Supabase auth — partially audited under `feat-0015-document-model-phase1-audit-2026-05-16.md`; recording-related interactions (transcript document apply/clear) are surfaced here as B8 / B9 but the sync layer itself is excluded.
- **DB migrations** and schema design beyond the speaker/transcript tables touched by the recording flow.
- **Tauri/cpal/hound/Speechmatics SDK** internal reliability — assumed working as documented.
- **Network reliability and Speechmatics pricing/throttling** beyond the reconnect/backoff gaps surfaced in B3/B11/B13.
- **Voice-profile matching pipeline** (brief 0010) beyond the persistence regression in B8 — full audit would warrant its own feature pass.

---

## Positive notes (not counted as findings)

Several deliberate engineering investments held up well under scrutiny:

- **Two-phase stop split** (synchronous `stop_capture` returning quickly + async `lumen-stop-finalize` for encryption + DB) cleanly resolves the long-session-stop freeze documented in brief 0011. The `Arc<Mutex<Option<WavWriter>>>` pattern avoids the historic `try_unwrap` race even though the close-window race in A1 still needs work.
- **`useRecording` singleton** (`useRecording.ts:30-114`) — `useSyncExternalStore` with a stable-fields projection materially reduces re-render churn for the ~7 consumer surfaces; listener lifecycle is reference-counted. Same shape would benefit `useSpeakers` (D11).
- **`LiveTranscript` virtualization** — `VIRTUALIZATION_THRESHOLD_ROWS = 200`, per-row height cache, anchor compensation, jump-to-bottom settle loop — is a serious brief-0011 effort with well-documented rationale inline.
- **`useTranscript` delta cursor + rAF-batched partial coalescer** (`useTranscript.ts:195-219`) cleanly solves the WebView2 flicker problem.
- **`PlaybackAvailability` + `classify_playback_origin_disk_failure`** is pure, exhaustively unit-tested, and produces structured failure events rather than opaque strings. Coupled with the in-flight coalescing + mtime-aware decrypt cache (`PLAYBACK_PATH_CACHE`, `PLAYBACK_DECRYPT_IN_FLIGHT`), it cleanly prevents duplicate decrypt work across racing IPC calls.
- **`LiveTranscriptBuffer` boundary** keeps live capture out of the SQLite mutex's hot path; `clear_and_apply_transcript_document_with_rebuild` is the right atomicity primitive (the residual data-quality issue in B8 is preservation, not atomicity).
- **Playback HTTP server** correctly binds to `127.0.0.1` with token-based path indirection (no path traversal possible from the URL). The token leak (B19) and the buffering bug (B10) are the residual issues.
- **`merge_live_transcript_speakers_with_disk`** has good test coverage for its merge semantics.
- **Mixer scratch-Vec reuse tick-over-tick** (`mixer.rs:182-189`) and the stateful per-source `StreamResampler` (preserving phase across cpal/WASAPI callback boundaries) reflect real attention to allocator pressure and click-free audio. AGC asymmetry (fast attack / slow release) plus silence-drift heuristic is the right shape for voice. macOS pre-flight of Screen Recording permission with an actionable error message is well-targeted UX.
- **Sidecar** correctly binds loopback-only and exposes a clean readiness handshake via `LUMEN_PORT=` on stdout plus an stdin watchdog for orphan cleanup. Pydantic request/response models give the Rust side a real schema. `transcribe._get_model` lock implementation is the correct pattern to mirror in `diarize` (E2).

---

## One-screen summary

| Verdict | Ship-blocking issues present |
|---------|------------------------------|
| Critical | 4 |
| High | 30 |
| Medium | 47 |
| Low | 18 |
| Nit | 2 |
| **Total** | **101** |

**Top 5 to fix first:** A1 (audio writer race) · A2 (Linux UB) · B1/C2 (`prepare_playback` arbitrary-path decrypt) · B2 (`wav_duration_ms` IPC-thread freeze) · B3 (Speechmatics no reconnect).

**Report path:** `/Users/numanibnmazid/Workspace/Personal/Projects/lumen/docs/audits/recording-feature-audit-2026-05-17.md`

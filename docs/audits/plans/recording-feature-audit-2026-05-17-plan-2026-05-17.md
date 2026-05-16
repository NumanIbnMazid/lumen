# Implementation Plan: recording feature + pipeline (full feature pass)

**Plan date:** 2026-05-17
**Audit:** [recording-feature-audit-2026-05-17.md](../recording-feature-audit-2026-05-17.md) @ 2026-05-17
**Audit verdict:** *"Ship-blocking issues present. 4 Critical and 30 High findings span (a) two cross-platform soundness/race bugs in audio capture, (b) an IPC security gap, (c) a Speechmatics live stream with no reconnect, (d) a multi-second freeze re-introduced into Audio Playback, and (e) several finalize / state-machine bugs."*
**Plan scope:** All 101 findings (A1–A18 · B1–B25 · C1–C21 · D1–D23 · E1–E14). Structured as Phase 1 (work items 1–8: all Critical + ship-blocking High) and Phase 2 (work items 9–14: remaining High + Medium + Low + Nit clusters).
**Plan authors:** Cursor agent (Opus 4.7), reviewed by Numan Ibn Mazid

---

## 1. Executive summary

The recording feature has solid bones — two-phase stop, `useRecording` singleton, live-buffer boundary, `PlaybackAvailability` enum, virtualized transcript — but four classes of defects make it ship-unsafe today: (a) **soundness races** between audio callback threads and the writer/mixer finalize path, including one Linux-specific UB (`unsafe impl Send` over a thread-affine ALSA handle); (b) **a renderer-controlled arbitrary-path decrypt** (`prepare_playback`) that bypasses the careful `validated_playback_plaintext_path` gating elsewhere; (c) **a multi-second IPC freeze** in `register_playback_media_url` that undoes brief 0011's responsiveness work; (d) **state-machine ordering bugs** in the stop flow (8-s join leaks, `recording-stopped` emit-before-quiesce, duplicate idle timers) that cause stuck-live UI and missing trailing transcript words. This plan groups the 101 findings into 14 work items, sequences Phase 1 (the eight ship-blocking clusters) ahead of Phase 2 (perf, hardening, sidecar, polish), and treats four cross-cutting themes (`eprintln!`→`log::*`, PII redaction, `unwrap()` on `Mutex`, IPC input validation) as sweeps applied opportunistically within each cluster.

After Phase 1 the user sees: stop-recording completes within ~1.5 s on long sessions, audio plays back without "Preparing audio…" hangs, mic hot-unplug surfaces as a degraded-recording banner, the live caption stream auto-reconnects across brief Wi-Fi blips, and the finalize path is transactional — a meeting is either fully finalised or fully rolled back. Residual risk: the `rtrb`/`ringbuf` lock-free audio path (work item 7) is the largest single change and has the highest regression surface; we mitigate by feature-flagging it on Windows-only initially.

## 2. Scope & out-of-scope

**In scope (clustered):**

- **WI 1 — Audio capture soundness & finalize race:** A1, A2 (the two Critical concurrency bugs in the audio stop/finalize seam).
- **WI 2 — Playback IPC: security + freeze:** B1, C2, B2 (Critical: arbitrary-path decrypt + brief-0011-regressing wav-duration decode), plus C4 (JSON `number[]` blob fallback) and D19 (no retry CTA after decrypt timeout).
- **WI 3 — Finalize transactional integrity:** B4, B9, C1, C9 (orphan DB rows on start failure; unencrypted-WAV-on-disk on stop spawn failure; abort-not-checked during finalize; partial-DB-write cascade).
- **WI 4 — Stop flow concurrency & event ordering:** B5, C3, C11, D4, D5 (8-s join leaks ASR worker; `recording-stopped` emit ordering; heartbeat-after-stop; stale event flips active recording; duplicate `setTimeout(idle)` race).
- **WI 5 — Speechmatics live + batch reliability:** B3, B11, B13, B17, B18 (no reconnect/backoff; no handshake timeout; fixed-interval batch polling; AU-region routes to EU; abort callback doesn't interrupt HTTP).
- **WI 6 — Audio failure visibility:** A3, A4, A5, B14, C12, D14 (WASAPI silent exit; mic init returns Ok on failure; no hot-unplug recovery; segment write errors silenced; misleading "not recording" toast; mic device list never refreshes).
- **WI 7 — WASAPI / cross-platform audio correctness & perf:** A6, A8, A9, A10, A11, A12, A13, A14, A15, A16, A17 (alignment UB; mixer halts on stalled source; wall-clock drift; thread-local resampler fragility; aliasing; drop-newest cap; writer mutex contention; resampler allocs; mute-meter UX; dead `loopback.rs`; missing tests).
- **WI 8 — Long-session perf & live buffer:** B6, B7, B21, D1, D6, D7, D12, D16, D17, D18 (unbounded live-buffer growth; in-RAM rename loss; SpeakersResult queue clone; leaked `transcript-documents-updated` listener; rAF when paused; 10 Hz prop drilling; polling when hidden; unstable `getRowHeight`; shell-height observer; snapshot-replaces-Set).
- **WI 9 — Playback HTTP & token lifecycle:** B10, B19, B23, B24, C19 (full-range buffering; token leak; zero-frame WAV no error; suffix range parsing; emitted-but-unused `playback-progress`).
- **WI 10 — Speaker / transcript document integrity:** B7, B8, B12, B15, B16 (rename-only-in-RAM; batch enhance regresses `voice_profile_id`; `should_abort_post_processing` masks DB errors; batch O(B × L) on write thread; tmp prefix collision risk).
- **WI 11 — IPC boundary hygiene & state machine:** C5, C6, C7, C8, C10, C13, C14, C15, C16, C17, C18, C20, C21 (heartbeat leaked thread; speaker-rename TOCTOU; URL injection; mutating `get_*`; no `meeting_id` validation; `run_meeting_followup` silent no-op; `eprintln!`; `.unwrap()` on Mutex; no correlation IDs; overly-broad `pub`; negative cursor not clamped; swallowed `get_speaker` errors; aggregated nits).
- **WI 12 — Frontend hooks, UX & accessibility:** D2, D3, D8, D9, D10, D11, D13, D15, D20, D21, D22, D23 (start/stop error policy; stuck overlay on stop fail; scroll-handler ordering; partial coalescer race; partial bypasses seenIds; `useSpeakers` proactive hardening; missing `aria-live`; global keyboard shortcuts; `formatTime` past 60 min; overlay `select-none` + theme; Home banner color tokens; aggregated UI nits).
- **WI 13 — Sidecar Python hardening:** E1, E2, E3, E4, E5, E6, E7, E8, E9, E10, E11, E12, E13, E14 (dead `/transcribe`; unlocked `/diarize` cache; wrong status code; no input validation; broad `except`; ignored `LUMEN_MODEL_DIR`; logger.warning for info; dead modules; concurrency guard; health-endpoint richness; test contract; nit modules).
- **WI 14 — Cross-cutting standards sweeps:** A18, B20, B25, C14, C21, D23 (`eprintln!`→`log::*`, PII redaction, `.unwrap()` Mutex sweep, doc strings, dead-code removal).

**Out of scope (and why):**

- **AssemblyAI gateway recap path** (`assemblyai_gateway_recap.rs`) — already covered by `summary-template-feature-audit-2026-05-17.md`; track separately.
- **Cloud sync push/pull** (`sync/**`) — partially audited in `feat-0015-document-model-phase1-audit-2026-05-16.md`. B8 (speaker-link regression) and B9 (post-trash leak) are in scope because they sit inside the recording finalize path; the rest of `sync/*` is not.
- **Schema design beyond recording-adjacent tables** — `meeting`, `recording`, `transcript_segment`, `transcript_document`, `speaker`, `speaker_embedding`, `voice_*` are in scope. Cloud-sync tables not directly touched are not.
- **Tauri / cpal / hound / Speechmatics SDK reliability** — treated as upstream contracts.
- **Voice-profile matching pipeline** (brief 0010) beyond the persistence regression in B8 — full audit warranted later.

## 3. Constraints & non-goals

**Hard constraints (no negotiation):**

- **Cross-device sync semantics** — every persisted change must continue to be queued by `sync_enqueue_row_push_conn`; an `updated_at` bump is required for any mutation other peers should see. Old clients on `main` must keep working until the schema migration in WI 10 ships.
- **Persisted-schema compatibility** — adding columns is fine (NOT NULL needs DEFAULT for backfill); renaming/dropping columns requires a deprecation window because other peers may push rows shaped for the old schema.
- **Brief 0011 perf budgets** — Transcript-tab open ≤ 200 ms p95 on 10k-segment session; Audio Playback interactive ≤ 200 ms p95; mixer worker tick variance < 5 ms p99 (no GC pauses).
- **Brief 0012 Windows responsiveness** — no allocation on cpal/WASAPI callback threads; mutex acquisition forbidden on audio callback path.
- **Lumen theming** — every UI change must work in `midnight`, `eclipse`, `daybreak`. No hardcoded dark-only colors.
- **Authorship** — no `Co-authored-by:`, no AI signature lines, no tool attribution in commit messages or PR bodies (per `.cursor/rules/git-and-authorship.mdc`).
- **One logical change per commit; PR via branch, never push to `main` directly.**

**Non-goals:**

- We are **not redesigning the speaker model**, the diarization pipeline, or the recap surface.
- We are **not switching audio stack** (cpal/WASAPI/SCK stay; no CoreAudio rewrite).
- We are **not introducing a new STT vendor** in this plan.
- We are **not auditing or rewriting cloud-sync push/pull**.
- We are **not building a new test framework** — extend existing `cargo test`, `vitest`, `pytest` harnesses.

## 4. Architecture overview

```
┌─────────────────────────────────────────────────────────────────────────────┐
│                                Frontend (Tauri WebView)                     │
│  ┌──────────────┐  ┌──────────────┐  ┌──────────────┐  ┌──────────────────┐ │
│  │useRecording  │  │useTranscript │  │useSpeakers   │  │PlaybackTab       │ │
│  │  singleton   │──│  + delta     │──│  singleton   │  │ + HtmlMediaClock │ │
│  └──────┬───────┘  └──────┬───────┘  └──────┬───────┘  └─────────┬────────┘ │
│         │                 │                 │                    │           │
└─────────┼─────────────────┼─────────────────┼────────────────────┼───────────┘
          │  invoke + Tauri events (recording-state, transcript-segment, …)    │
┌─────────┴─────────────────┴─────────────────┴────────────────────┴──────────┐
│                                Rust host (Tauri)                            │
│  ┌─────────────────────┐  ┌──────────────────────┐  ┌─────────────────────┐ │
│  │ ipc/recording.rs    │  │ ipc/pipeline.rs      │  │ ipc/transcription.rs│ │
│  │ start/stop/pause    │  │ playback + speakers  │  │ live + delta        │ │
│  └──────────┬──────────┘  └──────────┬───────────┘  └──────────┬──────────┘ │
│             │                        │                         │            │
│  ┌──────────┴───────────────┐  ┌─────┴──────────┐  ┌───────────┴─────────┐  │
│  │ audio::RecordingHandle   │  │ playback_http  │  │ transcription::     │  │
│  │  + Mixer (lock-free*)    │  │  + token TTL   │  │  SpeechmaticsStreamer│ │
│  │  + Writer (single owner) │  │                │  │  (reconnect loop)   │  │
│  └──────────┬───────────────┘  └────────────────┘  └──────────┬──────────┘  │
│             │                                                  │            │
│  ┌──────────┴───────────────────────────────────────────────────┴──────┐    │
│  │  LiveTranscriptBuffer (cap=N, Arc<str>)  +  pending_speaker_results │    │
│  └────────────────────────────────────────────────────────────────────┘    │
│                                                                            │
│  ┌────────────────────────────────────────────────────────────────────┐    │
│  │  DB: meeting, recording, transcript_segment, transcript_document   │    │
│  │  speaker, speaker_embedding, voice_profile*                        │    │
│  │  + sync_state (queued pushes)                                      │    │
│  └────────────────────────────────────────────────────────────────────┘    │
└────────────────────────────────────────────────────────────────────────────┘
                                       │  HTTP loopback (token-gated)
                                       ▼
                          ┌─────────────────────────────┐
                          │  Sidecar (Python / FastAPI) │
                          │  /diarize (locked cache)    │
                          │  /health  (rich payload)    │
                          └─────────────────────────────┘
```

(*) `Mutex<VecDeque<f32>>` queues become `rtrb` SPSC rings in WI 7; until then they remain mutex-backed but with `parking_lot::Mutex` and reduced lock scope.

**Boundaries that shift:**

- **Audio writer** moves from "shared via `Arc<Mutex<Option<…>>>` across mixer worker + finalize" to "owned by mixer worker; finalize receives it via channel after worker exit." (WI 1)
- **Stop sequence** becomes: stop_capture → wait for mixer + transcription joins → emit `recording-stopped` → spawn finalize. Today emit happens before joins. (WI 4)
- **Speechmatics streamer** gains an inner reconnect loop with bounded exponential backoff; a fresh handshake + audio resume from ring buffer. (WI 5)
- **`prepare_playback`** is deleted (zero callers). All decrypt paths route through `get_meeting_playback_path` which resolves from DB. (WI 2)
- **Playback HTTP** stops fully buffering ranges and switches to chunked streaming with cap. Tokens gain TTL + per-meeting eviction. (WI 9)
- **`/diarize`** is async with `asyncio.Semaphore(1)` and a double-checked locked cache keyed by `hf_token`. (WI 13)

## 5. Work items

### 5.1 Audio capture soundness & finalize race (resolves: A1, A2)

- **Findings addressed:**
  - **A1 (Critical):** System-audio loopback writer-finalize race on stop — mixer worker can be mid-`write_sample` after `stop_capture` calls `writer.finalize()`.
  - **A2 (Critical):** Unsound `unsafe impl Send` on Linux `SystemAudioHandle` — `cpal::Stream` over ALSA is `!Send` because PCM handles are thread-affine.

- **Goal / desired end state:** No data race possible between audio capture threads and the WAV writer at stop. No `unsafe impl Send` on a thread-affine handle. The "writer Arc still held" panic class is unreachable by construction, not by lucky timing.

- **Approach (chosen):** Make the **mixer the sole owner** of the writer and finalize it inside the mixer worker thread's exit path. The orchestrator (`audio::RecordingHandle::stop_capture`) signals stop, joins the mixer, and *receives the finalized writer's path* over a `oneshot` channel rather than sharing the writer via `Arc<Mutex<Option<…>>>`. For A2, replace the `unsafe impl Send` on Linux `Handle` with the same **owner-thread + `mpsc::SyncSender<()>`** pattern the Windows backend uses (`audio/system.rs:288-302`): the `cpal::Stream` lives entirely on its spawn thread, and Drop sends a stop signal + joins.

- **Design details:**
  - **Data model changes:** None (no persisted state).
  - **API / IPC contract changes:** None externally. Internal `RecordingHandle` signature for `stop_capture` unchanged; the change is in how it joins the mixer.
  - **Algorithm sketch (`Mixer::stop_and_finalize`):**
    ```rust
    // Replaces today's Mixer::stop() returning () + external writer.finalize()
    pub fn stop_and_finalize(self: Arc<Self>) -> Result<PathBuf, AudioError> {
        self.state.stop_flag.store(true, Ordering::SeqCst);
        let join = self.join.lock().unwrap().take().unwrap();
        join.join().map_err(|_| AudioError::MixerPanicked)?;
        // After join, writer is exclusively ours.
        let mut guard = self.state.writer.lock().unwrap();
        let writer = guard.take().ok_or(AudioError::AlreadyFinalised)?;
        writer.finalize()?;
        Ok(self.state.wav_path.clone())
    }
    ```
    Caller (`audio/mod.rs::stop_capture`) sequences as: (1) drop `system_audio` (Drop on the system handle blocks until its owner thread is joined — fixed in A2), (2) drop mic stream handles (same), (3) call `mixer.stop_and_finalize()` which joins the mixer before touching the writer.
  - **Module boundaries:** `audio/mixer.rs` gains the finalize call; `audio/mod.rs::stop_capture` no longer touches `active.writer`. `audio/system.rs` Linux mod replaces `unsafe impl Send` with `Handle { stop_tx, join: Option<JoinHandle<()>> }`.
  - **Invariants newly introduced:**
    - **I-A1.1:** When `Mixer::stop_and_finalize` returns `Ok(_)`, no other thread can write to `state.writer`.
    - **I-A1.2:** `system_audio` Drop is a **synchronous barrier** — when Drop returns on any platform, the OS audio thread has stopped delivering callbacks to this `Mixer`.
    - **I-A2.1:** `cpal::Stream` only exists on its spawn thread; cross-thread Drop is impossible by type.

- **Failure modes & idempotency:**
  - Mixer panic during finalize → join returns `Err`, `stop_and_finalize` returns `AudioError::MixerPanicked`; orchestrator emits `recording-finalize-failed` with code `mixer_panicked`. WAV file may be truncated but not corrupted (hound writes are append-only).
  - Linux owner-thread fails to spawn → `try_start` returns `Err` synchronously; no `system_audio_warning = None` while a dead thread limps along (also resolves A3's silent-exit class for Linux).
  - Calling `stop_and_finalize` twice → second call sees `guard.take() == None`, returns `AudioError::AlreadyFinalised`. Idempotent at the recording-handle level.

- **Observability:**
  - `log::info!("[mixer] stop_and_finalize: joined worker after {ms}ms, wrote {samples} samples to {path}")`.
  - New metric: `mixer.worker.join.duration_ms` (intended to stay < 50 ms; alert if > 500 ms).

- **Test plan:**
  - **Unit:** `mixer::tests::stop_and_finalize_blocks_until_worker_done` — push 1000 samples after `stop_flag` set; assert finalize doesn't return until worker has processed them. Verify WAV byte count matches sample count.
  - **Stress:** loop start → push from 2 threads → stop → finalize → verify no `Mutex` panic, no Miri UB on `cargo +nightly miri test --target x86_64-unknown-linux-gnu -p lumen audio::mixer::`.
  - **Linux integration:** spawn cpal stream, `Drop` on a foreign thread (simulate `Mutex<Option<ActiveRecording>>` cross-thread guard release) — must not crash. Run under `ASAN_OPTIONS=detect_leaks=1`.
  - **Manual smoke:** macOS 60-min recording + stop; Windows + system audio toggle mid-session + stop; Linux PulseAudio + USB headset hot-unplug + stop.

- **Rollout:** No flag. Lands as one PR; revertable by reverting the PR. Cross-device: no impact (no IPC contract change).

- **Effort:** **M** (2–3 days).

- **Risks & mitigations:**
  - **Risk:** `Mixer::stop_and_finalize` deadlock if some path still grabs the writer mutex. *Mitigation:* `rg 'state\.writer\.lock'` to enumerate callers; assert only one outside the mixer (the new finalize call).
  - **Risk:** Linux owner-thread refactor breaks PulseAudio default-device handling. *Mitigation:* keep the existing device-enumeration code; only change the thread-ownership wrapping.

---

### 5.2 Playback IPC: security + freeze (resolves: B1, C2, B2, C4, D19)

- **Findings addressed:**
  - **B1 (Critical) / C2 (Critical):** `prepare_playback` decrypts any caller-supplied path with no validation.
  - **B2 (Critical):** `wav_duration_ms` decodes whole WAV synchronously on the IPC pool, re-introducing brief 0011's freeze.
  - **C4 (High):** `read_playback_wav` returns `Vec<u8>` over JSON, ~3× memory blow-up.
  - **D19 (Medium):** Decrypt timeout shows generic error with no retry CTA.

- **Goal / desired end state:** Audio Playback opens within < 200 ms p95 even on 60-min sessions. Renderer cannot ask the backend to decrypt or read an arbitrary path. Blob fallback uses binary IPC, not JSON `number[]`. On any timeout, the user has a clear "Try again" CTA.

- **Approach (chosen):**
  - **Delete `prepare_playback`** (zero callers verified via `rg "invoke\\(['\"]prepare_playback['\"]\\)"`). This collapses B1, C2, and the deletion-vs-gating dilemma to a one-line `main.rs` change.
  - **Replace `wav_duration_ms`** with a **header-only parse** (44 bytes: RIFF/fmt/data sizes, divide). This makes `register_playback_media_url` O(1) instead of O(file).
  - **Switch `read_playback_wav` to `tauri::ipc::Response::new(bytes)`** for binary `ArrayBuffer` over IPC.
  - **Thread `onRetry` through `PlaybackUnavailable`** for `playback_timeout` / generic codes.

- **Design details:**
  - **Data model changes:** None.
  - **API / IPC contract changes:**
    - `prepare_playback`: **removed**.
    - `read_playback_wav`: return type changes from `Result<Vec<u8>, String>` to `Result<tauri::ipc::Response, String>`. Frontend caller in `lib/playbackPath.ts:50` switches from `invoke<number[]>` to `invoke<ArrayBuffer>` (Tauri v2 auto-detects binary).
    - `register_playback_media_url`: response shape unchanged (`{ url, durationMs }`), implementation swaps `wav_duration_ms` for header-only parse.
  - **Algorithm — `wav_header_duration_ms`:**
    ```rust
    // Reads at most 44 bytes of WAV header; returns 0 if header is malformed.
    fn wav_header_duration_ms(path: &Path) -> Result<u64, String> {
        use std::io::{Read, Seek, SeekFrom};
        let mut f = File::open(path).map_err(|e| format!("open: {e}"))?;
        let mut riff = [0u8; 12];
        f.read_exact(&mut riff).map_err(|e| format!("riff: {e}"))?;
        if &riff[0..4] != b"RIFF" || &riff[8..12] != b"WAVE" {
            return Err("not a RIFF/WAVE file".into());
        }
        // Walk chunks until `fmt ` and `data` are found (typically first 36 bytes).
        let mut sample_rate: u32 = 0;
        let mut channels: u16 = 0;
        let mut bits_per_sample: u16 = 0;
        let mut data_bytes: u64 = 0;
        loop {
            let mut hdr = [0u8; 8];
            if f.read_exact(&mut hdr).is_err() { break; }
            let id = &hdr[0..4];
            let size = u32::from_le_bytes(hdr[4..8].try_into().unwrap()) as u64;
            match id {
                b"fmt " => {
                    let mut fmt = vec![0u8; size as usize];
                    f.read_exact(&mut fmt).map_err(|e| format!("fmt: {e}"))?;
                    channels = u16::from_le_bytes(fmt[2..4].try_into().unwrap());
                    sample_rate = u32::from_le_bytes(fmt[4..8].try_into().unwrap());
                    bits_per_sample = u16::from_le_bytes(fmt[14..16].try_into().unwrap());
                }
                b"data" => { data_bytes = size; break; }
                _ => { f.seek(SeekFrom::Current(size as i64)).ok(); }
            }
        }
        if sample_rate == 0 || channels == 0 || bits_per_sample == 0 { return Ok(0); }
        let frames = data_bytes / (channels as u64 * (bits_per_sample as u64 / 8));
        Ok(frames.saturating_mul(1000) / sample_rate as u64)
    }
    ```
    Complexity: O(1) for typical WAV (no chunks before `data`). Memory: ~44 bytes.
  - **Module boundaries:** `playback_http.rs` (replace `wav_duration_ms`); `ipc/pipeline.rs` (drop `prepare_playback`, update `read_playback_wav` return); `main.rs` (remove command from `generate_handler!`); `lib/playbackPath.ts` (update IPC return type); `pages/SessionDetail.tsx` (add `onRetry` to `PlaybackUnavailable`).
  - **Invariants:**
    - **I-2.1:** No IPC command accepts a free-form path for decryption — every decrypt is `meeting_id`-driven via DB.
    - **I-2.2:** `register_playback_media_url` returns within 50 ms p99 regardless of file size.

- **Failure modes & idempotency:**
  - Malformed WAV header → `wav_header_duration_ms` returns `0`; UI displays `0:00` *and* receives `media_duration_unavailable` warning so player can fall back to `audio.duration` once `loadedmetadata` fires (also resolves B23).
  - Binary IPC response over Tauri serialization fails on very large WAV → caller's `.catch` triggers loopback HTTP fallback path (which already supports byte-range requests post-WI 9).

- **Observability:** `log::info!("[playback] register meeting_id={} duration_ms={} (header)")`.

- **Test plan:**
  - **Unit:** `wav_header_duration_ms` against (a) typical RIFF/fmt/data WAV, (b) WAV with `LIST` chunk before `data`, (c) header-only zero-frame WAV → `0`, (d) corrupted RIFF magic → `Err`.
  - **Integration:** snapshot-test that `register_playback_media_url` returns in < 50 ms for a 660 MB WAV (use `tempfile` + zero-filled).
  - **Frontend:** vitest for `playbackPath.ts` binary response handling.
  - **Manual smoke:** open 60-min session on Mac + Win; click Audio Playback → verify no "Preparing audio…" pause beyond ~80 ms.

- **Rollout:** No flag. Single PR. Frontend type change requires coordinated update — both ship in same commit.

- **Effort:** **S** (1 day).

- **Risks & mitigations:**
  - **Risk:** Some Tauri v2 client versions don't auto-detect binary response. *Mitigation:* explicit `responseType: 'arraybuffer'` in the `invoke` call.
  - **Risk:** Deleting `prepare_playback` breaks a hidden caller in plugins/tests. *Mitigation:* `rg "prepare_playback"` across `apps/`, `packages/`, `tests/` before delete.

---

### 5.3 Finalize transactional integrity (resolves: B4, B9, C1, C9)

- **Findings addressed:**
  - **B4 (High):** Stop-finalize swallows DB errors after partial flush; meeting marked complete with no transcript/recording row.
  - **B9 (High):** `replay_pending_speaker_results` doesn't gate on `should_abort_post_processing`; trashed meeting can still promote speaker identifiers.
  - **C1 (High):** `start_recording` writes DB rows before audio engine starts → orphan rows on `AlreadyRecording`.
  - **C9 (Medium):** `stop_recording` spawn failure leaves WAV unencrypted, no event emitted.

- **Goal / desired end state:** A meeting is either **fully finalized** (transcript + recording rows + encrypted WAV) or **fully rolled back** (no DB rows, no plaintext WAV on disk, single `recording-finalize-failed` event with a specific code). Start failures don't pollute cross-device sync with phantom in-progress sessions.

- **Approach (chosen):**
  - **Start: audio-engine-first.** `handle.start(...)` runs *before* `db.insert_meeting()` / `db.insert_recording()`. If audio start fails, no DB rows are inserted. If DB insert fails, `handle.stop_capture()` rolls back. Today's order is reversed.
  - **Finalize: transactional helper.** Introduce `db.finalize_meeting_after_recording(meeting_id, recording_row, transcript_doc) -> Result<(), DbError>` that wraps the three current `finish_*` calls in **one transaction**. Caller short-circuits to `recording-finalize-failed` on any error, with WAV cleaned up.
  - **Abort gate.** `replay_pending_speaker_results` checks `meeting_is_active_not_trashed` before each speaker upsert. Same gate added to the encrypt-on-finalize step.
  - **Spawn failure: synchronous fallback.** If `Builder::spawn("lumen-stop-finalize")` returns `Err`, run finalize inline on the IPC thread (already in stop, can't get any worse) instead of dropping the WAV.

- **Design details:**
  - **Data model changes:** None.
  - **API / IPC contract changes:**
    - `recording-finalize-failed` event payload gains discriminated `step` field: `"flush_live_transcript" | "snapshot_doc" | "encrypt" | "finish_recording" | "finish_meeting" | "spawn"`.
    - `start_recording` returns a new structured failure shape when audio engine fails before DB insert; no DB rows means no cross-device tombstone push needed.
  - **Algorithm — `start_recording` (revised):**
    ```rust
    pub fn start_recording(...) -> Result<StartResponse, String> {
        // 1. Validate inputs (meeting_id shape — see WI 11).
        let mid = validate_meeting_id(&meeting_id)?;
        // 2. Start audio engine FIRST.
        handle.start(mid.clone(), recordings_dir, mic_device, capture_system_audio)
              .map_err(|e| format!("audio: {e}"))?;
        // 3. Only now persist. If this fails, roll back audio.
        let now = now_unix_ms();
        let insert_result = db.with_transaction(|tx| {
            tx.insert_meeting(...)?;
            tx.insert_recording(...)?;
            Ok(())
        });
        if let Err(e) = insert_result {
            let _ = handle.stop_capture(); // best-effort rollback
            return Err(format!("db: {e}"));
        }
        // 4. Emit + return.
        ...
    }
    ```
  - **Algorithm — `finalize_meeting_after_recording`:**
    ```rust
    pub fn finalize_meeting_after_recording(
        conn: &Connection,
        meeting_id: &str,
        encrypted_path: &Path,
        encrypted_size: u64,
        transcript_doc: Option<TranscriptDocumentSnapshot>,
    ) -> Result<(), DbError> {
        let tx = conn.unchecked_transaction()?;
        // I-3.1: All three finish_* writes succeed or none do.
        finish_recording_tx(&tx, meeting_id, encrypted_path, encrypted_size)?;
        if let Some(doc) = transcript_doc {
            sync_transcript_document_snapshot_tx(&tx, meeting_id, &doc)?;
        }
        finish_meeting_tx(&tx, meeting_id)?;
        tx.commit()?;
        Ok(())
    }
    ```
  - **Module boundaries:** `db/mod.rs` (new `finalize_meeting_after_recording` + `_tx` variants of three finish methods); `ipc/recording.rs` (rewrite stop-finalize body around the new helper; rewrite start order); `meeting_abort.rs` (no change but new callsite in `replay_pending_speaker_results`).
  - **Invariants newly introduced:**
    - **I-3.1:** Either all of `(recording row complete, transcript_document snapshotted, meeting row complete)` are persisted or none are.
    - **I-3.2:** No DB row exists for a meeting that never had audio capture confirmed running.
    - **I-3.3:** `replay_pending_speaker_results` reads `meeting_is_active_not_trashed` once per replay step.

- **Failure modes & idempotency:**
  - Audio start succeeds, DB insert fails → audio rolled back, no orphan rows, no cross-device push.
  - Finalize transaction commit fails → encrypted WAV remains on disk (idempotent: next start with same meeting id will fail by C1 because no DB row exists — that's correct). User sees `recording-finalize-failed` with `step="finish_meeting"` and a "Recover this recording" CTA that re-runs finalize.
  - Spawn failure → inline finalize completes synchronously; UI may briefly freeze (acceptable: it's the stop path, not steady state).

- **Observability:** every `step` failure logged with `meeting_id`, `step`, error chain (using `log::error!`).

- **Test plan:**
  - **Unit:** `finalize_meeting_after_recording` rollback test — inject failure at each step, assert no partial state.
  - **Integration:** `start_recording` with `audio::AlreadyRecording` simulated → assert zero rows in DB after.
  - **Integration:** Trash a meeting mid-finalize → assert `replay_pending_speaker_results` doesn't promote any voice profile.
  - **Manual smoke:** double-click record button rapidly → no phantom sessions in DB.

- **Rollout:** No flag. Single PR. Backwards-compatible IPC event addition.

- **Effort:** **M** (2–3 days).

- **Risks & mitigations:**
  - **Risk:** Transactional helper hides a SQLite mutex held across slow I/O. *Mitigation:* benchmark on 60-min session; the three `finish_*` writes are small, < 50 ms p95 expected.
  - **Risk:** Inline finalize on spawn failure freezes UI. *Mitigation:* unlikely path (spawn failure means OS is low on threads), and we emit a `recording-finalize-running` event before so UI can show "Saving…".

---

### 5.4 Stop flow concurrency & event ordering (resolves: B5, C3, C11, D4, D5)

- **Findings addressed:**
  - **B5 (High):** `stop_recording` 8-s join timeout leaks Speechmatics worker thread.
  - **C3 (High):** `recording-stopped` emitted before ASR worker joins → tail-of-meeting transcript words dropped.
  - **C11 (Medium):** Heartbeat thread emits `recording-state` after `stop_capture` until next 100 ms tick.
  - **D4 (High):** Race: stale `recording-stopped` callback flips active recording back to idle.
  - **D5 (High):** Duplicate `setTimeout(idle)` race in stop path.

- **Goal / desired end state:** Stop emits exactly one `recording-stopped` event, after both audio and ASR workers have quiesced. Frontend reaches `idle` state via a single deterministic path. Fast restart (Stop A → Start B within 500 ms) never causes B's UI to flip back to idle.

- **Approach (chosen):**
  - **Cooperative cancellation in Speechmatics.** `stop_and_join` flips an `Arc<AtomicBool>` checked inside the WS loop's `select!`; the WS loop aborts within one poll cycle rather than waiting up to 8 s for `EndOfTranscript`. Existing 8 s becomes an outer guard, not the primary signal.
  - **Move emit after join.** `app.emit("recording-stopped", …)` moves into the `lumen-asr-stop-join` thread *after* `stop_and_join` returns (or after the 8 s outer timeout — whichever first). Frontend transcript listeners stay bound to `meetingId` until then.
  - **Heartbeat shutdown flag.** New `Arc<AtomicBool> heartbeat_running` flipped to `false` inside `stop_capture` before audio threads stop. Heartbeat reads it at loop top; one tick of staleness max (vs. 100 ms today, but now bounded).
  - **`recording-stopped` payload id guard.** Frontend `recording-stopped` listener ignores the event when `payload.meetingId !== meetingId`. Resolves D4.
  - **Single owner of idle transition.** Remove the `setTimeout(idle)` from `stop()` action; let only the `recording-stopped` listener own the `stopped → idle` transition. Action returns synchronously after IPC `stop_recording` completes; listener handles state. Resolves D5.

- **Design details:**
  - **Data model changes:** None.
  - **API / IPC contract changes:** `recording-stopped` event payload unchanged (already includes `meetingId`).
  - **Algorithm sketch — Speechmatics inner cancellation:**
    ```rust
    // transcription/speechmatics.rs::stream_loop
    loop {
        tokio::select! {
            biased;
            _ = stop_notify.notified() => break, // immediate cancel
            res = ws_rx.next() => { /* existing handling */ }
            audio = audio_rx.recv() => { /* send to WS */ }
        }
    }
    ```
    `stop_notify: Arc<Notify>` shared with `TranscriptionHandle::stop_and_join`.
  - **Module boundaries:** `transcription/speechmatics.rs` (add `stop_notify`); `transcription/mod.rs` (`stop_and_join` signals notify); `ipc/recording.rs` (move emit after join thread `recv_timeout`; add `heartbeat_running` flag); `hooks/useRecording.ts` (id guard on listener; remove action-side timer).
  - **Invariants newly introduced:**
    - **I-4.1:** `recording-stopped` is emitted at most once per stop call.
    - **I-4.2:** When `recording-stopped` arrives, all transcript-segment events for that meeting have already been emitted.
    - **I-4.3:** Heartbeat ticks ≥ 1 with `is_active = true` AND ≥ 0 after stop signal AND 0 after `recording-stopped` emit.
    - **I-4.4:** A stale `recording-stopped` cannot flip another meeting's UI to idle.

- **Failure modes & idempotency:**
  - Speechmatics `stop_notify` notified but WS already disconnected → `ws_rx.next() = None` exits loop; same path. Idempotent.
  - 8 s outer timeout fires → join thread leaks fewer resources because cancellation already happened on the inner side; emit `recording-stopped` anyway. (Audit acknowledges B5 leaks today; 8 s outer timeout becomes a safety net rather than primary.)

- **Observability:**
  - `log::info!("[stop] asr_join_duration_ms={} timed_out={}")`.
  - Frontend Sentry breadcrumb on each `recording-stopped` rejected by id guard.

- **Test plan:**
  - **Unit (Rust):** Mock WS that never sends `EndOfTranscript`; `stop_and_join` with `stop_notify` returns within 200 ms.
  - **Integration:** Stop → assert `recording-stopped` fires exactly once. Stop → start within 500 ms → assert old `recording-stopped` does not idle the new session.
  - **Manual smoke:** Long session with poor network → stop → trailing words present in saved transcript.

- **Rollout:** No flag. Single PR.

- **Effort:** **M** (2 days).

- **Risks & mitigations:**
  - **Risk:** Cancelling the WS loop drops in-flight `AddTranscript` payloads. *Mitigation:* the live buffer is the source of truth for live captions; missed late payloads only affect server-side delivery, which we accept (Speechmatics doesn't re-deliver).
  - **Risk:** Frontend id guard hides legitimate events if id casing differs. *Mitigation:* compare via `String === String` (Rust already lowercases UUIDs); add a test.

---

### 5.5 Speechmatics live + batch reliability (resolves: B3, B11, B13, B17, B18)

- **Findings addressed:**
  - **B3 (High):** Speechmatics live stream has no WebSocket reconnect or backoff.
  - **B11 (High):** Handshake loop blocks forever on `ws_rx.next()` with no timeout.
  - **B13 (Medium):** Batch `wait_done` polls every 900 ms with no backoff.
  - **B17 (Medium):** `au1` region silently routes live to EU RT.
  - **B18 (Medium):** `wait_done` HTTP calls don't honour abort.

- **Goal / desired end state:** A 60-min meeting that hits a 1-s Wi-Fi blip recovers within 1–3 s with no perceived caption loss (audio is buffered locally). Batch enhance survives transient 5xx. `au1` users get an explicit data-residency warning. Trashing a meeting cancels in-flight batch HTTP within 500 ms.

- **Approach (chosen):**
  - **Live reconnect loop.** Wrap `stream_loop` in an outer `loop { try_stream(); if stopping { break; } sleep(backoff); }` with bounded exponential backoff (500 ms → 8 s, capped) + jitter. Audio continues to be captured locally throughout. On reconnect, resume from the last successful checkpoint (Speechmatics offers no resume — we accept some duplicate words; downstream merge already de-dupes via id).
  - **Handshake timeout.** Wrap the `RecognitionStarted` wait in `tokio::time::timeout(Duration::from_secs(10), …)`. Also `select!` on `stop_notify` from WI 4 so user-initiated stop during handshake exits cleanly.
  - **Batch backoff + jitter.** `wait_done` switches to exponential backoff starting at 1 s, capped at 30 s, with ±20% jitter. Honor `Retry-After` from 5xx responses. Retry transient errors up to 5 times.
  - **Region mismatch warning.** When `realtime_ws_host_for_batch_region(region)` returns a host whose region tag (`eu`/`us`) doesn't match the user's selected `batch_region`, emit a one-time `transcription-region-mismatch` event with the resolved host. Frontend surfaces a Settings banner.
  - **Async batch HTTP.** Move `wait_done` from sync `thread::sleep` + `reqwest::blocking` to `tokio::time::sleep` + `reqwest::Client` with `tokio::select!` on the abort signal. Cancels mid-request, not just between polls.

- **Design details:**
  - **Data model changes:** None.
  - **API / IPC contract changes:**
    - New events: `transcription-reconnecting { meetingId, attempt, nextBackoffMs }`, `transcription-reconnected { meetingId, gapMs }`, `transcription-region-mismatch { selectedRegion, actualHost }`.
  - **Algorithm sketch — reconnect loop:**
    ```rust
    let mut backoff_ms = 500;
    let mut total_reconnect_ms = 0;
    let max_total = 5 * 60 * 1000; // 5 min hard cap
    loop {
        let started_at = Instant::now();
        let outcome = try_stream(&audio_rx, &ws_url, &auth, &stop_notify, &enrollments).await;
        match outcome {
            Ok(()) => break, // stopping
            Err(e) if stop_notify.is_set() => break,
            Err(_) if total_reconnect_ms >= max_total => break,
            Err(_) => {
                app.emit("transcription-reconnecting", ...);
                let jitter = (rand::random::<f32>() * 0.4 - 0.2) * backoff_ms as f32;
                let sleep_ms = (backoff_ms as f32 + jitter).max(50.0) as u64;
                tokio::time::sleep(Duration::from_millis(sleep_ms)).await;
                total_reconnect_ms += started_at.elapsed().as_millis() as u64 + sleep_ms;
                backoff_ms = (backoff_ms * 2).min(8000);
                app.emit("transcription-reconnected", ...);
            }
        }
    }
    ```
  - **Module boundaries:** `transcription/speechmatics.rs` (reconnect + handshake timeout + region warn); `speechmatics_batch.rs` (async `wait_done` + backoff); frontend `useTranscript.ts` (handle new events for degraded badge).
  - **Invariants newly introduced:**
    - **I-5.1:** Total reconnect window ≤ 5 min per meeting; after that, live captions stay dark for the rest of the session (audio still captured for batch enhance).
    - **I-5.2:** Batch HTTP is cancellable mid-request within 500 ms.

- **Failure modes & idempotency:**
  - WS server permanently down → reconnect loop exits after 5 min hard cap; batch path still recovers transcript after stop.
  - Transient 502 on batch → retried up to 5 times with backoff; if all fail, surface `transcription-batch-failed` event.

- **Observability:** Reconnect attempts, total gap time, backoff schedule logged.

- **Test plan:**
  - **Unit:** mock WS server that drops after 30 s; assert reconnect with at least 2 attempts within 5 s.
  - **Unit:** mock batch endpoint returning 502 → 502 → 200; assert success with two retries.
  - **Manual smoke:** Wi-Fi off for 2 s during a live session; UI shows "Reconnecting…" badge; captions resume.

- **Rollout:** Reconnect behaviour behind `LUMEN_SPEECHMATICS_RECONNECT_DISABLED` env var for emergency disable. No frontend flag.

- **Effort:** **M–L** (3–4 days).

- **Risks & mitigations:**
  - **Risk:** Reconnect storm if server returns 401 (bad key) — would loop forever. *Mitigation:* classify 401/403 as non-retryable; emit `transcription-error` and exit.
  - **Risk:** Async batch refactor invalidates existing tests pinned to blocking shape. *Mitigation:* keep blocking entry points as thin wrappers during transition.

---

### 5.6 Audio failure visibility & device hot-unplug (resolves: A3, A4, A5, B14, C12, D14)

- **Findings addressed:**
  - **A3 (High):** WASAPI worker swallows fatal errors silently.
  - **A4 (High):** Mic stream init failures invisible to caller.
  - **A5 (High):** No recovery from mic device hot-unplug mid-session.
  - **B14 (Medium):** `emit_segment` ignores DB insert errors silently.
  - **C12 (Medium):** `set_capture_system_audio_live` misleading "not recording" error.
  - **D14 (Medium):** `RecordingInputControls` mic device list never refreshes.

- **Goal / desired end state:** Every audio-stack failure (init, mid-stream, hot-unplug) surfaces as a structured event the UI can render. Toggling settings outside a session is a no-op, not an error. Device list refreshes on `devicechange`.

- **Approach (chosen):**
  - **`StreamHandle` returns Result.** `mic::start_stream` and `system::try_start` become `Result<Handle, AudioError>`; `RecordingHandle::start` refuses to proceed when both mic *and* system fail.
  - **Synchronous device acquisition.** WASAPI device + format negotiation moves to the IPC thread before spawning the worker. Spawned worker only runs `wasapi_loop`; init errors return synchronously from `try_start`.
  - **Stream-error channel.** cpal/WASAPI error callbacks forward via `mpsc` to a watcher thread that sets `RecordingHandle::system_audio_warning` and emits `recording-degraded`. Heartbeat surfaces this.
  - **Mic hot-unplug detection.** On macOS, listen to `AVAudioSession` route-change; on Windows, watch `MMDeviceEnumerator` default-input change; on Linux, react to cpal error. On change: emit `recording-degraded { reason: "mic_disconnected" }`. Auto-reopen to new default is **out of scope** (defer to follow-up; brief 0011 doesn't require it).
  - **`set_capture_system_audio_live` softens.** Returns `Ok({ state: "idle_noop" })` when not recording instead of `Err("not recording")`. Frontend treats as success.
  - **`emit_segment` write errors.** Logged via `log::warn!`; emit `transcription-segment-write-failed` warning event. Live buffer path unaffected.
  - **Device list refresh.** Frontend `useEffect` subscribes to `navigator.mediaDevices.addEventListener('devicechange', refresh)`.

- **Design details:**
  - **API / IPC contract changes:**
    - `recording-degraded` event: `{ meetingId, reason: "mic_disconnected" | "system_audio_failed", platform, deviceLabel? }`.
    - `transcription-segment-write-failed`: `{ meetingId, errorCode }`.
    - `set_capture_system_audio_live` return type adds `state` discriminator.
  - **Module boundaries:** `audio/mic.rs`, `audio/system.rs`, `audio/mod.rs` (error channels + Result returns); `ipc/recording.rs` (emit on watcher); `RecordingInputControls.tsx` (devicechange).
  - **Invariants:**
    - **I-6.1:** `RecordingHandle::start` returns `Err` iff no source produced a single sample within 2 s of start.
    - **I-6.2:** Heartbeat reports `system_audio_active = false` immediately after WASAPI worker fails.

- **Failure modes & idempotency:** Repeated `recording-degraded` events deduped by `(meetingId, reason)` — first emit only.

- **Observability:** Audio errors at `log::error!` with platform + reason; degraded events visible to user.

- **Test plan:**
  - **Unit:** `start_stream` returns `Err` when `default_input_device() == None`.
  - **Manual smoke:** unplug USB mic mid-session → UI shows "Microphone disconnected" banner; recording continues with mic silent (or stops if no system audio).
  - **Manual smoke:** open Settings → toggle Capture System Audio while idle → no error toast.

- **Rollout:** No flag.

- **Effort:** **M–L** (3–5 days; hot-unplug detection is the long pole).

- **Risks & mitigations:** Hot-unplug detection is platform-specific and may need iteration; keep auto-reopen out of scope.

---

### 5.7 WASAPI / cross-platform audio correctness & perf (resolves: A6, A8, A9, A10, A11, A12, A13, A14, A15, A16, A17)

- **Findings addressed:**
  - **A6 (High):** WASAPI `bytemuck_cast` alignment / partial-read / non-float UB.
  - **A8 (High):** Mixer halts when one source stalls (zero-padding contract not honoured).
  - **A9 (Medium):** Wall-clock-driven tick drifts on suspend.
  - **A10 (Medium):** Thread-local resampler state fragile.
  - **A11 (Medium):** Linear-interpolation resampler aliases above 8 kHz.
  - **A12 (Medium):** `enforce_queue_cap` drops newest samples (trade-off backwards).
  - **A13 (Medium):** Writer mutex held across per-sample writes; disk-full swallowed.
  - **A14 (Medium):** `StreamResampler::push_and_resample` allocates fresh `Vec` every callback.
  - **A15 (Medium):** Mute UX confused by mixer-RMS level meter.
  - **A16 (Medium):** Dead stub `loopback.rs`.
  - **A17 (Medium):** Test coverage gaps on critical audio paths.

- **Goal / desired end state:** Audio capture is allocation-free on the real-time path, robust to suspend/wake and per-source stalls, aligned-safe on Windows-on-ARM, and not lossy in user-perceptible ways. Mute meter shows mic-only RMS.

- **Approach (chosen):**
  - **Lock-free SPSC ring (A7, A14).** Replace `Mutex<VecDeque<f32>>` per source with `rtrb::Producer/Consumer` preallocated to `MAX_BUFFER_SAMPLES` (4 s). Producer side (audio callbacks) does zero-alloc `try_push`; consumer side (mixer worker) does zero-alloc `read_chunk`. **Behind a `windows`-target-gated feature initially** because brief 0012 prioritises Windows responsiveness; macOS/Linux follow once Windows is validated.
  - **Aligned WASAPI buffer (A6).** Allocate `Vec<f32>` directly, `bytemuck::cast_slice_mut` to `&mut [u8]` for the `read_from_device` call. Assert `mix_format.get_subformat() == KSDATAFORMAT_SUBTYPE_IEEE_FLOAT`; if PCM, route through an `i16→f32` or `i24→f32` converter.
  - **Always-emit silence (A8).** `drain_one_chunk` always emits `TICK_SAMPLES` zero-padded samples once at least one source has ever delivered, regardless of which side is empty.
  - **Sample-clock-driven tick (A9).** Replace `next += tick` with a counter of samples emitted; on catch-up, cap at 5 ticks and re-anchor `next = Instant::now() + tick`. Track `wall_clock_drift_ms` for observability.
  - **Drop-oldest cap (A12).** Reverse the drop direction: when queue exceeds cap, `pop_front` (drop oldest backlog) instead of `pop_back`. Emit `samples_dropped` counter.
  - **Anti-alias filter (A11).** Insert a biquad low-pass at ~7.5 kHz before the 48→16 kHz downsample. Use `biquad` crate (or hand-rolled — coefficient table is small).
  - **Resampler state reset (A10).** Reset `MIC_RESAMPLER` slot on `start_stream` entry.
  - **Writer write-error surfacing (A13).** Capture first write error per tick; bubble via `recording-degraded { reason: "disk_full" }`.
  - **Separate mic / system RMS (A15).** `recording-state` payload gains `mic_rms` and `system_rms` (existing `audio_level` stays as combined for backwards compat one release).
  - **Delete `audio/loopback.rs` (A16).**
  - **Tests (A17).** Cover SCK channel-layout branches (planar/interleaved/mono); AGC silence-drift; soft-clip; `Mixer::stop_and_finalize` happy-path + drain.

- **Design details:**
  - **Module boundaries:** `audio/mixer.rs` (ring + tick + AGC + cap), `audio/system.rs` (WASAPI aligned read + subformat check), `audio/mic.rs` (resampler reset), `audio/buffer.rs` (drop-oldest), `audio/mod.rs` (mic_rms/system_rms split). Delete `audio/loopback.rs` + remove `pub mod loopback;`.
  - **Algorithm — `rtrb` push from callback (Windows feature gate):**
    ```rust
    #[cfg(all(target_os = "windows", feature = "audio-rtrb"))]
    fn push_mic_lockfree(prod: &mut rtrb::Producer<f32>, samples: &[f32]) {
        for &s in samples {
            // Drop oldest if full; rtrb has no "force push", so consumer reads first.
            if prod.push(s).is_err() {
                // Track sample drop counter for observability.
                SAMPLES_DROPPED.fetch_add(1, Ordering::Relaxed);
            }
        }
    }
    ```
    (The "drop oldest" semantics live on the consumer side: when the ring is full, consumer reads a fixed-size chunk to make room.)
  - **Invariants:**
    - **I-7.1:** No allocation, no mutex acquire on the audio callback hot path (on Windows after rtrb lands).
    - **I-7.2:** Mixer emits exactly `wall_clock_ms / TICK_MS` ticks ± 5 over a session.
    - **I-7.3:** `samples_dropped` is strictly monotonic; nonzero only under pressure.

- **Failure modes & idempotency:** Ring full → samples dropped at producer with counter increment; recovery automatic.

- **Observability:** `samples_dropped`, `wall_clock_drift_ms`, `mixer_tick_p99_us` metrics in heartbeat.

- **Test plan:**
  - **Unit:** `Mixer` with mic stalled but system flowing → output WAV has zero-padded mic samples.
  - **Property:** push synthetic 48 kHz tone through `StreamResampler` + anti-alias → no aliased components above 8 kHz in output FFT.
  - **Stress:** 60-min synthetic session; assert mixer tick p99 < 5 ms.

- **Rollout:** rtrb behind `feature = "audio-rtrb"`, default-on for Windows; macOS/Linux default-off until validated. Cross-cutting nits land as separate small PRs.

- **Effort:** **L** (1+ week; multiple sub-PRs).

- **Risks & mitigations:**
  - **Risk:** rtrb consumer side starves if mixer can't keep up. *Mitigation:* watchdog metric; fallback to `parking_lot::Mutex` for one release with feature flag.
  - **Risk:** Anti-alias filter changes audio quality perceptibly. *Mitigation:* A/B comparison clip in PR; user-facing release note.

---

### 5.8 Long-session perf & live buffer (resolves: B6, B7, B21, D1, D6, D7, D12, D16, D17, D18)

- **Findings addressed:**
  - **B6 (High):** `LiveTranscriptBuffer.segments` grows unbounded; every poll deep-clones.
  - **B7 (High):** `apply_speaker_name_if_in_buffer` lost on crash before finalize.
  - **B21 (Medium):** `queue_speakers_result` clones whole `Value` with no bound.
  - **D1 (High):** `transcript-documents-updated` listener leaked on every effect run.
  - **D6 (High):** `useHtmlMediaClock` runs rAF when paused.
  - **D7 (High):** Echo tab passes 10 Hz `elapsedMs` to `LiveTranscript`.
  - **D12 (Medium):** `useTranscript` polling doesn't pause when page hidden.
  - **D16 (Medium):** `getRowHeight` identity changes per render.
  - **D17 (Medium):** Shell-height observer ignores DPI changes.
  - **D18 (Medium):** `applySnapshot` replaces `seenIdsRef` Set.

- **Goal / desired end state:** Live transcript on a 2-hour session feels indistinguishable from a 5-min session. No leaked listeners. Memory grows ≤ O(N) once with no per-poll clone amplification.

- **Approach (chosen):**
  - **Live buffer Arc<str> + delta-only (B6, B21).** `TranscriptSegmentRow.text: String` becomes `Arc<str>`. IPC `get_transcript_segments` while recording **errors** ("use delta variant"); only `get_transcript_segments_since(cursor_ms)` returns rows. Speakers-result queue stores only the latest payload (`Mutex<Option<Value>>`).
  - **Pending-rename persistence (B7).** Eagerly insert a placeholder `speaker` row with the new name when `assign_speaker_name` lands on a not-yet-persisted speaker, so an app crash doesn't lose the rename.
  - **Listener leak (D1).** Mirror sibling unlisten pattern.
  - **rAF gating (D6).** Start rAF on `play`/`playing`, stop on `pause`/`ended`/`seeked`.
  - **Stop 10 Hz prop drilling (D7).** Add `useRecordingStable()` selector returning only `{ meetingId, status }`; `SessionDetail` uses it. `LiveTranscript` prop changes from `recordingElapsedMs: number | null` to `isFollowingLiveRecording: boolean`.
  - **Visibility-aware polling (D12).** `useTranscript` wires `document.addEventListener('visibilitychange', ...)` to start/stop the 500 ms interval.
  - **Stable `getRowHeight` (D16).** Read from `sentencesRef.current[i]` (ref synced via `useLayoutEffect`); `useCallback` no longer depends on `sentences`.
  - **Shell-height ResizeObserver (D17).** Observe `document.documentElement` instead of `window.resize`.
  - **`applySnapshot` Set merge (D18).** `for (const id of new) seenIds.add(id)` rather than `seenIds = new Set(new)`.

- **Design details:**
  - **Data model changes:** None (all in-memory).
  - **API / IPC contract changes:**
    - `get_transcript_segments` returns `Err("use_delta_while_recording")` when called for an active meeting; frontend retries `get_transcript_segments_since(0)` on this error.
    - `recording-state` payload gains `mic_rms` and `system_rms` (continued from WI 7).
  - **Module boundaries:**
    - Rust: `live_transcript_buffer.rs`, `ipc/transcription.rs`.
    - TS: `hooks/useTranscript.ts`, `hooks/useRecording.ts` (add stable selector), `hooks/useHtmlMediaClock.ts`, `components/LiveTranscript.tsx`, `pages/SessionDetail.tsx`.
  - **Invariants:**
    - **I-8.1:** `LiveTranscriptBuffer` text is reference-counted; mutating a row's text is forbidden.
    - **I-8.2:** No IPC commands return full transcript while recording is active.
    - **I-8.3:** Hidden-tab polling is fully paused.

- **Failure modes & idempotency:** Errored snapshot fetch retried as delta within 50 ms; user sees no degradation.

- **Observability:** `live_buffer.bytes_in_use` metric (sum of Arc<str> lengths + segment overhead).

- **Test plan:**
  - **Unit:** `LiveTranscriptBuffer::push_final_segment` with 10k segments → memory increases linearly, not quadratically.
  - **Unit (RTL):** `useTranscript` with mocked visibility events — poll start/stop verified.
  - **Manual smoke:** 2-hour session; Transcript tab open; profile renders/sec drops below 5 once idle.

- **Rollout:** No flag. Single coordinated PR (Rust + TS).

- **Effort:** **L** (1 week).

- **Risks & mitigations:**
  - **Risk:** `Arc<str>` migration breaks serde-derived JSON IPC. *Mitigation:* serialise via `&str` impl.
  - **Risk:** Stable `getRowHeight` over a ref makes virtualizer stale on rapid sentence inserts. *Mitigation:* layout effect bumps a numeric `cacheVersion` dep.

---

### 5.9 Playback HTTP & token lifecycle (resolves: B10, B19, B23, B24, C19)

- **Findings addressed:**
  - **B10 (High):** Full byte-range buffered into memory.
  - **B19 (Medium):** Token registry leaks; entries never evicted.
  - **B23 (Low):** Zero-frame WAV returns duration 0 instead of error.
  - **B24 (Low):** Suffix ranges (`bytes=-N`) rejected.
  - **C19 (Low):** `playback-progress` emitted but no listener.

- **Goal / desired end state:** Audio Playback for a 60-min session uses < 8 MB of Tauri-process RAM steady-state regardless of file size or seek pattern. Tokens are time-boxed; old WAVs aren't readable forever via loopback. Zero-frame recordings surface a clear "no audio" error.

- **Approach (chosen):**
  - **Chunked streaming (B10).** Cap per-range read at 4 MB; if client requests more, clamp `end_inclusive = start + 4 MB - 1` and return `206 Partial Content`. Use `Response::from_string` + manual `Content-Range` and a `Read`-based body (`tiny_http::Response::new` with a `Box<dyn Read + Send>` from `File::open`).
  - **Token TTL + eviction (B19).** `MEDIA_REGISTRY` becomes `Mutex<HashMap<String, MediaEntry>>` where `MediaEntry { path, issued_at, last_access }`. Background task expires entries `> 1 h` since issuance or `> 5 min` since `last_access`. Also evicted on `recording-stopped` for the meeting (re-decrypt on next playback).
  - **Zero-frame error (B23).** `wav_header_duration_ms` (WI 2) returns `Err("no_audio_frames")` for zero-frame; `register_media` propagates as `PlaybackFailedEvent { code: "audio_file_empty" }`.
  - **Suffix range (B24).** Parser accepts `bytes=-N` (last N bytes).
  - **Wire `playback-progress` or drop (C19).** Audit decision: wire it. `PlaybackLoader` in `SessionDetail` already supports a `progress` prop; subscribe and render.

- **Design details:**
  - **Module boundaries:** `playback_http.rs` (streaming + TTL); `lib/playbackPath.ts` (progress listener already exists, just plug it in).
  - **Invariants:**
    - **I-9.1:** No `MEDIA_REGISTRY` entry persists beyond its TTL.
    - **I-9.2:** No single playback request allocates > 4 MB on the Rust side.

- **Failure modes & idempotency:** Token expiry mid-playback → `<audio>` element fires `error`; frontend re-fetches `register_playback_media_url`.

- **Observability:** `playback.tokens.active` gauge.

- **Test plan:**
  - **Unit:** range parser accepts suffix ranges; clamps oversized ranges.
  - **Integration:** seek across 600 MB WAV; Rust RSS doesn't grow past baseline + 8 MB.

- **Rollout:** No flag.

- **Effort:** **M** (2 days).

- **Risks & mitigations:**
  - **Risk:** Some `<audio>` implementations don't honor 4 MB clamps. *Mitigation:* configurable cap via env; test on WebView2 + WKWebView.

---

### 5.10 Speaker / transcript document integrity (resolves: B7, B8, B12, B15, B16)

- **Findings addressed:**
  - **B7 (High):** In-RAM speaker rename lost on crash. *(Already touched by WI 8 for persistence; this WI is the deeper rebuild-path fix.)*
  - **B8 (High):** `clear_and_apply_transcript_document_with_rebuild` clears `voice_profile_id` linkages during batch enhance.
  - **B12 (Medium):** `should_abort_post_processing` returns `true` on DB error.
  - **B15 (Medium):** Batch persist O(B × (L + S)) on the SQLite write thread.
  - **B16 (Medium):** `safe_meeting_tmp_prefix` collision allows cross-meeting cleanup.

- **Goal / desired end state:** Batch enhance preserves manually-confirmed `voice_profile_id` and `match_source`. Transient DB lock during finalize doesn't cancel post-processing. Batch persist for a 2-hour meeting completes in < 1 s of write-thread time.

- **Approach (chosen):**
  - **Preserve voice linkage on rebuild (B8).** Before `DELETE FROM speaker WHERE meeting_id = ?`, snapshot `(id, voice_profile_id, match_source)` for the meeting. Use `INSERT … ON CONFLICT(id) DO UPDATE` for speakers, preserving linkage columns when the new doc has no override. Materialised-view rebuilder only touches columns it owns.
  - **Abort discriminates DB error (B12).** `should_abort_post_processing` returns `false` on `Err(_)` (log warn), `true` only on `Ok(false)`. Batch + Speechmatics wait loops treat `Err` as continuable.
  - **Compute then commit (B15).** Hoist `best_speaker_id_by_live_overlap` outside the transaction; the loop becomes a pure pass over `Vec<BatchSegment>` + `Vec<LiveSegmentRef>` building a plan, then a brief transaction applies the plan. `reusable_speaker_ids` becomes `HashSet<String>`.
  - **Prefix collision (B16).** `validate_meeting_id` (introduced in WI 11) rejects non-UUID ids. `safe_meeting_tmp_prefix` becomes a no-op since input is already alphanumeric-with-`-`.

- **Design details:**
  - **Data model changes:** No schema changes. New `db::SpeakerLinkSnapshot { id, voice_profile_id: Option<String>, match_source: Option<String> }` helper.
  - **Module boundaries:** `db/mod.rs::apply_transcript_document_in_transaction`, `db/materialised_view.rs`, `meeting_abort.rs`, `batch_transcript_persist.rs`.
  - **Invariants:**
    - **I-10.1:** A manually-confirmed `match_source = 'manual'` survives batch enhance unless the new doc explicitly overrides.
    - **I-10.2:** Batch persist holds the SQLite write mutex for ≤ 200 ms p95.

- **Failure modes & idempotency:** Batch persist is idempotent on retry (plan recomputed from inputs).

- **Observability:** `batch_persist.write_duration_ms`, `batch_persist.plan_compute_ms`.

- **Test plan:**
  - **Regression:** Manually link a speaker → `voice_profile_id` survives batch enhance.
  - **Unit:** `should_abort_post_processing` returns `false` on injected DB error.

- **Rollout:** No flag.

- **Effort:** **M** (2–3 days).

- **Risks & mitigations:** Care needed in transactional ordering — voice-profile linkage rows reference speaker by id; preserve order.

---

### 5.11 IPC boundary hygiene & state machine (resolves: C5, C6, C7, C8, C10, C13, C14, C15, C16, C17, C18, C20, C21)

- **Findings addressed:**
  - **C5 (Medium):** Heartbeat is leaked `std::thread` with no abort.
  - **C6 (Medium):** `assign_speaker_name` non-transactional, TOCTOU on rename.
  - **C7 (Medium):** `meeting_id` / `encrypted_path` interpolated into URLs without percent-encoding.
  - **C8 (Medium):** `get_meeting_playback_path` mutates DB, error dropped.
  - **C10 (Medium):** No `meeting_id` validation at IPC entry.
  - **C13 (Medium):** `run_meeting_followup` silent no-op vs. `generate_summary` error — inconsistent contract.
  - **C14 (Low):** `eprintln!` on critical paths.
  - **C15 (Low):** `.unwrap()` on Mutex acquisitions.
  - **C16 (Low):** No idempotency / correlation IDs.
  - **C17 (Low):** Overly-broad `pub`.
  - **C18 (Low):** Negative cursor not clamped.
  - **C20 (Low):** Swallowed `get_speaker` errors.
  - **C21 (Nit):** Aggregated IPC nits.

- **Goal / desired end state:** Every IPC entry validates inputs, has a correlation id in logs, runs critical operations in transactions, and never panics from a poisoned mutex.

- **Approach (chosen):**
  - **`validate_meeting_id(&str) -> Result<&str, String>` helper.** UUID-shape regex. Same for `speaker_id`, `voice_profile_id`. Called at the top of every IPC command. (C10, C7 — combined with `urlencoding::encode` at URL build sites.)
  - **`update_speaker_name_and_link_in_tx` (C6).** Single DB method that runs all eight operations inside one `transaction()`. IPC `assign_speaker_name` becomes a thin wrapper.
  - **Heartbeat with shutdown flag (C5).** `Arc<AtomicBool> running` + `JoinHandle` retained. Spawn failure logged at `error!`. Coalesce: skip emit if `duration_ms == previous` (also helps C11 from WI 4).
  - **Split repoint (C8).** `repoint_recording_origin_if_local(meeting_id)` returns `Result<bool, DbError>` and logs on error. `get_meeting_playback_path` calls it but stays pure-read in its name.
  - **Consistent dedupe contract (C13).** `run_meeting_followup` returns structured `{ status: "started" | "deduped" }` to match `generate_summary`.
  - **Sweeps (C14, C15, C17, C18, C20, C21).** Apply opportunistically inside each cluster above; this WI captures the residual ones.
  - **Correlation ID (C16).** Every IPC command logs `cid={UUIDv4}` at entry. Logged through `log::*`.

- **Module boundaries:** `ipc/{recording,pipeline,transcription}.rs`, `db/mod.rs`. New `ipc/validation.rs` for `validate_*`.

- **Invariants:**
  - **I-11.1:** No IPC command takes a free-form path; either `meeting_id` shape or an enum.
  - **I-11.2:** A poisoned `Mutex` does not crash the IPC handler.

- **Observability:** Correlation IDs in every log line; `ipc.command.duration_ms` histogram per command.

- **Test plan:**
  - **Unit:** `validate_meeting_id` accepts UUID v4, rejects everything else (empty, with slash, with `..`).
  - **Unit:** `update_speaker_name_and_link_in_tx` rollback test.
  - **Integration:** Two concurrent `assign_speaker_name` calls → second sees committed state of first.

- **Rollout:** No flag. Several small PRs.

- **Effort:** **M** (3–4 days).

- **Risks & mitigations:** Adding validation rejects legacy meeting ids if any non-UUID slipped through. *Mitigation:* one-time migration to renumber legacy ids (no rows expected on `main`).

---

### 5.12 Frontend hooks, UX & accessibility (resolves: D2, D3, D8, D9, D10, D11, D13, D15, D20, D21, D22, D23)

- **Findings addressed:**
  - **D2 (High):** `start()` action wipes user-visible errors on failure.
  - **D3 (High):** `useRecording.stop()` swallows failure when `stop_recording` returns not-ok.
  - **D8 (Medium):** Scroll-handler `setScrollTopPx` runs before suppression check.
  - **D9 (Medium):** `useTranscript` partial coalescer race on rapid meeting switch.
  - **D10 (Medium):** Partial events bypass `seenIdsRef` guard.
  - **D11 (Medium):** `useSpeakers` proactive hardening.
  - **D13 (Medium):** Live transcript missing `aria-live`.
  - **D15 (Medium):** Global keyboard shortcuts steal focus.
  - **D20 (Low):** `formatTime` ignores hours past 60 min.
  - **D21 (Low):** Overlay no `aria-live`, `select-none`, hardcoded color.
  - **D22 (Low):** Home banner uses `--lumen-status-live-*` (red) for non-live errors.
  - **D23 (Low):** Aggregated UI nits.

- **Goal / desired end state:** Start/stop failures surface as both toast and inline banner. Captions are screen-reader-accessible. Live overlay theme-aware. Keyboard shortcuts scoped to the audio panel.

- **Approach (chosen):**
  - **Error policy (D2, D3).** `start`/`stop` catches set `error: humanizeError(e)` (sticky); banner has explicit `dismissError` button. Stop not-ok branch still closes overlay/Pulse windows.
  - **Scroll suppression order (D8).** Move `setScrollTopPx` after the suppression check.
  - **Coalescer re-validate (D9, D10).** Partial application reads `payload.meeting_id !== currentMeetingId` and `seenIdsRef.current.has(payload.id)` before applying.
  - **`useSpeakers` → singleton (D11).** Adopt `useSyncExternalStore` shape mirroring `useRecording`.
  - **`aria-live="polite"` (D13).** Wrap appended sentence container; hidden mirror region for screen reader if visible region uses CSS transforms.
  - **Scoped keyboard (D15).** Attach listener to the audio panel root with `tabIndex={0}`; remove window-level handler.
  - **`formatDuration` helper (D20).** New shared helper emitting `H:MM:SS` past 60 min; replace all four sites.
  - **Overlay (D21).** Drop `select-none`, add `aria-live="polite"`, replace `#0d0d14` with `var(--lumen-bg-deep)`.
  - **Home banner tokens (D22).** Switch to `--lumen-status-error-*` / `--lumen-status-warn-*`.
  - **Aggregated nits (D23).** Use `useLocation` for activeTab; `Intl.DateTimeFormat`; `passive: true` wheel listener; etc.

- **Design details:**
  - **Theming:** Verify every change in `midnight`, `eclipse`, `daybreak`.
  - **Module boundaries:** `hooks/useRecording.ts`, `hooks/useTranscript.ts`, `hooks/useSpeakers.ts`, `components/LiveTranscript.tsx`, `components/TranscriptOverlay.tsx`, `pages/Home.tsx`, `pages/SessionDetail.tsx`, `lib/format.ts` (new helper).

- **Invariants:**
  - **I-12.1:** Every start/stop failure surfaces in at least one place the user can see.
  - **I-12.2:** Every UI surface passes a daybreak readability check.

- **Test plan:**
  - **RTL:** start failure → banner present; toast present; banner dismissible.
  - **A11y:** axe-core run on Live Transcript region.
  - **Manual smoke:** all three themes; keyboard navigation through Audio Playback panel.

- **Rollout:** No flag.

- **Effort:** **M** (3–4 days).

- **Risks & mitigations:** A11y changes can change visual layout subtly; review with theme switch.

---

### 5.13 Sidecar Python hardening (resolves: E1, E2, E3, E4, E5, E6, E7, E8, E9, E10, E11, E12, E13, E14)

- **Findings addressed:** All 14 sidecar findings.

- **Goal / desired end state:** Sidecar accepts only validated inputs, caches models with a lock + token-keyed key, returns correct HTTP codes, and exposes useful health diagnostics. Dead code removed.

- **Approach (chosen):**
  - **Delete dead code (E1, E8, E13).** `apps/sidecar/lumen_ai/api/transcribe.py`, `prompts/`, `providers/` — brief 0007 §7 greenlit this. Update PyInstaller `pyproject.toml` if it references removed modules.
  - **Locked cache (E2).** `_pipeline_lock = threading.Lock()`; double-checked. Cache key `(hf_token,)` so token rotation invalidates.
  - **Correct status code (E3).** Missing file → `HTTPException(400, "audio file not found")`; remove path echo. Update test (E12).
  - **Input validation (E4).** Pydantic validators: `audio_path` must canonicalise under an allowed root (configurable, default `~/.lumen/recordings`); reject `..`, symlinks resolved before check; `.wav` extension; `num_speakers: int = Field(ge=1, le=32)`. Probe duration via `wave.open(...)`; reject > 6 h. Add `--limit-concurrency 4` to uvicorn.
  - **Narrow except (E5).** Catch `ImportError`, `RuntimeError`, `torch.cuda.OutOfMemoryError`; re-raise otherwise. Surface `speaker_embeddings_error: Optional[str]` in response.
  - **Re-enabled-safe `/transcribe` (E6).** Addressed by E1 deletion.
  - **Logger levels (E7).** Use `logger.info` for lifecycle, `logger.warning` only for actual abnormal conditions.
  - **`/diarize` async + semaphore (E9).** `async def`; `await run_in_threadpool(pipeline, audio_path)` behind `asyncio.Semaphore(1)`.
  - **Resolved cache log (E10).** Log `HF_HOME`, `HF_HUB_CACHE` at startup.
  - **Rich health (E11).** Return version, `torch_cuda`, `pyannote_loaded`. Update Rust `check_sidecar_health` deserializer (`main.rs:99-108`) to read but tolerate missing fields for back-compat.
  - **Test contract (E12).** After E3, tighten to `assert resp.status_code == 400`.
  - **`from __future__ import annotations` everywhere (E14).** Project-wide.

- **Module boundaries:** `apps/sidecar/lumen_ai/api/diarize.py`, `lumen_ai/api/__init__.py`, `lumen_ai/main.py`. Delete `transcribe.py`, `prompts/`, `providers/`.

- **Invariants:**
  - **I-13.1:** Only one pyannote inference runs at a time.
  - **I-13.2:** `/diarize` rejects paths outside the allowed root.

- **Test plan:** Pytest suite extended; sidecar smoke test with batch enhance.

- **Rollout:** Sidecar bumps its `__version__`; Rust health-check tolerates old + new shape.

- **Effort:** **M** (2–3 days).

- **Risks & mitigations:** Validation root configuration mismatch with Rust host. *Mitigation:* Rust passes `--allowed-root` CLI flag at sidecar spawn.

---

### 5.14 Cross-cutting standards sweeps (resolves: A18, B20, B25, C14, C17, D22, D23 + cross-cutting themes)

- **Findings addressed:**
  - Aggregated nits (A18, B25, C21, D23).
  - **B20 (Medium):** PII (transcript text, API keys) printed to stderr.
  - **C14 (Low):** `eprintln!` on critical paths.
  - **C17 (Low):** Overly-broad `pub`.
  - **Cross-cutting themes from audit §"Cross-cutting themes":**
    - `eprintln!` → `log::*` sweep (A18, B14, B20, C14, E7).
    - `redact_pii()` helper used at every log site interpolating free-form errors (B20, C14).
    - `.unwrap()` on `Mutex` → `parking_lot::Mutex` or `.unwrap_or_else(|p| p.into_inner())` (A18, C15).
    - `validate_meeting_id` at every IPC entry (C7, C10).
    - Bounded exponential backoff + jitter standard (B3, B11, B13, B18 — done in WI 5).
    - No malloc on audio callback (A7, A14, B6, B21 — done in WI 7/8).
    - Event ordering: emit-after-durable (C3, C11 — done in WI 4).

- **Goal / desired end state:** A new contributor can copy the patterns once and they apply everywhere.

- **Approach (chosen):**
  - **`log::*` sweep.** `rg "eprintln!\(" apps/desktop/src-tauri | wc -l` → enumerate sites; replace with `log::error!/warn!/info!` using consistent `[component] field=value` format.
  - **`redact_pii(text: &str) -> String` helper** in `apps/desktop/src-tauri/src/observability/redact.rs`. Truncates to 40 chars, replaces emails with `<email>`, scrubs `Bearer` tokens. Used at every `format!`/`log!` site interpolating user data.
  - **`safe_lock` helper.** `pub fn safe_lock<T>(m: &Mutex<T>) -> MutexGuard<T> { m.lock().unwrap_or_else(|p| p.into_inner()) }`. Drop-in replacement for `.lock().unwrap()`.
  - **`pub(crate)` downgrade.** Module-by-module, downgrade `pub fn` to `pub(crate)` unless cross-crate consumed.
  - **Lint rules.** Add to `clippy.toml`: deny `print_stdout` / `print_stderr` in `apps/desktop/src-tauri`. Add to ESLint: forbid `console.log` in src.

- **Effort:** **M** (2–3 days total across sweeps).

- **Risks & mitigations:** Mass-replace can introduce typos. *Mitigation:* `cargo check` between sweeps; small commits per module.

---

## 6. Alternatives considered (for non-obvious decisions)

| Cluster | Option A (chosen) | Option B | Why A |
|---------|-------------------|----------|-------|
| WI 1 | Mixer owns writer; finalize on join | Add a "drain barrier" CV outside the mixer | A removes the shared-`Arc<Mutex<Option<…>>>` entirely; B keeps the lock and adds another. Less surface. |
| WI 1 (A2) | Owner-thread + mpsc (Windows pattern) | `Arc<Mutex<cpal::Stream>>` with explicit lock-on-drop ordering | B still requires `unsafe impl Send`; A is type-safe. |
| WI 2 | Delete `prepare_playback` | Gate by `meeting_id` whitelist | Zero callers + identical functionality in `get_meeting_playback_path` → delete is the lowest-risk fix. |
| WI 3 | Audio-first start order | Compensating-delete on failure | Audio-first prevents the orphan rather than racing to clean it up; no cross-device tombstone push needed for never-inserted rows. |
| WI 4 | Cooperative cancel via `Notify` + emit-after-join | Move emit to a new "stop-complete" event, keep current `recording-stopped` | New event would mean a contract change for every consumer; reusing the existing event with corrected timing is less churn. |
| WI 5 | Per-meeting reconnect with 5-min cap | Indefinite reconnect | 5-min cap matches user expectations (a meeting that loses audio for 5 min likely has bigger problems). |
| WI 7 | `rtrb` SPSC ring, feature-flagged Windows-first | Replace VecDeque with `crossbeam::ArrayQueue` | rtrb is purpose-built SPSC, smaller surface, no per-slot atomic per push. ArrayQueue is MPMC overkill. |
| WI 7 | Anti-alias biquad | Switch resampler to `rubato` | `rubato` is multi-file, more deps, larger binary. Biquad is ~30 lines. |
| WI 8 | `Arc<str>` for transcript text | Interned string table | Interning has higher peak memory benefit but adds a singleton; `Arc<str>` is simpler and matches Speechmatics's "string per segment" delivery shape. |
| WI 9 | 4 MB chunked streaming | Move to `axum` + tokio file streaming | tiny_http is already vendored; switching frameworks is a bigger change for a fix. |
| WI 11 | Correlation IDs via `log` only | OpenTelemetry tracing | OTel is overkill for current diagnostic needs; log correlation suffices and can be upgraded later. |
| WI 13 | Delete dead `/transcribe` and `prompts/` | Keep but stub | Brief 0007 §7 greenlit deletion; less surface to maintain. |

## 7. Cross-cutting concerns

- **Logging & PII redaction.** Every new log site uses `redact_pii()` on free-form input. Existing sites swept in WI 14. No transcript text in error messages. API keys never leave the auth module. Lint rule denies `eprintln!`/`println!` in production crates.
- **Feature flags / kill switches.**
  - `LUMEN_SPEECHMATICS_RECONNECT_DISABLED` (env) — disables WI 5 reconnect loop.
  - `LUMEN_AUDIO_RTRB` (cargo feature, Windows-default-on) — toggles WI 7 lock-free ring.
  - `LUMEN_PLAYBACK_HTTP_MAX_CHUNK_BYTES` (env) — overrides 4 MB cap in WI 9.
- **Telemetry / metrics.** New counters (heartbeat-emitted):
  - `mixer.worker.join.duration_ms`, `mixer.tick.p99_us`, `mixer.samples_dropped`, `mixer.wall_clock_drift_ms`.
  - `playback.tokens.active`, `playback.register.duration_ms`.
  - `speechmatics.reconnects`, `speechmatics.reconnect_total_gap_ms`.
  - `batch_persist.write_duration_ms`, `batch_persist.plan_compute_ms`.
  - `live_buffer.bytes_in_use`, `live_buffer.segments`.
  - `ipc.command.duration_ms{command}`, with a `cid` label.
- **Backwards compatibility.** All event payload additions are additive (new fields optional). One contract change: `recording-state` separates `mic_rms` and `system_rms` while keeping `audio_level` for one release. `recording-finalize-failed`'s new `step` field is optional in the consumer. No persisted-schema changes.
- **Security.** WI 2 (delete `prepare_playback`), WI 11 (`validate_meeting_id`, `urlencoding::encode`), WI 13 (sidecar input validation) all reduce attack surface. No new secrets handling.
- **Performance budgets.**
  - Audio Playback open p95 ≤ 200 ms (WI 2, WI 9).
  - Transcript-tab open p95 ≤ 200 ms on 10k-segment session (WI 8).
  - Mixer worker tick p99 ≤ 5 ms (WI 7).
  - Stop-recording UX completes ≤ 1.5 s p95 (WI 1, WI 4).
- **Accessibility / theming.** WI 12 introduces `aria-live` on live regions; every UI change verified in all three themes; overlay select-none removed; hardcoded colors replaced.
- **i18n.** WI 12's `formatDuration` introduces an `Intl.DurationFormat` fallback. No new user-visible strings beyond status badges (kept short for translation).

## 8. Sequencing & dependencies

```mermaid
flowchart TD
  WI1[WI 1 — Audio soundness] --> WI4[WI 4 — Stop flow + events]
  WI1 --> WI7[WI 7 — WASAPI / cross-plat audio]
  WI2[WI 2 — Playback IPC] --> WI9[WI 9 — Playback HTTP]
  WI3[WI 3 — Finalize integrity] --> WI4
  WI3 --> WI10[WI 10 — Speaker/doc integrity]
  WI4 --> WI8[WI 8 — Long-session perf]
  WI5[WI 5 — Speechmatics reliability] --> WI8
  WI6[WI 6 — Audio failure visibility]
  WI11[WI 11 — IPC hygiene] --> WI10
  WI11 --> WI6
  WI12[WI 12 — Frontend UX]
  WI13[WI 13 — Sidecar]
  WI14[WI 14 — Cross-cutting sweeps]
  WI8 --> WI14
  WI11 --> WI14
```

**Critical path (Phase 1):** WI 1 → WI 4 → WI 8. WI 2 in parallel (no dep). WI 3 → WI 10 in parallel. WI 5, WI 6, WI 7 mostly parallel after WI 1.

**Candidate landing order (rough sizes):**

| Order | Work item | Effort | PR size | Phase |
|-------|-----------|--------|---------|-------|
| 1 | WI 2 — Playback IPC: security + freeze | S | ~400 LoC | 1 |
| 2 | WI 1 — Audio capture soundness & finalize race | M | ~600 LoC | 1 |
| 3 | WI 3 — Finalize transactional integrity | M | ~700 LoC | 1 |
| 4 | WI 4 — Stop flow + event ordering | M | ~500 LoC | 1 |
| 5 | WI 5 — Speechmatics live + batch reliability | M–L | ~900 LoC | 1 |
| 6 | WI 6 — Audio failure visibility & device hot-unplug | M–L | ~700 LoC | 1 |
| 7 | WI 8 — Long-session perf & live buffer | L | ~1200 LoC | 1 |
| 8 | WI 11 — IPC boundary hygiene | M | ~600 LoC | 1 |
| 9 | WI 9 — Playback HTTP & token lifecycle | M | ~500 LoC | 2 |
| 10 | WI 10 — Speaker / transcript document integrity | M | ~600 LoC | 2 |
| 11 | WI 7 — WASAPI / cross-platform audio correctness | L | ~1500 LoC | 2 |
| 12 | WI 12 — Frontend hooks, UX & accessibility | M | ~700 LoC | 2 |
| 13 | WI 13 — Sidecar Python hardening | M | ~600 LoC | 2 |
| 14 | WI 14 — Cross-cutting sweeps | M | ~800 LoC | 2 |

**Estimated total effort:** ~30–40 engineer-days (6–8 weeks for one engineer; 3–4 weeks with two working in parallel).

Deviates from audit's "Suggested fix order" only in that **WI 2 lands first** (smallest + Critical + zero-coupling) before WI 1, because WI 2 unblocks the user-visible playback freeze immediately while WI 1's refactor is reviewed.

## 9. Migration & rollback

| Change | Forward migration | Verification | Rollback |
|--------|-------------------|--------------|----------|
| WI 1 (writer ownership) | Code-only; in-process | Stop a long session, assert no `writer Arc still held` panic in stderr; mixer-tick metric green | Revert PR; no persisted state |
| WI 2 (delete `prepare_playback`) | Code-only | `grep` zero callers post-merge | Revert PR; one-line change |
| WI 3 (transactional finalize) | Code-only; DB migration unneeded | Existing meetings in `status=recording` continue to be re-finalised on next stop (idempotent); no half-finalized rows after stress test | Revert PR; behaviour reverts to "swallow errors and continue" (acknowledged buggy but stable) |
| WI 5 (Speechmatics reconnect) | Code-only; env flag for emergency disable | Manual Wi-Fi-off test | Flip `LUMEN_SPEECHMATICS_RECONNECT_DISABLED=1`; restart |
| WI 7 (rtrb feature) | Cargo feature flag, Windows-default-on | Profile audio CPU on Win11 reference machine | `cargo build --no-default-features` rolls back to Mutex |
| WI 8 (`Arc<str>` migration) | Code-only; in-memory representation only | Memory profile on 2-hour session | Revert PR |
| WI 13 (sidecar version bump) | Sidecar packaged with each Lumen release; Rust health-check tolerates old + new shape | Sidecar `/health` returns new fields after bump | Old sidecar (no `version` field in health) still works thanks to tolerant deserializer |

**Not rollback-safe:** None. No persisted schema changes in this plan. All changes are code-only and revertable by reverting the PR.

## 10. Acceptance criteria

A reviewer can call the plan complete when:

- [ ] **WI 1:** Long-session stop completes < 1.5 s p95 on Windows reference machine; no `writer Arc still held` panic in 100 consecutive stop tests; Miri passes for `audio::mixer::*`.
- [ ] **WI 1 (A2):** `cargo clippy --target x86_64-unknown-linux-gnu -- -D unsafe_impl_send` passes; ALSA stress test (1000 start/stop cycles) doesn't crash.
- [ ] **WI 2 (B1, C2):** `rg "prepare_playback"` returns zero matches in `apps/desktop/src-tauri/src` post-merge. Renderer cannot decrypt arbitrary paths (penetration test passes).
- [ ] **WI 2 (B2):** `register_playback_media_url` returns < 50 ms for 660 MB WAV; Audio Playback open < 200 ms p95.
- [ ] **WI 3 (B4, C1, C9):** Stress test (100 double-clicks of record button) leaves zero orphan rows in `meeting` or `recording` tables. Forced finalize failure leaves zero plaintext WAVs on disk.
- [ ] **WI 4 (B5, C3):** Stop-restart within 500 ms doesn't flip new session's UI to idle. Trailing transcript words present in 100 consecutive stop tests.
- [ ] **WI 5 (B3, B11):** Live captions resume within 3 s of 2-s Wi-Fi blip on a 60-min session.
- [ ] **WI 6 (A3, A4, A5):** Mic hot-unplug produces `recording-degraded` banner within 1 s; no silent partial recordings.
- [ ] **WI 7 (A6):** WASAPI loopback passes `cargo test --release` on Windows-on-ARM emulation; subformat assertion catches non-float endpoints.
- [ ] **WI 8 (B6, D1):** 2-hour session memory steady-state ≤ 80 MB for live buffer; no leaked Tauri event listeners after 50 tab navigations.
- [ ] **WI 9 (B10):** Tauri process RSS doesn't grow > 8 MB above baseline during full playback of 60-min session.
- [ ] **WI 10 (B8):** Regression test passes: manually-confirmed `voice_profile_id` survives batch enhance.
- [ ] **WI 11 (C7, C10):** `validate_meeting_id` rejects non-UUID; URL-injection regression test passes.
- [ ] **WI 12 (D13):** Axe-core passes on Live Transcript region (no violations).
- [ ] **WI 13 (E1, E4):** Sidecar `/diarize` rejects paths outside allowed root; deleted `transcribe.py`.
- [ ] **WI 14:** `rg "eprintln!" apps/desktop/src-tauri/src | wc -l == 0` for non-test files.
- [ ] **Cross-cutting:** All UI changes verified in `midnight`, `eclipse`, `daybreak`.
- [ ] **No regression:** Existing 100-test recording smoke suite passes; brief 0011/0012 perf budgets not regressed.
- [ ] **Diagnostics panel** reports `mixer.tick.p99_us`, `live_buffer.bytes_in_use`, `playback.tokens.active`.

## 11. Open questions

1. **WI 1 — A2 alternative validation.** Can we ship `unsafe impl Send` with an `assert_eq!(thread_id, owner_thread_id)` runtime check in Drop as a less-invasive alternative? Resolves to: probably no, because the runtime assert can fire too late (after the Drop has already touched the ALSA handle). Defer to PR review.
2. **WI 5 — Speechmatics reconnect ordering.** Should the reconnect attempt include a fresh handshake or attempt to resume? Speechmatics live API does not document resume; assume fresh handshake. Confirm with Speechmatics support if costs spike.
3. **WI 6 — Hot-unplug auto-recovery.** Should the app auto-reopen to the new default mic, or just warn? Plan defers auto-reopen to follow-up; if user testing shows it's a major pain point, escalate.
4. **WI 7 — rtrb vs ringbuf.** Both are mature. `rtrb` is SPSC-only (matches our shape), `ringbuf` supports SPSC + MPMC. Defaulting to `rtrb` for simpler API; revisit if we need multiple producers.
5. **WI 8 — `Arc<str>` impact on serde.** Tauri v2's serde-derive should handle `Arc<str>` via `Serialize for str`. Verify in PR; if not, swap to a custom impl.
6. **WI 13 — Sidecar `--allowed-root`.** Rust host needs to pass the runtime user data dir. Confirm the existing sidecar spawn command supports CLI args (likely yes via `Command::args`).
7. **Phase 1 / Phase 2 split discipline.** This plan recommends 8 work items in Phase 1. If Phase 1 lands faster than 4 weeks, opportunistically pull WI 9 / WI 11 forward. If slower, defer WI 6's hot-unplug detection to Phase 2.
8. **Test fixtures.** WI 8's transcript performance test needs a 10k-segment fixture. Generate synthetically vs. use a real meeting transcript? Plan defers to fixture-generation script in WI 8 PR.

## 12. Follow-ups (post-plan, post-merge)

- **Brief 0010 (speaker identification) audit pass.** WI 10 fixes B8 but doesn't address the full voice-matching pipeline reliability.
- **Sync layer audit.** `sync/**` recording-relevant interactions touched here (B8, B9) hint at a broader sync audit.
- **Audio auto-recovery to new default mic on hot-unplug** (deferred from WI 6 by O3).
- **Migrate macOS / Linux audio to lock-free ring** (deferred from WI 7 to Phase 2+ after Windows is validated).
- **Speechmatics-resume via session id** if/when the API supports it.
- **OpenTelemetry tracing** for correlation IDs (deferred from WI 11 alternative).
- **`aria-live` user-toggleable verbosity** (terse vs verbose announcement).
- **PyInstaller bundle audit** after WI 13 deletes dead modules — re-check `apps/sidecar/lumen.spec` / equivalent.

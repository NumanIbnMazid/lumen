# Brief 0011 — Long-session responsiveness

## User story

As a user recording long sessions (30–120 min), I want the app to stay responsive
when I stop a recording and when I open Audio Playback, Transcript, or Echo for an
existing long session — without multi-second freezes or mouse-loading cursor.

## Symptoms (user-reported)

1. **Pulse → Stop** on a long recording: app freezes / shows OS busy cursor for
   several seconds, sometimes > 30s, before it returns to "Stopped".
2. **Session Detail → Audio Playback** on a long session: same multi-second freeze
   when entering the tab.
3. **Session Detail → Transcript (Echo)** on a long session: same multi-second freeze.
4. **Echo tab** scrolling glitches / is not smooth on long sessions.
5. **Audio Playback**: transcript should render immediately if it is ready,
   independent of whether audio has loaded.

## Diagnosis

### Symptom 1 (Pulse Stop)
`stop_recording` is a **sync** Tauri command running on the sync-command worker
pool. Inside, `handle.stop()` calls `crypto::encrypt_file`, which:

- `std::fs::read(src)` — reads the **entire** WAV into memory,
- `cipher.encrypt(nonce, plaintext.as_slice())` — AES-256-GCM in one shot,
- writes the ciphertext back to disk.

For a 60-min stereo recording this is hundreds of MB of CPU-bound AES work on the
IPC thread. The frontend `await`s this. Sync command pool starvation (per
`docs/guides/01-DEVELOPER_GUIDE.md` §12.2) makes the rest of the UI feel frozen.

### Symptom 2 (Audio Playback open)
`get_meeting_playback_path` calls `crypto::decrypt_to_temp` → `decrypt_file`,
which performs the same full-file-in-memory pattern (`fs::read` + decrypt + write).
No cache, so re-opening the tab decrypts again. All on the IPC worker.

### Symptom 3 + 4 (Transcript / Echo open and scroll)
`useTranscript` polls `get_transcript_segments` **every 350 ms** forever, returns
the **entire** transcript every time, normalizes it, deep-equality-checks each
row, and on any change re-runs `groupIntoSentences` over all segments.
`LiveTranscript` renders **every** sentence as a DOM node — no virtualization.
At 2000+ sentences this blocks paint and produces scroll jank.

### Symptom 5 (Playback transcript gated on audio)
`PlaybackTab` does render the transcript section independently of `loading`, but
the decrypt blocks the same sync IPC worker pool the transcript query uses, so
the user perceives both as stuck. Decoupling decrypt onto a background thread
removes the contention.

## Design

### A) Two-phase stop (Rust)

- Split `RecordingHandle::stop` into:
  - `stop_capture()` — join audio threads + finalize WAV writer + return
    `(meeting_id, wav_path, duration_ms)`. Fast; no encryption.
  - `finalize_encryption(meeting_id, wav_path) -> (encrypted_path)` — the AES
    encrypt step, intended for a background thread.
- New IPC behavior: `stop_recording` runs `stop_capture` synchronously (returns
  immediately to the frontend with `{ meetingId, durationMs }`) and spawns a
  worker thread that runs `finalize_encryption` + the three `db.finish_*` writes
  + `auto_title_meeting`, then emits `recording-finalized`
  `{ meetingId, encryptedPath, durationMs }`.
- Existing `recording-stopped` event still fires immediately after capture stop,
  preserving its current "UI may switch out of recording state" contract.
- Frontend `useRecording.stop()` becomes non-blocking. A new listener for
  `recording-finalized` kicks off `run_meeting_followup` with the encrypted path
  and emits the `encryptedPath` into UI state.

### B) Background decrypt + cache (Rust)

- Add an in-process `PlaybackPathCache` keyed by `meeting_id`:
  `(encrypted_file_mtime, plaintext_temp_path)`. On hit, return the cached path
  iff the encrypted file's mtime is unchanged AND the temp file still exists.
- `get_meeting_playback_path`:
  - On cache hit, return the cached path immediately.
  - On miss, spawn a background thread to decrypt, return `null` immediately,
    emit `playback-ready` `{ meetingId, path }` when done.
- `recording-stopped` and `recording-finalized` invalidate the cache entry for
  that `meeting_id` (already done via `playbackPathCache.delete` on frontend;
  also do it server-side to be consistent).

### C) Smart transcript polling (frontend)

`useTranscript`:
- Always listen for `transcript-segment` / `transcript-partial` /
  `speaker-updated` events.
- Replace the constant 350 ms poll with adaptive polling:
  - While recording is **active for this meeting**: poll every 500 ms.
  - Otherwise: poll on visibility change + focus + a slow safety-net interval
    (5 s) only while the tab is visible.
- Short-circuit `applySnapshot` when the new rows array length matches the
  current `seenIds` size (length-equal fast path) before the per-row check.

### D) Windowed sentence rendering (frontend)

Add a lightweight, dependency-free virtualizer to `LiveTranscript`:
- Below ~200 sentences, render the existing simple list path (no risk to
  active-line scrolling).
- Above that threshold: measure rendered row heights on the fly, keep an
  estimated average height (default 56 px). Render only sentences whose
  estimated `top` is within `[scrollTop − overscan, scrollTop + viewport +
  overscan]` (overscan ≈ 1.5× viewport). Use a top/bottom spacer to maintain
  scroll height.
- Preserve current behaviors:
  - Stick-to-bottom for live tail (when `atBottom === true`).
  - Scroll-into-view for the active playback sentence (`activeLineRef`).
  - `onSeek` click-through and inline speaker editing.

### E) Decouple transcript from audio loading (frontend)

`PlaybackTab`:
- Render `<LiveTranscript>` unconditionally (it manages its own loading via
  `useTranscript`).
- Confine the "Preparing audio…" message to the player card.
- Treat `audioSrc === null && !loading` as a soft state: keep the transcript and
  the play card visible; show a small "Audio still finalizing — retry"
  affordance.

## Out of scope (defer)

- Replacing AES-256-GCM with a streaming AEAD (format change).
- Server-side incremental transcript fetch (`since_id`).
- Video Playback tab (placeholder).
- Switching to an external virtualizer dependency (`react-window` /
  `@tanstack/react-virtual`) — the dependency policy
  (`docs/06-MAAGS.md` §6) prefers writing < 100 LOC ourselves first.

## Risks

- **`stop_recording` contract change.** Existing callers
  (`useRecording.stop`) currently use `path` from the response to call
  `run_meeting_followup`. Migration: `stop_recording` no longer returns `path`;
  the followup is triggered from the `recording-finalized` listener. Verify no
  other site consumes the path field.
- **Decrypt cache staleness.** Re-encryption after post-meeting batch must
  invalidate the cache. Mtime comparison + invalidation on
  `recording-stopped` / `recording-finalized` covers this.
- **Virtualization regression for active-line scrolling.** Active-line
  `scrollIntoView` must still work when the row is currently inside the
  windowed range; on out-of-window, scroll to estimated position then re-anchor
  after the row mounts.

## Acceptance criteria

- [ ] Stopping a 60-min recording on Pulse: UI status flips to "Stopped" in
      ≤ 500 ms; encryption + DB finalize happen on a background thread; followup
      pipeline still runs after `recording-finalized`.
- [ ] Opening Audio Playback on a 60-min session: header/tabs/transcript section
      are interactive within ≤ 200 ms; the audio card shows "Preparing audio…"
      while decrypt runs; second open is instant (cached).
- [ ] Opening Transcript / Echo on a 60-min, 2000-sentence session: first paint
      ≤ 300 ms; scrolling stays smooth (no main-thread stalls > 50 ms).
- [ ] Audio Playback transcript appears immediately on tab open, even before
      audio has loaded.
- [ ] No regressions in: stick-to-bottom live transcript, click-to-seek,
      sentence speaker rename, active-line karaoke highlight.

## Implementation plan (vertical slices)

1. **Rust** — split `RecordingHandle::stop`; two-phase `stop_recording` IPC;
   emit `recording-finalized`. Unit test for the split.
2. **Rust** — `PlaybackPathCache` + background decrypt; emit `playback-ready`;
   invalidate on stop / finalize.
3. **Frontend** — `useRecording`: stop becomes fast-return; new listener for
   `recording-finalized` runs followup.
4. **Frontend** — `useTranscript`: adaptive polling + length fast-path.
5. **Frontend** — `LiveTranscript`: virtualizer for > 200 sentences (utility
   module + tests).
6. **Frontend** — `PlaybackTab`: render transcript outside the audio loading
   ternary; handle `playback-ready` event for delayed audio.
7. **Tests** — Vitest for virtualizer math + transcript polling gating; Rust
   `cargo test` for cache mtime invalidation.

## Touches

- `apps/desktop/src-tauri/src/audio/mod.rs`
- `apps/desktop/src-tauri/src/ipc/recording.rs`
- `apps/desktop/src-tauri/src/ipc/pipeline.rs`
- `apps/desktop/src-tauri/src/crypto/mod.rs` (cache module)
- `apps/desktop/src-tauri/src/main.rs` (IPC registration if new commands)
- `apps/desktop/src/hooks/useRecording.ts`
- `apps/desktop/src/hooks/useTranscript.ts`
- `apps/desktop/src/components/LiveTranscript.tsx`
- `apps/desktop/src/pages/SessionDetail.tsx`
- `apps/desktop/src/lib/transcriptVirtualizer.ts` (new)
- `apps/desktop/src/lib/transcriptVirtualizer.test.ts` (new)
- `PROGRESS.md`, `CHANGELOG.md`

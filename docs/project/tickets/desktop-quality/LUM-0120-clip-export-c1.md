# LUM-0120 — Meeting clips C1: local clip export

**Status:** Done
**Track:** desktop-quality
**Priority:** P2
**Owner:** Claude (loopdriver)
**Created:** 2026-07-26
**Issue:** #157
**Related:** LUM-0047 (requirements: `docs/project/research/meeting-clips-requirements-2026-07-25.md`),
LUM-0053 (highlights are the eventual clip source), `apps/desktop/src-tauri/src/audio/wav_slice.rs`

## Scope (per the approved C1 requirements)

- **Backend (THIS ticket's first leg — landed):** `export_clip` IPC command — padded/validated
  bounds (±2 s, clamp ≥0, ≤10 min), deliberate decrypt via the existing playback crypto path, slice
  via `extract_wav_range_ms`, audited `export_log` row with new `'clip'` kind + `'wav'` format
  (SCHEMA CHECK widened; guarded recreate migration for existing DBs, LUM-0084 pattern).
- **UI (next leg):** transcript-selection / highlight action → save dialog → `export_clip`; "Copy
  moment" text affordance.
- Out of scope: cloud share links (C2 — owner-gated on retention/permissions).

## Acceptance criteria
- [x] Bounds math unit-tested (pad, clamp, inverted/negative/marathon rejection, 10-min boundary).
- [x] `export_log` accepts `'clip'`/`'wav'` on fresh DBs AND via migration preserving legacy rows.
- [x] Rust suite + fmt green.
- [x] UI affordance + browser-verified flow (per-row export icon on completed review-transcript rows; verified in mock mode: 10 rows rendered the control, click exercises the dialog flow, zero console errors).
- [ ] Manual smoke: export and play a clip from a registered public-labelled QA session.

## Notes / updates
- 2026-07-26 — Backend leg landed on `feat/lum-0120-clip-export`; UI leg queued next.
- 2026-07-26 — **UI leg landed → In Review.** Per-row export icon (review mode only, memo-stable callback threading), errors surface via the standard `invokeWithFeedback` dialog. Remaining: owner smoke — export a clip from a real session and play the WAV.
- 2026-07-26 — **Owner approved on PR #156 + commissioned full-audio export.** Added `export_audio` (decrypt whole recording → WAV, `export_log` kind `'audio'` + widened guarded migration incl. clip-only-shape upgrade), Export Audio button on the Audio Playback tab header (double-dispatch latch, hidden while live), honest mock playback-failure card. Browser-verified; desktop 820/821, Rust 690/690. Merging per owner instruction (CI skipped — billing).
- 2026-07-26 — **Done.** Owner smoke passed ("Working"); full-audio export delivered on the same PR; merged as `799c145` (PR #156, CI skipped per owner — billing).

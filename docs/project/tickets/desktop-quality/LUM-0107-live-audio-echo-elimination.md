# LUM-0107 — Eliminate duplicated / echoing live-capture audio

**Status:** Ready
**Track:** desktop-quality
**Priority:** P0
**Owner:** Codex
**Created:** 2026-07-16
**Updated:** 2026-09-26
**Issue:** #140
**Related:** LUM-0090, LUM-0101, LUM-0103

## Problem

Users intermittently hear repeated or echoing audio during live meetings. Lumen mixes microphone and
system-loopback capture, so the same voice can reach the output through both paths with real acoustic
delay. The existing duplicate suppression only compares sub-millisecond alignment and can miss normal
speaker-to-microphone delays.

## Goals

- Prevent duplicate mic + system-loopback speech from reaching the recording and STT uplink.
- Preserve genuinely distinct simultaneous mic and remote meeting speech.
- Provide deterministic regression coverage for delayed duplicate audio.

## Non-goals

- Full acoustic echo cancellation for arbitrary room impulse responses.
- Muting or controlling a third-party meeting app.

## Scope

### In scope

- Delayed duplicate correlation detection and smooth suppression in the live mixer.
- Unit tests that exercise the realistic delayed-echo path.
- Native replay verification with system audio enabled.

### Out of scope

- Soniox finalization latency, tracked in LUM-0090.
- Speaker identity clustering changes, tracked in LUM-0103.

## Implementation plan

- `apps/desktop/src-tauri/src/audio/mixer.rs` — extend duplicate-path detection to a bounded
  acoustic-delay search and add precision guards.
- `apps/desktop/src-tauri/src/audio/mixer.rs` tests — reproduce a delayed duplicate and ensure
  unrelated speech is not attenuated.

## Data model / migrations

None.

## Acceptance criteria

- [x] A 10–80 ms delayed duplicate is materially attenuated before it reaches the output ring.
- [x] Uncorrelated simultaneous sources remain at normal gain.
- [ ] No backlog or timeline regression under a native system-audio replay.

## Verification

- [x] Focused mixer unit tests.
- [ ] Native labelled-audio replay with system-audio capture enabled.

## Risks / edge cases

- Delayed remote speech can coincidentally resemble local speech; use a high correlation threshold and
  bounded smoothing so uncertain matches remain unaltered.

## Notes / updates

- 2026-07-16 — Ticket opened from owner live-meeting report. Baseline investigation in progress.
- 2026-07-16 — Added an 80 ms cross-tick microphone history to the shared Rust mixer and
  tests for 40 ms in-chunk and cross-tick loopback plus unrelated simultaneous sources. All
  three tests pass. The mixer is shared by macOS, Windows, and Linux; native system-capture
  adapters remain platform-specific. A physical-device system-audio replay remains the final gate.

## Board sync — 2026-09-26

Ready: Nobody is working on this now, so it moves out of In Progress. An audio-mixer echo bug, not a diarization bug; 2 of 3 boxes done, one native verification step remains, untouched 2+ months

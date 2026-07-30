# LUM-0151 — Transcript recovery is implemented in Rust and unreachable from the product

**Status:** In Progress
**Track:** desktop-quality
**Priority:** P0
**Owner:** Unassigned
**Created:** 2026-07-29
**Updated:** 2026-07-30
**Issue:** #192
**Related:** LUM-0090, LUM-0144, LUM-0148, LUM-0152

## Problem

The native `retranscribe_meeting` and `meeting_recovery_status` commands existed
without a frontend caller. A session with a recoverable recording and no
transcript therefore showed only “No transcript available.”

## Fix

- `meetingRecovery.ts` owns the pure recovery decision and copy.
- `SessionRecoveryAction.tsx` exposes status, recovery, confirmation, and
  lifecycle handling.
- `LiveTranscript.tsx` renders the action in the empty state.

Recovery with zero lines does not require confirmation. Reprocessing existing
lines requires confirmation and states that it replaces content and consumes
transcription allowance. Unknown blocked reasons degrade to an honest generic
explanation.

## Acceptance criteria

- [x] A zero-transcript synthetic session with registered audio offers recovery.
- [x] Reprocess and recovery paths have distinct confirmation behavior.
- [x] Blocked reasons remain visible.
- [x] Component and decision-layer tests cover success, refusal, and refresh.
- [ ] Final-SHA desktop verification uses an isolated QA account and a
      public-labelled or synthetic recording.
- [ ] Refusal copy names a known reason rather than a generic failure.

## Verification procedure

Create an isolated QA data root, import a registered fixture, stop the local
token service before capture so audio persists without live captions, restore
the service, open Transcript, select “Transcribe from saved audio,” and confirm
that the first line appears and the stale failure banner clears. Do not use a
personal database or private recording.

# LUM-0293 — Stop the grid's discarded work while the live attributor owns rows

**Status:** Todo
**Issue:** #426
**Created:** 2026-09-26
**Updated:** 2026-09-26
**Landed:**
**Owner:** Numan Ibn Mazid
**Track:** desktop-quality
**Priority:** P2
**Type:** chore
**Related:** LUM-0287

## Problem

When the live row attributor owns row speakers (the default local mode, LUM-0287), the older 4-second grid keeps running because turn membership still reads its timeline. Two of its lanes still do full work whose result is now thrown away: source-correction audio crops, and Soniox boundary inference and planning (every plan it tries to commit is refused). Per-context recognition and its roster refresh already stop (LUM-0287). The reader sees nothing, but it costs CPU during every recording, on top of the attributor's own passes.

## Goals

Do not start grid lanes whose output is discarded while the live attributor owns rows, keeping the turn timeline the attributor still relies on.

## Scope

### In scope
- Source-correction audio crops and Soniox boundary inference and planning while the attributor owns rows.

### Out of scope
- Removing the grid; changing how turns are formed (LUM-0292).

## Plan

- `apps/desktop/src-tauri/src/speaker_engine/embedding_worker.rs`: skip source-correction crops when `grid_row_writers_retired()`.
- `apps/desktop/src-tauri/src/live_transcript_buffer.rs` and `soniox.rs`: do not admit boundary-inference jobs while retired (the `live-paced` harness leg already asserts that none of its commits lands).

## Acceptance criteria

1. With the attributor on, the harness legs show zero boundary-plan jobs admitted and zero source crops, and unchanged row results.
2. With the attributor off (`LUMEN_LIVE_ROW_ATTRIBUTION=0`), every grid lane runs as before.
3. Measured CPU per minute of recording falls in a release build.

## Verification

Speaker-harness legs with and without `LUMEN_LIVE_REPLAY_ROW_ATTRIBUTION=1`; focused Rust suites; a release-build timing comparison.

## Notes

2026-09-26 — Opened from the independent review of LUM-0287 (finding 12). Capabilities: none selected yet.

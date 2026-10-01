# LUM-0313 — The speaker harness gives one verdict on Linux and macOS

**Status:** In Progress
**Issue:** #476
**Created:** 2026-10-01
**Updated:** 2026-10-01
**Landed:**
**Owner:** Numan Ibn Mazid
**Track:** desktop-quality
**Priority:** P1
**Type:** test
**Related:** LUM-0282, LUM-0286, LUM-0285, LUM-0119, LUM-0311

## Problem

Hosted CI runs again since 2026-10-01, and the speaker harness (the check that replays labelled
meetings through the speaker engine) fails on Linux on main. On the "dominant 24k VoIP" meeting
shape (one voice holding most of the call, four brief voices over a degraded call leg) one of 35
lines is left unnamed: its voice was heard but sat too close between two speakers to be placed
(`row_ambiguous`), and the gate allows no unnamed line. The same code passes on macOS.

Main (commit 2e9f2226) and PR #474 give identical results on all six shapes, line for line, in
three Linux runs, so the failure is deterministic and older than #474.

This gate has never passed on Linux. The shape was added on 2026-09-04 and the no-unnamed ceiling
on 2026-09-26, both while hosted CI was blocked by billing; the harness last ran on Linux on
2026-09-03. Every speaker-engine change since then was checked on macOS only.

The likely cause is the test audio, not the engine. The VoIP shapes are made at test time by
encoding the far-end voices with the machine's own Opus library
(`scripts/der-meeting-turn-benchmark.sh`, ffmpeg with libopus). CI's Ubuntu 24.04 has ffmpeg 6.1
with libopus 1.4; the development Mac has ffmpeg 9.0.1 with a newer libopus. Two encoder versions
make two different recordings, so the two platforms would be scoring different audio. Not yet
proven.

## User impact

Nothing changes on macOS today. But while this check is red, no speaker-engine change can merge
with every check green, and a check that gives two verdicts for one commit cannot be trusted to
catch a real regression on either platform.

## Goals

- Find out, with evidence, why the two platforms disagree.
- One verdict per commit on every platform, with the gate exactly as strict as it is today.

## Scope

### In scope

- A checksum of every meeting the harness renders, on both platforms, and the detail of each
  unnamed line (which line, its two closest speakers and the margin between them) printed beside
  the detail the harness already prints for a wrong line.
- Swapping the audio: the Linux-rendered meeting scored on macOS (and the reverse if needed), which
  separates "different audio" from "different arithmetic".
- The fix the evidence supports, for example rendering the VoIP shapes once and pinning them by
  checksum, or fixing the engine if the arithmetic differs.

### Out of scope

- Loosening any ceiling of the gate so that it passes.
- Re-running CI on the commits merged on local evidence (LUM-0282).

## Plan

1. Add the checksums and the unnamed-line detail; run the row-anchored leg on macOS and on hosted
   Linux (a workflow dispatch on this branch).
2. Swap the audio across platforms.
3. Choose and build the fix; the harness passes on hosted Linux and on macOS at the same commit.

## Acceptance criteria

1. The cause is recorded here with evidence.
2. The speaker harness passes on hosted Linux CI and on macOS at the same commit, with every
   ceiling unchanged.
3. The harness log says enough about an unnamed line to diagnose it without a rerun.

## Verification

Hosted "Speaker harness" runs on this branch; `scripts/speaker-harness.sh rows` on macOS;
`pnpm tickets:issues`, `pnpm tickets:check` and `pnpm privacy:check`; an independent review before
merge.

## Notes

2026-10-01 — Found while resuming LUM-0311: the hosted speaker harness failed on PR #474, and the
same workflow dispatched on main (run 36868687159) failed identically. Capabilities: the catalog
lists skills (engineering, design, code review and others); this is measurement and harness work
done in place, so no skill or extra agent changes it; an independent reviewer (a separate agent)
before merge.

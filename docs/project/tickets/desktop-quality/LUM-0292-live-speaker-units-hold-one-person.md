# LUM-0292 — Live speaker units that hold one person each

**Status:** Todo
**Issue:** #425
**Created:** 2026-09-26
**Updated:** 2026-09-26
**Landed:**
**Owner:** Numan Ibn Mazid
**Track:** desktop-quality
**Priority:** P1
**Type:** bug
**Related:** LUM-0287 (the live row attributor this builds on), LUM-0133 (splitting a line that holds two people), LUM-0286

## Problem

The live row attributor (LUM-0287) decides who spoke each transcript turn from that turn's own audio. Two measured limits remain, both about what a "turn" contains:

- **Turn grouping depends on timing.** A live turn is the set of lines that share a turn key, and turn keys still come from the older 4-second grid, whose timing varies from run to run. On the paid Speechmatics leg the vendor sent identical lines in six runs, yet the saved result ranged from 85.2% to 90.9% of known-speaker time named correctly, and one run showed an unenrolled person under an enrolled person's name. Same audio, same code, different answer: a stability problem the reader cannot see or fix.
- **A line or turn that holds two people gets one name.** On the natural AMI meeting about 16% of the speech inside vendor lines belongs to a second person, so one name per line tops out near 84%. On Speechmatics this is most of the wrong names (wrong share 16–17% with enrolled voices).

## Goals

Live speaker units that hold one person each, formed independently of the grid's timing, so the same audio gets the same answer every time and a unit never joins two people's lines.

## Scope

### In scope
- Unit boundaries from evidence that does not depend on timing: for example local speaker-change detection (the pyannote segmentation model the pipeline already ships) inside a turn, and vendor speaker-label changes as a hint, never as authority.
- The same rules at Stop, so the saved view keeps matching the live view.

### Out of scope
- Splitting a single line that holds two people into two owners: LUM-0133 owns that, and this ticket is its prerequisite on the live path.
- Vendor-labelled diarization mode; new models; relaxing thresholds to raise scores.

## Plan

- `apps/desktop/src-tauri/src/speaker_engine/live_rows/runtime.rs` (`Session::commit`): unit boundaries from local change evidence rather than turn keys alone.
- `apps/desktop/src-tauri/src/speaker_engine/live_rows.rs`: per-unit separations fed to `row_attribution::attribute_observations` (the offline replay already supports `LUMEN_LRA_SEPARATIONS=1`).
- Measurement: add a per-line change scorer to `scripts/transcription-qa/` (with its test) that reads a reliability capture and reports, per line, a name replaced by another name, a name withdrawn, and whether each change was a correction or a regression against the reference speakers. The LUM-0287 counts came from a local prototype of exactly this.

## Acceptance criteria

1. Paid Speechmatics held-out leg: three runs of the same code differ by at most 2 points of correctly named known-speaker time, and no run shows the unenrolled control voice under an enrolled name for more than 1 s.
2. AMI ES2004a through the real buffer, enrolled library: no unit spans two reference speakers by more than 0.5 s where the vendor's lines do not, and the correct share does not fall on any vendor.
3. No regression on the speaker-harness legs (`live`, `dominant-live`, `conference`, `single-turn`, `live-paced`) or on the Soniox and ElevenLabs paid legs.
4. Saved view equals the live view at Stop.

## Verification

`LUMEN_LIVE_REPLAY_ROW_ATTRIBUTION=1 bash scripts/speaker-harness.sh <leg>` for each leg; AMI through `captured_live_local_first_replay`; paid legs through `live_vendor_reliability` scored by `scripts/transcription-qa/score-speaker-reliability.mjs`; focused and full Rust suites; independent review.

## Notes

2026-09-26 — Opened from the LUM-0287 measurements. Capabilities: none selected yet; the work will need an implementer plus an independent reviewer, as LUM-0287 used.

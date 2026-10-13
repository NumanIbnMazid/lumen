# LUM-0331: The saved speaker pass reads a long recording in pieces

**Status:** Todo
**Issue:** #533
**Created:** 2026-10-11
**Updated:** 2026-10-11
**Owner:** Numan Ibn Mazid
**Track:** desktop-quality
**Priority:** P3
**Type:** chore
**Related:** LUM-0328

## Problem

The pass that works out speakers from a saved recording loads the whole recording into memory
before it starts. It runs after Stop when the live pass at Stop did not land, and when a reader
asks for speakers to be worked out again.

Until LUM-0328 that pass refused any meeting longer than about 24 minutes, so the recording it
loaded was always small. It now takes meetings of up to 3 hours. Measured on a public meeting of
143 minutes recorded at the app's capture rate (48 kHz): 2.06 GB of memory at its peak, for the
few seconds in which the file's bytes and the decoded samples are both held, and about half that
while the pass runs. At the 3-hour bound that works out to about 2.6 GB for a moment.

The pass only needs the audio at 16 kHz, a third of the capture rate.

**User impact:** on a Mac with little free memory, working out speakers again on a meeting of two
to three hours can make the whole machine slow for a few seconds. Nothing is lost, and shorter
meetings are not affected.

## Goals

The saved pass's memory grows with the 16 kHz copy it needs and no more, so the length bound can
rise or go.

## Scope

### In scope

- `apps/desktop/src-tauri/src/speaker_rederivation/engine_replay.rs` (`decode_recording`): read
  the recording from disk in pieces, turning each piece into 16 kHz mono as it is read, with
  exactly the samples the whole-file path gives today.
- `apps/desktop/src-tauri/src/audio/wav_slice.rs`: find the audio in the file from its first
  bytes and its length (the recorder can leave the length field empty).
- `apps/desktop/src-tauri/src/speaker_rederivation/row_replay.rs`: look again at the 3-hour
  bound (`MAX_RECORDING_MS`) once the cost is measured.
- Tests: the same samples as today for one and two channels, 16, 44.1 and 48 kHz, odd lengths and
  the empty length field.

### Out of scope

- How the pass decides speakers (LUM-0328) and the live pass at Stop, which needs no audio.
- Encrypted recordings are decrypted to a temporary file first, as today.

## Acceptance criteria

1. The saved pass gives the same result as before on the registered fixtures.
2. Peak memory on the 143-minute public meeting is recorded before and after, and is under 1 GB
   after.
3. Tests pin that the pieces give exactly the whole-file samples.

## Verification

Focused tests with undo checks; the saved pass measured on the long public legs with
`/usr/bin/time -l`; the full suite and both clippy forms; `pnpm ci:parity`.

## Notes

2026-10-11: Opened from the measurement in LUM-0328. Capabilities: the long public legs of
LUM-0328 and the saved pass run on them; an independent reviewer at review time.

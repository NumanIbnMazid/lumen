# Live transcription verification — 2026-07-16

## Fixture and method

- Local fixture: `.qa-fixtures/generated/librispeech-3speaker-live-20260716.wav`.
- Source: public LibriSpeech readers 3570, 1089, and 7176, arranged as six alternating
  English turns; duration 52.31 seconds, 48 kHz mono.
- Ground truth was independently checked with the local Whisper model before vendor replay.
- The exact debug macOS bundle was launched with `LUMEN_TEST_AUDIO_FILE` and system capture
  disabled. This feeds only the fixture and avoids ambient microphone or system sound.
- The managed local stack was started by `pnpm dev:cloud`; vendor selection was changed through
  the dashboard routing-policy endpoint and each vendor was observed in the Pulse window.

## Verified results

| Check | Soniox | Speechmatics |
| --- | --- | --- |
| Fixture reached live captions | Yes | Yes |
| Expected final speaker count (3) | 3 | 3 |
| New turn appended to prior row then rewritten | Fixed | Fixed |
| Realtime partial captions | Yes | Yes |
| Stable-final behavior | Vendor finality remains several seconds on continuous speech | Low-latency finals, with a remaining 1–2-word boundary-label error |

Soniox now separates a finalized turn from a different-speaker provisional tail before it is
sent to the desktop. Speechmatics now splits mixed provider messages into contiguous speaker
spans instead of assigning the entire message to one dominant label. It also has a conservative
750 ms pause guard for a one/two-word early diarization revision; unit coverage locks the observed
boundary shape.

## Additional verification

- API live-relay unit tests: 11 passing.
- API typecheck: passing.
- Desktop mixed Speechmatics handoff test: passing.
- Desktop echo tests: 40 ms delayed duplicate suppression in a chunk and across mixer ticks,
  plus an uncorrelated-source guard: passing.
- `bash -n scripts/dev-cloud.sh`: passing.
- Debug macOS bundle rebuilt after the Speechmatics change and used for the final fixture pass.

## Open quality gates

1. Speechmatics can still label one or two outgoing words as the new speaker on an
   uninterrupted handoff. The transcript no longer moves whole rows, but the acoustic
   boundary requires a conservative audio-evidence reconciliation before this can be closed.
2. Soniox stable finals still trail partial captions on continuous speech; transport backlog
   is bounded, but vendor finalization is not yet a 1.5-second stable-final experience.
3. Repeat the fixture matrix with an expert-labelled 15–20-speaker, multilingual corpus and
   physical macOS/Windows/Linux system-audio capture devices before release.

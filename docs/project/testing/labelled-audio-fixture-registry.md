# Labelled audio fixture registry

This registry records replay material used for Lumen's live transcription and
speaker-identification verification. Audio is deliberately local-only under
`.qa-fixtures/` (ignored by Git); this document retains reproducibility,
licensing, and ground-truth provenance without committing third-party media.

## Fixture: LibriSpeech test-clean, 20 sequential speakers

- **Source:** [OpenSLR SLR12](https://www.openslr.org/12), `test-clean.tar.gz`
- **License:** CC BY 4.0
- **Downloaded:** 2026-07-14
- **Local corpus path:** `.qa-fixtures/corpora/librispeech/LibriSpeech/test-clean/`
- **Generated replay:** `${TMPDIR}/lumen-der-nspk/nspk.wav` (16 kHz mono WAV)
- **Ground truth:** `${TMPDIR}/lumen-der-nspk/segments.json` and the generated RTTM
- **Shape:** 20 distinct LibriSpeech reader IDs, each contributing an 8 s sequential
  turn; total duration 160 s; English read speech; no intended overlap.
- **Generator:** `scripts/der-nspeaker-benchmark.sh /tmp/lumen-librispeech-20.manifest`
- **Offline local-acoustic gate:** 20 reference speakers / 20 clusters, B3-F1 1.000
  at the production 0.45 cosine threshold.

The generated manifest lists these source reader IDs: 1089, 1188, 121, 1221,
1284, 1320, 1580, 1995, 2094, 2300, 237, 260, 2830, 2961, 3570, 3575, 3729,
4077, 4446, and 4507. The exact source file and selected start/duration for
every turn are retained in `/tmp/lumen-librispeech-20.manifest` during a test
run and must be copied into the run record before temporary files are cleaned.

## Live replay handling

- Start the debug desktop bundle with `LUMEN_TEST_AUDIO_FILE` set to the generated
  WAV. The dev-only file-as-mic path feeds Lumen's mixer at real-time pace and
  does **not** play the fixture through the system output device.
- Keep “Capture system audio” disabled during the replay. This prevents a
  concurrent meeting from entering the test session.
- Treat the 20-speaker fixture as a high-cardinality stress case. Soniox documents
  a 15-speaker live limit, so Soniox's supported acceptance fixture is the first
  15 turns (120 s); the 20-turn run is a graceful-degradation observation only.
- Record vendor, managed routing version, session ID, truth count, persisted
  acoustic count, maximum count while live, caption arrival/commit lag, any
  library-match decisions, and visual/UI observations in the verification runbook.

## Results recorded so far

| Date | Vendor | Fixture | Result | Decision |
|---|---|---|---|---|
| 2026-07-14 | Speechmatics | LibriSpeech 20 | 8 persisted acoustic clusters; one existing `QA Speaker Y` library profile matched during the first run | **Fail** — live rolling-context speaker recall and library-match precision need investigation before treating this as a release pass. |
| 2026-07-14 | Speechmatics | LibriSpeech 20 (cadence build) | Pulse reached 19 live labels without the prior library-name match, but final persistence still retained only 8 acoustic clusters | **Fail** — rolling-context overlap attribution is still collapsing the saved transcript. |

Related tickets: LUM-0088, LUM-0103.
## Product Marketing Meeting YouTube UI regression (local-only working labels)

- **Source:** `https://www.youtube.com/watch?v=lBVtvOpU80Q` — *Product Marketing
  Meeting (weekly) 2021-06-28*.
- **Local path:** `.loopdriver/fixtures/youtube/lBVtvOpU80Q/` (ignored; never
  redistributed).
- **Excerpt:** 00:00–02:15, 16 kHz mono WAV; four sequential voices in the
  excerpt, with the second voice entering at 01:10 and voices three/four after
  01:52.
- **Labels:** local `reference.rttm` working annotation derived from visible
  speaker/transcript handoffs. It is a UI/cardinality regression fixture, not
  expert DER truth and does not annotate overlap.
- **Reproduction:** launch the debug bundle with
  `LUMEN_TEST_AUDIO_FILE="$PWD/.loopdriver/fixtures/youtube/lBVtvOpU80Q/replay-16k-mono.wav"`,
  disable system-audio capture, open Pulse → Transcript, and verify sequential
  `Speaker 1`/`2`/`3`/`4` labels with no permanent `Identifying…` rows.

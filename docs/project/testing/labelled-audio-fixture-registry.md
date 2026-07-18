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
- **Retained manifest:** `.qa-fixtures/generated/librispeech-20-speaker.manifest`
  (ignored local test material; each source file, reader ID, start, and duration is explicit).
- **Generator:** `scripts/der-nspeaker-benchmark.sh .qa-fixtures/generated/librispeech-20-speaker.manifest`
- **Offline local-acoustic gate:** 20 reference speakers / 20 exact-acoustic clusters,
  B3-F1 1.000 at the production 0.45 cosine threshold. The full production-like
  pipeline produced 34 turns for 20 reference speakers, best B3-F1 0.980 at
  its fixed 0.45 threshold.

The generated manifest lists these source reader IDs: 1089, 1188, 121, 1221,
1284, 1320, 1580, 1995, 2094, 2300, 237, 260, 2830, 2961, 3570, 3575, 3729,
4077, 4446, and 4507. The manifest retains the exact source file and selected
start/duration for every turn; only the derived WAV/RTTM under `${TMPDIR}` is
temporary.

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
| 2026-07-17 | Speechmatics | LibriSpeech 20 | Correct 160 s fixture; source completed. Only 8 persisted local speakers remained for 20 labelled readers; several complete eight-second spans had no local owner and an unrelated enrolled profile (`Gitlab Smart Boy`) matched one source speaker. | **Fail** — reproduced as local-worker coverage loss plus false-positive voice-library recognition. The coverage-preserving scheduler is now under verification; no threshold was lowered. |
| 2026-07-17 | Speechmatics | LibriSpeech 20 (post speaker-budget repair) | 17 durable local speakers persisted from 20 sequential labelled readers; no false voice-library name was attached and no temporary phantom identity was observed in Pulse. Eight short tail fragments were still unassigned and the session did not reach 20/20 recall. Signed configuration was `standard` accuracy, `speed` latency, local identity, maximum 20 speakers, acoustic threshold 0.45, and a 4 s local-context advance. | **Fail, improved** — proves the hidden 8-speaker persistence cap was fixed, but high-card speaker recall remains below release target. |
| 2026-07-17 | Soniox | LibriSpeech 15 (supported live limit) | 13 durable local speakers persisted from 15 sequential labelled readers. Two final fragments (3.66 s total) remained explicitly unassigned; no excess identity was created. Relay telemetry measured 0.6–0.7 s ingress queue, 0.2–0.6 s vendor processing, about 4.1 s finality, and 5.4–7.7 s stable final-arrival lag. | **Fail** — no phantom-speaker regression, but speaker recall and final-caption latency both miss the release target. |
| 2026-07-17 | Speechmatics | LibriSpeech 20 (2 s cadence A/B) | 16 durable local speakers persisted. Pulse formed only the sequential 1–16 labels with no extra identity, but the final four source turns never arrived before a bounded 30 s drain. This is lower recall than the 17/20 4 s run and adds acoustic work. | **Fail / rejected default** — retain 4,000 ms as the measured dashboard recommendation; do not tune the cadence further without a new labelled hypothesis. |
| 2026-07-17 | Speechmatics | LibriSpeech 20 (0.60 acoustic-floor A/B) | 16 durable speakers, 4 unresolved rows, no excess identity. The prior 0.45 run retained 17 readers. | **Fail / rejected default** — reset the temporary override; offline count does not justify a live regression. |
| 2026-07-17 | Soniox | LibriSpeech 15 (explicit upstream-ready + paced startup) | 13 durable speakers, one unresolved fragment, 60 rows through 120.18 s, and no excess identity. Cold relay drop improved from 0.6–0.8 s to 0.0 s. | **Transport pass; speaker-recall fail** — keep 0.45; vendor finality remains ~4.1 s. |
| 2026-07-17 | Speechmatics | LibriSpeech 20 (fresh isolated replay) | 16 durable local speakers, one 560 ms unattributed gap, 336 transcript segments through 157.88 s, no imported library profile, and no phantom extra identity. The first provider final covered 0–13.2 s, crossing the intended 8 s reader handoff. | **Fail, diagnostic accepted** — confirms late-final-driven context loss; a regression-covered audio-clock scheduler now queues 4/8/12 s contexts independently and needs a repeat score. |
| 2026-07-19 | Speechmatics | LibriSpeech first 15 readers / 120 s | **15/15** persisted speakers, 248 final segments through 120.44 s. Pulse rendered sequential rows without a phantom speaker or permanent identifying row. | **Pass for this controlled high-card sequential acceptance fixture.** Desktop consumed the current signed dashboard controls before speaker-engine start. |
| 2026-07-19 | Soniox | LibriSpeech first 15 readers / 120 s | **15/15** persisted speakers, 32 final segments through 119.88 s, zero unattributed final segments. Full desktop Pulse and saved Transcript each rendered 15 stable rows/chips. A five-second relay probe had first partial at 2.17 s and first stable final at 6.31 s. | **Pass for this controlled high-card sequential acceptance fixture.** A relay config bug that rejected disabled endpoint tuning was fixed; normal routing was restored after the test. |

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

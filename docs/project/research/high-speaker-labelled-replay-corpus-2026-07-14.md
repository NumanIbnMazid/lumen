# High-speaker labelled replay corpus

**Date:** 2026-07-14  
**Purpose:** legally sourced, reproducible 15–20 speaker sessions for real-time desktop replay. This is an evaluation-only asset plan: do not commit source audio to the repository.

## Decision

There is no currently downloadable, officially hosted natural meeting corpus that both supplies audio plus diarization labels and reliably contains 15–20 speakers in one recording. The closest exact natural benchmark is VoxConverse: its paper reports recordings with up to 20 speakers in development and 21 in test, but the Oxford owner page currently says that audio is unavailable. Do **not** use an unofficial mirror as a shortcut. [VoxConverse paper](https://arxiv.org/abs/2007.01216), [Oxford owner page](https://www.robots.ox.ac.uk/~vgg/data/voxconverse/)

Use two complementary fixtures:

1. **`synthetic-20-en` (required high-count gate):** deterministic, single-channel mix of 20 distinct English speakers from LibriSpeech `test-clean`. It has source transcript text and stable speaker directory IDs, so the generated RTTM is exact. The official archive is 346 MB and CC BY 4.0. [OpenSLR SLR12](https://www.openslr.org/12), [archive](https://www.openslr.org/resources/12/test-clean.tar.gz)
2. **`synthetic-20-zh` (required multilingual high-count gate):** same construction using 20 distinct Mandarin speakers from AISHELL-3. It contains 218 labelled native Mandarin speakers and transcripts, and is Apache 2.0. The official full archive is 19 GB; download only when the English gate is passing. [OpenSLR SLR93](https://www.openslr.org/93), [archive](https://www.openslr.org/resources/93/data_aishell3.tgz)
3. **`aishell4-real-5to7-zh` (natural-conversation control):** evaluate the synthetic high-count result against a real Mandarin meeting. The official AISHELL-4 evaluation documentation specifies `.wav` and `.rttm` material and 5–7 speaker meetings; OpenSLR publishes the corpus under CC BY-SA 4.0. [OpenSLR SLR111](https://www.openslr.org/111/), [official evaluation README](https://aishell-doc.oss-cn-beijing.aliyuncs.com/AISHELL-2022C-EVAL.pdf)

The 20-speaker mixes intentionally stress identity cardinality and late-return recognition. They are **not** substitutes for a natural 20-person meeting; retain VoxConverse fixtures already lawfully held for natural overlap/noise stress, and retain AISHELL-4 for natural multi-party behavior.

## Exact fixture preparation

1. Fetch one archive from its official owner URL and record the URL, retrieval date, checksum, licence, and tool versions in a local ignored manifest. Verify the published checksum before use.
2. Select 20 distinct source speaker IDs; select two non-adjacent 3–8 second utterances per ID. Keep their source transcript lines. Never derive labels from vendor output.
3. Resample each utterance to Lumen's real capture format (mono, 16 kHz PCM) before scheduling. Build a 6–10 minute schedule with:
   - 20 speakers introduced one at a time in the first half;
   - 8–12 returning turns after other speakers have intervened;
   - short backchannels (250–900 ms), normal turns, and controlled two-way overlap;
   - at least 30 seconds of silence and an end-of-file tail drain.
4. Render exactly one mono WAV and write its generated RTTM at render time. Each RTTM `SPEAKER` record must use the source speaker ID (for example `LS-103-1240`), never a UI ordinal. Write a JSON manifest mapping output ranges to source file, source transcript, language, licence, checksum, mixing gain, and overlap flag.
5. Replay at sample-clock pace through the actual desktop system-audio capture path. Reduce only the **player/application output volume**, not macOS system volume, so the meeting remains unobtrusive while the capture receives the selected source. Before relying on this setup, record a 10-second calibration clip and assert that Lumen receives non-silent samples at the expected level.

## Vendor runs and scoring

Run the same rendered file through both dashboard routes, preserving the policy/version and source manifest in the result:

| Route | Required observation |
|---|---|
| Soniox | Durable local identities must remain at or below the 20 RTTM identities; record partial/final latency, vendor processed-audio backlog, first-label delay, wrong-label revisions, and end-tail completeness. Soniox documents support for up to 15 speakers, so the 20-speaker fixture is deliberately an explicit **beyond-supported-capacity** fallback test, not a pass/fail claim of vendor support. [Soniox diarization](https://soniox.com/docs/stt/concepts/speaker-diarization) |
| Speechmatics | Run the known-count path with `max_speakers: 20`, then a product-ceiling fallback path. Record whether labels are capped, merged, or rejected—never silently invent durable people. Speechmatics documents `max_speakers` as a diarization control. [Speechmatics real-time diarization](https://docs.speechmatics.com/speech-to-text/realtime/realtime-diarization) |

Score separately: observed durable speaker count versus RTTM count, phantom durable identities, unique-reference recall, late-return recognition, label-change settle time, speaker-attributed WER/CER, capture-to-partial/final latency, maximum queue backlog, and source-duration versus final processed-audio clock. For the 20-speaker fixture, a graceful product fallback is acceptable; an unsupported phantom identity or unbounded backlog is not.

## Licensing and repository handling

- LibriSpeech: retain CC BY 4.0 attribution with the fixture manifest.
- AISHELL-3: retain Apache 2.0 notices.
- AISHELL-4: retain CC BY-SA 4.0 attribution and assess share-alike obligations before redistributing any derivative.
- Keep downloaded corpora, rendered WAVs, RTTMs, and manifests outside version control unless the licence and product policy explicitly allow distribution. Commit only preparation scripts and a source manifest schema without personal source identifiers.

## Multilingual design constraint

Do not create one artificial 20-language conversation as the primary vendor comparison. Speaker cardinality, language recognition, and language-pack selection would be confounded—especially because Speechmatics real-time uses selected languages/packs. Use one homogeneous 20-speaker English run, one homogeneous 20-speaker Mandarin run, then a small separately labelled bilingual/code-switch fixture for language-routing behavior. [Speechmatics language support](https://docs.speechmatics.com/speech-to-text/languages)

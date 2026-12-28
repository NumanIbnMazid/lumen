# Labelled audio fixture registry

This registry is the provenance and safety boundary for Lumen's transcription,
speaker, recap, and Assistant evaluation data. Only public, licensed corpora or
fully synthetic fixtures belong here. Meeting audio, transcripts, titles,
participant identities, session IDs, and structural projections from a user's
private data never belong in the repository or a test artifact that leaves the
machine.

## Storage boundary

- Small redistributable excerpts and labels may live under `fixtures/audio/`
  when their license and checksum are committed beside them.
- Larger corpus material lives under `.qa-fixtures/`, which is ignored by Git.
- Download caches live under `${XDG_CACHE_HOME:-~/.cache}/lumen/eval/`.
- Public model artifacts may cache under `~/.lumen/models/`.
- Evaluation data never lives beside private application data under
  `~/.lumen/`.
- Run artifacts use opaque local run labels, not application meeting IDs.

## Live transcription vendors

The implemented live-vendor matrix is:

1. Speechmatics
2. Soniox
3. ElevenLabs
4. AssemblyAI (managed relay)
5. Meta Muse (managed relay)

Every release-relevant live-STT claim must identify the vendor, fixture,
language, direct or managed route, completion semantics, and number of repeated
runs. A single vendor or single run is diagnostic evidence, not a routing
decision.

## LibriSpeech test-clean: 20 sequential speakers

- **Source:** [OpenSLR SLR12](https://www.openslr.org/12)
- **License:** CC BY 4.0
- **Committed excerpts:** `fixtures/audio/librispeech/*.wav`
- **Attribution/checksums:** `fixtures/audio/librispeech/ATTRIBUTION.md` and
  `fixtures/audio/librispeech/manifest.tsv`
- **Shape:** 20 distinct readers, one sequential turn per reader, no intended
  overlap.
- **Use:** high-cardinality clustering, speaker-count, and deterministic DER /
  B3-F1 regression.
- **Do not use for:** identity enrollment, voice-library matching, demographic
  inference, or natural-conversation routing claims.

Run:

```bash
bash scripts/speaker-harness.sh nspk
```

The script concatenates the committed excerpts, generates exact timing truth,
and runs the production speaker pipeline with machine thresholds.

## Speaker harness VoIP meetings (pinned renderings)

- **Source:** derived from the committed LibriSpeech excerpts above (readers 1089, 1188, 121,
  1221, 1284) by `scripts/der-meeting-turn-benchmark.sh`, far-end readers band-limited and
  round-tripped through Opus at 8 kbit/s (`conference`) and 24 kbit/s (`dominant-conference`).
- **License:** CC BY 4.0, as the source corpus.
- **Committed files:** `fixtures/audio/harness-voip/conference-8k.flac` and
  `fixtures/audio/harness-voip/dominant-24k-voip.flac` (lossless, 3.3 MB together).
- **Attribution/checksums:** `fixtures/audio/harness-voip/ATTRIBUTION.md` and
  `fixtures/audio/harness-voip/manifest.tsv` (the FLAC file and its decoded PCM).
- **Why pinned:** rendered at test time, the meetings depended on the machine's ffmpeg and Opus
  version, so hosted Linux and macOS scored different audio and the row-anchored gate gave two
  verdicts for one commit (LUM-0313). The pinned files are the hosted Linux rendering; the harness
  verifies the decoded checksum before scoring.
- **Use:** the speaker harness's row-anchored leg, shapes "conference 8k" and "dominant 24k VoIP".
- **Do not use for:** codec-quality claims about a particular Opus version.

Run:

```bash
bash scripts/speaker-harness.sh rows
```

## AMI ES2004a 720–840 s: natural meeting diarization

- **Source:** AMI Meeting Corpus, ES2004a Mix-Headset.
- **License/provenance:** authoritative AMI corpus and download pages; signals
  and manual annotations are CC BY 4.0.
- **Pinned inputs:** the authoritative WAV and manual annotation v1.6.2 ZIP
  URLs and SHA-256 values are in `scripts/speaker-harness.sh`.
- **Truth:** generated deterministically from
  `words/ES2004a.[A-D].words.xml` by
  `scripts/transcription-qa/build-ami-speaker-truth.mjs`, then clipped and
  shifted by `window-speaker-truth.mjs`.
- **Window:** 720–840 seconds; four reference speakers and natural overlap.
- **Derived live-vendor input:**
  `${TMPDIR:-/tmp}/lumen-speaker-harness/ami-es2004a-720-840.wav`, produced by
  the exact `ffmpeg` cut and PCM conversion in `scripts/speaker-harness.sh`.
- **Derived PCM contract:** mono signed 16-bit little-endian PCM at 16 kHz,
  exactly 1,920,000 samples / 120,000 ms. The WAV's decoded PCM bytes have
  SHA-256
  `e7bdcba69cb93fda0af8cbe38bdcb5738472efc3dd244837b5cf5e9affd881a3`.
  Live-vendor tests must attest this contract before sending audio.
- **Baseline/gate:** gate is a maximum 38% zero-collar overlap-aware DER and a
  minimum pipeline B3-F1 of 0.90. Measured at HEAD `5d841ca1` on 2026-08-20:
  **27.65% DER, B3-F1 0.905, 6 clusters against a roster of 4.** The earlier
  figures recorded here (32.78% / 0.934) predate the match threshold moving
  0.45 -> 0.40 and are a *different operating point*, not a better one: that
  change traded B3-F1 for DER deliberately. Read 0.905 as the current baseline,
  not as a regression against 0.934.
- **Use:** zero-collar DER on natural multi-speaker conversation.

Run:

```bash
bash scripts/speaker-harness.sh ami
```

Run both speaker gates with:

```bash
bash scripts/speaker-harness.sh
```

## LibriSpeech 1089: exact transcript and adverse mutations

- **Source:** OpenSLR SLR12 `test-clean`, reader 1089.
- **License:** CC BY 4.0.
- **Local generated control:**
  `.qa-fixtures/generated/live-probe-exact-1089.wav`
- **Reference:**
  `.qa-fixtures/generated/live-probe-exact-1089.reference.txt`
- **Mild adverse slice:**
  `.qa-fixtures/generated/live-probe-exact-1089-adverse-pink-echo.wav`
- **Severe adverse slice:**
  `.qa-fixtures/generated/live-probe-exact-1089-adverse-severe.wav`
- **Use:** final WER/CER, partial stability, first-partial and first-stable-final
  latency, completion behavior, reconnect, and graceful degradation.
- **Boundary:** the mutations are deterministic band-limit, echo, noise, gain,
  and dropout transforms. They are regression slices, not a representative
  natural-noise distribution.

## LibriSpeech: three alternating readers

- **Source:** OpenSLR SLR12 `test-clean`.
- **Local generated audio:**
  `.qa-fixtures/generated/librispeech-3speaker-live.wav`
- **Shape:** three anonymous readers in alternating turns.
- **Use:** cross-vendor terminal speaker cardinality, turn consistency,
  provisional-to-durable convergence, and transcript/rail parity.
- **Acceptance:** compare anonymous reader slots only. Public corpus voices are
  not consent for enrollment or cross-session matching.

The reference must be generated from the selected LibriSpeech transcript files
in the same turn order as the WAV. Record source utterance IDs in the local
manifest rather than copying application session identifiers into docs.

## LibriSpeech: naturally paused meeting with late-entering speakers

- **Registry ID:** `paused-meeting-late-entry` (transformation
  `paused-meeting-v1`, LUM-0234).
- **Source:** the four committed, checksum-pinned CC BY 4.0 excerpts
  `fixtures/audio/librispeech/{1089,1188,121,1221}.wav` — the same voices as
  `scripts/der-meeting-turn-benchmark.sh`. Pins are verified against
  `fixtures/audio/librispeech/manifest.tsv` before any cut.
- **License:** CC BY 4.0 (`fixtures/audio/librispeech/ATTRIBUTION.md`).
- **Local generated audio:**
  `.qa-fixtures/generated/paused-meeting-late-entry-v1.wav`
- **Truth:**
  `.qa-fixtures/generated/paused-meeting-late-entry-v1.speaker-truth.json`
  (`[{start,end,speaker}]` seconds, anonymous slots A–D — the
  `LUMEN_EVAL_RTTM` schema).
- **Manifest:**
  `.qa-fixtures/generated/paused-meeting-late-entry-v1.manifest.json`
  (per-turn placement, source offsets, roles, measured gap silences,
  voiced-coverage report, checksums).
- **Shape:** 27 turns, 4 readers, 105.100 s. Every turn is followed by
  ≥ 800 ms of sub-embedder-floor dither "silence" (measured ≥ 780 ms in the
  built audio, all above the 600 ms VAD-commit floor and the 750 ms
  adjacency-heal bound), so a pause-commit provider emits roughly one final
  per turn. Speech starts at 200 ms, before the first 4 s acoustic context
  can complete. Speakers C and D enter late with sub-1.2 s first utterances
  placed 400 ms before a 4 s context boundary — rows a fast-committing vendor
  must draw before their speaker evidence can exist — and each later
  accumulates > 5 s across ≥ 3 embeddable finals, the promotion bar that lets
  those early rows resolve afterwards.
- **Derived PCM contract:** mono signed 16-bit little-endian PCM at 16 kHz,
  exactly 1,681,600 samples / 105,100 ms. WAV SHA-256
  `7806c22d7cd82312fef4521870ff8a4085be53a77448f6b92e5e1a7a9b5eef87`; decoded
  PCM bytes SHA-256
  `ad492addb810574da47859d288c89dee21d09283050511733b6ed2319587e37b`. The
  build is byte-deterministic; a rebuild that changes either digest is a
  different fixture version and must be re-registered.
- **Use:** the naturally paused leg the live-testing runbook prescribes for
  VAD-commit providers (minimum all-vendor matrix leg 6); row-sequence and
  reflow captures that must contain post-draw speaker resolutions
  (LUM-0234); pause-commit row-count behavior.
- **Do not use for:** WER/CER or any transcript-accuracy claim — turns are
  fragments cut from 8 s excerpts and repeat source content, so no reference
  transcript is shipped. Not for identity enrollment, voice-library matching,
  or demographic inference.

Build (verifies source checksums, then refuses to write unless every gap,
voiced-coverage, straddle, and promotion-bar guarantee measured true):

```bash
node scripts/transcription-qa/build-paused-meeting-fixture.mjs
```

## FLEURS Bengali `bn_in`

- **Source:** [Google FLEURS](https://huggingface.co/datasets/google/fleurs)
- **License:** CC BY 4.0
- **Local generated PCM16 WAV:**
  `.qa-fixtures/generated/fleurs-bn-in-dev-pcm16.wav`
- **Local reference:**
  `.qa-fixtures/generated/fleurs-bn-in-dev.reference.txt`
- **Use:** Unicode-safe Bengali WER/CER, explicit-language and auto-language
  behavior, partial rewrite stability, and terminal persistence.
- **Boundary:** transcription quality only. Corpus metadata and voices are not
  identity-evaluation consent.

## AMI Meeting Corpus: natural multi-party meetings

- **Audio source:** [AMI Meeting Corpus](https://groups.inf.ed.ac.uk/ami/corpus/)
- **License:** CC BY 4.0.
- **Manual annotation source:** AMI public manual annotations.
- **Summary/QA source:** [QMSum](https://github.com/Yale-LILY/QMSum), MIT.
- **Local corpus root:** `.qa-fixtures/corpora/ami/`
- **Generated truth root:** `.qa-fixtures/generated/`
- **Registered meetings:** `ES2002a`, `ES2004a`, and `TS3004a`; and, for meetings longer than
  one speaker-engine window (LUM-0328), the other three sessions of each group: `ES2002b`,
  `ES2002c`, `ES2002d`, `ES2004b`, `ES2004c`, `ES2004d`, `TS3004b`, `TS3004c`, and `TS3004d`
  (37 to 50 minutes each; a group's four sessions are the same four people).

Uses:

- annotated-window and whole-recording WER/CER;
- word-level speaker attribution and overlap-aware scoring;
- natural decision/action/owner recall;
- summary omission, contradiction, evidence, and hallucination checks;
- meeting-scoped Assistant answerability and abstention.

Important scoring rules:

- Keep annotated-window and whole-recording scores separate.
- Use AMI word-level timings for DER/attribution; QMSum turns alone do not
  provide diarization timing truth.
- Preserve QMSum's distinction between whole-meeting and query-focused
  summaries.
- Do not copy generated application meeting IDs, model response IDs, local
  temporary directories, or credentials into tickets or this registry.
- Treat named roles in the licensed annotations as corpus labels, not voice
  enrollment permission.
- When sessions of one group are joined into one long meeting, name speakers by
  the corpus's global participant id (`corpusResources/meetings.xml`), not by
  the per-session letter: `ES2002d` swaps the letters C and D against the
  group's other sessions.
- `ES2002d` is a weak fixture for speaker scoring: the voice model refuses most
  of one participant's long lines (level too low), so about 40% of its speech
  stays unnamed whatever the engine does. Use it for comparisons between two
  builds, not as a level.

Generators and scorers:

```bash
node scripts/transcription-qa/build-ami-speaker-truth.mjs
node scripts/transcription-qa/build-qmsum-fixture.mjs
pnpm transcription:qa:test
```

Consult each script's argument validation before running it; keep generated
corpus outputs under `.qa-fixtures/`.

## Native desktop replay procedure

1. Start from a clean isolated data root. Never point a replay at private
   application data.
2. Set `LUMEN_TEST_AUDIO_FILE` to a registered local WAV before launching the
   debug desktop bundle.
3. Keep **Capture system audio** off so no live conversation enters the test.
4. Select exactly one live vendor for the run. Test Speechmatics, Soniox, and
   ElevenLabs separately.
5. Confirm the recording window shows the intended vendor before pressing
   record.
6. Let the file-as-mic path feed at real-time pace. Do not play the fixture
   through speakers.
7. Observe first audio acknowledgement, first partial, first stable final,
   visible speaker count, identifying/provisional transitions, corrections,
   reconnect behavior, and Stop/finalization.
8. After Stop, inspect only the isolated test database. Score chronological
   persisted text against the registered reference and speaker output against
   the registered truth.
9. Generate recap and Assistant probes only when the fixture has suitable
   human-labelled truth.
10. Record opaque run labels, vendor, route, fixture version/checksum, commands,
    metrics, and UI observations. Never record application session UUIDs or
    owner-local paths.

## Dashboard routing procedure

The dashboard controls managed routing; it is not the source of audio truth.

1. Start the local cloud stack with `pnpm dev:cloud`. It prints the actual API
   and dashboard URLs; do not assume ports from memory.
2. Use the normal authenticated test account already provisioned for Lumen.
   Credentials stay in the approved local secret store and never enter docs.
3. Open **Vendor routing** and select the live-STT vendor for the next run.
4. Verify the corresponding vendor is active and advertises `stt.live`.
5. Save the policy, read it back, and record only the policy version plus vendor
   slug.
6. Restart or refresh the desktop configuration as required, then confirm the
   recording window displays the selected vendor.
7. Restore the prior routing policy after the matrix only when that reversible
   cleanup is part of the current test authorization.

For BYOK testing, use **Desktop → Settings → Transcription** and supply the key
through the normal secret field. Never paste a key into a shell command, issue,
ticket, screenshot, or test report.

## Minimum result record

For each vendor/fixture/run, retain:

- source license and fixture checksum/version;
- language and route (`managed-direct`, `managed-relay`, or `BYOK-direct`);
- repeated-run index;
- WER/CER and scorer boundary;
- first partial, first stable final, finalization time, and completion reason;
- partial rewrite/retraction counts;
- expected versus visible versus persisted speaker count;
- unattributed and confused duration/word share;
- correction result and whether learning was permitted;
- recap decision/action/owner recall and evidence validity;
- Assistant answerability, citation validity, false-answer, and false-refusal
  outcomes;
- reconnect/Stop stability and any typed degradation code;
- declared coverage gaps.

No result may be labelled “all-vendor” unless all five implemented live
vendors ran on the same fixture version and scoring boundary.

## Synthetic held-out speaker recognition

- **Registry ID:** `synthetic-held-out-v1` (LUM-0287).
- **Source:** locally synthesized macOS system voices Samantha, Daniel, Karen,
  Moira, and Tessa, speaking fully synthetic test prose. No human recording or
  voice-library data is used.
- **Use:** isolated library recognition, unknown-voice rejection, short turns,
  late entry, and live/saved speaker attribution. Four voices are enrolled;
  the fifth is deliberately absent from the library.
- **Separation:** enrollment and evaluation are separate synthesis calls with
  different prose. The manifest records source sample ranges and hashes; the
  generator rejects reused PCM and overlapping source ranges. Existing replay
  harnesses enroll the first half of each enrollment WAV. No part of those WAVs
  is used in the meeting.
- **Output:** `clean.wav`, `adverse.wav`, `finals.json`, `truth.json`,
  `truth-adverse.json`, `ideal-boundary-finals.json`, `manifest.json`, and
  `profiles.local.json`, under the
  ignored local evaluation cache. The profile map contains execution-only local
  paths and must not be published.
- **Boundary controls:** `finals.json` has no speaker labels and tests acoustic
  independence. `ideal-boundary-finals.json` carries synthetic truth labels for
  an explicitly oracle-boundary diagnostic; it is never evidence of vendor
  boundary quality. Real vendor captures supply their own boundaries.
- **Timing:** 20 whole utterances with varied pauses. Short utterances are
  synthesized naturally, not truncated mid-word. Final row bounds are rounded
  outward to integer milliseconds; truth and provenance use exact samples.
- **Adverse transform:** fixed-seed noise, narrowband filtering, reduced gain,
  and an 80 ms echo, preserving the sample clock. Adverse truth includes each
  echo tail and can overlap the next utterance.
- **Boundary:** system synthesis can vary by OS/voice version; record the
  generated manifest hashes per run. These are synthetic voices, not evidence
  of natural conversational or demographic accuracy. Truth identifies the
  placed utterance, including internal pauses; it is not frame-level speech
  activity, and results must not be called speech-activity DER.

Build and validate:

```bash
node --test scripts/transcription-qa/build-synthetic-speaker-fixture.test.mjs
node scripts/transcription-qa/build-synthetic-speaker-fixture.mjs \
  "${XDG_CACHE_HOME:-$HOME/.cache}/lumen/eval/synthetic-held-out-v1"
```

Use the clean and adverse truth files with their respective WAVs. Score library
identity against the fixed A–D profile IDs; anonymous speaker clustering and
unknown control E must be reported separately. A majority cluster mapping must
not turn a wrong enrolled name into a correct result.

## Synthetic held-out short turns: intermediate duration coverage

- **Registry ID:** `synthetic-held-out-short-v1` (LUM-0287).
- **Source, separation and transforms:** the same synthetic system voices,
  independently synthesized enrollment prose, sample provenance checks, and
  clean/adverse transform as `synthetic-held-out-v1` above. This is a separate
  generation; never replace the original frozen fixture when comparing fixes.
- **Timing:** 15 utterances, including early and returning short turns and
  longer context. The generator requires at least one naturally spoken
  1.2–3 second utterance from each of the five voices. It fails if the installed
  voice assets do not produce that coverage; it never truncates or stretches
  speech to meet the duration range.
- **Use and limits:** held-out library and empty-library checks of short-turn
  identification, late correction, and unseen voice E. All source-utterance
  truth and synthetic-voice limitations above apply. Record the actual hashes
  and durations; this is not natural conversation or speech-activity DER.
- **Immutability:** both generator cases require a fresh output directory and
  refuse an existing one before synthesis. Reruns need a new directory.

```bash
node scripts/transcription-qa/build-synthetic-speaker-fixture.mjs \
  "${XDG_CACHE_HOME:-$HOME/.cache}/lumen/eval/synthetic-held-out-short-v1" short
```

Point `LUMEN_RELIABILITY_FIXTURE_DIR` at that generation for the same three
paid capture legs. `LUMEN_RELIABILITY_LIBRARY=none` skips enrollment; the default
`heldout` condition enrolls the separate A–D clips. Use matching manifest and
truth files with `score-speaker-reliability.mjs`.

### Saved decisions over frozen vendor rows

The private `synthetic_saved_speaker_reliability` test reuses the verified
fixture loader and runs the production saved-attribution algorithm over a
healthy capture's final rows. Put the exact paid capture bytes in `capture.json`
inside a fresh directory under the evaluation cache. Set:

- `LUMEN_RELIABILITY_FIXTURE_DIR` to the matching frozen fixture generation;
- `LUMEN_SAVED_RELIABILITY_DIR` to that fresh capture directory;
- `LUMEN_SAVED_RELIABILITY_LIBRARY` explicitly to `heldout` or `none`.

The replay library condition is independent of the source capture's condition,
so the same caption timings can be compared with and without enrollment.
`none` skips enrollment inference. Installed models must match their pinned
checksums. The test refuses to overwrite `saved.json`.

```bash
cargo test --manifest-path apps/desktop/src-tauri/Cargo.toml --bin lumen \
  transcription::live_vendor_session::live_vendor_reliability::saved::synthetic_saved_speaker_reliability \
  -- --ignored --exact --nocapture
```

Score it with `score-speaker-reliability.mjs`, supplying `--capture` for the
original capture, `--saved` for `saved.json`, `--manifest` for the frozen
manifest, and `--truth` for the matching clean or adverse truth file. The scorer
checks source bytes, capture health, enrollment, and unchanged ordered row
identities and timing. It reports saved acoustic decisions only. It provides no
live latency, dwell, persistence, or native UI evidence; live-only limits fail
as unmeasured. A passing inference test is not an accuracy pass.

### Retained word evidence for saved partition tests

Set `LUMEN_RELIABILITY_EXPORT_LEXICAL=1` for a new synthetic paid capture to
include `lexical_schema_version`, `lexical_rows`, and `lexical_score_kind` in
the final snapshot. Prepare its fresh output directory inside the evaluation
cache first; the opt-in refuses missing directories, paths outside that cache,
and malformed flag values before vendor work. Existing capture files are never
overwritten. Default and periodic scalar snapshots still omit transcript text.

The final scalar rows and word evidence come from one atomic buffer snapshot.
Each lexical row uses the corresponding scalar row ordinal and includes exact
retained text, timing and optional score, including an empty unit list when
evidence is absent. Scores retain their provider meaning: Speechmatics
alternative confidence, Soniox token confidence, or ElevenLabs word log
probability. They are not a common probability scale.

This is retained production evidence: the buffer may already have filtered
invalid units or reached its 512-unit cap. Capturing 512 units does not prove
complete alignment. Consumers must verify lossless alignment before proposing
any split; the exporter never invents or repairs word timings. New captures
must be used for this verification, since prior scalar files contain no word
evidence. Text is confined to local registered-fixture evaluation artifacts and
must not be published.

The export caps each source row at 64 KiB of text and 512 units, the combined
row and unit text at 8 MiB, and the complete escaped JSON file at 64 MiB.
Invalid scores or exceeded limits fail the capture without publishing a
truncated success result. These artifacts establish neither saved persistence
nor native desktop behavior.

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

## Fixture: LibriSpeech 1089 exact-transcript adverse mutations

- **Source:** the complete LibriSpeech `test-clean`
  `1089-134691-0009` utterance from the OpenSLR SLR12 corpus above.
- **License:** CC BY 4.0.
- **Shape:** one English reader, 49 reference words, 20.055 seconds before
  mutation; intended for transcript robustness and latency, not speaker
  cardinality.
- **Clean probe:** `.qa-fixtures/generated/live-probe-exact-1089.wav`.
- **Reference:** `.qa-fixtures/generated/live-probe-exact-1089.reference.txt`.
- **Mild mutation:**
  `.qa-fixtures/generated/live-probe-exact-1089-adverse-pink-echo.wav`;
  deterministic 250–3,800 Hz band limit, 75 ms echo, gain, and seeded pink
  noise.
- **Severe mutation:**
  `.qa-fixtures/generated/live-probe-exact-1089-adverse-severe.wav`;
  deterministic 300–3,200 Hz band limit, 110 ms echo, seeded pink noise,
  reduced speech gain, and two near-dropouts at 5.0–5.5 and 12.0–12.7 seconds.
- **SHA-256:** clean WAV
  `955c2d832f374c94b3933bbd9065f01255dce12ff93f551175baa467f695bc69`;
  reference
  `6abeac21ad685494ae256a34e3d3370942b3dd2c0d131c4a19ec77a1d40e35e4`;
  mild mutation
  `c8b019e5bf74d4368ffa634874939cec1872c62213b71f2b5e7fb04c55bb78c8`;
  severe mutation
  `f78f913af1adf2da883c5c3110701cb981d7650d452a1ca049540fe07e9092b5`.
- **Boundary:** these are deterministic synthetic degradations of a real
  labelled utterance, not natural room/noise-distribution benchmarks. Retain
  them as regression slices and pair future routing claims with natural
  adverse corpora.

Credentialed 100 ms sample-clock results on 2026-07-26:

| Slice | Speechmatics WER/CER | Soniox WER/CER | ElevenLabs WER/CER | Finding |
| --- | ---: | ---: | ---: | --- |
| Mild band-limit + echo + pink noise | 0.000/0.000 | 0.000/0.000 | 0.000/0.000 | All three retained the exact final transcript. Soniox still had about 6.6 s p95 final lag; ElevenLabs finalized only after Stop. |
| Severe low-SNR + echo + dropouts | 0.469/0.373 | 0.286/0.219 | 0.408/0.288 | Every route completed, but none met an accuracy release bar. Soniox was least inaccurate while also showing 13 partial rewrites, a 36-character maximum retraction, about 6.6 s p95 final lag, and two provider speaker labels for the one-reader truth. |

Raw severe report:
`/tmp/lumen-live-probe-adverse-severe-all-vendors-2026-07-26.json`; rendered
score:
`/tmp/lumen-live-probe-adverse-severe-all-vendors-2026-07-26.md`.
Speechmatics emitted the expected single provider label; Soniox emitted two;
ElevenLabs supplies no live speaker labels. This is vendor-session diagnostic
evidence, not Lumen terminal cardinality: local-first keeps these labels
ephemeral and requires independent durable local anchors before correlation.

A fresh post-confidence-retention rerun is stored at
`/tmp/lumen-live-probe-adverse-severe-reliability-all-vendors-2026-07-26.json`.
Speechmatics and Soniox reproduced WER/CER `0.469/0.373` and `0.286/0.219`.
ElevenLabs varied to `0.469/0.266`, rather than the earlier `0.408/0.288`,
which reinforces the need for repeated streaming runs. Within each provider,
the clean-to-severe native mean moved in the expected direction:

| Vendor-native unit | Clean control | Severe mutation | Calibration warning |
| --- | ---: | ---: | --- |
| Speechmatics final-alternative confidence mean | 0.9932 (39 finals) | 0.8298 (32 finals) | Severe median remained 0.96 and p75 was 1.0 despite 0.469 WER. |
| Soniox final-token confidence | 0.9579 (90 tokens, finalize/ack) | 0.8634 (79 tokens) | Severe median remained 0.984 and p90 was 1.0 despite 0.286 WER. |
| ElevenLabs final-word-logprob mean | -0.0455 (one committed span) | -1.2685 (three committed spans) | Commit-level means are too coarse to locate fragile names or numbers. |

These are single clean/severe observations, not thresholds or calibrated
probabilities. High-score errors and incompatible aggregation units rule out a
session-average warning policy. Claim-level product behavior requires retained
word/span evidence plus repeated labelled clean, mild, severe, language, and
acoustic-lane calibration.

## Fixture: FLEURS Bengali (`bn_in`) dev row 1530

- **Source:** [Google FLEURS on Hugging Face](https://huggingface.co/datasets/google/fleurs),
  `data/bn_in/dev.tsv` and `data/bn_in/audio/dev.tar.gz`
- **License:** CC BY 4.0
- **Downloaded:** 2026-07-26
- **Selected source:** sentence id `1530`, audio
  `3289492805494426112.wav`, 113,280 samples at 16 kHz (7.08 s)
- **Exact normalized reference:** `এটিকে মঙ্গলবার কেটে ফেলার কথা ছিল তবে আদালতের জরুরী রায় আসার পরে এটি বাঁচানো হয়`
- **Local source:** `.qa-fixtures/generated/fleurs-bn-in-dev-3289492805494426112.wav`
- **Probe WAV:** `.qa-fixtures/generated/fleurs-bn-in-dev-3289492805494426112-pcm16.wav`
- **Reference:** `.qa-fixtures/generated/fleurs-bn-in-dev-3289492805494426112.reference.txt`
- **Retained local manifest:** `.qa-fixtures/generated/fleurs-bn-in-dev-3289492805494426112.manifest.json`
- **Derivation:** owner WAV was extracted and converted from 32-bit float to
  PCM16, mono, 16 kHz. No trim, resampling, mixing, or content transform.
- **SHA-256:** dev TSV
  `239a59e4d60a76d4d388d44f72df6d28b91e4526d829186d15ef33fde7a089db`;
  dev archive
  `b7f380b67d50bc59f328af3e1bd8096ab9e728bd0103349b9746ca95ab75ff30`;
  source WAV
  `7e289eb422a38ae828402647579933188aa79c6cdcc470ce31eee480a43f11f0`;
  probe WAV
  `3918125d5fd3282ee5c5b508fa2909345ad6fa196d9d682a15e000d62633d48c`;
  reference
  `042549f6defd48ae17a98876e87e256bb0f942fabd94020f524fcb92867b8f7c`.
- **Privacy boundary:** use only for transcription quality. The public speaker
  and FLEURS demographic label are not consent for enrollment, matching,
  correction learning, or identity evaluation.

Credentialed direct-protocol result on 2026-07-26, with 100 ms sample-clock
pacing and the corrected Unicode-mark-preserving WER/CER scorer:

| Vendor | Final WER | Final CER | First partial | First stable final | Completion | Finding |
| --- | ---: | ---: | ---: | ---: | ---: | --- |
| Speechmatics `standard` | 0.133 | 0.030 | 1,230 ms | 2,738 ms | 7,300 ms | `আদালতের` became `আদালতে`; `জরুরী` used the modern `জরুরি` spelling. Zero non-monotonic partial rewrites. |
| Soniox `stt-rt-v5` | 0.067 | 0.015 | 1,602 ms | 6,394 ms | 7,338 ms | Only the `জরুরী` → `জরুরি` orthographic variant. Zero non-monotonic partial rewrites. |
| ElevenLabs `scribe_v2_realtime` | 0.067 | 0.015 | 2,620 ms | 7,547 ms | 8,298 ms | Same final variant, but all 5 raw partial transitions rewrote prior text, retracting up to 32 normalized characters; tracked by LUM-0123. |

This is a clean single-speaker Bengali control, not an adverse, conversational,
overlap, diarization, or accent-distribution claim. Raw report:
`/tmp/lumen-live-probe-fleurs-bn-in-all-vendors-2026-07-26.json` on the owner
Mac.

Native desktop replay on 2026-07-26 used a fresh isolated data root, Bengali as
the declared language, system-audio capture disabled, managed ElevenLabs
routing, and the exact registered PCM through the development file-as-mic path.
At 00:06, Captions exposed only the legitimate prefix
`এটিকে মঙ্গলবার কেটে ফেলার কথা ছিল, তবে`; it later showed the complete sentence.
None of the raw direct-probe inventions reached the product UI. Two stopped
sessions (`c862cd49-b93c-4088-ac21-2ac5456b33dd` and
`02d841e4-2d8b-43c7-ad13-5f4683751961`) each persisted one segment from
759–6,739 ms:
`এটিকে মঙ্গলবার কেটে ফেলার কথা ছিল, তবে আদালতের জরুরি রায় আসার পরে এটি বাঁচানো হয়।`
Both sessions created one local provisional `A1` acoustic cluster; because the
public fixture is not consent for identity matching, the UI correctly left it
unnamed as `Unknown speaker`. This is one clean native macOS replay, not a
general cross-language, adverse-audio, or platform guarantee.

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

## Native severe one-reader all-vendor replay (2026-07-26)

- **Source/label:** the registered
  `.qa-fixtures/generated/live-probe-exact-1089-adverse-severe.wav` and
  `.qa-fixtures/generated/live-probe-exact-1089.reference.txt` pair above.
- **Method:** rebuilt debug macOS bundle, development file-as-mic at real-time
  pace, system-audio capture off, managed local control plane, a fresh isolated
  data root per accepted run, and terminal SQLite/UI inspection.
- **Scoring boundary:** concatenate saved `transcript_segment.text` in
  chronological order and score with
  `scripts/transcription-qa/metrics.mjs`. These are native terminal scores and
  are intentionally separate from the direct-protocol scores.

| Vendor | Meeting | Isolated root | Saved segments | Terminal WER / CER | Terminal product observation |
| --- | --- | --- | ---: | ---: | --- |
| Soniox | `ef60de2d-10a3-43e0-b531-da88e25d93d7` | `/tmp/lumen-adverse-native-soniox-Jtc5jM` | 6 | 0.327 / 0.197 | One visible speaker; safe empty recap; Assistant abstained on absent decision/owner |
| Speechmatics | `79c5eb65-4291-4396-b137-94e8148a9414` | `/tmp/lumen-adverse-native-speechmatics-final-lSAIrB` | 26 | 0.592 / 0.464 | One visible speaker; four terminal fragment resolutions; LUM-0129 title validator required one bounded repair |
| ElevenLabs | `f16173ee-9917-4370-ad74-9f3225013ee7` | `/tmp/lumen-adverse-native-elevenlabs-final-jO05dW` | 9 | 0.347 / 0.313 | One visible speaker; three provisional plus one durable stored acoustic clusters; safe non-dialogue title |

Negative roots are intentionally retained for regression evidence:

- `/tmp/lumen-adverse-native-speechmatics-8j9mxV` — raw `A1/A2/A3` recap-title
  leak before LUM-0129.
- `/tmp/lumen-adverse-native-speechmatics-postfix-ZvF0OC` — prompt-only
  `Unidentified speaker exchange excerpt` failure.
- `/tmp/lumen-adverse-native-elevenlabs-qnXcts` — first title validator omitted
  semantic multi-party framing and allowed `Bridge scene dialogue with Ricky`.

The final ElevenLabs recap was structurally grounded to transcript timestamps
but repeated `light color` and `Ricky`, which are wrong against the label.
LUM-0130 tracks this transcript-reliability boundary. Public LibriSpeech audio
is used only for transcription/anonymous session-speaker quality; it is not
consent for identity enrollment, correction learning, or cross-session
matching.

## Frozen reference for the three-reader fixture

`.qa-fixtures/generated/librispeech-3speaker-live-20260716.wav` had no committed
reference, so earlier scores against it were not independently reproducible. The
reference is the concatenation, **twice in order**, of these three exact OpenSLR
SLR12 `test-clean` transcripts (CC BY 4.0), giving 158 reference words:

| Reader | Utterance id | Reference text |
| --- | --- | --- |
| 3570 | `3570-5695-0002` | BUT AS WE DESCEND THE SOCIAL SCALE THE POINT IS PRESENTLY REACHED WHERE THE DUTIES OF VICARIOUS LEISURE AND CONSUMPTION DEVOLVE UPON THE WIFE ALONE |
| 1089 | `1089-134686-0006` | THE DULL LIGHT FELL MORE FAINTLY UPON THE PAGE WHEREON ANOTHER EQUATION BEGAN TO UNFOLD ITSELF SLOWLY AND TO SPREAD ABROAD ITS WIDENING TAIL |
| 7176 | `7176-92135-0006` | I'VE GOT A LITTLE IDEA FOR A PLAY ABOUT A MAN AND A WOMAN AND ANOTHER WOMAN AND BUT PERHAPS I'D BETTER KEEP THE PLOT A SECRET FOR THE MOMENT |

Rebuild it by reading those three transcript lines from the local corpus and
concatenating `S1 S2 S3 S1 S2 S3`. Score persisted `transcript_segment.text` in
start-time order with `scripts/transcription-qa/metrics.mjs`. A rendered copy of
the reference and the three accepted hypotheses are kept in
`/tmp/lumen-v3-artifacts/` until the next agent has incorporated them.

The reference covers transcription accuracy only. Speaker acceptance on this
fixture uses anonymous reader cardinality and turn consistency; the corpus
voices are not consent for enrollment, correction learning, or cross-session
matching.

## Native clean three-reader all-vendor replay (2026-07-26)

- **Source/label:** `.qa-fixtures/generated/librispeech-3speaker-live-20260716.wav`,
  52.31 seconds, six alternating turns from LibriSpeech readers 3570, 1089, and
  7176. The three corpus-owner sentences are repeated once in the same order.
- **Method:** rebuilt macOS debug app, real-time file-as-mic, English selected,
  system-audio capture off, a managed live route changed one vendor at a time,
  fresh isolated data root per vendor, and terminal UI/SQLite/document
  inspection. The route was restored to Soniox primary after the run.
- **Scoring boundary:** concatenate persisted transcript segments in start-time
  order. WER/CER uses the frozen six-sentence reference; speaker acceptance
  uses anonymous reader cardinality and turn consistency, not cross-session
  identity.

| Vendor | Meeting / isolated root | Terminal WER / CER | Terminal speaker result | Live and product observation |
| --- | --- | ---: | --- | --- |
| Speechmatics | `86340ebe-4eb8-421a-abf7-691af48b716c` / `/tmp/lumen-3speaker-speechmatics-2RqdkO` | 0.0253 / 0.0086 | 3 durable readers; one separate provisional tail | Pulse showed all three readers by 37 s. Saved Transcript had seven grouped lines; only the terminal word `moment` remained Unknown. Completion was authoritative via `speechmatics_end_of_transcript`. |
| Soniox | `ba0c5944-ad99-42a6-8f2d-e121a0f90639` / `/tmp/lumen-3speaker-soniox-AfylXQ` | 0.0253 / 0.0029 | 3/3 durable; zero saved unknown rows | Pulse briefly exposed two readers and an unknown third, then stop-time convergence produced six correct grouped turns. Completion was authoritative via `soniox_finalize_ack`. |
| ElevenLabs, pre-fix | `557925d9-5b07-4d4d-af3a-66747f018653` / `/tmp/lumen-3speaker-elevenlabs-N3BUO7` | not rescored | **2/3 visible despite three distinct acoustic owners** | Two 7+ s turns from reader 1 stayed provisional solely because they arrived as two vendor finals. First timestamped finals arrived 28.4 s behind the tap. LUM-0118 reopened. |
| ElevenLabs, post-fix | `52e61eb5-cb68-4433-b031-d1bc90cf49d6` / `/tmp/lumen-3speaker-elevenlabs-postfix-4Pwe0o` | **0.0000 / 0.0000** | 3 durable readers; one separate 480 ms provisional tail | Captured replay first improved to 3/3 and 0/8 visible unknown rows. The rebuilt native header and rail showed all three readers; only terminal `moment` remained Unknown. Completion remains honestly `unknown` because ElevenLabs exposes no authoritative submitted-audio acknowledgement. |

The ElevenLabs repair adds no vendor-specific identity trust. It confirms an
anonymous acoustic owner only after two non-overlapping finals each contribute
at least five seconds of unique local evidence. Existing gates for three
shorter finals, one continuous eight-second final, overlapping revisions,
sparse phantom clusters, and conflicting boundaries remain unchanged.

Meeting-intelligence observations from this constructed source are deliberately
bounded. Soniox produced the most conservative recap. Speechmatics and the
post-fix ElevenLabs run produced grounded timestamp links but over-framed the
stitched readings as collaborative brainstorming. The pre-fix ElevenLabs run
also produced a structurally accepted recap with empty evidence sections,
whereas the repeat produced populated sections. LUM-0115 owns repeated
generation and blinded natural-meeting quality; this fixture must not be used
as narrative-summary ground truth.

The same Soniox session exposed LUM-0126: two correct Assistant responses cited
`00:44-00:47` but were rejected because the verifier used the final segment
start (`00:44`) as the source ceiling instead of its captured end
(`00:51.960`). After the bounded fix, the rebuilt app rendered the answer and
both evidence ranges in one 3.544-second call; a citation beyond `00:51` still
fails closed.

## Rebuilt-bundle schema-v3 native acceptance (2026-07-26)

Same fixture and method as the section above, repeated after the rejected
stale-bundle attempt. The bundle executable was confirmed newer than every
`src-tauri` source and confirmed to contain `lexical_evidence_score_kind` plus
all three raw score kinds before any run; each leg used a brand-new isolated root
proven empty, and the saved routing policy was restored and re-read by GET after
every vendor.

| Vendor | Meeting / isolated root | Assertions | Terminal WER / CER | Lexical evidence | Completion |
| --- | --- | ---: | ---: | --- | --- |
| Speechmatics | `0c7e0f51-0c2e-451a-9fcc-bd74cd4123e8` / `/tmp/lumen-v3-speechmatics-pGHcBZ` | 17/17 | 0.0253 / 0.0114 | 117/117 segments, 158 units, 0.52–1.0 | `complete` via `speechmatics_end_of_transcript` |
| Soniox (direct lane) | `9b4f06fe-4f6b-4571-8a69-5b299a86b279` / `/tmp/lumen-v3-soniox-dI8wAE` | 18/18 | 0.0253 / 0.0057 | 13/13 segments, 269 units, 0.415–1.0 | `complete` via `soniox_finalize_ack` |
| ElevenLabs, pre-fix | `4326ecd5-709a-4696-8182-7cd363a65b65` / `/tmp/lumen-v3-elevenlabs-vlu9n0` | 17/17 | 0.0316 / 0.0142 | 9/9 segments, 159 units, −8.9518 to −0.000149 | honestly `unknown` |
| ElevenLabs, post-LUM-0131 | `c12353d1-dbe9-4c0e-8ee1-22dffdb92482` / `/tmp/lumen-v3-el-postfix-oIwWxD` | 17/17 | **0.0253 / 0.0114** | 158 scored units, −2.0639 to −0.000314 | honestly `unknown` |

The pre-fix ElevenLabs leg is retained as negative evidence: it persisted a
durable `<|en|>` control-token segment with a `NULL` speaker and produced an
all-empty recap. The post-fix leg has zero control-token segments in SQLite and
in the transcript document, zero `NULL`-speaker segments, and a populated
grounded recap. Both defects have their own tickets (LUM-0131, LUM-0132), and a
turn-boundary attribution leak seen on both Speechmatics and ElevenLabs is
LUM-0133.

## Fixture: AMI Meeting Corpus `ES2002a` — natural multi-party meeting

The first **natural** meeting fixture. Every prior recap/Assistant observation
came from stitched LibriSpeech read speech, which this registry explicitly says
must not be used as narrative-summary ground truth. This fixture closes that gap:
it is a real four-person kick-off meeting with overlap, disfluencies, laughter,
and non-speech events, and it ships with human-written summaries and
human-answered questions.

- **Audio source:** [AMI Meeting Corpus](https://groups.inf.ed.ac.uk/ami/corpus/),
  `ES2002a`, `Mix-Headset` mixdown.
- **Audio licence:** CC BY 4.0. Attribution required; redistribution and
  research/evaluation use permitted. Audio stays local under `.qa-fixtures/`
  (git-ignored) and is never redistributed from this repo.
- **Annotation source:** [QMSum](https://github.com/Yale-LILY/QMSum) (MIT,
  Yale-LILY), `data/ALL/train/ES2002a.json`.
- **Downloaded:** 2026-07-26.
- **Local corpus paths:** `.qa-fixtures/corpora/ami/ES2002a.Mix-Headset.wav`,
  `.qa-fixtures/corpora/qmsum/ES2002a.json`.
- **Shape:** 1,272.6 s (21.2 min), mono, 16 kHz PCM — already the replay format,
  so no resample, trim, or mix transform was applied.
- **Speakers:** four labelled roles — Project Manager, Marketing, Industrial
  Designer, User Interface.
- **Transcript reference:** `.qa-fixtures/generated/ami-es2002a.reference.txt`,
  3,100 words. Built by concatenating the 287 QMSum turns in order and removing
  AMI annotation markers (`{vocalsound}`, `{disfmarker}`, `{gap}`, …) — those are
  not speech, and the scorer's normalizer would otherwise count `vocalsound` as
  a spoken word and inflate WER.
- **Human ground truth:** `.qa-fixtures/generated/ami-es2002a.truth.json` retains
  the QMSum whole-meeting summary, six specific query/answer pairs, the two
  annotated topics, and the speaker roles.
- **SHA-256:** audio
  `9c76866990fcc8b84006dc32d273ad99df439090b748ebe72103bb78c3216ee7`;
  reference
  `7ef4f9394f6e8c251fbd699a69b79d888d59d6f70b866181ef5d4b85f6c127c8`;
  truth
  `1e2b6c22da16b36c0a9ef39b31754dbaaa87629109674155a7ee846ecaad26f0`.

### What this fixture may and may not prove

- **May prove:** transcript accuracy on natural conversational speech; recap
  factuality and coverage against a human whole-meeting summary; Assistant
  answer quality against six human-written answers; speaker **cardinality**
  against a known four-participant truth.
- **May not prove:** DER. QMSum turns carry speaker and content but no
  timestamps, so this fixture supports cardinality and turn consistency, not
  diarization error rate. Use the AMI word-level annotations if DER is needed.
- **Privacy boundary:** AMI participants consented to corpus release for
  research. That is **not** consent for voiceprint enrollment, correction
  learning, or cross-session biometric matching in this product. Use for
  transcription, summary, and assistant quality only — the same boundary applied
  to LibriSpeech and FLEURS.
- QMSum's train/val/test split matters for model training, not for evaluating a
  shipped product; `ES2002a` is from the train split and that is recorded here
  so the choice is explicit rather than accidental.

## Product Marketing Meeting YouTube UI regression (local-only working labels)

- **Source:** `https://www.youtube.com/watch?v=lBVtvOpU80Q` — *Product Marketing
  Meeting (weekly) 2021-06-28*.
- **Local path:** formerly `.loopdriver/fixtures/youtube/lBVtvOpU80Q/`; that
  cache was deleted when loopdriver was retired (2026-07-30). Re-download
  from the source into any gitignored local directory (never redistributed)
  and point `LUMEN_TEST_AUDIO_FILE` at it.
- **Excerpt:** 00:00–02:15, 16 kHz mono WAV; four sequential voices in the
  excerpt, with the second voice entering at 01:10 and voices three/four after
  01:52.
- **Labels:** local `reference.rttm` working annotation derived from visible
  speaker/transcript handoffs. It is a UI/cardinality regression fixture, not
  expert DER truth and does not annotate overlap.
- **Reproduction:** launch the debug bundle with
  `LUMEN_TEST_AUDIO_FILE="<local fixture dir>/youtube/lBVtvOpU80Q/replay-16k-mono.wav"`,
  disable system-audio capture, open Pulse → Transcript, and verify sequential
  `Speaker 1`/`2`/`3`/`4` labels with no permanent `Identifying…` rows.

## AMI manual annotations — per-speaker timing truth (2026-07-26)

- **Source:** `https://groups.inf.ed.ac.uk/ami/AMICorpusAnnotations/ami_public_manual_1.6.2.zip`
- **Licence:** CC BY 4.0, same as the audio.
- **Local path:** `.qa-fixtures/corpora/ami-annotations/` (git-ignored).
- **Derived truth:** `.qa-fixtures/generated/ami-es2002a.speaker-truth.json` and
  `ami-es2004a.speaker-truth.json` — `{speaker, start, end}` per annotated
  segment, taken from `transcriber_start`/`transcriber_end` in
  `segments/<meeting>.<A-D>.segments.xml`.

| Meeting | Segments | Speakers | Speech | Annotated span | Recording |
| --- | ---: | ---: | ---: | --- | ---: |
| ES2002a | 277 | 4 (A 97 s, B 490 s, C 45 s, D 386 s) | 1,018 s | 50.2–1,109.5 s | 1,272.6 s |
| ES2004a | 283 | 4 (A 132 s, B 432 s, C 192 s, D 296 s) | 1,052 s | 0.0–1,048.7 s | 1,049.4 s |

**Read this before scoring anything against these meetings.** ES2002a's
annotation ends 163 seconds before its recording does; that tail is real
post-meeting chatter, not silence, and scoring it against the QMSum reference
counts it as insertions. Doing so inflated every ES2002a WER by roughly 0.08–0.10
and manufactured a spurious "tail attribution collapse" that consumed four wrong
hypotheses and one retracted ticket. **Always intersect the scoring window with
the annotated span.**

Unlike QMSum, these annotations carry timestamps, so they support DER and
per-speaker attribution measurement — not just cardinality. That is the missing
capability the speaker work has been blocked on.

**Superseded for attribution scoring** by the words-layer fixtures below. These
two `speaker-truth.json` files are kept, unmodified, only so previously
published numbers remain reproducible. Do not score new attribution work
against them.

## AMI manual annotations — word-level timing truth (2026-07-27)

- **Source:** `https://groups.inf.ed.ac.uk/ami/AMICorpusAnnotations/ami_public_manual_1.6.2.zip`,
  **words layer** — `words/<meeting>.<A-D>.words.xml`, one file per speaker,
  declared `ISO-8859-1`.
- **Licence:** CC BY 4.0, same as the audio and the segments layer.
- **Local path:** `.qa-fixtures/corpora/ami-annotations/words/` (git-ignored).
- **Generator:** `scripts/transcription-qa/build-ami-speaker-truth.mjs`
  (committed; unit tests in `build-ami-speaker-truth.test.mjs`, run by
  `pnpm transcription:qa:test`). Deterministic — two runs on the same input
  produce byte-identical output. Reproduce with:

  ```
  node scripts/transcription-qa/build-ami-speaker-truth.mjs \
    --words .qa-fixtures/corpora/ami-annotations/words \
    --out .qa-fixtures/generated \
    --old-truth-dir .qa-fixtures/generated
  ```

- **Derived truth:**
  - `.qa-fixtures/generated/ami-<meeting>.word-truth.json` — `{speaker, start,
    end}` per real word token, globally sorted. The finest truth this corpus
    supports.
  - `.qa-fixtures/generated/ami-<meeting>.turn-truth.json` — the same words
    merged per speaker across gaps shorter than `--max-gap` (default **0.5 s**).
    The merge rule is stated and reproducible, unlike the annotation's blocks.
- **Token selection:** `<w>` elements only. Dropped: `punc="true"` (zero-width
  punctuation timestamps), non-numeric/NaN times, durations ≤ 0, and every
  non-word element. What actually occurs in these eight files, all skipped:
  `vocalsound` (138), `disfmarker` (90), `gap` (8). Kept deliberately:
  `trunc="true"` (79) and `mispronounced="true"` (2) — those are real speech.
  1,026 punctuation tokens dropped; zero bad-time and zero non-positive-duration
  tokens occurred.

| Meeting | Words | Turns @0.5 s | Speaker-time | Wall-clock speech | Word-level overlap | Median / max turn |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| ES2002a | 2,600 | 233 | 890.5 s | 807.3 s | 80.7 s | 1.26 s / 32.00 s |
| ES2004a | 2,614 | 260 | 923.4 s | 787.3 s | 124.3 s | 0.94 s / 43.33 s |

**Why this replaces the segment layer.** Measured by the generator against the
old `speaker-truth.json` files:

| Meeting | Old segment span | Real speech | Silence inside it | Overlap @turn | Overlap @word | Spurious overlap |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| ES2002a | 1,018.5 s | 890.5 s | 128.0 s (**12.6 %**) | 143.3 s | 80.7 s | 62.7 s (**43.7 %**) |
| ES2004a | 1,051.7 s | 923.4 s | 128.3 s (**12.2 %**) | 183.6 s | 124.3 s | 59.3 s (**32.3 %**) |

So roughly an eighth of the old turn-level "speech" is silence, and **a third to
nearly half of every annotated overlap is not overlap at all** — it is an
interjection landing inside a pause the segment layer swallowed. Any attribution
or DER number scored against the segment layer carries that bias.

**Honest limits of the words layer** — it is better, not perfect:

- Silence in the old segments is concentrated at the edges of *short* segments
  (< 2 s segments are ~45 % silence; ≥ 20 s segments only ~1–2 %), because the
  transcriber's `transcriber_start`/`transcriber_end` pad each utterance.
- Inside a continuous run the AMI word times are contiguous (word *n*'s end is
  word *n+1*'s start), so intra-run pauses are absorbed into word **durations**
  rather than left as gaps. 5.7 % / 5.9 % of word tokens run longer than 1 s and
  carry ~23 % of all speech time. That is why ES2004a still yields one 43.3 s
  turn at a 0.5 s gap threshold. The word layer therefore under-reports short
  pauses; it does not over-report speech the way the segment layer does.
- Both figures above are floors on the bias, not point estimates of true speech.
- The 2026-07-26 warning still applies: ES2002a's annotation ends 163 s before
  its recording. **Always intersect the scoring window with the annotated span.**

**Privacy boundary:** unchanged and non-negotiable. AMI participants consented
to corpus release for research; that is **not** consent for voiceprint
enrollment, correction learning, or cross-session biometric matching. These
fixtures are for offline timing/attribution scoring only.

## Fixture: AMI `TS3004a` — third natural-meeting baseline (2026-07-28)

- **Why this meeting:** Twente-site four-speaker Product/test meeting, adding a
  different recording site and participant cohort to Edinburgh `ES2002a` and
  `ES2004a`. It has QMSum whole-meeting and query-focused summary truth plus
  AMI manual per-word speaker times.
- **Audio source:** official AMI `TS3004a.Mix-Headset.wav`, CC BY 4.0.
- **Annotation sources:** QMSum `Product/test/TS3004a.json` (MIT) and AMI manual
  annotations 1.6.2 words/segments layers (CC BY 4.0).
- **Local paths:** `.qa-fixtures/corpora/ami/TS3004a.Mix-Headset.wav`,
  `.qa-fixtures/corpora/qmsum/TS3004a.json`, and
  `.qa-fixtures/corpora/ami-annotations/{words,segments}/TS3004a.*.xml`.
- **Audio shape:** 1,345.322625 s, mono 16 kHz PCM, 43,050,368 bytes. No trim,
  resample, mix, denoise, loudness change, or content transform.
- **QMSum shape:** 435 ordered human transcript turns, four roles, one
  whole-meeting summary, six specific question/answer pairs, three topics.
- **Derived lexical reference:** 3,637 whitespace words at
  `.qa-fixtures/generated/ami-ts3004a.reference.txt`. Built by
  `scripts/transcription-qa/build-qmsum-fixture.mjs`, which concatenates turns
  in source order, removes AMI brace markers and normalizes whitespace. The
  same script reproduces the frozen ES2002a reference byte-for-byte.
- **Derived summary/Assistant truth:**
  `.qa-fixtures/generated/ami-ts3004a.truth.json`, retaining roles, the human
  whole-meeting summary, all six specific answers, evidence-turn spans and
  topics.
- **Derived speaker truth:** 3,045 real timed words and 346 turns at the stated
  0.5 s merge gap. Speaker-time 1,005.20 s, wall-clock lexical speech 875.77 s,
  genuine word-level overlap 112.56 s. Per speaker: A 1,498 words/462.61 s,
  B 545/180.85 s, C 327/118.65 s, D 675/243.09 s.
- **Checksums:** audio
  `ca3bc00d6c85451918290b0a3dd137e322ad8b063fd26f71fe3bdaa42ad66719`;
  QMSum JSON
  `dcd543b2ebe895069a33cd3b1e0bf3e7072010bc32e34c31798d43a9a4616c10`;
  reference
  `8c3758e4384e4d8ac2471b01188cd13399c3c27bc9bfc8d956612b21a62e94ae`;
  summary/Assistant truth
  `6d947527e1b7ef2767df11d4238b802456febdd09e9bbdfac770382ff0db2f1c`;
  word truth
  `23a0aea7ff5ebe013b8baa33cd1c18486d2d86e1d6013d4b9aa75335bfcd9b79`;
  turn truth
  `7862b57107f09f54726e66d3511567f2dd1839ea8c1cbee8f886ba322b221d23`.
- **Active verification:** native Speechmatics/Soniox/ElevenLabs matrix is in
  progress under LUM-0137. Do not quote a TS3004a vendor score until all three
  isolated roots are terminal and the route has been restored.
- **Privacy boundary:** transcription, anonymous session-speaker attribution,
  recap and Assistant evaluation only. Do not enroll, name, match, or learn a
  cross-session biometric identity from these corpus voices.

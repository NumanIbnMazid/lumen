# Labelled-audio audit corpus for speaker identity and live transcription

**Date:** 2026-07-25

**Scope:** public or officially distributed audio with independent speaker/transcript truth for auditing Lumen's speaker identification, diarization, transcription quality, and live latency
**Source policy:** primary sources only: dataset-owner pages and repositories, NIST evaluation material, and original papers

## Executive findings

1. **Use NOTSOFAR-1 as the primary English acceptance corpus.** Its current open release is unusually well matched to Lumen: real far-field meetings; 4–8 attendees; single- and multi-channel devices; close-talk recordings for enrollment; and per-meeting `gt_transcription.json`, `gt_meeting_metadata.json`, and `devices.json`. The transcript reference contains speaker aliases, segment boundaries, text, and word timings. The open ground-truth evaluation subset is CC BY 4.0 and is explicitly intended for open research. [Microsoft NOTSOFAR-1 repository](https://github.com/microsoft/NOTSOFAR1-Challenge) [ground-truth eval-small tree](https://huggingface.co/datasets/microsoft/NOTSOFAR/tree/main/benchmark-datasets/eval_set/240629.1_eval_small_with_GT)
2. **A 44.4-second live lag is not a diarization-quality metric and labelled audio will not fix it by itself.** The replay harness must independently timestamp capture, engine enqueue/dequeue, vendor send/ack, result receipt, and UI application. Google defines endpoint latency as the time until a hypothesis is finalized after the user stops speaking; emission latency is the delay before hypothesized words are emitted. NIST separately reports runtime factor against source-audio duration. Lumen needs all three concepts—queue backlog, word/partial emission, and finalization—not one overloaded “lag” number. [Google streaming ASR latency definition](https://research.google/pubs/a-streaming-on-device-end-to-end-model-surpassing-server-side-conventional-model-quality-and-latency/) [Google FastEmit](https://research.google/pubs/fastemit-low-latency-streaming-asr-with-sequence-level-emission-regularization/) [NIST OpenASR21](https://tsapps.nist.gov/publication/get_pdf.cfm?pub_id=934557)
3. **Score speaker activity and speaker identity separately.** DER/JER answer “who spoke when” after an optimal anonymous-speaker mapping; they do not prove that `Ron` remained `Ron`, that an enrolled person was named correctly, or that 18 durable profiles were justified. NOTSOFAR's close-talk files and aliases support a separate enrollment/identification test without treating a diarization label as an identity.
4. **Score with the difficult diarization convention by default:** zero collar and overlap included. The official DIHARD `dscore` implementation defines DER as missed speech + false-alarm speech + speaker confusion, defines JER per mapped speaker, and defaults to a 0 ms collar with reference overlap scored. Report both; DER can exceed 100%, while JER is bounded and prevents a dominant speaker from hiding weak minority-speaker performance. [DIHARD `dscore`](https://github.com/nryant/dscore)
5. **Bengali needs a separate labelled lane.** No owner-hosted Bengali meeting corpus found here combines natural multi-speaker meetings, word-level transcripts, speaker activity, and permissive direct download. Use OpenSLR SLR53 and FLEURS/Common Voice Bengali for lexical and single-speaker identity tests, then create deterministic 2–4-speaker mixtures with exact generated RTTM. Label these results as synthetic-mixture results, not natural-meeting accuracy.
6. **“Bad data” should normally be generated from good truth.** Add noise, reverberation, competing speech, clipping, bandwidth loss, and transport faults to a fixed reference while retaining a transform manifest. Do not calculate WER against a known-invalid transcript or treat vendor output as ground truth.

## Primary acceptance corpus: NOTSOFAR-1

### Why it is the best fit

The owner currently describes 237 released meetings averaging six minutes, recorded in 30 conference rooms with 4–8 attendees and 35 unique speakers. The open release provides train, development, and two ground-truth evaluation subsets. `240629.1_eval_small_with_GT` contains 80 meetings and 16 hours for each single-/multi-channel track; the owner explicitly recommends it for resource-constrained evaluation and licenses the repository data under CC BY 4.0. A Hugging Face read token is required for the official downloader. [release and download documentation](https://github.com/microsoft/NOTSOFAR1-Challenge#notsofar-1-datasets) [20 GB eval-small directory](https://huggingface.co/datasets/microsoft/NOTSOFAR/tree/main/benchmark-datasets/eval_set/240629.1_eval_small_with_GT)

Each meeting directory contains:

- one `gt_transcription.json` list whose records include `speaker_id`, `ct_wav_file_name`, `start_time`, `end_time`, `text`, and per-word `[word, start, end]` timing;
- `gt_meeting_metadata.json` with meeting duration, room, participant count and aliases, topic, condition hashtags, and alias-to-close-talk-device mapping;
- `devices.json` with channel count, close-talk/far-field designation, and relative WAV paths;
- one close-talk WAV per participant;
- multiple far-field devices, including one-channel `sc_*/ch0.wav` inputs suitable for Lumen's mono path.

Those exact file names and layouts are visible in the official ground-truth data tree and are consumed by the owner's download/evaluation code. [eval-small meeting tree](https://huggingface.co/datasets/microsoft/NOTSOFAR/tree/main/benchmark-datasets/eval_set/240629.1_eval_small_with_GT/MTG) [official dataset utility](https://github.com/microsoft/NOTSOFAR1-Challenge/blob/main/utils/notsofar_dataset.py)

### Frozen eight-meeting stress suite

Freeze these meetings from `benchmark-datasets/eval_set/240629.1_eval_small_with_GT/MTG`. They total about 52 minutes before running the second device or any corruptions.

| Meeting | Owner condition | Speakers | Primary mono file | What it isolates |
|---|---|---:|---|---|
| `MTG_32046` | `#TurnsNoOverlap` | 5 | `sc_meetup_0/ch0.wav` | clean turn-taking control |
| `MTG_32000` | `#NaturalMeeting` | 4 | `sc_meetup_0/ch0.wav` | ordinary meeting baseline |
| `MTG_32107` | `#DebateOverlaps` | 7 | `sc_meetup_0/ch0.wav` | high count plus argumentative overlap |
| `MTG_32185` | `#ShortTurnsOverlap` | 6 | `sc_panacast_0/ch0.wav` | backchannels and brief overlapping turns |
| `MTG_32022` | `#TransientNoise=high` | 5 | `sc_meetup_0/ch0.wav` | nonstationary acoustic interference |
| `MTG_32178` | `#FarLowTalker=Rachel` | 6 | `sc_meetup_0/ch0.wav` | weak/far minority speaker |
| `MTG_32109` | `#LeaveAndJoin=Linda` | 7 | `sc_studio_0/ch0.wav` | identity continuity after absence |
| `MTG_32110` | `#YesOkHmm` | 7 | `sc_studio_0/ch0.wav` | very short acknowledgement retention |

The owner publishes condition-level baseline breakdowns for `#DebateOverlaps`, `#TurnsNoOverlap`, `#TransientNoise=high`, and `#TalkNearWhiteboard`, which makes these tags intended analysis strata rather than inferred labels. [NOTSOFAR baseline condition table](https://github.com/microsoft/NOTSOFAR1-Challenge#-baseline-results-on-notsofar-dev-set-1)

For device robustness, repeat each session on its other one-channel device from `devices.json`; do not average both devices without reporting them separately. Convert each reference segment to RTTM with the JSON `speaker_id`, `start_time`, and `end_time`. Preserve the word-timing JSON for WER/tcpWER and latency alignment.

### Speaker identification protocol

For every participant in a meeting:

1. Select a clean, non-overlapping 15–30 second enrollment span from the participant's referenced `close_talk/CT_*.wav`; keep the selected source intervals in the fixture manifest.
2. Enroll the alias only from that span.
3. Replay the far-field mono file without exposing the alias or close-talk channel to the live engine.
4. Score, in addition to DER/JER:
   - speech-weighted top-1 identity accuracy;
   - per-person recall, especially the tagged low/far/returning participant;
   - unknown/abstain duration;
   - false accepts and false rejects at the product threshold;
   - durable identities created without reference support;
   - identity changes after a speaker leaves and rejoins.

Also form same-speaker and different-speaker close-talk/far-field pairs and report EER plus the deployed-threshold false-accept/false-reject rates. VoxSRC identifies EER and minimum detection cost as standard speaker-verification measures, but its original VoxCeleb audio is no longer owner-downloadable, so NOTSOFAR is the practical lawful source for new Lumen fixtures. [VoxSRC metrics and task definition](https://www.robots.ox.ac.uk/~vgg/data/voxceleb/competition2020.html) [VoxCeleb1 availability notice](https://www.robots.ox.ac.uk/~vgg/data/voxceleb/vox1.html)

## Complementary labelled corpora

| Corpus | Exact data/annotations | Conditions covered | License and access | Recommended use |
|---|---|---|---|---|
| AMI Meeting Corpus | Owner-hosted signal chooser; select `Headset mix`, individual headsets, and microphone-array channels. Download manual NXT annotations `v1.6.2` (22 MB), which include orthographic transcription. The pyannote/BUT `only_words` setup provides deterministic RTTM/UEM and a fixed ASR partition derived from those manual annotations. For an owner-defined unseen scenario-only evaluation set, freeze all `a`/`b`/`c`/`d` meetings under `ES2004`, `ES2014`, `IS1009`, `TS3003`, and `TS3007` (20 meetings). | English meetings; close versus far field; natural and scenario speech; overlap | Signals/transcripts and some annotations CC BY 4.0; direct owner download. [AMI download](https://groups.inf.ed.ac.uk/ami/download/) [owner partitions](https://groups.inf.ed.ac.uk/ami/corpus/datasets.shtml) [fixed diarization setup](https://github.com/pyannote/AMI-diarization-setup) | A smaller English geometry baseline and an independent check that NOTSOFAR-specific JSON conversion is not biasing results. |
| LibriCSS | Official `for_release.zip`, prepared by the owner script into conditions `0L`, `0S`, `OV10`, `OV20`, `OV30`, `OV40`; seven-channel and microphone-0 mono; `utterance_transcription.txt`; eight speakers per mini-session; ten one-hour sessions split into six ten-minute overlap conditions. | Controlled 0–40% overlap, quick/long turn gaps, far-field re-recording | Official Google Drive download through owner script. Repository code is Apache-2.0, but the repository does not clearly state a separate data-archive license; keep the archive local and obtain explicit confirmation before redistributing derived audio. [owner repository and task layout](https://github.com/chenzhuo1011/libri_css) [download/preparation script](https://github.com/chenzhuo1011/libri_css/blob/master/dataprep/scripts/dataprep.sh) [original paper](https://www.microsoft.com/en-us/research/wp-content/uploads/2020/04/ICASSP2020__Continuous_speech_separation__dataset_and_analysis.pdf) | Controlled overlap dose-response. Use the continuous segments for latency, WER, and speaker-count stress; do not substitute it for natural meetings. |
| CHiME-6 | Start with `CHiME6_dev.tar.gz` (11 GB), `CHiME6_eval.tar.gz` (12 GB), and `CHiME6_transcriptions.tar.gz` (2.4 MB). Dev contains two dinner parties, eight speakers, 4:27 hours, and 7,440 utterances; eval contains two parties, eight speakers, 5:12 hours, and 11,028 utterances. Every four-person session has participant-worn binaural audio plus six four-channel arrays, for 32 microphone channels. Per-session JSON gives `session_id`, room location, `speaker`, `words`, aligned `start_time`/`end_time`, and reference array; transcripts retain `[noise]`, `[inaudible]`, `[laughs]`, and `[redacted]`. | Natural conversational English in 20 real homes; reverberation, household noise, overlap, missing/unreliable microphones, clock skew | CC BY-SA 4.0; direct OpenSLR download. OpenSLR's CHiME-6 copy fixes CHiME-5 array synchronization errors. [OpenSLR SLR150](https://www.openslr.org/150/) [official data and annotation specification](https://chimechallenge.github.io/chime6/track1_data.html) | Best independent naturally noisy/reverberant English stress set. Keep dev and eval separate; do not use eval binaural channels for diarization, enhancement, or recognition. |
| AliMeeting | `Eval_Ali.tar.gz` (3.42 GB) is the smallest official split and includes eight real 15–30 minute meetings with far-field 8-channel and near-field headset audio, high-quality transcripts, and diarization material. | Mandarin; 2–4 speakers; real rooms; varied overlap | CC BY-SA 4.0; direct owner URL through OpenSLR. [OpenSLR SLR119](https://www.openslr.org/119/) | Multilingual real-meeting control and near-/far-field identity comparison. |
| AISHELL-4 | `test.tar.gz` (5.2 GB); accurate transcript and speaker activity; 211 meetings in the full corpus, 4–8 speakers, 8-channel arrays. | Mandarin; short pauses, quick turns, overlap, noise, 4–8 speakers | CC BY-SA 4.0; direct OpenSLR download. [OpenSLR SLR111](https://www.openslr.org/111/) | High-count natural multilingual stress after the English suite passes. |
| OpenSLR SLR53 Bengali | `utt_spk_text.tsv` plus `asr_bengali_0.zip` … `asr_bengali_f.zip`; approximately 196,000 utterances. Each TSV row has file ID, anonymized user ID, and manually quality-checked transcript. | Bengali lexical recognition and within-release speaker consistency | CC BY-SA 4.0; direct archives and published MD5 file. There is no canonical evaluation split. [OpenSLR SLR53](https://www.openslr.org/53/) [resource index](https://www.openslr.org/resources/53/) | Freeze a speaker-disjoint local test split and generate exact 2/3/4-speaker mixtures. Report that it is a Lumen-defined split. |
| Google FLEURS Bengali | Hugging Face config `google/fleurs`, `bn_in`: 3,006 train, 402 validation, and 920 test examples; 16 kHz audio, normalized and raw transcription, and language/gender fields. FLEURS uses 2,009 parallel sentences and about 12 hours per language, with train speakers disjoint from dev/test. | Bengali ASR and language-routing control; clean read speech | CC BY 4.0; official Google dataset repository. [Google FLEURS paper page](https://research.google/pubs/fleurs-few-shot-learning-evaluation-of-universal-representations-of-speech/) [dataset card, split sizes, and schema](https://huggingface.co/datasets/google/fleurs/blob/main/README.md) | Canonical clean Bengali WER/CER gate. It is read speech, not a diarization corpus. |
| AI4Bharat IndicVoices Bengali | Hugging Face config `bengali`; use the curated `valid` split for a fixed test lane. For original recordings, download all five non-overlapping full-length archives, `v1_Bengali_train.tgz` … `v5_Bengali_train.tgz`; each audio file has a paired JSON metadata/annotation file. The current release describes 23.7K hours across 22 languages and 51K speakers: 8% read, 76% extempore, and 15% conversational, with 11.2K hours transcribed. Inspect Bengali JSON before claiming turn-level or RTTM truth. | Natural and spontaneous Bengali; extempore and conversational speech; broad geographic/demographic coverage | CC BY 4.0, but Hugging Face access is gated on sharing contact information and using an access token. Full recordings are owner-hosted separately. [official dataset card and archive pattern](https://huggingface.co/datasets/ai4bharat/IndicVoices) | Spontaneous Bengali ASR and robustness lane. It improves ecological coverage over read speech, but should not be scored as diarization until its recording-level JSON is validated for overlapping, time-aligned speaker turns. |
| AI4Bharat IndicVoices-R Bengali | Download the Bengali archive listed in the owner repository's `data_links.txt` and its manifest. The derived corpus contains 1,704 enhanced hours from 10,496 speakers across 22 languages. Manifest fields include `filename`, normalized and verbatim text, `speaker_id`, scenario/task, demographics, verification report, SNR, C50, pitch, and CER. | Clean, enhanced Bengali multi-speaker speech with unusually rich quality and speaker metadata | CC BY 4.0; direct owner links in the repository. [AI4Bharat IndicVoices-R repository](https://github.com/AI4Bharat/IndicVoices-R) | Clean Bengali speaker-ID/enrollment anchor and metadata-stratified ASR. Because it is enhanced TTS-oriented material derived from IndicVoices, pair it with raw audio and frozen corruptions for robustness conclusions. |
| Mozilla Common Voice 25.0 | Locale `bn` (24.84 GB) and `en` (87.84 GB); use the supplied train/dev/test TSVs. Rows include hashed `client_id`, audio path, expected text, votes, and optional accent/variant/demographics. | Bengali/English speaker diversity and self-declared accent slices | CC0-1.0, but downloading also forbids identifying speakers and re-hosting/re-sharing the dataset. Treat `client_id` only as a within-release pseudonymous grouping key. [Mozilla release catalog](https://commonvoice.mozilla.org/en/datasets) [Mozilla field and usage terms](https://datacollective.mozillafoundation.org/datasets/cmn2avimf019no107bb37vfx8) | Accent-stratified ASR and deterministic mixtures. Keep raw and derived audio local; never use it to infer real identities. |

### Restricted or unavailable benchmarks

- **DIHARD III** is a high-value domain stress set—restaurant speech, clinical recordings, broadcast interviews, meetings, telephone speech, and amateur web video—with 16 kHz mono FLAC, RTTM, segmentation, and UEM. It is not a frictionless public fixture: the 34-hour development release is distributed under an LDC non-member agreement, and the old challenge download license has ended. Use it only if Lumen obtains the LDC release; do not fetch a mirror. [LDC2022S12 catalog](https://catalog.ldc.upenn.edu/LDC2022S12) [DIHARD access notice](https://dihardchallenge.github.io/dihard3/faq.html)
- **VoxCeleb1/VoxCeleb2** still publish official trial lists and metadata terms, but Oxford says the URLs, audio, and identifying metadata are no longer downloadable from its site. Do not newly source audio from an unofficial mirror. Preserve already-lawful local material only if its provenance is recorded. [VoxCeleb1 owner page](https://www.robots.ox.ac.uk/~vgg/data/voxceleb/vox1.html) [VoxCeleb2 owner page](https://www.robots.ox.ac.uk/~vgg/data/voxceleb/vox2.html)
- **VoxConverse** remains useful for already-lawful fixtures, but its owner page currently says audio is unavailable. It cannot be the reproducible download path for a new audit. [VoxConverse owner page](https://www.robots.ox.ac.uk/~vgg/data/voxconverse/)

## Reproducible adverse-data matrix

### Acoustic corruptions that preserve truth

Apply every transform to a byte-identical clean source and write the transform parameters, tool version, random seed, source checksum, output checksum, peak level, and duration to a JSON manifest.

| Fault | Frozen levels | Expected diagnostic value |
|---|---|---|
| Additive nonspeech noise | SNR `+20`, `+10`, `0`, `-5` dB | false speech, hallucinated text, profile creation from noise |
| Competing speech | target-to-interferer `+10`, `0`, `-5` dB; 10%, 20%, 40% scheduled overlap | secondary-speaker recall, confusion, attribution WER |
| Reverberation | one short, medium, and long-decay RIR | far-field clustering drift and endpoint delay |
| Low level | peak `-12`, `-24`, `-36` dBFS | weak-speaker misses and gain assumptions |
| Hard clipping | clip 1%, 5%, 15% of samples | embedding instability and ASR substitution growth |
| Bandwidth/sample format | canonical 16 kHz; 8 kHz narrowband upsampled to 16 kHz; production 44.1/48 kHz conversion path | resampler and declared-rate defects |
| Long continuous speech | 10, 30, and 60 minutes with sparse silence | accumulating queue/backpressure defects |

Use OpenSLR SLR28 `rirs_noises.zip` (1.3 GB) for 16 kHz real/simulated RIRs plus isotropic and point-source noise; it is Apache-2.0. Use the `noise` portion of MUSAN when broader noise classes are needed; OpenSLR distributes the 11 GB corpus under CC BY 4.0. [OpenSLR SLR28](https://www.openslr.org/28/) [OpenSLR MUSAN](https://www.openslr.org/17/)

Noise and RIR convolution preserve reference timing. If a transform changes duration, regenerate every segment/word time from sample indices and verify the rendered duration; never reuse the original RTTM blindly.

### Transport and scheduler faults

These are harness-level tests and must not modify the reference audio:

- deterministic 20/60/120/240 ms packet cadences;
- ±20/±100/±250 ms send jitter around a sample-clock deadline;
- one dropped, duplicated, and delayed packet at known sample offsets;
- a bounded two-second and ten-second consumer stall;
- UI thread pause while audio transport continues;
- reconnect at a known word boundary and during overlap;
- end-of-stream immediately after speech versus a two-second silence tail;
- deliberately wrong declared sample rate or channel count, which must fail loudly rather than continue with plausible but mis-timed output.

The clean path must pass before fault injection. A fault run is successful only if it either stays within its explicit degradation budget or emits an observable error/recovery state; silent unbounded backlog is a failure.

## Metric contract

### Diarization and identity

Use the official `dscore` convention as the normative reference:

```text
DER = (missed speaker time + false-alarm speaker time + confused speaker time)
      / total reference speaker time
```

Run with zero collar and overlap included, and report the three DER components. Report JER, exact speaker-count rate, count MAE, overlap recall, short-turn recall (`<1 s` and `<500 ms`), per-speaker recall, and unsupported durable identities. `dscore` documents that DER may exceed 100% and that JER is averaged after an optimal one-to-one speaker mapping. [DIHARD `dscore` definitions and CLI](https://github.com/nryant/dscore)

Do not use a 250 ms collar/ignore-overlap score as the only product metric; those settings erase precisely the short-turn/overlap failures under audit. A compatibility score may be published second if comparing with a paper that used those settings.

### Transcription

NIST defines:

```text
WER = (substitutions + deletions + insertions) / reference words
```

Use corpus-appropriate, frozen text normalization and publish both raw and normalized scores. For Bengali, also publish CER because whitespace/tokenization policy can dominate WER. NIST's `sclite` is the standard single-stream scorer. [NIST WER definition](https://www.nist.gov/system/files/documents/2021/08/03/OpenASR20_EvalPlan_v1_5.pdf) [NIST SCTK](https://github.com/usnistgov/SCTK)

For meetings, also use MeetEval:

- ordinary WER for the lexical lane;
- `tcpWER` when Lumen emits speaker labels and times;
- `tcORC-WER` as a speaker-agnostic multi-output diagnostic;
- per-meeting results plus an overall score formed by total errors divided by total reference words, not the arithmetic mean of meeting WERs.

MeetEval accepts STM, CTM, RTTM, and its JSON `SegLST` format with `session_id`, `words`, `speaker`, `start_time`, and `end_time`, which maps directly from NOTSOFAR reference/hypothesis events. [MeetEval CLI and formats](https://github.com/fgnt/meeteval) [tcpWER definition](https://github.com/fgnt/meeteval/blob/main/doc/tcpwer.md)

### Live latency and stability

Use a monotonic clock and retain every partial revision, not only the final transcript. Pace replay from source samples:

```text
source_deadline(i) = replay_start + samples_sent(i) / source_sample_rate
```

Do not `sleep(chunk_duration)` after each send; send/compute time accumulates into artificial lag.

Record these independent measures per event and publish p50/p95/p99/max:

| Measure | Definition |
|---|---|
| capture pacing error | actual send/enqueue time minus `source_deadline` |
| capture backlog | captured source duration minus engine-enqueued source duration |
| engine backlog | engine-enqueued source duration minus engine-consumed source duration |
| transport/vendor backlog | audio sent minus vendor-reported processed audio, when the route exposes a processed-audio clock |
| matched-word first-emission latency | first UI-visible emission time minus `replay_start + reference_word_end`, after time-constrained alignment |
| matched-word stable latency | time after which the word is never revised minus `replay_start + reference_word_end` |
| segment finalization latency | final-result receipt/application time minus `replay_start + reference_segment_end` |
| UI application delay | UI commit time minus result-receipt time |
| real-time factor | processing wall time divided by source-audio duration |

Google's streaming work distinguishes partial revisions from final quality and defines a stable partial as an unchanging prefix retained by future hypotheses. Report unstable-segment ratio, unstable-word ratio, revisions per final word, and maximum revised prefix length alongside latency; hiding partials can improve apparent stability only by increasing latency. [Google/ISCA streaming stability paper](https://www.isca-archive.org/interspeech_2020/shangguan20_interspeech.pdf)

The current UI values `44.4s lag` and `44.4s arrival` are insufficient to locate the queue. If both are derived from the same wall-clock/audio-offset pair, they are duplicate symptoms, not independent evidence. The next run must expose the stage clocks above and demonstrate which delta grows.

## Initial acceptance gates

These are product gates for the first repeatable audit, not claims that the cited corpora prescribe the numbers:

1. **Backlog:** no monotonically growing backlog on a 60-minute clean replay; each stage's p99 backlog below 1 second; no unexplained maximum above 3 seconds.
2. **Live text:** matched-word first-emission p95 below 1.5 seconds and segment-finalization p95 below 4 seconds; no clean-run event above 10 seconds. A 44.4-second peak is an automatic failure even if WER is good.
3. **Completeness:** final processed/captured source duration differs from fixture duration by at most one packet; zero silent drops; end-tail words retained.
4. **Identity safety:** zero unsupported durable identities on `#TurnsNoOverlap`; no durable profile may be created from noise-only or overlap-only evidence; leave/rejoin identity must remain stable.
5. **Quality reporting:** full DER + JER + components, WER/CER, tcpWER, count error, overlap/short-turn recall, and per-speaker identity recall are all mandatory. No pass decision from aggregate WER or speaker count alone.
6. **Adverse behavior:** every injected fault has a named expected outcome and degradation budget. Wrong format/rate and unbounded queues must be observable failures, never silently accepted “bad audio.”

After one baseline run, lock numeric DER/WER/identity thresholds from the user-impacting strata instead of tuning on the eight acceptance meetings. Use separate development material (`240825.1_dev1`, AMI development meetings, or corpus train/dev splits) for parameter changes, then rerun the frozen acceptance set once.

## Repository and legal handling

- Do not commit corpora, enrollment clips, generated mixtures, or raw result audio.
- Commit only downloader/preparation code, the fixture schema, source URL/version, license, checksum, selected IDs/intervals, and transform manifests.
- Preserve CC BY/CC BY-SA attribution and review share-alike obligations before redistributing derivatives.
- For Common Voice, comply with the additional no-identification and no-rehosting/no-resharing conditions even though the files are CC0.
- Treat code licenses and dataset licenses separately. LibriCSS is the clearest case where the repository's Apache license should not be assumed to settle redistribution of the downloaded recording archive.
- Never derive reference labels from the system under test. A human/corpus label or deterministic render schedule is the ground truth.

## Recommended order

1. Implement the sample-clock replay and stage-clock telemetry first; reproduce the current 44.4-second symptom on `MTG_32046`.
2. Run the eight clean NOTSOFAR files, scoring full DER/JER, WER/tcpWER, identity, partial stability, and latency.
3. Add the fixed noise/RIR/transport matrix without changing model thresholds.
4. Add FLEURS `bn_in`, IndicVoices-R Bengali, plus a frozen SLR53 Bengali speaker-disjoint split and deterministic Bengali mixtures; add raw IndicVoices Bengali as the spontaneous-speech lane.
5. Add AMI and LibriCSS as independent English/overlap checks and CHiME-6 for natural household noise/reverberation; add AliMeeting/AISHELL-4 after the English and Bengali lanes are stable.

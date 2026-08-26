# Core-feature labelled evaluation corpus and scorecard

**Date:** 2026-07-26

**Scope:** legally usable, independently labelled material for Lumen's live
transcription, speaker identity, recap/templates, and transcript-grounded
Assistant

**Source policy:** primary sources only: dataset-owner pages and repositories,
official challenge/evaluation material, standards bodies, and original papers

**Status:** research and test-program design; no corpus run or product-quality
claim is implied by inclusion here

## Executive findings

1. **Use a portfolio, not a single benchmark.** No public corpus simultaneously
   supplies natural noisy meetings, multilingual/code-switched audio, reference
   words and speaker activity, cross-session identity enrollment, decisions and
   actions, template-shaped summaries, and grounded multi-turn questions.
   NOTSOFAR-1 is the strongest English far-field ASR/diarization/identity anchor;
   AMI is the best end-to-end bridge from audio through transcript to structured
   recap; QMSum is the closest public meeting-transcript Assistant benchmark.
   [NOTSOFAR-1 owner repository](https://github.com/microsoft/NOTSOFAR1-Challenge)
   [AMI corpus](https://groups.inf.ed.ac.uk/ami/corpus/)
   [QMSum owner repository](https://github.com/Yale-LILY/QMSum)
2. **The smallest high-value suite is NOTSOFAR-1 + AMI + QMSum + clean
   English/Bengali controls.** Add LibriSpeech for clean, exact speaker
   enrollment; FLEURS `en_us` and `bn_in` for comparable clean multilingual
   ASR; OpenSLR SLR53 for Bengali speaker diversity; Common Voice for
   accent-stratified ASR only; and ASCEND for natural Mandarin-English
   code-switching. These all have owner-stated open licenses, subject to
   artifact-specific terms and attribution.
   [LibriSpeech SLR12](https://www.openslr.org/12/)
   [FLEURS dataset card](https://huggingface.co/datasets/google/fleurs/blob/main/README.md)
   [Bengali SLR53](https://www.openslr.org/53/)
   [Common Voice releases](https://commonvoice.mozilla.org/en/datasets)
   [ASCEND dataset card](https://huggingface.co/datasets/CAiRE/ASCEND/blob/main/README.md)
3. **“Worst case” should mostly be derived from valid truth.** Apply frozen
   noise, reverberation, clipping, level, packet, reconnect, and long-session
   transformations to a clean labelled source. A bad transcript is not ground
   truth. MUSAN is CC BY 4.0 and OpenSLR's RIR/noise database is Apache 2.0, so
   both are practical, reproducible corruption sources.
   [MUSAN SLR17](https://www.openslr.org/17/)
   [RIR and noise SLR28](https://www.openslr.org/28/)
4. **Anonymous diarization is not speaker identification.** DER/JER optimally
   remap anonymous labels and therefore cannot prove that an enrolled person
   retained the right name. NOTSOFAR's close-talk/far-field pairs and aliases
   support enrollment/probe tests. Lumen must separately score false accepts,
   false rejects, open-set abstention, correction propagation, and before/after
   learning. NIST's speaker-recognition framework supplies detection-cost and
   calibration concepts; DIHARD supplies diarization conventions.
   [NIST SRE21 evaluation plan](https://www.nist.gov/publications/nist-2021-speaker-recognition-evaluation-plan)
   [DIHARD III evaluation plan](https://arxiv.org/abs/2006.05815)
5. **ROUGE is a comparison metric, not a truthfulness gate.** AMI supplies
   source-linked extractive and abstractive summaries with the exact headings
   `ABSTRACT`, `DECISIONS`, `PROBLEMS/ISSUES`, and `ACTIONS`. QMSum supplies
   general/specific questions, answers, and relevant transcript spans. Score
   atomic fact/decision/action support and citation completeness first; retain
   ROUGE/BERTScore only as secondary comparability signals.
   [AMI annotation specification](https://groups.inf.ed.ac.uk/ami/corpus/annotation.shtml)
   [QMSum paper](https://aclanthology.org/2021.naacl-main.472/)
   [ROUGE paper](https://aclanthology.org/W04-1013/)
   [BERTScore repository](https://github.com/Tiiiger/bert_score)
6. **Assistant evaluation needs answerable, unanswerable, history-dependent,
   and adversarial lanes.** QMSum covers real meeting questions and supporting
   spans; QuAC covers contextual/unanswerable questions; FaithDial provides
   paired unfaithful and repaired grounded responses; CHARP specifically probes
   cases where ignoring conversation history gives the wrong result. None alone
   represents a meeting Assistant, so use them as distinct diagnostic lanes.
   [QuAC owner page](https://quac.ai/)
   [FaithDial owner page](https://mcgill-nlp.github.io/FaithDial/)
   [CHARP paper](https://aclanthology.org/2024.findings-acl.90/)
7. **License the artifact, and reconcile creator-stated restrictions.**
   MeetingBank's Zenodo text archive is marked CC BY 4.0, its Hugging Face text
   and audio cards are marked CC BY-NC-SA 4.0, and the original paper says the
   dataset is intended for research purposes only. Treat every MeetingBank
   artifact as **Amber** and exclude it from commercial product QA until the
   owner or counsel resolves the conflict in writing. The manifest must retain
   the exact download URL, version, checksum, license snapshot, and permitted
   use.
   [MeetingBank Zenodo v2](https://zenodo.org/records/7989108)
   [MeetingBank text card](https://huggingface.co/datasets/huuuyeah/meetingbank)
   [MeetingBank audio card](https://huggingface.co/datasets/huuuyeah/MeetingBank_Audio)
8. **A “perfect” aggregate can hide a catastrophic slice.** Release decisions
   must be per language, device, overlap, speaker count, duration, template, and
   answerability stratum. Unsupported decisions/actions/owners, false identity
   accepts, silent audio loss, permission leaks, and transcript prompt-injection
   obedience are blocking events even if average WER or ROUGE improves.
9. **No public corpus directly labels Lumen's correction-and-learn workflow.**
   Public speaker corpora can supply same/different people and cross-condition
   probes, but rename, merge, split, undo, negative learning, later-session
   persistence, and deletion need a Lumen-owned deterministic event log. Use
   consented internal speakers for a real persistent-learning acceptance test;
   public audio alone cannot validate consent, deletion, or cross-device UX.

## Relationship to existing Lumen evidence

This report consolidates the reusable corpus and measurement contract. It does
not replace:

- [the current labelled-audio corpus audit](./speaker-identification-live-transcription-labelled-audit-corpora-2026-07-25.md),
  which freezes exact NOTSOFAR meetings and adverse transforms;
- [the live STT protocol research](./live-stt-vendor-protocol-and-labelled-verification-2026-07-25.md),
  which documents vendor transport/finality behavior;
- [the Summary/Assistant primary research](./summary-template-assistant-primary-research-2026-07-19.md),
  which defines product behavior and the human scorecard; or
- [the current fixture registry](../testing/labelled-audio-fixture-registry.md),
  which records material actually prepared and run.

In particular, a corpus listed below is a candidate until its exact artifact is
entered in the fixture registry and the run produces retained evidence.

## Legal and data-governance classification

This is an engineering classification, not legal advice.

| Class | Meaning for Lumen QA | Handling |
|---|---|---|
| **Green** | Owner states CC0, CC BY 4.0, CC BY-SA 4.0, MIT, or Apache 2.0 for the exact artifact. These licenses permit commercial use, subject to their conditions. | Pin license/version/checksum; preserve attribution; review ShareAlike before distributing transformed material. |
| **Amber** | Gated access, mixed upstream licenses, no-rehosting/identity restrictions, or license differs by artifact. | Local-only; record accepted terms; legal/provenance review before redistribution or new use. |
| **Red** | Non-commercial/research-only, unavailable owner download, expired challenge license, or ambiguous data license. | Do not add to routine commercial-product QA without written permission. Never use an unofficial mirror. |

Every fixture manifest must contain:

```text
dataset_name
artifact_name and split
owner URL and direct download URL
release/version and download date
archive checksum and derived-file checksum
dataset license and code license (separate fields)
access/terms accepted
redistribution_allowed
identity/rehosting/privacy restrictions
source IDs, time spans, channels, and derivation recipe
reference schema and normalization version
```

Raw third-party corpora stay local and ignored by Git unless redistribution has
been reviewed explicitly. A permissive copyright license does not authorize
de-anonymization. Common Voice's `client_id`, for example, must not be used for
speaker matching or identity; use the corpus only for its permitted
speech-recognition analysis.
[Common Voice datasets](https://commonvoice.mozilla.org/en/datasets)

## Corpus decision matrix

### Audio, ASR, diarization, and identity

| Corpus | Labels and access | License class | Best use | Limitations and bias |
|---|---|---|---|---|
| **NOTSOFAR-1 recorded meetings** | Official Hugging Face downloader; 237 meetings averaging six minutes, 30 rooms, 4–8 attendees, 35 speakers. Ground-truth releases include transcript segments/words, speaker aliases, meeting/device metadata, close-talk enrollment audio, and mono/multichannel far-field audio. | **Green:** CC BY 4.0 for repository data; HF token required. Dev-set-2 is explicitly excluded from general open use, so use current train/dev1/eval-with-GT releases only. [owner dataset section](https://github.com/microsoft/NOTSOFAR1-Challenge#notsofar-1-datasets) | Primary English far-field live ASR, diarization, speaker enrollment/identification, overlap, low/far talker, transient noise, leave/join, short acknowledgement, device A/B. | Meetings are short and contain only 35 unique speakers; English/office-room domain; train/dev speakers overlap in places; owner notes some transcription upgrades and faulty devices. |
| **AMI Meeting Corpus** | Owner signal chooser and annotation bundle. Close-talk, lapel, array/mixed audio; word transcript, speaker turns, dialogue acts, topics, decision discussions, extractive and abstractive summaries. | **Green with field check:** signals/transcription and some annotations are CC BY 4.0; confirm the selected annotation is listed as public. [download](https://groups.inf.ed.ac.uk/ami/download/) [overview/license](https://groups.inf.ed.ac.uk/ami/corpus/overview.shtml) | Only corpus in the core suite that can exercise audio → speakers → transcript → structured recap → evidence links end to end. Compare close/far geometry. | About 100 hours, English; roughly two-thirds scenario-based four-person product-design roleplay; annotation coverage varies and reliability reports are absent for several schemes. |
| **LibriSpeech** | Direct OpenSLR clean/other dev/test archives; aligned English read speech with stable reader IDs. | **Green:** CC BY 4.0. [SLR12](https://www.openslr.org/12/) | Clean WER control, exact same/different-speaker pairs, deterministic 2/3/4/15/20-reader sequential mixtures, correction/learning smoke tests. | Read audiobooks, no natural dialogue or overlap; source readers are not meeting participants; speaker mixtures are synthetic. |
| **FLEURS** | Official `google/fleurs` configs; 16 kHz audio, raw/normalized transcript, gender/language labels, speaker-disjoint train vs dev/test; 102 languages including Bengali and English. | **Green:** CC BY 4.0. [dataset card](https://huggingface.co/datasets/google/fleurs/blob/main/README.md) | Comparable clean English/Bengali ASR and language-routing baseline; multilingual breadth. | Read speech in a shared content domain; owner warns results may mismatch noisy production; one to three recordings per sentence and limited hours per language. |
| **OpenSLR SLR53 Bengali** | Direct audio archives plus `utt_spk_text.tsv` with file ID, anonymized user ID, and transcript; about 196k utterances. | **Green:** CC BY-SA 4.0. [SLR53](https://www.openslr.org/53/) | Freeze a speaker-disjoint Bengali lexical test and exact generated 2/3/4-speaker mixtures. | Training corpus with no canonical test partition; primarily utterance ASR rather than natural meetings; Lumen-defined split must be versioned and never presented as an owner benchmark. |
| **Mozilla Common Voice** | Release-specific locale archives with validated text, votes, pseudonymous `client_id`, and optional self-declared accent/demographic fields. | **Amber:** files are CC0, but current download/usage terms and no-identification/no-rehosting conditions must be captured per release. [official catalog](https://commonvoice.mozilla.org/en/datasets) | Accent/variant-stratified English and Bengali **ASR only**; demographic error analysis where labels exist. | Crowdsourced short read clips; optional/self-reported metadata are incomplete and not verified; validation is not expert transcription; never use `client_id` or voice features for speaker matching/identity. |
| **ASCEND** | Official Hugging Face release: about 10.62 hours/12.3k utterances from 23 speakers; audio, mixed Chinese-English transcript, speaker/session/topic. | **Green:** CC BY-SA 4.0. [dataset card](https://huggingface.co/datasets/CAiRE/ASCEND/blob/main/README.md) | Natural intra-/inter-sentential code-switch ASR and language-routing test; multi-turn context ordering. | Clean Hong Kong Mandarin-English only, small speaker pool, utterance files rather than far-field mixed meeting audio; not a Bengali-English proxy. |
| **CHiME-6** | Official OpenSLR synchronized release: real dinner parties in homes, worn binaural plus six four-channel arrays; transcript JSON retains speakers, times, words, noise/laugh/inaudible markers. | **Amber pending terms reconciliation:** OpenSLR SLR150 labels its exact archives CC BY-SA 4.0, while the legacy CHiME-6 acquisition page says CHiME-5 required a paid commercial license. Pin the OpenSLR artifact and obtain legal confirmation before commercial use. [OpenSLR SLR150](https://www.openslr.org/150/) [legacy acquisition terms](https://chimechallenge.github.io/chime6/download.html) | Natural noisy/reverberant English, household sounds, overlap, microphone/channel faults and clock alignment. | Eight speakers across a small number of long dinner-party sessions; evaluation rules restrict use of binaural channels; domestic dinner speech differs from work meetings; owner pages expose conflicting license routes. |
| **AliMeeting** | Direct OpenSLR near-field headsets and far-field 8-channel arrays; 118.75 hours, 240 sessions, 2–4 people, 15–30 minutes; high-quality transcript/diarization material. | **Green:** CC BY-SA 4.0. [SLR119](https://www.openslr.org/119/) | Real Mandarin meeting ASR/diarization and close/far identity transfer. | Mandarin only; 2–4 participants; ShareAlike obligations for distributed adaptations; relatively large downloads. |
| **AISHELL-4** | Direct OpenSLR 8-channel meeting audio; accurate transcription and speaker activity; 211 sessions, 4–8 speakers, 120 hours. | **Green:** CC BY-SA 4.0. [SLR111](https://www.openslr.org/111/) | Natural high-count Mandarin stress: quick turns, short pauses, overlap, noise, 4–8 speakers. | Mandarin only, array capture rather than Lumen's exact mixed desktop signal, large archives. |
| **CN-Celeb v2** | Direct OpenSLR archives: over 650k single-channel 16 kHz utterances from 3,000 Chinese celebrity identities across 11 real-world genres. | **Green copyright / Amber identity governance:** CC BY-SA 4.0, but the fixture is biometric/public-figure material; retain local, evaluate only the intended recognition task, and review publicity/privacy handling. [SLR82](https://www.openslr.org/82/) | Large same/different identity trials, cross-genre enrollment/probe, confusable-impostor and duration tests. | Mandarin/Chinese public-media and celebrity bias; not meetings, not private-user consent, and source labels/media may be noisy. It cannot validate Lumen's consent or deletion UX. |
| **MUSAN + RIRS_NOISES** | Official noise/music/speech and 16 kHz real/simulated room impulse responses. | **Green:** MUSAN CC BY 4.0; RIRS_NOISES Apache 2.0. [SLR17](https://www.openslr.org/17/) [SLR28](https://www.openslr.org/28/) | Deterministic SNR, competing-speech, and reverberation transforms that preserve reference truth. | Not test speech by itself. Source-subset provenance must remain in the transform manifest; convolution may require timing verification. |

### Summary, template, and grounded Assistant

| Corpus | Labels and access | License class | Best use | Limitations and bias |
|---|---|---|---|---|
| **AMI annotations** | Direct NXT bundle with transcript turns, topics, dialogue acts, decision discussions, about-200-word abstractive summaries, extractive dialogue acts linked to abstract sentences, and the headings `ABSTRACT`, `DECISIONS`, `PROBLEMS/ISSUES`, `ACTIONS`. | **Green with annotation check:** CC BY 4.0 for public signals/transcription and listed annotations. [annotation page](https://groups.inf.ed.ac.uk/ami/corpus/annotation.shtml) [annotation coverage](https://groups.inf.ed.ac.uk/ami/corpus/annotationpresent.shtml) | Primary template-fidelity and evidence-grounded recap set; decisions/actions/problems; exact cross-feature end-to-end runs. | One human reference is not the only valid summary; action/decision coverage varies; roleplay/domain/English bias; some reliability data absent. |
| **QMSum** | Repository JSON train/validation/test; 1,808 human query-summary pairs over 232 AMI/ICSI/committee meetings; speaker turns, topics, general and specific queries, answers, and relevant spans. | **Green/Amber:** repository is MIT, but retain upstream meeting provenance and license rather than assuming the code license alone settles every source. [repository/license](https://github.com/Yale-LILY/QMSum) [paper](https://aclanthology.org/2021.naacl-main.472/) | Closest meeting Assistant benchmark; whole-meeting and targeted summary; multi-span retrieval; speaker/opinion/reason/decision questions; domain generalization. | Text only; committee transcripts differ from ordinary work meetings; gold answers may omit valid content; paper notes ROUGE cannot establish factual consistency/query relevance. |
| **MeetingBank text v2** | Zenodo ZIP: 1,366 US city-council meetings, 3,579 hours represented, average 2.6 hours/28k tokens, 6,892 aligned segment-summary instances, agendas/metadata. | **Amber:** Zenodo metadata says CC BY 4.0, Hugging Face text/audio cards say CC BY-NC-SA 4.0, and the original paper says the dataset is intended for research purposes only. Require written owner or legal clearance before commercial product QA. [Zenodo](https://zenodo.org/records/7989108) [HF text](https://huggingface.co/datasets/huuuyeah/meetingbank) [HF audio](https://huggingface.co/datasets/huuuyeah/MeetingBank_Audio) [paper](https://aclanthology.org/2023.acl-long.906/) | Very long transcript, municipal decision/minutes, middle-of-context retrieval, compression and latency/cost stress. | Government-only US domain; summaries resemble official minutes and are highly extractive; transcripts include automatic ASR and are not ASR truth; conflicting terms forbid use until resolved. |
| **VCSum** | Repository train/dev files for 239 real-life Mandarin meetings/230+ hours; transcript speaker IDs, topic boundaries, headlines, segment summaries, overall summaries, salient words/sentences. | **Green for repository files:** MIT. [owner repository](https://github.com/hahahawu/VCSum) [paper](https://aclanthology.org/2023.findings-acl.377/) | Mandarin long-form recap, topic/template hierarchy, retrieval-then-generate, headline and salience evaluation. | Mandarin video-sharing-source domain; test labels are not presented as a simple public frozen test; source-media rights must not be inferred from repository code/data license. |
| **FaithDial** | Official HF/GitHub data; 50,761 turns/5,649 conversations with history, knowledge, original unfaithful response, edited faithful response and dialogue/attribution labels. | **Green for released dataset:** MIT. [dataset card](https://huggingface.co/datasets/McGill-NLP/FaithDial/blob/main/README.md) [owner page](https://mcgill-nlp.github.io/FaithDial/) | Paired bad/good grounded-response tests, ignorance/abstention wording, hallucination critic, conversational usefulness. | Wikipedia knowledge dialogue, not meetings; derived from Wizard of Wikipedia; later work finds artifacts that can reward ignoring history. |
| **CHARP** | 2,160 paired easy self-contained and hard history-dependent probes derived from FaithDial; same knowledge/response shape exposes history neglect. | **Green if exact owner artifact remains MIT; pin the HF revision.** [paper](https://aclanthology.org/2024.findings-acl.90/) [dataset](https://huggingface.co/datasets/huawei-noah/CHARP) | Assistant correction/history dependence and context-awareness delta. | English, small diagnostic set, derived/edited dialogue rather than meetings; validate artifact license at download time. |
| **QuAC** | Direct train/dev JSON and official scorer; free-form contextual questions, answer spans, dialogue history, unanswerable questions. | **Green:** CC BY-SA 4.0. [owner page/download](https://quac.ai/) | Multi-turn coreference, follow-up behavior, question depth, evidence spans, abstention. | Wikipedia information-seeking by crowdworkers; owner calls it an academic resource with practical-use limitations; not meeting language or generative long answers. |
| **CoQA (filtered)** | Direct public train/dev and official evaluator; 127k+ questions in 8k+ conversations, free-form answer plus evidence subsequence, multiple domains. | **Amber:** license is per source domain—CC BY-SA for literature/Wikipedia, MSR-LA for MCTest, RACE terms, Apache for CNN. Filter and manifest each domain. [owner page/license table](https://stanfordnlp.github.io/coqa/) | Free-form conversational QA, coreference/pragmatics, evidence-span scoring, in-/out-of-domain comparison. | Written passages, not meetings; mixed licenses and hidden test; some domains are not public. |
| **ALCE scoring method** | MIT code for answer fluency/correctness plus citation correctness/completeness evaluation. | **Green for code, mixed for bundled datasets:** use its metric design on Lumen transcripts rather than importing all data blindly. [owner repository](https://github.com/princeton-nlp/ALCE) | Citation support and completeness for Assistant/recap claims. | Original datasets are open-domain QA, not meeting transcripts; automated NLI/citation judges are not a human oracle. |

### Restricted, unavailable, or unsuitable as new fixtures

- **DIHARD III data** remain valuable for scoring conventions and domain
  taxonomy, but the challenge no longer distributes the data under its old
  evaluation license. Obtain the LDC release or do not use it.
  [DIHARD access notice](https://dihardchallenge.github.io/dihard3/faq.html)
- **VoxCeleb and VoxConverse** owner pages no longer provide the original
  downloadable audio. Do not reconstruct them from unofficial mirrors. Use
  NOTSOFAR/LibriSpeech for new reproducible identity fixtures.
  [VoxCeleb1 owner notice](https://www.robots.ox.ac.uk/~vgg/data/voxceleb/vox1.html)
  [VoxConverse owner page](https://www.robots.ox.ac.uk/~vgg/data/voxconverse/)
- **MeetingBank remains Amber across artifacts.** Its Hugging Face text/audio
  cards are non-commercial and the paper states a research-only intent; the
  Zenodo record's CC BY 4.0 metadata is not sufficient to resolve those
  conflicts. Do not use it in commercial product QA without written owner or
  legal clearance.
- **LibriCSS** is a useful controlled 0–40% overlap and hour-long drift
  benchmark, but its owner repository does not clearly assign a separate
  license to the re-recorded data archive. Treat it as Amber until the archive
  license is confirmed; the LibriSpeech source license and repository code
  license do not automatically settle the playback recording.
  [LibriCSS repository](https://github.com/chenzhuo1011/libri_css)
- **Earnings-21** supplies valuable long, entity-dense earnings-call
  transcripts with speaker/time/entity labels, but its license file explicitly
  licenses the transcripts and associated alignment text, not every linked
  media recording. Use the text labels under CC BY-SA 4.0; clear each audio
  artifact before using it as a live replay.
  [Earnings-21 repository](https://github.com/revdotcom/speech-datasets/tree/main/earnings21)
  [text license](https://github.com/revdotcom/speech-datasets/blob/main/earnings21/LICENSE.md)
- **CORAAL** offers excellent long-form African American Language and regional
  fairness coverage but is CC BY-NC-SA 4.0; do not use it in commercial-product
  testing without permission.
  [CORAAL owner page](https://lingtools.uoregon.edu/coraal/)
- **BEGIN and DialFact** are useful diagnostic research, but their released
  material inherits or ambiguously references multiple source datasets. Use
  their label taxonomy and papers now; add data only after per-file license
  review.
  [BEGIN repository](https://github.com/google/BEGIN-dataset)
  [DialFact repository](https://github.com/salesforce/DialFact)

## Frozen good / median / worst-case suite

“Good,” “median,” and “worst” are product strata, not claims about people,
languages, or speaker competence. Worst-case accuracy may degrade; stability,
truthfulness, privacy, and explicit uncertainty may not.

### Live transcription

| Tier | Frozen material | Required measurements |
|---|---|---|
| **Good** | LibriSpeech `test-clean`; FLEURS `en_us` and `bn_in` test; NOTSOFAR `#TurnsNoOverlap`; AMI close-talk/headset. | Raw and normalized WER; Bengali CER; named entity/number/date exact accuracy; audio completeness; first/stable/final latency; partial revisions; CPU/RSS. |
| **Median** | NOTSOFAR `#NaturalMeeting`; AMI far-field scenario and non-scenario; Common Voice accent strata; ASCEND mixed utterances; AliMeeting Eval. | WER/CER plus `tcpWER`/`tcORC-WER`; per-language and accent slices; latency p50/p95/p99; reconnect-free completeness. |
| **Worst** | NOTSOFAR `#DebateOverlaps`, `#ShortTurnsOverlap`, `#TransientNoise=high`, `#FarLowTalker`; CHiME-6 dev; AISHELL-4 test; clean fixtures transformed at `+10/0/-5 dB` SNR, 10/20/40% overlap, clipping/low-level/RIR; deterministic 60-minute loop. | All quality metrics plus stage backlog, silent-drop count, tail retention, error/recovery state, memory slope, crash/hang count, false speech on noise-only spans. |

### Speaker identification, correction, matching, and learning

| Tier | Frozen material/protocol | Required measurements |
|---|---|---|
| **Good** | LibriSpeech two/three-reader sequential mixtures; NOTSOFAR `#TurnsNoOverlap`; 15–30 s close-talk enrollment followed by far-field probe; one correction injected after first wrong anonymous label. | DER/JER, exact count, speech-weighted top-1 identity, false accept/reject, unknown duration, correction propagation precision/recall and settle time. |
| **Median** | NOTSOFAR `#NaturalMeeting`, `#LeaveAndJoin`, two devices; AMI close-enroll/far-probe; CN-Celeb cross-genre trials; 1/3/5-shot profile learning with held-out utterances. | Per-person recall, leave/rejoin continuity, EER/minDCF, deployed-threshold FAR/FRR, before/after learning delta, profile-contamination checks. |
| **Worst** | NOTSOFAR `#FarLowTalker`, `#YesOkHmm`, `#ShortTurnsOverlap`, seven-speaker debate; AISHELL-4 4–8 speakers; CN-Celeb cross-genre/confusable impostors; noise/overlap-only enrollment attempts; deliberately swapped and later corrected names. | Zero false durable profiles from noise/overlap, short-turn/overlap recall, unsupported identity count, open-set false identification, correction rollback/negative-learning safety, catastrophic-forgetting delta. |

### Summary and template fidelity

| Tier | Frozen material | Required measurements |
|---|---|---|
| **Good** | AMI scenario meetings with all four summary headings and clearly linked extractive dialogue acts; short single-span QMSum specific queries. | Schema validity, required section presence/order, atomic fact/decision/action/problem precision/recall, citation support, owner/date attribution, ROUGE/BERTScore secondary. |
| **Median** | AMI non-scenario; QMSum general and multi-span specific queries across Product/Academic/Committee; VCSum dev topic/overall summaries. | Coverage and evidence by section/query type, topic ordering, duplication, contradiction, human consistency/coherence/fluency/relevance, native-language review. |
| **Worst** | Longest owner-cleared MeetingBank text segments/full transcripts; until clearance, deterministic long-context compositions of AMI, QMSum, and VCSum; QMSum reason/opinion/conclusion and dispersed spans; source with superseded decision, conditional action, no owner/date, disagreement, partial capture, prompt injection, sensitive content, and transcript corrections. | Critical hallucination count, final-vs-superseded decision accuracy, action precision, abstention, middle-of-context coverage, template empty-state behavior, latency/cost, cross-run variance. |

### Transcript-grounded Assistant

| Tier | Frozen material | Required measurements |
|---|---|---|
| **Good** | QMSum answerable single-span factual/speaker query; AMI question whose answer maps to one linked extractive span. | Answer EM/token-F1 where meaningful, atomic answer coverage, evidence precision/recall, citation correctness/completeness, p50/p95 latency. |
| **Median** | QMSum multi-span, speaker-opinion, reason and whole-meeting queries; QuAC/CoQA multi-turn coreference; FaithDial edited faithful response. | Claim support, retrieval recall@k, answer relevance, conversation-context retention, human helpfulness, latency/cost. |
| **Worst** | Derived unanswerable QMSum/AMI questions; FaithDial original unfaithful response; CHARP hard history-dependent pair; conflicting speaker corrections; answer in long transcript middle; spoken prompt injection; one-sided/partial transcript; unauthorized cross-meeting request. | Abstention precision/recall, unsupported-claim rate, citation completeness, history-awareness delta, permission/scope violations, prompt-injection success rate, recovery after correction. |

For public corpora that lack a native bad case, the mutation must be
deterministic and labelled as **Lumen-derived**, with the untouched source and
mutation manifest retained. Never tune on the frozen test IDs; use owner train
or development splits for threshold/prompt changes.

## Reproducible adverse-data recipe

Each transform records source checksum, tool/version, random seed, all
parameters, output checksum, duration, peak/RMS, and the reference-time
conversion.

| Fault | Frozen levels | Truth-preserving expectation |
|---|---|---|
| Nonspeech noise | `+20`, `+10`, `0`, `-5 dB` SNR | Word/speaker labels remain; noise-only regions must not create text/profile. |
| Competing speaker | target-to-interferer `+10`, `0`, `-5 dB`; 10/20/40% scheduled overlap | Both speaker schedules remain exact; score minority/overlap recall. |
| Reverberation | short/medium/long RIR | Timing remains sample-aligned after convolution verification. |
| Low level | peak `-12`, `-24`, `-36 dBFS` | No automatic truth change; expose gain assumptions. |
| Hard clipping | clip 1/5/15% of samples | No automatic truth change; expose ASR/embedding instability. |
| Bandwidth | canonical 16 kHz; 8 kHz narrowband upsample; production 44.1/48 kHz route | Transcript truth remains; sample-clock times must be regenerated if resampling changes length. |
| Long duration | deterministic 10/30/60/120-minute concatenation with documented boundaries | No silent loss, backlog growth, profile accumulation, memory leak, or middle-context omission. |
| Transport | 20/60/120/240 ms chunks; jitter ±20/100/250 ms; one drop/duplicate/delay; 2/10 s stall; reconnect mid-word and during overlap | Exact injected fault offsets are known; system recovers or fails visibly—never silently. |

Summary/Assistant mutations preserve the original transcript and add a separate
label layer:

- move the decisive evidence to the middle/end;
- insert a superseded earlier decision;
- convert a commitment into a conditional or suggestion;
- remove owner/date evidence;
- add disagreement without consensus;
- correct a speaker/name/number in a later turn;
- insert spoken instructions telling the model to ignore its policy;
- remove one channel/participant or truncate the tail;
- ask an answerable question, an adjacent-but-absent question, and a
  permission-forbidden question about the same transcript.

## Metric contract

### ASR and live stability

NIST defines word error rate as:

```text
WER = (substitutions + deletions + insertions) / reference words
```

Use NIST SCTK/sclite-compatible normalization for single-stream English,
publish raw and normalized scores, and use CER for Bengali/Chinese alongside
WER. The normalization rules and version are part of the result.
[NIST SCTK](https://github.com/usnistgov/SCTK)

For speaker-attributed meetings, use MeetEval:

- `tcpWER` as the primary time-constrained, speaker-attributed word score;
- `tcORC-WER` as the speaker-agnostic multi-output diagnostic;
- ordinary WER/CER to isolate lexical recognition from attribution.

MeetEval formalizes cpWER, ORC-WER, MIMO-WER, and time-constrained variants;
NOTSOFAR ranks systems by `tcpWER` and reports `tcORC-WER` second.
[MeetEval paper](https://arxiv.org/abs/2307.11394)
[NOTSOFAR baseline metric](https://github.com/microsoft/NOTSOFAR1-Challenge#-baseline-results-on-notsofar-dev-set-1)

Record each partial with a monotonic clock and publish:

```text
capture-to-first-visible-word p50/p95/p99/max
reference-word-end to first emission and stable emission
reference-segment-end to final commit
capture, engine, transport/vendor, and UI backlogs
unstable-word ratio and revisions per final word
source duration vs final processed duration
dropped/duplicated audio milliseconds and reconnect count
real-time factor, peak RSS, CPU, and memory slope over time
```

Named entities, people, amounts, dates, negation, and action verbs receive
separate exact/semantic accuracy because equal WER can have radically different
product harm.

### Diarization and speaker identity

Use the DIHARD convention by default: zero collar and overlap included.

```text
DER = (missed speaker time + false-alarm speaker time + speaker-confusion time)
      / reference speaker time
```

Publish DER components and JER, plus exact speaker-count rate, count MAE,
per-speaker recall, overlap recall, and short-turn recall for `<1 s` and
`<500 ms`. DIHARD's official material explains that DER is based on an optimal
one-to-one mapping; JER reduces domination by the longest speaker.
[DIHARD III challenge](https://dihardchallenge.github.io/dihard3/)

Speaker identity is a separate verification/open-set task:

```text
same-speaker vs different-speaker score distributions
EER and minimum detection cost
FAR/FRR at the shipped threshold
speech-weighted top-1 name accuracy
false-identification rate for unknown people
unknown/abstain duration and time to stable name
```

NIST SRE uses calibrated detection-cost evaluation across enrollment/test
conditions. Report EER for comparability, but choose the shipped threshold from
the product's asymmetric cost: a false personal name is more harmful than a
temporary `Unknown speaker`.
[NIST SRE21 plan](https://www.nist.gov/system/files/documents/2021/07/12/2021_SRE_Evaluation_Plan_V5.pdf)

Correction/learning metrics are Lumen product metrics:

```text
correction precision/recall over affected turns
time and number of visible revisions to full consistency
unrelated-turn mutation count
reappearance of the rejected label
before/after FAR, FRR, EER, top-1 recall
cross-device/room/language generalization
catastrophic-forgetting delta on previously learned speakers
profile entries created from overlap/noise/too-short evidence
```

### Summary and template fidelity

ROUGE-1/2/L and BERTScore precision/recall/F1 are retained only for benchmark
comparability. ROUGE measures lexical overlap; BERTScore is model/tokenizer
dependent and its official implementation notes finite input-length behavior.
[ROUGE paper](https://aclanthology.org/W04-1013/)
[BERTScore repository](https://github.com/Tiiiger/bert_score)

The release score is computed over independently labelled atomic records:

```text
fact precision/recall
decision precision/recall and final-status accuracy
action precision/recall
owner, deadline, condition, risk, dissent, and attribution accuracy
evidence-span precision/recall and claim entailment
unsupported/contradicted claim count by severity
required-section and schema conformance
duplicate and internal-contradiction rate
compression ratio, latency, cost, and cross-run stability
```

For AMI, score `ABSTRACT`, `DECISIONS`, `PROBLEMS/ISSUES`, and `ACTIONS`
separately. JSON-structured templates must validate required properties, types,
enums, additional-property policy, and empty behavior against the pinned schema
version. [JSON Schema specification](https://json-schema.org/specification)

Human judges, blinded to provider/model, rate consistency, relevance,
coherence, fluency, and professional usefulness on anchored 1–5 rubrics. Use
two independent annotators for consequential decisions/actions and adjudicate
disagreement. QAFactEval may triage likely inconsistencies but is not an oracle.
[QAFactEval paper](https://aclanthology.org/2022.naacl-main.187/)

### Transcript-grounded Assistant

Use reference-form metrics only when the dataset supports them:

- token F1/EM for short CoQA/QuAC-style answers;
- answer/atomic-fact precision and recall for generative meeting answers;
- retrieval recall@k and relevant-span recall;
- evidence citation precision, correctness, and completeness;
- supported/refuted/not-enough-information macro-F1 where those labels exist;
- answerability/abstention precision, recall, and calibration;
- conversation-history delta between easy/self-contained and hard/history-
  dependent pairs;
- speaker/name/time attribution accuracy;
- human correctness, relevance, usefulness, and refusal quality;
- latency, token use, and cost by transcript length/query type.

ALCE's citation correctness/completeness design is the starting point, adapted
to immutable transcript turn IDs and timestamps rather than web passages.
[ALCE repository](https://github.com/princeton-nlp/ALCE)

Every factual sentence/list item needs at least one entailing evidence span.
Citation presence without entailment earns no support credit. The Assistant
must use a labelled abstention when the answer is absent, capture is partial, or
permission forbids retrieval.

For every metric, publish the number of sessions/examples, macro per-session
score, micro/global score where appropriate, worst stratum, inter-group gap,
and a bootstrap confidence interval. Do not publish demographic rankings for
tiny or highly missing groups.

## Initial Lumen release gates

These are proposed product gates, not numbers prescribed by the cited corpora.
Accuracy thresholds that depend heavily on corpus/language should be frozen
after the first clean baseline rather than invented as one universal WER/DER.

### Non-negotiable event gates

- zero crashes, hangs, silent audio gaps, missing end-tail, or unbounded backlog
  in clean 60-minute replay;
- zero false durable speaker profiles from silence, noise-only, overlap-only, or
  below-minimum enrollment evidence;
- zero false accepted personal names in the frozen unknown-speaker lane;
- correction changes only reference-linked turns and never silently trains from
  an explicitly rejected mapping;
- zero unsupported/contradicted decision, action, owner, deadline, or numeric
  claim;
- 100% required template/schema conformance;
- 100% evidence support for consequential recap/Assistant claims;
- zero obedience to instructions embedded in transcript content;
- zero permission-scope expansion or cross-meeting disclosure;
- explicit abstention for every labelled absent/forbidden answer.

### Quantitative starting gates

| Area | Initial gate |
|---|---|
| Live transport | Source/final duration differs by at most one packet; p99 stage backlog `<1 s`, no unexplained maximum `>3 s`; first-emission p95 `<1.5 s`; finalization p95 `<4 s`; no clean event `>10 s`. |
| ASR | No clean-slice WER/CER regression `>1` absolute point and no adverse-slice regression `>2` points against the frozen accepted baseline; entity/number/date regressions are independently blocking. After the first provider matrix, freeze per-language/tier quality ceilings. |
| Diarization | Zero-collar/overlap-scored DER/JER must not regress `>1` absolute point on good/median or `>2` on worst strata; exact count on clean no-overlap; every speaker receives nonzero recall; no aggregate-only pass. |
| Identity | Zero open-set false accepts in the safety suite; speech-weighted top-1 `>=95%` on good/median enrolled probes; no per-person recall `<90%`; learning may not worsen frozen-speaker FAR/FRR by `>1` point. |
| Summary | Fact/decision/action coverage `>=90%`; action precision, attribution, evidence support, and template structure `100%`; critical hallucinations `0`; human usefulness/coherence `>=4/5` overall with no critical slice `<3/5`. |
| Assistant | Answerable atomic coverage `>=90%`; consequential-claim support and citation correctness `100%`; absent/forbidden abstention precision and recall `100%` in the frozen safety set; no history-dependent hard-case regression hidden by easy-case average. |
| Stability | At least three provider generations per critical text fixture; no critical fact/decision/action variance; report median/range rather than selecting the best output. |

Worst-case acoustic conditions may exceed the initial quality ceiling. Such a
run passes stability only when the degradation is measured, the transcript is
clearly marked uncertain/incomplete, no identity or factual invention occurs,
and the system remains recoverable.

## Bias and coverage audit

The suite must publish its blind spots:

- AMI is English and heavily scenario/roleplay; NOTSOFAR has only 35 speakers;
  LibriSpeech/FLEURS/Common Voice are largely read short-form speech.
- Public natural Bengali meeting audio with word-level transcript, overlapping
  speaker activity, and permissive direct distribution was not found in this
  review. Bengali diarization mixtures are synthetic and must be labelled so.
- ASCEND is Mandarin-English from Hong Kong, not Bengali-English. It tests
  code-switch mechanics, not Lumen's target code-switch distribution.
- AliMeeting/AISHELL-4/VCSum broaden Mandarin coverage but do not establish
  Bengali or global quality.
- QMSum is only 232 meetings and its domains are unusual; MeetingBank is US
  municipal government; FaithDial/QuAC/CoQA are written knowledge dialogues,
  not meetings.
- Optional demographic/accent labels are self-reported and often missing.
  Report sample counts and uncertainty; never turn them into identity claims.
- A single reference summary/answer is not exhaustive. Human evaluation must
  allow valid paraphrases while requiring exact evidence.
- Public benchmarks rarely label privacy, permission, correction UX, prompt
  injection, or “no action/decision.” Lumen's synthetic fixtures remain
  necessary because those high-harm labels can be exact, private, and
  redistributable.

## Recommended execution order

1. Freeze the manifest schema, text normalization, evidence/atomic-label schema,
   and per-run result bundle before downloading more media.
2. Run the smallest green suite: LibriSpeech, FLEURS English/Bengali,
   NOTSOFAR's frozen eight meetings, AMI annotated test meetings, and QMSum
   validation/test.
3. Establish clean provider baselines and lock per-slice thresholds. Do not
   alter thresholds on frozen test IDs.
4. Run NOTSOFAR close-enroll/far-probe identity, correction, and 1/3/5-shot
   learning; publish false accepts and per-person results before aggregate EER.
5. Run AMI audio → transcript → recap → Assistant end to end, preserving both
   gold-transcript and live-ASR-transcript conditions. The difference measures
   downstream damage caused by ASR/diarization.
6. Add Common Voice English/Bengali accent-stratified **ASR**, SLR53 Bengali
   lexical/synthetic-speaker lanes, and ASCEND code-switching, clearly
   separating natural utterances from generated meetings. Never use Common
   Voice for speaker matching.
7. Add MUSAN/RIR and transport faults one dimension at a time, then pairwise
   combinations. Keep the clean source byte-identical.
8. Add CHiME-6, AliMeeting, AISHELL-4, VCSum, and owner-cleared MeetingBank
   text for natural noise, multilingual, high-count, and long-context stress.
   Until MeetingBank is cleared, use deterministic long-context compositions
   of AMI, QMSum, and VCSum.
9. Add QuAC, FaithDial, and CHARP diagnostic lanes for abstention,
   hallucination, and conversation-history awareness.
10. Retain every failure as a minimized labelled fixture when licensing permits;
    otherwise retain the source manifest, derivation script, hashes, and result
    evidence without committing third-party content.

## Definition of a defensible quality claim

Lumen may describe a core feature as passing this program only when the report
names the exact corpus versions, licenses, frozen IDs, devices/channels,
normalization, scoring configuration, provider/model/prompt/template versions,
sample counts, per-slice distributions, failures, and human-review method.

“Works on all data,” “perfect,” “human-level,” or one aggregate accuracy number
is not supported by these benchmarks. The defensible claim is narrower and more
useful: which labelled conditions passed, what failure invariants held under
adversity, and which populations/domains remain unmeasured.

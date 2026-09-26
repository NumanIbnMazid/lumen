# LUM-0130 — Make recaps and Assistant aware of transcript reliability

**Status:** Ready
**Track:** desktop-quality
**Priority:** P1
**Owner:** Unassigned
**Created:** 2026-07-26
**Updated:** 2026-09-26
**Issue:** #171
**Related:** LUM-0018, LUM-0056, LUM-0088, LUM-0115, LUM-0129,
`docs/project/audits/core-feature-all-vendor-hardening-run-2026-07-26.md`

## Problem

Transcript citations prove that a recap claim came from stored text; they do not
prove that the stored text matches the audio. A fresh native ElevenLabs replay
of the registered severe one-reader fixture ended at 0.347 WER / 0.313 CER.
The recap correctly cited the transcript but confidently repeated two
recognition errors: `light color` instead of `tape-like collars` and `Ricky`
instead of `Hickey`.

The current recap and Assistant paths receive neither a session-level
transcription-reliability signal nor a usable per-segment confidence boundary.
Under degraded capture, polished grounded prose can therefore amplify uncertain
ASR into something that feels more trustworthy than the source.

## Goals

- Distinguish transcript-grounded from audio-reliable meeting intelligence.
- Propagate usable vendor/local confidence and degradation signals into recap
  and Assistant context without treating vendor confidence as calibrated truth.
- Make low-reliability output visibly cautious, especially for names, numbers,
  commitments, owners, deadlines, and decisions.

## Non-goals

- Correcting ASR against labelled ground truth in production.
- Hiding or deleting low-confidence transcript text.
- Claiming one universal confidence threshold across vendors and languages.

## User stories

- As a user recording in a noisy environment, I want Lumen to tell me when its
  recap rests on uncertain transcription, so I know what to verify in audio.
- As a user asking about an owner or deadline, I want Assistant to abstain when
  the supporting words are too uncertain to trust.

## Scope

### In scope

- Preserve available word/segment confidence and vendor finalization health.
- Derive a calibrated, vendor-aware session reliability band.
- Pass reliability metadata to recap and Assistant prompts and validators.
- UI copy that distinguishes transcript evidence from verified audio truth.
- Labelled adverse regression fixtures for names, numbers, actions, and
  decisions.

### Out of scope

- A universal public accuracy percentage.
- Cloud storage of raw audio or biometric information.

## Implementation plan

- `apps/desktop/src-tauri/src/transcription/*` — retain normalized confidence and
  finalization/degradation evidence without inventing confidence for adapters
  that do not provide it.
- `apps/desktop/src-tauri/src/db/*` — add the minimal local reliability fields
  needed by post-meeting intelligence.
- `apps/desktop/src-tauri/src/post_meeting.rs` and
  `session_chat_context.rs` — provide certainty-aware context.
- `apps/desktop/src-tauri/prompts/*` — require caveats/abstention for fragile
  claims when reliability is low.
- `apps/desktop/src/*` — show a concise, accessible verification warning with a
  direct jump to supporting transcript/audio.

## Data model / migrations

No SQLite migration is required for the first evidence-retention slice:
`transcript_segment.confidence` and the transcript document's nullable segment
confidence already survive the RAM → SQLite → compressed document → sync path.
The transcript document now retains the actual live vendor in
`metadata.source` and names the native aggregate unit in
`metadata.confidence_kind`.

The nullable value remains provider-native:

- Speechmatics: arithmetic mean of final word-alternative confidence in `[0,1]`;
- Soniox: arithmetic mean of final token/subword confidence in `[0,1]`;
- ElevenLabs: arithmetic mean of final lexical-word `logprob` in `[-∞,0]`.

`None` means unavailable, never low. These aggregates are evidence features,
not calibrated accuracy and not cross-vendor comparable. A later raw-word
evidence object is still required before claim-span calibration; the existing
field is a backward-compatible first retention boundary.

The product-facing contract keeps four independent dimensions: lexical
uncertainty, finality/stability, audio coverage/completeness, and stream health.
Only a versioned labelled-data calibrator for a specific
vendor/model/language/acoustic lane may derive a user-facing reliability band.

The second persistence slice uses a structured transcript-metadata object:

- `sent_audio_ms`: the local monotonic audio clock drained toward STT;
- `provider_final_audio_ms` / `provider_total_audio_ms`: documented provider
  processing cursors when available;
- `dropped_audio_ms`: known intentional transport loss;
- `completion_state`: `complete`, `incomplete`, or `unknown`;
- `completion_barrier`: the exact authoritative barrier when one exists;
- `degradation_signals`: bounded stable machine-readable codes, never raw
  provider messages or credentials.

Speechmatics `EndOfTranscript`, Soniox `<fin>`/`finished`, and the normalized
relay `complete` frame may establish `complete`. A timeout, ignored/dropped
audio, or terminal typed error establishes `incomplete` unless a later
authoritative barrier proves recovery. ElevenLabs stop-time committed text
remains `unknown` because its realtime protocol does not document an
all-submitted-audio-processed barrier.

The next evidence-retention slice is intentionally narrower than a reliability
band. Transcript document schema v3 adds a bounded `lexical_evidence` list to
each final segment. Each unit contains only the provider-rendered lexical text,
its provider audio span, and an optional provider-native score interpreted by
`metadata.lexical_evidence_score_kind`. This discriminator is deliberately
separate from `metadata.confidence_kind`, whose values describe segment means.
The document stores neither raw provider frames nor audio. Missing scores
remain absent rather than becoming zero.

The public test seams for this slice are:

1. a final from Speechmatics, direct Soniox, or ElevenLabs becomes the expected
   bounded lexical-evidence list;
2. the Soniox relay transports the same normalized list without exposing its
   vendor key or raw response;
3. live finalization and later metadata-only transcript rebuilds preserve the
   list by stable segment id, while batch replacement cannot inherit stale live
   evidence.

The list is an audit/calibration input, not a product score. User-visible
warnings and Assistant abstention remain disabled until labelled calibration
can align fragile claim spans to these units per vendor/model/language lane.

## Acceptance criteria

- [x] Each implemented live vendor retains its available final lexical score
  with an explicit vendor-native unit; missing evidence remains unavailable.
- [x] Live sessions persist sent/provider audio coverage, known dropped audio,
  an explicit completion state/barrier, and bounded typed degradation signals;
  later transcript rebuilds preserve that evidence.
- [x] Objectively incomplete capture reaches recap and Assistant prompts;
  Assistant visibly limits its answer to the available transcript, while
  complete, unknown, and missing completion evidence remain warning-free.
- [ ] Reliability bands are calibrated separately by vendor/language against
  labelled fixtures; no raw vendor score is presented as a universal accuracy.
- [x] Every implemented live vendor retains bounded timestamped lexical units,
  including explicitly unavailable scores, through finalization and
  metadata-only rebuilds.
- [ ] Low-reliability names, numbers, actions, owners, deadlines, and decisions
  trigger cautious recap wording or safe omission.
- [ ] Assistant abstains when its only support is a low-reliability fragment.
- [ ] Recap and Assistant UI clearly say when citations are transcript evidence
  rather than verification against audio.
- [ ] Clean controls do not receive noisy false warnings.

## Verification

- [x] Severe and mild registered adverse fixtures run through all live vendors.
- [x] Clean English and Bengali controls remain accurate and warning-free.
- [x] Native UI, persistence, recap, and Assistant evidence are inspected.
- [ ] Automated regressions cover unavailable, low, mixed, and high confidence.

## Risks / edge cases

- Vendor confidence scales are not interchangeable. Calibration must remain
  vendor/language specific and fail closed when evidence is missing.
- Excessive warnings can make the product unusable. The UI should prioritize
  fragile high-impact claims over blanket caveats on every sentence.
- A low-confidence correct word and high-confidence wrong word are both
  possible; confidence guides verification and abstention, not automatic truth.

## Notes / updates

- 2026-07-26 — Discovered in isolated native ElevenLabs root
  `/tmp/lumen-adverse-native-elevenlabs-final-jO05dW`, meeting
  `<isolated-run-id>`. Terminal UI showed one speaker. The
  recap used valid in-range transcript citations and made no decision/action
  claims, but its polished title and highlights repeated labelled ASR errors.
  This is distinct from LUM-0129: speaker-certainty framing is now safe, while
  source-transcript reliability remains unknown.
- 2026-07-26 — First-party protocol research completed in
  `docs/project/research/live-stt-confidence-and-reliability-evidence-2026-07-26.md`.
  Speechmatics final alternatives and Soniox final tokens use distinct
  uncalibrated `[0,1]` scales; ElevenLabs timestamped final/committed words use
  log probability. Finality proves immutability, not correctness, and Soniox
  explicitly warns against cross-provider comparison.
- 2026-07-26 — First implementation slice is in progress. Speechmatics,
  direct Soniox, relayed Soniox, and ElevenLabs now carry terminal lexical
  evidence into the existing segment confidence field. Transcript snapshots
  retain `live_<vendor>` provenance plus a namespaced `confidence_kind`, and a
  post-meeting rebuild preserves that provenance. ElevenLabs now also surfaces
  every documented typed realtime error instead of silently ignoring capacity,
  queue, input, activity, and transcriber failures.
- 2026-07-26 — This slice deliberately does not emit a warning, threshold, or
  Assistant/recap abstention yet. Doing so before per-lane labelled calibration
  would convert uncalibrated vendor self-scores into false certainty and would
  warn every clean session whose score is unavailable.
- 2026-07-26 — Fresh credentialed exact-control wire verification confirmed
  every implemented live vendor's score on current responses. Speechmatics
  passed at 0 WER/CER with 39 final segment aggregates (native mean 0.993205);
  ElevenLabs passed at 0 WER/CER with timestamped word-logprob mean -0.045460.
  Soniox ordinary EOS emitted 83 scores and processed 20.04 s before the known
  `request_timeout`; its manual-finalize/ack lane passed at 20.358 s with 90
  scores (native mean 0.957933), 20.16/20.16 s final/total coverage, and 0
  WER/CER. This proves why lexical evidence, coverage, and completion health
  must remain independent.
- 2026-07-26 — GitHub #171 received the implementation/evidence update and both
  project status fields now read In Progress. The Soniox EOS recurrence was
  appended to existing GitHub #129 rather than duplicated.
- 2026-07-26 — Verification: focused API relay/probe suite 21/21; full desktop
  Rust 763 passed, 10 ignored, zero failed; full JS/TS 1,517 passed with one
  expected credentialed skip; typecheck 14/14; rustfmt and `git diff --check`
  clean. Ordinary API health, dashboard, and landing all remain healthy.
- 2026-07-26 — Second persistence slice implemented the structured
  `metadata.stream_evidence` contract. The live audio tap supplies
  `sent_audio_ms`; Soniox direct/relay retain provider final/total cursors;
  every direct/relay explicit skip records dropped duration; stable typed
  errors and drain/close/readiness timeouts are bounded degradation codes.
  Speechmatics `EndOfTranscript`, Soniox `<fin>` / `finished`, and relay
  `complete` are authoritative barriers. ElevenLabs retains its final word
  coverage but intentionally remains `unknown` after Stop because the protocol
  supplies no documented all-audio-processed acknowledgement.
- 2026-07-26 — The Soniox relay now sends the same verified manual-finalize
  control as the direct adapter, converts `<fin>` or `finished:true` into one
  normalized `complete` frame with terminal progress, and does not send a
  second empty EOS after `<fin>`. Fresh exact-control evidence reproduced why:
  finalize + EOS received `<fin>` and 20.16/20.16-second cursors, then the
  redundant EOS triggered `request_timeout`; finalize + close passed at
  20.347 seconds with 0.0408 WER / 0.0086 CER.
- 2026-07-26 — Post-slice verification: Rust 767 passed / 10 environment tests
  ignored with one test thread; two process-global actor tests that collided in
  the default parallel run each passed alone. JS/TS 1,519 passed / one expected
  skip; typecheck 14/14; relay focused suite 15/15; rustfmt, Biome, and
  `git diff --check` clean. Fresh Speechmatics and ElevenLabs exact controls
  passed at 0 WER/CER; fresh Soniox manual-finalize control passed with full
  provider coverage.
- 2026-07-26 — First product-behavior slice now treats only the durable
  `completion_state: incomplete` fact as actionable. Recap and Assistant
  provider instructions forbid treating missing transcript text as evidence
  that a topic was absent and require caution around names, numbers, owners,
  deadlines, and decisions. Every successful Assistant outcome receives a
  deterministic capture note that says the answer covers only the available
  transcript; answer classification still distinguishes supported,
  verification-failed, and not-in-capture results after that prefix.
  `complete`, `unknown` (including ElevenLabs), missing, and unreadable legacy
  evidence remain neutral. This does not introduce a raw-confidence threshold,
  claim-span calibration, or the still-pending recap UI warning.
- 2026-07-26 — The behavior review caught and fixed a source-provenance edge:
  a successful full-recording batch recap no longer inherits stale incomplete
  evidence from an earlier live transcript document. Existing
  `speechmatics_batch` documents and fresh batch results remain neutral unless
  batch-specific completeness evidence is implemented.
- 2026-07-26 — Transcript schema v3 now persists bounded timestamped raw
  lexical evidence for Speechmatics final alternatives, direct/relayed Soniox
  final tokens, and ElevenLabs final lexical words. Raw score kinds are
  explicitly separate from the existing segment-mean `confidence_kind`;
  missing native scores stay unavailable. Blank, invalid-span, overlong, and
  non-finite units are sanitized and each segment is capped at 512 units.
  Metadata-only rebuilds preserve evidence only when segment id, bounds, and
  text still match, preventing stale word alignment.
- 2026-07-26 — Focused post-v3 verification passed: transcript-document 6/6,
  persistence rebuild 1/1, Speechmatics 50/50, direct Soniox 9/9,
  ElevenLabs 12/12, desktop relay 4/4, API relay 16/16, and API typecheck.
  `cargo fmt` and `git diff --check` are clean.
- 2026-07-26 — The first native Speechmatics acceptance attempt was rejected,
  not counted as a pass. `cargo build` rebuilt the Rust binary but the harness
  launched an older `target/debug/bundle/macos/Lumen.app`; the persisted
  artifact was schema v2 with no `lexical_evidence_score_kind` and zero lexical
  units. Rebuild the actual Tauri debug bundle, then repeat Speechmatics,
  Soniox, and ElevenLabs in fresh roots. The post-v3 full Rust/JS/typecheck
  suite also remains pending.
- 2026-07-26 — Product-behavior verification: full Rust 774 passed / 10
  environment tests ignored / zero failed; full JS/TS 1,519 passed / one
  expected skip; typecheck 14/14; rustfmt and `git diff --check` clean.
- 2026-07-26 — Fresh severe confidence-retention probe completed every live
  vendor and reproduced the accuracy failure: Speechmatics WER/CER
  `0.469/0.373`, Soniox `0.286/0.219`, and ElevenLabs `0.469/0.266`.
  Clean-to-severe native session means moved from `0.9932→0.8298`,
  `0.9579→0.8634`, and `-0.0455→-1.2685` respectively, but the distributions
  disprove a simple threshold: severe Speechmatics median confidence was 0.96
  and Soniox median was 0.984. ElevenLabs exposed only three coarse committed
  spans. Raw word/span retention is therefore required to align fragile claims
  with evidence; session averages must not drive warnings or abstention. Raw
  report:
  `/tmp/lumen-live-probe-adverse-severe-reliability-all-vendors-2026-07-26.json`.
- 2026-07-26 — **Rebuilt-bundle native schema-v3 acceptance passed for all three
  implemented live vendors.** The bundle executable was confirmed newer than
  every `src-tauri` source and confirmed to contain `lexical_evidence_score_kind`
  plus all three raw score kinds before any run; each vendor used a brand-new
  isolated root proven empty and the registered three-reader fixture.
  Speechmatics 17/17 assertions (meeting
  `<isolated-run-id>`, WER/CER `0.0253/0.0114`, `complete`
  via `speechmatics_end_of_transcript`, 117/117 evidence-bearing segments and
  158 units, scores 0.52–1.0); Soniox 18/18 (meeting
  `<isolated-run-id>`, `0.0253/0.0057`, `complete` via
  `soniox_finalize_ack` with 92,880/92,880 ms cursors and no timeout code, 13/13
  segments and 269 units, scores 0.415–1.0); ElevenLabs 17/17 (meeting
  `<isolated-run-id>`, `0.0316/0.0142`, honestly `unknown`
  with `elevenlabs_completion_unverifiable`, 9/9 segments and 159 units, log
  probabilities −8.9518 to −0.000149). No artifact contained a blank unit, an
  invalid span, an over-cap segment, a non-finite score, or a unit drifting
  outside its emitted segment span. Preserved artifacts: `/tmp/lumen-v3-artifacts/`
  plus isolated roots `/tmp/lumen-v3-speechmatics-pGHcBZ`,
  `/tmp/lumen-v3-soniox-dI8wAE`, and `/tmp/lumen-v3-elevenlabs-vlu9n0`.
- 2026-07-26 — Coverage boundary: the Soniox artifact exercises the **direct**
  grant lane, because the vendor seed marks Soniox `temp-token`. The relay lane's
  normalized `lexicalEvidence` remains covered by the API relay suite and the
  desktop normalized-relay suite only. Native relay coverage is not claimed.
- 2026-07-26 — The three-reader fixture had no committed reference. It was
  reconstructed exactly from the local OpenSLR SLR12 `test-clean` transcripts
  (`3570-5695-0002`, `1089-134686-0006`, `7176-92135-0006`, concatenated twice in
  order, 158 words) and recorded in the fixture registry so future native scores
  are reproducible rather than relative.
- 2026-07-26 — **Real-meeting proof of this ticket's thesis.** The first natural
  meeting evaluation (AMI `ES2002a`, 21.2 min, four speakers, Soniox route,
  LUM-0137) produced exactly the failure this ticket exists to prevent, on
  material a customer would actually record. Transcript WER was 0.3756 against
  the QMSum human reference, and two errors propagated into cited output: the
  participant `Craig` became `Greg`, and `twenty five Euro` / `twelve fifty`
  became `$25` / `1,250`. The recap asserted "Greg (UI)" and a "$1,250"
  production-cost cap. Asked directly about currency, the Assistant answered
  *"The currency discussed was US dollars ($) [07:56]"* — confidently wrong, with
  a valid citation — and in the same answer stated $1,250 "is 50% of the selling
  price" of $25 without noticing the contradiction.
  Every citation was in range and every claim was genuinely present in the stored
  transcript. Grounding worked perfectly and the output was still materially
  wrong about a person, a currency, and a magnitude. This is the strongest
  argument yet that citation provenance must be visibly distinguished from audio
  truth, and it gives calibration a concrete target: names, currency symbols, and
  numeric magnitudes are the fragile classes to align first. Artifacts:
  `/tmp/lumen-natural-meeting-evidence/`.
- 2026-07-26 — Note for the calibration design: an internally inconsistent claim
  ("$1,250 is 50% of $25") was emitted without challenge. A cheap, uncalibrated
  first guard — arithmetic self-consistency within a single claim — may catch a
  useful slice of magnitude errors before any per-lane confidence work lands.
- 2026-07-26 — The acceptance matrix exposed defects that belong to separate
  tickets, not to LUM-0130: an ElevenLabs realtime special token reaching the
  saved transcript (LUM-0131), an all-empty recap accepted and rendered as a
  normal result (LUM-0132), and turn-boundary word leakage across speaker
  changes (LUM-0133).
- 2026-07-26 — **Three-vendor natural-meeting evidence gives calibration a free
  first signal.** On AMI `ES2002a`, every implemented vendor produced at least one
  materially wrong name-or-money fact, and each got a *different* one wrong:
  Soniox missed the name (`Greg`), the currency (`$`) and the production cost
  (`1,250`); Speechmatics missed only the cost (`1250`); ElevenLabs got the name,
  currency and cost right but reported revenue as `15 million` against a truth of
  `fifty million`. Switching the default route therefore cannot fix this — it only
  changes which fact is wrong.
  The useful consequence: **cross-vendor disagreement on a fragile token is a
  reliability signal that costs nothing to compute and needs no per-lane
  calibration.** Two vendors said "50 million" and one said "15 million"; two said
  "1250" and one said "12.50". Independently-trained recognizers disagreeing on a
  number or a name is exactly where a caution belongs. Worth evaluating as a
  cheap first policy before the full versioned calibrator, though it costs a
  second transcription pass and so is likely a batch/post-meeting affordance
  rather than a live one.

## Board sync — 2026-09-26

Ready: Nobody is working on this now, so it moves out of In Progress. Evidence-retention groundwork landed, but the user-facing feature (confidence bands, cautious wording, abstention, UI warning) is explicitly unbuilt; no notes since 2026-07-26

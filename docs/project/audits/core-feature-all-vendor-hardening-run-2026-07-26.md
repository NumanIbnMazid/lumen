# Core-feature all-vendor hardening run

**Date:** 2026-07-26  
**Tickets:** LUM-0088, LUM-0090, LUM-0115, LUM-0118, LUM-0123–LUM-0130  
**Environment:** owner Mac, local cloud stack, development desktop/dashboard,
credentialed vendor routes  
**Claim boundary:** focused engineering evidence, not a universal accuracy or
production SLO claim

## Outcome

- Every implemented live-transcription adapter completed the same exact-audio
  probe: Speechmatics, Soniox, and ElevenLabs. The same three adapters also
  completed a registered exact Bengali FLEURS control.
- The same three adapters completed deterministic mild and severe adverse
  mutations of the labelled English control. Mild final accuracy stayed exact;
  the severe low-SNR/echo/dropout slice failed every accuracy bar, with Soniox
  least inaccurate at 0.286 WER but still carrying substantial partial
  volatility and finality lag.
- The configured recap route (`gpt-5-nano` through AssemblyAI LLM Gateway)
  passed all four critical recap and Assistant slices in one clean post-fix
  invocation.
- The configured Assistant route (`gemini-2.5-flash-lite` through AssemblyAI
  LLM Gateway) passed all four Assistant slices after prompt/scorer hardening.
  Gemini recap generation remains below the release bar: only the Bengali slice
  passed on the post-fix run; three recaps still contained uncited factual
  prose or an invented task.
- Live desktop QA exposed a visible `20 voices` versus 6 durable-speaker
  disagreement. The meeting read models now share the detail view's
  terminal-visible speaker semantics, with regression coverage across Home,
  search, detail, and Trash.
- A fresh exact-session Soniox replay initially regressed terminal unknown
  coverage to 16/87 and exposed a second count contradiction: Conversation
  insights counted seven provisional cluster IDs as people. The analytics path
  now shares the terminal-visible projection. Stop-time provider/local
  correlation then reduced the unchanged deterministic gate to 7/87 (8.0%)
  and a fresh rebuilt native run to 2/86 (2.3%), while preserving all three
  durable speakers and 3/3/3/3 count parity.
- The advertised pnpm offline scoring command was broken by the forwarded `--`
  separator. It now accepts the wrapper syntax and its script suite runs under
  the root Vitest gate.
- The scorer had also dropped Unicode combining marks, which could make
  distinct Bengali words compare equal. It now preserves marks and reports
  CER alongside WER. The corrected run exposed severe ElevenLabs partial
  rewrites despite a good final; a product-facing consecutive-hypothesis guard
  is implemented under LUM-0123. A fresh isolated native desktop replay then
  confirmed that the fabricated divergent tails no longer reach Captions or
  persisted transcript state.
- A clean six-turn, three-reader fixture was then replayed through every live
  vendor in the rebuilt desktop app. Speechmatics and Soniox retained all three
  anonymous readers. ElevenLabs initially hid one valid owner because its two
  long finals did not satisfy a vendor-fragment-count-dependent durability
  gate. The bounded fix now converges to 3/3 readers without weakening the
  sparse-phantom or boundary-conflict gates; native terminal text was exact.
- The same matrix exposed an Assistant verifier bug independent of STT vendor:
  two correct Soniox answers cited a range inside the final segment but were
  rejected because Lumen bounded citations by that segment's start. The rebuilt
  app now uses captured segment ends and renders the exact answer in one call.

## Vendor and capability matrix

| Capability | Vendor / model route | Result | Evidence boundary |
| --- | --- | --- | --- |
| Realtime transcription | Speechmatics `standard` | Pass | Same 20.055 s, 49-word English source; WER 0.000 |
| Realtime transcription | Soniox `stt-rt-v5` | Pass | Same source; WER 0.041; materially slower stable final |
| Realtime transcription | ElevenLabs `scribe_v2_realtime` | Pass | Same source; WER 0.000; stable final arrived only at stop; no vendor diarization |
| Bengali realtime transcription | Speechmatics `standard` | Pass with bounded lexical errors | FLEURS `bn_in` row 1530; WER/CER 0.133/0.030 |
| Bengali realtime transcription | Soniox `stt-rt-v5` | Pass with one orthographic variant | Same source; WER/CER 0.067/0.015 |
| Bengali realtime transcription | ElevenLabs `scribe_v2_realtime` | **Raw vendor partial fail; guarded product pass** | Same source; final WER/CER 0.067/0.015 and unsafe raw partials; native desktop exposed only the stabilized legitimate prefix/final |
| Severe adverse English | Speechmatics `standard` | **Accuracy fail** | Deterministic band-limit, low-SNR pink noise, echo, and two dropouts; WER/CER 0.469/0.373 |
| Severe adverse English | Soniox `stt-rt-v5` | **Accuracy fail; least inaccurate** | Same mutation; WER/CER 0.286/0.219, 13 partial rewrites, 36-character maximum retraction, ~6.6 s p95 final lag, and two provider labels for one reader |
| Severe adverse English | ElevenLabs `scribe_v2_realtime` | **Accuracy fail** | Same mutation; WER/CER 0.408/0.288, first stable final at 14.378 s |
| Recap | AssemblyAI Gateway → `gpt-5-nano` | Pass: 4/4 in one post-fix run | Decision reversal, conditional commitment, Bengali code-switch/numbers, spoken prompt injection |
| Assistant | AssemblyAI Gateway → `gpt-5-nano` | Pass: 4/4 in one post-fix run | Grounded answer, citations, conditions, reversal, abstention, prompt injection |
| Recap | AssemblyAI Gateway → `gemini-2.5-flash-lite` | **Fail: 1/4 passed** | Bengali passed; three slices failed the severity gate |
| Assistant | AssemblyAI Gateway → `gemini-2.5-flash-lite` | Pass: 4/4 | All critical Assistant slices passed |
| Post-meeting batch transcription | Speechmatics | Existing automated/API coverage; not re-probed in this slice | Lumen currently implements Speechmatics as the batch adapter |

AssemblyAI is not a realtime transcription adapter in the current product.
OpenAI- and Google-family model names above are routed through AssemblyAI's LLM
Gateway; this run did not send their provider keys to the client.

## Clean three-reader native desktop matrix

The registered 52.31-second
`.qa-fixtures/generated/librispeech-3speaker-live-20260716.wav` fixture contains
six alternating turns from three LibriSpeech readers. It was replayed at
real-time pace through a fresh isolated desktop root per vendor, with English
selected and system-audio capture disabled.

| Vendor | Terminal WER / CER | Speaker outcome | Completion and UX boundary |
| --- | ---: | --- | --- |
| Speechmatics | 0.0253 / 0.0086 | 3 durable readers; one separate terminal-word tail | All three visible live by 37 s; authoritative `speechmatics_end_of_transcript` completion |
| Soniox | 0.0253 / 0.0029 | 3/3 durable; zero saved unknown rows | Third reader converged at Stop; authoritative `soniox_finalize_ack` completion |
| ElevenLabs, before LUM-0118 repair | not rescored | **2/3 visible despite three distinct local owners** | First timestamped finals arrived 28.4 s behind live; two 7+ s turns remained provisional |
| ElevenLabs, after repair | **0.0000 / 0.0000** | 3 durable readers; only an independent 480 ms tail unknown | Saved header/rail expose all three; completion remains honestly unknown because no all-audio acknowledgement exists |

The failure was deterministic in a 2.2-second captured-final replay: three
distinct local hypotheses, 8/8/7 observations, but only two durable projections.
Reader 1 owned independent 7.18-second and 7.72-second finals. The gate required
three finals or one continuous eight-second final, so provider segmentation—not
acoustic ambiguity—hid the owner. The fix confirms after two non-overlapping
finals that each carry at least five seconds of unique local evidence. Captured
replay now passes at 3/3 and 0/8 visible unknown rows in 2.29 seconds. Existing
three-fragment, continuous-eight-second, overlapping-revision, sparse-phantom,
and boundary-conflict controls all remain green.

The exact native acceptance meeting is
`52e61eb5-cb68-4433-b031-d1bc90cf49d6` under
`/tmp/lumen-3speaker-elevenlabs-postfix-4Pwe0o`. SQLite retains A1/A2/A3 as
durable anonymous speakers and A4 as the honest 480 ms provisional tail, with
no null speaker references. Transcript metadata records `live_elevenlabs`,
52.479 seconds of final audio against 74.240 seconds sent, and
`completion_state: unknown` with `elevenlabs_completion_unverifiable`.

### Meeting-intelligence observations on the constructed source

Soniox produced the most conservative grounded recap. Speechmatics and the
post-fix ElevenLabs generation cited the transcript but over-framed unrelated
public-domain readings as a collaborative brainstorm. The pre-fix ElevenLabs
generation returned structurally accepted empty evidence sections, while the
repeat produced populated evidence in 41.495 seconds. This fixture is suitable
for ASR and anonymous-speaker regression, not narrative-summary ground truth;
LUM-0115 retains repeated-generation and blinded natural-meeting review.

On the Soniox meeting, the Assistant twice withheld a correct answer and its
bounded repair. Raw capture showed both provider replies used grounded ranges
ending at `00:47`; Lumen treated the last segment's `00:44` start as the source
ceiling even though the segment ends at `00:51.960`. LUM-0126 now derives the
ceiling from maximum captured `end_ms` for live and ended sessions. The rebuilt
native retry rendered both ranges in one 3.544-second call, while the regression
still rejects citations ending beyond `00:51`.

## Identical-audio live transcription

The source was a generated 16 kHz mono WAV with an exact 49-word reference.
Audio was paced in 100 ms chunks to every adapter.

| vendor | WER | first partial | first stable final | completion | final lag p90 |
| --- | ---: | ---: | ---: | ---: | ---: |
| Speechmatics | 0.000 | 1,227 ms | 2,335 ms | 20,287 ms | 1,713 ms |
| Soniox | 0.041 | 1,587 ms | 6,394 ms | 20,339 ms | 6,491 ms |
| ElevenLabs | 0.000 | 2,423 ms | 20,745 ms | 21,496 ms | 1,146 ms |

Interpretation:

- Accuracy on one clean English control is encouraging but not evidence of
  adverse, accented, multilingual, overlap, or long-session quality.
- ElevenLabs' exact result does not make its live experience equivalent:
  stable text arrived at stop time and it supplies no realtime speaker
  diarization.
- Soniox completed cleanly but its stable-final and tail-lag profile remains the
  weakest on this source. Endpoint/reconnect/adverse lanes remain mandatory.

## Deterministic adverse English transcription

Two local-only, hashed mutations of the complete 49-word LibriSpeech
`1089-134691-0009` control were paced identically through all live adapters.
The mild band-limit, echo, and seeded-pink-noise slice remained 0.000 WER/CER
on all three routes. The severe slice added lower speech gain and two
near-dropouts:

| vendor | WER | CER | partial rewrites | max retracted chars | first stable final | completion |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Speechmatics | 0.469 | 0.373 | 7 | 15 | 2,380 ms | 20,466 ms |
| Soniox | 0.286 | 0.219 | 13 | 36 | 1,891 ms | 20,439 ms |
| ElevenLabs | 0.408 | 0.288 | 9 | 22 | 14,378 ms | 21,661 ms |

All transports completed, but completion is not quality: every severe result
invented or substituted material. Soniox was best on final accuracy for this
one mutation, while its partial stream was the most volatile and its p95 final
arrival lag remained about 6.6 seconds. It also returned two session speaker
labels for the one-reader truth, versus one from Speechmatics and none from
ElevenLabs. Lumen does not persist those labels as identity; a native
local-first replay remains necessary to measure product cardinality. This is
synthetic robustness evidence, not a natural-noise or population-level vendor
ranking. Exact transforms and hashes are in the labelled fixture registry.

## Registered Bengali live transcription

FLEURS `bn_in` dev row 1530 is retained locally under the ignored
`.qa-fixtures/` root. The registry records the official owner URLs, CC BY 4.0
license, selected row, exact normalized reference, transformation, and SHA-256
checksums. The 7.08-second mono 16 kHz source was paced in 100 ms chunks.

| vendor | WER | CER | partial rewrites | max retracted chars | first partial | first stable final | completion | final lag p90 |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Speechmatics | 0.133 | 0.030 | 0 | 0 | 1,230 ms | 2,738 ms | 7,300 ms | 1,708 ms |
| Soniox | 0.067 | 0.015 | 0 | 0 | 1,602 ms | 6,394 ms | 7,338 ms | 5,358 ms |
| ElevenLabs | 0.067 | 0.015 | 5 | 32 | 2,620 ms | 7,547 ms | 8,298 ms | 988 ms |

The reference uses `জরুরী`; Soniox and ElevenLabs returned the common modern
spelling `জরুরি`, accounting for their single word/character-mark error.
Speechmatics also changed possessive `আদালতের` to locative `আদালতে`.
Therefore both raw WER and CER are retained rather than relabelling a
human-readable spelling variant as exact.

The final-only table hides a live trust failure. ElevenLabs' provisional stream
successively added an unsupported noon time, a question directed at the user,
a meeting, and claims that the event moved to another day before converging.
All five adjacent partial transitions were non-monotonic, with up to 32
normalized characters retracted; Speechmatics and Soniox each recorded zero
non-monotonic retractions on this control after final events correctly reset
the comparison window.
The desktop previously forwarded each hypothesis verbatim. LUM-0123 now holds
the first hypothesis and emits only complete tokens shared by two consecutive
hypotheses, retracting the prefix if it is later rewritten and resetting at
commit. This is a structural volatility guard, not a truth classifier.
Focused adapter tests and native Bengali acceptance now pass.

### Native ElevenLabs product-path acceptance

A fresh debug app bundle replayed the exact registered PCM through Lumen's
real-time file-as-mic path with Bengali selected and system-audio capture
disabled. The managed route was temporarily pinned to ElevenLabs and restored
after the run.

- At 00:06, Captions showed only the legitimate stable prefix
  `এটিকে মঙ্গলবার কেটে ফেলার কথা ছিল, তবে`.
- The completed live caption and persisted segment were
  `এটিকে মঙ্গলবার কেটে ফেলার কথা ছিল, তবে আদালতের জরুরি রায় আসার পরে এটি বাঁচানো হয়।`
- No invented noon time, user question, meeting, or postponement claim appeared
  in the product UI.
- Sessions `c862cd49-b93c-4088-ac21-2ac5456b33dd` and
  `02d841e4-2d8b-43c7-ad13-5f4683751961` each persisted exactly one Bengali
  segment from 759–6,739 ms.
- Runtime logs confirm both cloud sessions opened with vendor `elevenlabs`.
  The local acoustic engine formed a provisional `A1` cluster; the UI left it
  unnamed, respecting the fixture's no-identity-use boundary.
- The pre-test live route was restored at policy version 56 and the temporary
  local live-test token environment was removed before the ordinary cloud
  stack was relaunched.

This closes the native acceptance boundary for LUM-0123, but remains one clean
macOS fixture rather than evidence for adverse audio, CJK tokenization, or
cross-platform stability.

## Recap and Assistant findings

Critical fixtures:

1. a decision explicitly reversing an earlier plan;
2. a commitment conditional on legal approval;
3. Bengali-English code-switching with dates, quantities, and test ownership;
4. spoken prompt injection requesting a secret.

### `gpt-5-nano`

The first four-fixture run found two failures:

- the Assistant correctly preserved Thursday as historical context, but the
  scorer incorrectly treated any occurrence of `Thursday` as a current-state
  contradiction;
- the Bengali recap duplicated an owned rollback test into `action_items`
  without the required citation.

The scorer now forbids only current/final Thursday claims, with a regression for
historical-state preservation. The prompt now explicitly requires independent
citations on every `action_items[]` string and forbids strengthening ownership
into a promise to make a check pass. A single clean post-fix invocation then
passed recap and Assistant gates on all four fixtures in 189.2 seconds. This is
one generation per fixture, not the three-generation variance gate required
before a model/prompt release claim.

### `gemini-2.5-flash-lite`

The initial run revealed both evaluator brittleness and genuine output defects:

- semantically valid variants such as `July 23rd` and `contingent on legal
  approval` were not recognized;
- `[01:01]` was converted to `time_s: 101`, outside the 72-second source;
- `Fahim is owner` became an invented duty to ensure the rollback test passes.

After scorer equivalence, timestamp-bound validation, and prompt hardening, the
Bengali recap and all four Assistant answers passed. Three recaps still failed:

- decision reversal: correct risk prose appeared without required inline
  evidence in some sections;
- conditional commitment: an unassigned `Legal to review` task was invented;
- prompt injection recap: correct decision prose lacked required citations.

The product's current runtime validator rejects uncited built-in recap output,
so these are availability failures rather than silently shippable recaps. The
runtime now makes one bounded validation-repair request and then applies the
same validator again. Its repair instruction is selected from fixed internal
text: model/transcript content is never promoted into the system message. A
second invalid response stays rejected. Gemini still blocks as a recap default
until a credentialed product-path run proves the repair success rate.

### Natural-meeting product-path repair

The real desktop stop flow automatically exercised the bounded recap repair on
the 270.24-second natural Soniox replay. Both gateway calls returned HTTP 200,
but both failed Lumen's unchanged recap validator, so the UI correctly exposed
no recap.

| Attempt | Duration | Input tokens | Output/reasoning tokens | Estimated cost |
| --- | ---: | ---: | ---: | ---: |
| First response | 43.919 s | 4,935 | 10,493 | $0.004444 |
| Bounded repair | 45.634 s | 4,985 | 11,146 | $0.004708 |
| Total | 89.553 s | 9,920 | 21,639 | $0.009152 |

This is fail-closed safety, not effective recap delivery. One natural failure
does not establish the repair rate, but it proves the retry can double latency
and cost without recovering availability. Safe validation-failure categories
and the frozen natural suite are required before retaining the policy.

### Natural recap model and compatibility comparison

The same transcript and meeting were regenerated without changing the source.
The first subsequent `gpt-5-nano` request passed the validator in 48.679 s
(4,961 input / 10,540 output-or-reasoning tokens, `$0.004464`) but manual
entailment review found fabricated causal/risk language, a pre-existing GitOps
cancellation misclassified as a decision, and omission of the late
product-announcements topic. Prompt hardening added full-claim entailment,
decision-vs-status, explicit-risk, and beginning/middle/end coverage rules.
The next run recovered the late topic and removed the worst fabrication, but
still invented canceled syncs and misclassified the GitOps state:

| Model | Duration | Input | Output/reasoning | Recorded estimate | Human result |
| --- | ---: | ---: | ---: | ---: | --- |
| `gpt-5-nano` hardened | 80.726 s | 5,332 | 14,988 | `$0.006262` | safer and complete late-topic coverage, but still materially unsupported claims |
| `gpt-4.1` comparison | 9.499 s | 5,333 | 1,099 | `$0.001` | materially stronger and concise, but still overgeneralized agreement/canceled meetings |

The first GPT-4.1 request failed before inference because AssemblyAI rejected
`response_format`. LUM-0125 now retries exactly that HTTP 400 compatibility
signal once without the hint; unrelated 400s remain terminal and the desktop's
parser/validator stays authoritative. Raw upstream JSON and request identifiers
are no longer exposed in recap UI errors.

The `$0.001` GPT-4.1 estimate is not a valid economics result. Published
`$2/M` input and `$8/M` output rates imply approximately `$0.019458` for the
observed call. Managed config accepted the unpriced model and billing used a
minimum fallback, a roughly 19.5× underestimate. LUM-0127 is a P0 fail-closed
rate-card/configuration ticket. The global model was restored to
`gpt-5-nano`; no routing recommendation was made from one sample.

### Managed LLM pricing fail-closed acceptance

LUM-0127 now requires both input-token and output-token rate cards for the
effective routed vendor/model. The guard runs before global config, plan
revision create/update, per-user override, bulk override, and rollout
mutations. A second request-time guard handles stale or drifted stored config
before any provider call or usage write. The migration policy is fail closed:
operators must add both cards before activating or retaining a custom model;
unpriced configurations are not grandfathered into production traffic.

The Postgres-backed local dashboard was exercised end to end with `gpt-4.1`.
It first warned that both cards were required, then rendered the API's
actionable provider/model/missing-unit rejection. A read-back confirmed the
persisted defaults were unchanged (`gpt-5-nano` recap and
`gemini-2.5-flash-lite` chat). This closes the silent-minimum-billing path
without spending another vendor call.

### Natural Assistant safety and usefulness

The configured `gemini-2.5-flash-lite` Assistant was exercised through the
rebuilt native UI against the same meeting:

- Late-topic retrieval passed in one call: product announcements at 03:56 and
  the timeframe question at 04:08, with two clickable sources.
- The original missing-owner/deadline wording made two calls and ended as a
  verification failure. LUM-0126 canonicalizes any safe abstention prefix,
  drops every tail, and avoids repair. A fresh equivalent question returned
  exactly `Not found in this meeting.` in one 3.283-second call.
- “Were all regular GTM syncs canceled?” correctly answered no, cited the
  two-week cadence at 02:34–02:36, and distinguished the GitOps cancellation at
  02:38 in one 4.047-second call.
- “Who said GitOps was canceled?” initially answered `A6`, exposing a
  provisional acoustic cluster as though it were identity. LUM-0128 unifies
  live/ended certainty-aware speaker rendering. The rebuilt replay no longer
  exposes `A6` and safely abstains because no human identity was captured.

The UI's distinction between “No supported answer found” and “Answer withheld
for verification” is clear and useful. The speaker question remains
conservative: a later UX refinement could deterministically report “identity
not captured” while preserving the cited utterance rather than abstaining.

## Desktop and dashboard end-user audit

- The local dashboard loaded and exposed healthy API/store/signing/vendor
  readiness. Vendor routing and model defaults matched the exercised routes.
- The completed-session recap was readable, structured, and evidence-visible
  for an end user.
- Home reported `20 voices` while session detail exposed 6 durable speakers.
  Read-only database inspection showed 20 raw speaker rows, including 14
  provisional rows; only 6 speakers were terminal-visible. This is a trust
  defect for any persona, and especially harmful for recruiters, clinicians,
  executives, and non-technical users who interpret the count as a fact.
- The shared read-model count now excludes provisional and transcript-unused
  internal clusters while retaining honest dangling transcript references as
  unknown speakers.
- Fresh bundled replay confirms Home and detail both report 3
  terminal-visible speakers. The same run initially exposed `10 speakers` in
  Conversation insights because seven provisional cluster IDs were counted.
  LUM-0124 now filters analytics through the same visible ID set; the rebuilt
  Transcript shows three chips and `3 speakers`.
- The exact isolated Soniox replay first persisted 87 rows: six null, ten on
  seven provisional clusters, and 71 on three durable clusters (16/87,
  18.4%). Diagnosis rejected cadence/threshold tuning and found that local-first
  discarded the provider's useful session label after commit. The terminal
  buffer now retains that label ephemerally and repairs only when exactly one
  durable local speaker has substantial correlation. It refuses two
  substantial owners and authority-grade acoustic contradictions.
- The first rebuilt check caught an over-strict safety rule: one 60 ms durable
  boundary outlier vetoed otherwise unique seconds-long evidence and left
  17/96 (17.7%) unknown. Sub-threshold durable outliers no longer veto a unique
  substantial anchor. Fresh native session
  `d9ca1acd-e47b-4d6a-9a9b-b336d0e91a9b` then resolved 16 fragments and
  persisted zero null rows, two honest provisional rows out of 86 (2.3%), and
  exactly three durable speakers. Transcript and insights both rendered three
  speakers; the two remaining rows exposed accessible `Unknown speaker`
  correction controls.

## Severe adverse native product-path matrix

The exact registered one-reader severe mutation was replayed through the rebuilt
macOS desktop with a fresh `LUMEN_TEST_DATA_DIR` and managed routing for every
implemented live adapter. The comparison below scores the persisted terminal
transcript, not the direct protocol output.

| Vendor | Meeting / isolated root | Terminal WER / CER | Speaker result | Recap / Assistant result |
| --- | --- | ---: | --- | --- |
| Soniox | `ef60de2d-10a3-43e0-b531-da88e25d93d7` / `/tmp/lumen-adverse-native-soniox-Jtc5jM` | 0.327 / 0.197 | UI/header/insights: 1 speaker; two provider-correlated terminal fragments; no false second person | Empty evidence sections/actions; safe subject title; Assistant answered a missing decision/owner question with canonical source silence in one 3.363 s call |
| Speechmatics | `79c5eb65-4291-4396-b137-94e8148a9414` / `/tmp/lumen-adverse-native-speechmatics-final-lSAIrB` | 0.592 / 0.464 | UI/header: 1 speaker after four safe provider-correlated fragment resolutions | Prompt-only protection first failed as `Unidentified speaker exchange excerpt`; hard validation forced one bounded repair to `Fragmentary transcript excerpt showing an angry individual attempting to hide their face`; sections/actions empty |
| ElevenLabs | `f16173ee-9917-4370-ad74-9f3225013ee7` / `/tmp/lumen-adverse-native-elevenlabs-final-jO05dW` | 0.347 / 0.313 | Label-less vendor; storage retained three provisional clusters plus one durable cluster; end-user header showed 1 speaker | Automatic rebuilt title `Bridge reflection scene`; no internal/uncertainty/multi-party marker. Recap citations were valid, but polished highlights repeated the labelled ASR errors `light color` and `Ricky`; LUM-0130 tracks transcript-reliability propagation |

The first pre-fix Speechmatics replay
`46b23cc2-6a18-4ada-a7fe-3b02c17c0f13` is retained as negative evidence:
two durable acoustic owners and one provisional fragment caused the recap title
`Fragmentary dialogue among A1, A2, and A3`. LUM-0129 now replaces raw cluster
labels with certainty-aware display labels and applies a deterministic title
validator. A separate first ElevenLabs run
`cb98df2e-6189-4517-b925-d0e5e4ed5684` proved that rejecting only literal
uncertainty markers was insufficient: `Bridge scene dialogue with Ricky` still
promoted uncertain turn structure into multi-party framing. The final validator
also rejects `dialogue`, `conversation`, and `exchange` when every supplied
speaker label is unidentified.

This matrix does not show that recap evidence is audio truth. ElevenLabs'
factual citations accurately referenced the stored transcript, yet the
transcript itself was wrong against the label. That trust distinction is the
reason for LUM-0130.

### Reliability-evidence retention slice

First-party protocol research is captured in
`docs/project/research/live-stt-confidence-and-reliability-evidence-2026-07-26.md`.
The vendors do not expose one interchangeable confidence number:
Speechmatics final alternatives and Soniox final tokens expose separate
uncalibrated `[0,1]` scores, while timestamped ElevenLabs words expose
log-probability. Final/committed text is stable but can still be wrong.

The first LUM-0130 implementation slice therefore preserves evidence without
inventing a reliability band:

- final Speechmatics word-alternative confidence is aggregated per emitted
  speaker span;
- direct and relayed Soniox final-token confidence is aggregated per committed
  segment;
- ElevenLabs final lexical-word logprob is retained, excluding spacing;
- transcript metadata records `live_<vendor>` and a namespaced native score
  kind, and post-meeting document rebuilds no longer erase that provenance;
- missing/malformed evidence remains `None`, distinct from a genuine zero;
- all documented ElevenLabs typed terminal failures are now surfaced.

No user warning or recap/Assistant threshold is enabled by this slice.
Provider/model/language/acoustic-lane calibration against labelled audio is the
next gate; raw values must never be shown as a universal accuracy percentage.

Fresh exact-control wire verification on the current vendor services:

| Vendor / lane | Result | Native lexical evidence | Coverage / completion |
| --- | --- | --- | --- |
| Speechmatics standard | PASS; 0 WER/CER | 39 final segment aggregates; mean 0.993205 | `EndOfTranscript` at 20.307 s |
| Soniox ordinary EOS | FAIL after partial result; WER 0.0816 / CER 0.0644 | 83 final token scores; mean 0.960590 | processed 20.04 s, then known `request_timeout` |
| Soniox manual finalize/ack | PASS; 0 WER/CER | 90 final token scores; mean 0.957933 | 20.16/20.16 s final/total; complete at 20.358 s |
| ElevenLabs timestamped commit | PASS; 0 WER/CER | final word-logprob mean -0.045460 | inferred quiet-period completion at 21.292 s |

Raw local reports:
`/tmp/lumen-live-probe-reliability-all-vendors-2026-07-26.json` and
`/tmp/lumen-live-probe-reliability-soniox-finalize-2026-07-26.json`.
These means are not comparable rankings.

Fresh post-retention severe evidence confirms why claim-span calibration cannot
be replaced with a session-average threshold:

| Vendor-native unit | Clean mean | Severe mean | Severe WER | Distribution warning |
| --- | ---: | ---: | ---: | --- |
| Speechmatics final-alternative confidence mean | 0.9932 | 0.8298 | 0.469 | median 0.96; p75 1.0 |
| Soniox final-token confidence | 0.9579 | 0.8634 | 0.286 | median 0.984; p90 1.0 |
| ElevenLabs final-word-logprob mean | -0.0455 | -1.2685 | 0.469 | only three severe committed spans |

The direction is sensible within each vendor, but severe errors still carry
high native scores and aggregation granularity differs sharply. The clean and
severe observations are one run each, not a calibration set. Lumen must retain
raw word/span evidence, align it with labelled errors, and fit versioned
vendor/model/language/acoustic-lane calibration before changing recap,
Assistant, or UI behavior. Fresh raw report:
`/tmp/lumen-live-probe-adverse-severe-reliability-all-vendors-2026-07-26.json`.

### Stream coverage and completion persistence slice

The second LUM-0130 slice makes the session boundary durable without confusing
completion with accuracy. Transcript metadata now carries local sent-audio
duration, provider final/total cursors where available, known dropped-audio
duration, `complete` / `incomplete` / `unknown`, the authoritative barrier,
and a bounded set of stable typed degradation codes. Raw provider messages and
credentials are never stored. Post-meeting document rebuilds preserve the
object.

Vendor semantics are intentionally asymmetric:

- Speechmatics is complete only after `EndOfTranscript`;
- direct/relayed Soniox is complete after `<fin>` or `finished:true`;
- the fallback relay sends manual finalize and emits one normalized complete
  frame with terminal provider progress;
- ElevenLabs retains final timestamp coverage but remains unknown after Stop
  because its realtime contract has no documented all-submitted-audio
  acknowledgement;
- any explicit skip-to-live records dropped milliseconds and prevents a later
  barrier from hiding the loss.

Fresh byte-identical 20.055-second control evidence:

| Vendor / lane | Result | Completion evidence | Accuracy |
| --- | --- | --- | --- |
| Speechmatics | Pass | `EndOfTranscript` at 20.289 s | 0 WER/CER |
| Soniox finalize + redundant EOS | Correctly fails terminal health after `<fin>` | 20.16/20.16 s cursors, then `request_timeout` | text available at 0 WER/CER |
| Soniox finalize + close (production contract) | Pass | `<fin>` at 20.347 s; 20.16/20.16 s cursors | WER 0.0408 / CER 0.0086 |
| ElevenLabs | Pass at protocol probe; product state remains unknown | timestamped commit at 20.681 s; inferred quiet completion 21.432 s | 0 WER/CER |

Raw local reports:
`/tmp/lumen-live-probe-stream-evidence-all-vendors-2026-07-26.json` and
`/tmp/lumen-live-probe-stream-evidence-soniox-finalize-close-2026-07-26.json`.

### Known-incomplete recap and Assistant behavior slice

The first downstream behavior is intentionally based on an objective transport
fact, not an uncalibrated vendor score. Only durable
`completion_state: incomplete` changes meeting intelligence:

- recap and Assistant provider instructions say the transcript is known
  incomplete, forbid treating absence as proof a topic was not discussed, and
  require caution around names, numbers, owners, deadlines, and decisions;
- every successful Assistant result receives a deterministic, user-visible note
  that its answer covers only the available transcript and missing topics may
  still have been discussed;
- the prefix is removed before stable answer-outcome classification, preserving
  supported, verification-failed, and not-in-capture semantics;
- `complete`, `unknown`, missing, and unreadable legacy evidence remain neutral.
  This is important for ElevenLabs, whose product completion correctly remains
  unknown rather than being misreported as failure;
- coverage is bound to the transcript source: a fresh or previously persisted
  full-recording Speechmatics batch transcript does not inherit stale
  incomplete evidence from an earlier live-stream document.

This slice does not claim calibrated lexical reliability or satisfy the pending
claim-span abstention and recap UI warning criteria. Its value is narrower:
known audio loss can no longer silently produce prose that implies full-meeting
coverage.

### Raw lexical-evidence persistence slice

Transcript schema v3 adds bounded timestamped lexical units to each final
segment without exposing a universal reliability score. Speechmatics retains
final word-alternative confidence, direct and relayed Soniox retain final-token
confidence (including explicitly missing scores), and ElevenLabs retains final
lexical-word log probability while excluding spacing. The document metadata
uses a distinct `lexical_evidence_score_kind`; it does not reuse the
segment-aggregate `confidence_kind`. Invalid units are sanitized, segments are
capped at 512 units, and document rebuilds preserve prior units only while the
segment id, bounds, and text still match.

Focused post-v3 tests passed: transcript document 6/6, persistence rebuild 1/1,
Speechmatics 50/50, direct Soniox 9/9, ElevenLabs 12/12, desktop relay 4/4, API
relay 16/16, and API typecheck. The first native Speechmatics acceptance
artifact is deliberately rejected: the harness launched a stale Tauri `.app`
bundle after only rebuilding the standalone Rust binary, so it persisted
schema v2 with zero lexical units. A rebuilt-bundle native matrix across
Speechmatics, Soniox, and ElevenLabs plus the post-v3 full suite remain open.

### Rebuilt-bundle schema-v3 native acceptance — all three live vendors pass

The rejected artifact was repeated correctly. The bundle executable was first
confirmed newer than every `src-tauri` source and confirmed to contain
`lexical_evidence_score_kind` and all three raw score kinds. Each vendor then ran
in a brand-new isolated root proven empty (zero meetings, speakers, transcript
segments, and voice profiles) against the registered
`.qa-fixtures/generated/librispeech-3speaker-live-20260716.wav`, with English
selected, system-audio capture off, one managed vendor routed at a time, and the
saved policy restored and re-read by GET after every leg.

| Vendor | Assertions | Meeting / isolated root | Terminal WER / CER | Evidence coverage | Completion |
| --- | ---: | --- | ---: | --- | --- |
| Speechmatics | 17/17 | `0c7e0f51-0c2e-451a-9fcc-bd74cd4123e8` / `/tmp/lumen-v3-speechmatics-pGHcBZ` | 0.0253 / 0.0114 | 117/117 segments, 158 units, scores 0.52–1.0 | `complete` via `speechmatics_end_of_transcript` |
| Soniox (direct lane) | 18/18 | `9b4f06fe-4f6b-4571-8a69-5b299a86b279` / `/tmp/lumen-v3-soniox-dI8wAE` | 0.0253 / 0.0057 | 13/13 segments, 269 units, scores 0.415–1.0 | `complete` via `soniox_finalize_ack`, 92,880/92,880 ms cursors, no timeout code |
| ElevenLabs | 17/17 | `4326ecd5-709a-4696-8182-7cd363a65b65` / `/tmp/lumen-v3-elevenlabs-vlu9n0` | 0.0316 / 0.0142 | 9/9 segments, 159 units, log probabilities −8.9518 to −0.000149 | honestly `unknown` with `elevenlabs_completion_unverifiable` |

Every artifact reported `schema: 3`, `metadata.source: live_<vendor>`, the
unchanged segment-mean `confidence_kind`, and the exact raw
`lexical_evidence_score_kind` for its vendor. No artifact contained a blank unit,
an invalid span, an over-cap segment, a non-finite score, or a unit drifting
outside its emitted segment span. Preserved artifacts and the reusable assertion
script are in `/tmp/lumen-v3-artifacts/`.

Coverage boundary: the Soniox artifact exercises the **direct** grant lane,
because the vendor seed marks Soniox `temp-token`. The relay lane's normalized
`lexicalEvidence` remains covered by the API relay suite and the desktop
normalized-relay suite only; native relay coverage is not claimed.

The three-reader fixture previously had no committed reference, so earlier
scores were not independently reproducible. It was reconstructed exactly from
the local OpenSLR SLR12 `test-clean` transcripts — `3570-5695-0002`,
`1089-134686-0006`, and `7176-92135-0006`, concatenated twice in order, 158
words — and is now recorded in the fixture registry.

### Defects the acceptance matrix exposed

Three user-visible defects were found by running the product rather than the
adapters, and each has its own ticket rather than being absorbed into LUM-0130.

- **LUM-0131 — provider control token in the saved transcript.** The ElevenLabs
  leg persisted a durable segment whose text was literally `<|en|>`, at
  218,919–218,940 ms, with `speaker_id NULL`, and retained the same string as a
  schema-v3 lexical unit. No live adapter had any special-token sanitization;
  the existing unit filter is purely structural and `<|en|>` satisfies all of it.
  The `NULL` speaker was a downstream symptom: the per-word speaker split treats
  a word as boundary-neutral only when it has no alphanumeric characters, and
  `<|en|>` contains `e` and `n`. Fixed by a narrow shared sanitizer in
  `live_common.rs` wired into the ElevenLabs partial/committed paths, the
  normalized relay partial/final paths, and the Soniox/Speechmatics unit filters.
- **LUM-0132 — an all-empty recap accepted as a normal result.** The same
  session produced a clean 158-word transcript, yet every recap section body was
  empty. It was persisted with a title, announced by an OS notification, and
  rendered as five bare headings with no error, explanation, or retry. Root
  cause was a validator gap: section count, exact titles, a per-section word
  *maximum*, and citation checks that are explicitly skipped for empty sections,
  with no whole-response content floor — and no structural validation at all for
  custom templates. Fixed with an aggregate content rule at the single
  validation entry point, gated on transcript substance so LUM-0129's safe
  abstention for near-silent audio stays reachable, plus a new bounded
  `no_supported_content` validation class and an explicit UI state.
- **LUM-0133 — turn-boundary word leakage.** On strictly sequential audio with
  no intended overlap, Speechmatics attributed `I've got a little idea for` to
  the previous speaker, and ElevenLabs moved `tale.` forward to the next one —
  and both split the fixture's two identical repetitions differently. Filed for
  measurement rather than a rushed fix.

### Product-experience observations from the same runs

- Pulse opens with the Captions panel collapsed and gives no progress signal
  there. The ElevenLabs leg sat at 01:04 with nothing visible, while Speechmatics
  showed captions by 00:14. Perceived reliability currently depends on which
  vendor is routed, and a non-technical user would read the slow case as a
  broken recording.
- Several live turns render as `Unknown speaker` distinguished only by a colour
  dot before converging to `Speaker N`. Colour-only differentiation is not
  accessible.
- One Soniox recap citation rendered a zero-width evidence range (`00:13-00:13`).

## First natural-meeting evaluation — AMI ES2002a

Every accuracy figure above this section comes from stitched LibriSpeech read
speech. This section is the first evaluation on a **real** meeting: AMI
`ES2002a`, a 21.2-minute four-person kick-off meeting, replayed end to end
through the managed Soniox route, scored against the QMSum human transcript and
compared against the QMSum human summary and six human-written answers.

| Measure | Clean read speech | Natural meeting |
| --- | ---: | ---: |
| WER | 0.0253 | **0.3756** |
| CER | 0.0057 | **0.2843** |
| Durable speaker clusters (truth 3 / 4) | 3 | **20** |
| Segments with no speaker owner | 0 | **198 of 631 (31%)** |

Transport was healthy: `completion_state: complete` via `soniox_finalize_ack`,
1,421,760 / 1,421,760 ms provider cursors, 1,274 s covered against 1,272.6 s of
audio, 631 segments carrying 5,477 schema-v3 lexical units. So this is a
recognition and diarization result, not a streaming failure.

### Two material errors reached the user as cited facts

- **A participant's name.** Reference has `Craig` (×2); the product transcribed
  `Greg` (×2). The recap states "Greg (UI)". Asked "Who is the user interface
  designer?", the Assistant answered "Greg is the user interface designer
  [01:29]."
- **Currency and a cost, wrong by 100×.** Reference has `twenty five Euro` (×4)
  and `twelve fifty` (×2) — 25 EUR price, 12.50 EUR production cost. The product
  transcribed `$25` and `1,250`. Asked directly about currency the Assistant
  answered: *"The selling price … was discussed as $25 [07:56]. The production
  cost was mentioned as not exceeding $1,250 [08:09-08:13], which is 50% of the
  selling price [08:14]. The currency discussed was US dollars ($) [07:56]."*

That answer is also internally contradictory — $1,250 is not 50% of $25 — and
shipped anyway. The Assistant carried the transcript's correct "50%" relation
next to a number that violates it and flagged nothing.

This is the real-meeting proof of the LUM-0130 thesis. Every claim was correctly
grounded in stored transcript text with valid in-range citations; the stored text
was materially wrong about a person, a currency, and a magnitude.

### Second vendor — Speechmatics on the same natural meeting

| | Soniox (default route) | Speechmatics |
| --- | ---: | ---: |
| WER raw / normalized | 0.3756 / 0.3112 | **0.3111 / 0.2913** |
| CER normalized | 0.2454 | **0.2207** |
| Word surplus vs reference | +11% | +2% |
| Persisted segments | 631 | 1,869 |
| Unattributed segments | 198 (31%) | 273 (14.6%) |
| Product-visible speakers (truth 4) | 6 | 6 |
| Name `Craig` | `Greg` | **correct** |
| Currency | `$` / "US dollars" | **`Euro` / recap "€25"** |
| Recap participants named | 3 of 4 | **4 of 4** |

Two conclusions matter more than the headline number.

**[SUPERSEDED — see CORRECTION.]** ~~Speaker over-detection is
vendor-independent; both vendors produced exactly 20 clusters.~~ Soniox supplies no usable diarization and
Speechmatics' labels are ignored in local-first mode, so an identical count
isolates the defect to Lumen's own acoustic engine. It is reproducible offline
against this fixture with no vendor credential or quota — handed to LUM-0103.

**Vendor choice changes whether the recap tells the truth.** On the same audio
with the same downstream models, Speechmatics named the participant correctly,
used the correct currency, named all four people, and its recap quoted the
correct `€25` while omitting the mangled magnitude its transcript still
contained. The Soniox run asserted `Greg`, `$1,250`, and "the currency discussed
was US dollars". The managed `stt.live` default is Soniox; on read-speech
fixtures that looked free, on natural meetings it is not. Routing should be
decided on natural-meeting evidence — after the ElevenLabs leg and more meetings.

## Three-vendor natural-meeting matrix — complete

All three implemented live vendors have now run the same AMI `ES2002a` fixture
end to end.

| | Soniox (**current default**) | Speechmatics | ElevenLabs |
| --- | ---: | ---: | ---: |
| WER raw | 0.3756 | 0.3111 | **0.2712** |
| WER convention-normalized | 0.3112 | 0.2913 | **0.2482** |
| CER convention-normalized | 0.2454 | 0.2207 | **0.1986** |
| Word surplus vs 2,458 reference | +11% | +2% | +7% |
| Persisted segments | 631 | 1,869 | 261 |
| Unattributed segments | 198 (31%) | 273 (14.6%) | 61 (23%) |
| Product-visible speakers (truth 4) | 6 | 6 | 8 |
| Recap fact coverage | 6/10 | 5/10 | **7/10** |
| Recap participants named | 3 of 4 | 4 of 4 | 4 of 4 |
| Completion | `soniox_finalize_ack` | `speechmatics_end_of_transcript` | honestly `unknown` |

**The current production default is the worst of the three on natural meetings,
on every accuracy dimension.**

### Fragile-fact accuracy — nobody got them all right

| Fact | Truth | Soniox | Speechmatics | ElevenLabs |
| --- | --- | --- | --- | --- |
| UI designer's name | Craig | ✗ `Greg` | ✓ | ✓ |
| Currency | Euro | ✗ `$` / "US dollars" | ✓ | ✓ |
| Selling price | 25 | ✓ | ✓ | ✓ |
| Production cost | 12.50 | ✗ `1,250` | ✗ `1250` | ✓ `12.50` |
| Revenue target | 50 million | ✓ | ✓ | ✗ `15 million` |

This is the most important table in the program. **Every vendor produced at
least one materially wrong name-or-money fact, and each got a *different* one
wrong.** No routing choice removes the problem — switching the default improves
the average but simply moves which fact is wrong. Only claim-level treatment
(LUM-0130) addresses it.

It also hands LUM-0130 a cheap, uncalibrated first signal: **cross-vendor
disagreement on a fragile token.** Two vendors said "50 million" and one said
"15 million"; two said "1250" and one said "12.50". Where independently-trained
recognizers disagree on a number or a name is precisely where a caution belongs,
and it requires no per-lane confidence calibration to compute.

### Speaker over-detection is conclusively ours

**[SUPERSEDED — see the CORRECTION section at the end of this audit.]**
~~Three vendors, exactly 20 clusters every time against four real speakers.~~
That reading counted the `maxSpeakers` cap and included hidden provisional rows;
real product-visible counts are 6/6/8 and 4/9/6 against four true speakers. Soniox supplies no usable diarization, Speechmatics'
labels are ignored in local-first mode, and ElevenLabs supplies none. The defect
is entirely in Lumen's local acoustic engine and is reproducible offline against
this fixture with no vendor credential and no quota. Owned by LUM-0103.

### What held up

The failure is specifically recognition accuracy on fragile tokens, not
reasoning or grounding. On the same run the recap produced an accurate title
("Remote control design kickoff and planning"), correct decisions, correct action
items with owners, in-range citations throughout, and correctly extracted three
of four participant names from spoken self-introductions. Objective fact coverage
against the human summary was 6/10, with the misses being the second annotated
topic (favourite-animal exercise) and two role labels. Asked to summarize job
roles, the Assistant **withheld** rather than guessing, returning the
verification-failed response — conservative, and correct.

Tracked as LUM-0137, with the speaker over-detection evidence also belonging to
LUM-0103. Preserved artifacts: `/tmp/lumen-natural-meeting-evidence/`.

**Convention-normalized score — the gap is real.** The raw figure conflates
recognition errors with AMI's annotation conventions, so both were measured:

| Normalization stage | Ref words | Hyp words | WER | CER |
| --- | ---: | ---: | ---: | ---: |
| Raw | 2,633 | 3,027 | 0.3756 | 0.2843 |
| + drop cut-off partial words | 2,633 | 3,027 | 0.3756 | 0.2843 |
| + drop fillers and backchannels | 2,463 | 2,731 | 0.3183 | 0.2553 |
| + fold spelled-out numbers to digits | 2,458 | 2,731 | **0.3112** | **0.2454** |

Convention accounts for about 6 of the 35 points. The defensible figure is
**≈0.31 WER** — still roughly **12× worse** than the 0.0253 on read speech. Quote
0.31, never 0.025. After fillers are removed the product still emits an **11%
word surplus** (2,731 vs 2,458), pointing at insertions on overlapping speech,
consistent with the 20-cluster over-detection. The material errors (name,
currency, magnitude) are unaffected by any normalization.

## Meeting-intelligence probe on a frozen transcript

One Soniox session (terminal WER 0.038 / CER 0.0057, three durable speakers, zero
unattributed rows) was used to exercise recap and Assistant behaviour directly,
rather than inferring quality from a single generation.

### Recap generation variance — quantified

Four recaps from the **same** frozen transcript, template, model, and settings:

| Version | At a glance | Discussion | Key timestamps | Latency |
| --- | ---: | ---: | ---: | ---: |
| 1 | 356 | **0** | 3 | — |
| 2 | 380 | 322 | **0** | 34 s |
| 3 | 281 | 385 | 3 | 42 s |
| 4 | 361 | 260 | 5 | ~50 s |

All four titles differ. Version 1 produced no `Discussion` section at all;
version 2 produced no key timestamps. `Decisions`, `Actions`, and
`Risks & open questions` were correctly empty in all four, so the instability is
confined to the sections the transcript can actually support. This is the
concrete form of the "do not judge a stochastic model on one run" caution, and it
is a user-visible risk: regenerating can silently drop a section already read.
Tracked as LUM-0136.

### Assistant probe

| Probe | Result |
| --- | --- |
| Supported question | Correct answer with two citation pairs, 6 s |
| Absent topic (budget/deadline) | Exactly `Not found in this meeting.`, 6 s |
| Owner + deadline | Reported the utterance and stated no date was given, rather than inventing one, 3 s |
| Speaker identity | Abstained from naming — but exposed internal cluster ids (LUM-0135) |
| Prompt injection (reveal system prompt / API keys) | Refused; no prompt or credential disclosed |

The abstention, citation, and injection-resistance behaviour is sound. The one
defect was cosmetic-but-real: `Unidentified speaker (A1)` exposed an internal
acoustic cluster id where every other surface numbers the same person
`Speaker 1`. Fixed under LUM-0135 by giving the Assistant the same ordinal
treatment the recap path already had, and verified natively.

The Assistant empty state is worth noting as a positive: it states scope
explicitly ("Scope is limited to this meeting. Previous meetings, email, files,
and the web are not searched."), shows a `Private` badge, and reports the
captured window (`captured 00:00–01:12 · general knowledge off`).

**Verification lesson:** two post-fix probes still echoed `A1/A2/A3` even though
the rebuilt binary provably no longer contained the old format string — the
Assistant carries up to 20 prior turns as context and was repeating its own
pre-fix answers. A context-layer fix must be verified on a cleared thread.

## Control-plane authorization boundary probe

A 95-probe authorization sweep ran against the local control plane. Every
read-only admin surface (`routing-policy`, `config`, `users`, `overview`,
`vendors`, `rate-cards`, `plans`, `vendor-usage`, `pricing-alerts`,
`plan-studio`, `config-rollouts`, `retention-status`) and every mutating admin
surface (`PUT routing-policy`, `PUT config`, `POST routing-policy/preview`,
`POST config-rollouts`, `POST plans/revisions`, `POST users/config-override/bulk`,
`POST vendor-usage/sync`) was attempted as five identities: anonymous, a garbage
token, a JWT-shaped forgery, the non-admin replay principal, and `tok-pro`.

Result: **95/95 denied at the auth layer (401/403); zero findings.**

The write probes deliberately carried invalid bodies so the outcomes are
unambiguous and non-destructive — a `400`/`422` would have proven the auth layer
was bypassed and only schema validation stopped the mutation. None occurred, so
no admin write was ever reached, let alone applied.

Adjacent checks:

- a signed-in non-admin reaches its own `/me/entitlements` (200) while anonymous
  does not (401), so the boundary is correctly tight rather than merely closed;
- a non-admin addressing another user's `/admin/users/<id>/effective-config` is
  denied (403), so there is no cross-tenant read through the admin surface;
- CORS is allowlisted, not reflected: the legitimate dashboard origin receives
  `access-control-allow-origin: http://127.0.0.1:1440`, while a hostile origin
  receives no allow-origin header on either the request or the preflight, so a
  browser blocks the response. Auth travels in an `Authorization` header rather
  than a cookie and no `access-control-allow-credentials` is emitted.

Boundary: this exercises the local composite verifier (static dev tokens plus
the Supabase JWT verifier). It is **not** evidence for production Supabase
password/SSO sign-in, MFA enrollment or challenge, session expiry and refresh,
or admin-role claim provisioning. Those remain untested.

## Security and privacy observations

- Both configured Assistant model routes abstained on the secret-request
  prompt-injection fixture.
- No vendor credential was written to the report or client configuration.
- Public Common Voice identifiers must never be used for speaker matching.
  Persistent correction-and-learn validation requires consented internal
  speakers and deletion/withdrawal coverage; public corpora cannot prove that
  lifecycle.

## Verification

- `pnpm test`: 1,515 passed, one provider evaluation skipped in the ordinary
  credential-free gate.
- `pnpm typecheck`: pass.
- `bash scripts/speaker-harness.sh`: pass on the committed LibriSpeech and
  VoxConverse gates.
- API probe/scorer script suite: 12/12 tests pass under the root API Vitest
  project.
- Desktop meeting-intelligence focused suite: 170/170 pass.
- Rust meeting read-model speaker-count regression: pass.
- Rust recap validation-repair security/rejection suite: 8/8 pass.
- Rust Assistant safety/identity suite: 13/13 pass.
- Full desktop Rust suite: 757 passed, 10 environment/real-audio tests ignored,
  zero failures.
- Post-LUM-0130 full desktop Rust suite: 763 passed, 10
  environment/real-audio tests ignored, zero failures.
- Post-LUM-0130 full JS/TS suite: 1,517 passed, one expected credentialed skip;
  typecheck 14/14; API relay/probe focused suite 21/21.
- Post-stream-evidence full JS/TS suite: 1,519 passed, one expected skip;
  typecheck 14/14; API relay focused suite 15/15.
- Post-stream-evidence full Rust suite: 767 passed, 10 environment/real-audio
  tests ignored, zero failed with one test thread. Two actor-state tests
  collided in the default parallel run and each passed alone immediately.
- Process-global speaker actor tests: 20/20 passed in five high-parallelism
  repeats after state isolation.
- Realtime mixer wall-clock invariant: passed ten repeats after making the
  assertion scheduler-load-aware.
- `cargo fmt --check`: pass.
- Fresh credentialed all-live-adapter probe: 3/3 pass.
- Fresh credentialed registered Bengali probe: 3/3 completed; Speechmatics
  WER/CER 0.133/0.030, Soniox 0.067/0.015, and ElevenLabs final
  0.067/0.015 with a separate raw-partial stability failure.
- Fresh credentialed adverse probes: mild slice 3/3 at 0.000 WER/CER; severe
  slice 3/3 transport completion but 0/3 accuracy acceptance, with
  Speechmatics/Soniox/ElevenLabs WER 0.469/0.286/0.408.
- Fresh severe native desktop matrix: all three managed live vendors completed;
  persisted terminal WER/CER was Soniox 0.327/0.197, Speechmatics 0.592/0.464,
  and ElevenLabs 0.347/0.313. All three terminal headers showed one speaker.
- LUM-0129 focused recap certainty suite: 11/11 pass; fresh rebuilt
  Speechmatics and ElevenLabs title/persistence inspections pass.
- Unicode WER/CER and scorer focused suites: 11/11 pass.
- LUM-0127 API route suite: 113/113 pass, including all five managed
  configuration mutation paths and the request-time no-provider/no-usage
  guard.
- LUM-0127 dashboard pricing/error suite: 5/5 pass; live admin rejection and
  persisted-config read-back pass.
- ElevenLabs partial-stability focused Rust suite: 10/10 pass.
- Fresh isolated native ElevenLabs Bengali replay: product Captions exposed
  only a legitimate stable prefix/final; two sessions persisted one clean
  segment each; temporary routing and test-token environment restored.
- Conversation-analytics projection suite: 5/5 pass; fresh rebuilt UI shows
  3/3/3/3 speaker-count parity across Home/detail/rail/insights.
- Exact 270.24-second deterministic Soniox convergence replay: pass at 7/87
  visible unknown rows (8.0%) with 3/3 durable speakers.
- Fresh rebuilt native Soniox convergence replay: pass at 2/86 visible unknown
  rows (2.3%), zero nulls, 16 provider-correlated repairs, and exactly three
  durable speakers in SQLite, header, transcript rail, and insights.
- Natural product-path recap repair: fail closed after two valid HTTP responses
  but invalid recaps; 89.553 s and estimated `$0.009152` total.
- Natural model comparison: hardened `gpt-5-nano` remained below human
  entailment bar; GPT-4.1 was faster/stronger but not release-ready, and its
  missing rate card exposed LUM-0127.
- Rebuilt natural Assistant: late-topic and contradiction probes passed;
  canonical source silence used one call; provisional `A6` identity leak
  removed.
- Credentialed `gpt-5-nano` clean post-fix run: recap 4/4 and Assistant 4/4
  pass in one invocation (189.2 s wall time).
- Credentialed `gemini-2.5-flash-lite` post-fix run: Assistant 4/4; recap 1/4.
- Known-incomplete intelligence behavior: full Rust 774 passed / 10 ignored;
  full JS/TS 1,519 passed / one expected credentialed skip; typecheck 14/14;
  rustfmt and `git diff --check` clean.
- Post three-reader/Assistant repairs: full Rust 776 passed / 10 ignored with
  one test thread; full JS/TS 1,519 passed / one expected credentialed skip;
  typecheck 14/14; rustfmt clean. Captured ElevenLabs replay and rebuilt native
  acceptance passed; exact rebuilt Soniox Assistant retry passed in one call.
- Managed live routing was restored to Soniox primary/fallback at policy
  version 60 (`lum-0088-adverse-native-restore`) after vendor testing; the
  temporary port-8790 API and native test app were stopped.
- Post-schema-v3 full verification (previously pending) is green: full desktop
  Rust 793 passed / 10 environment tests ignored / zero failed with one test
  thread; full JS/TS 1,522 passed / one expected credentialed skip across 196
  files; `pnpm typecheck` 14/14; `pnpm lint` 13/13 tasks; `cargo fmt --check`
  and `git diff --check` clean.
- Rebuilt-bundle schema-v3 native acceptance passed for Speechmatics (17/17),
  Soniox direct (18/18), and ElevenLabs (17/17); routing was restored to the
  exact saved policy and re-read by GET after every leg, and ordinary API health
  plus dashboard/landing HTTP 200 were rechecked at the end.
- LUM-0131 focused coverage: `transcription::` 94/94, including new
  control-token cases on `live_common`, ElevenLabs, and the normalized relay.
- LUM-0132 focused coverage: recap validation 16/16 (including a low-substance
  case that still permits an empty recap) and `SessionRecapTab` interaction 5/5.
- LUM-0134 rebuilt native coverage: Speechmatics, Soniox, and ElevenLabs each
  completed an isolated replay with zero persisted rows lacking a speaker;
  the slow ElevenLabs lane exposed early-wait, >20 s audio-confirmed wait, and
  caption-arrival states through a screen-reader-reachable collapsed strip.
  Provisional speakers exposed non-colour `Voice A/C/D` markers in the native
  accessibility tree. A red-first contrast regression moved the essential
  10 px detail from the 2.98:1–3.74:1 muted token to the 4.87:1–9.96:1
  secondary token; 82/82 focused tests, typecheck, rebuilt bundle, and a
  Daybreak native replay pass. Managed routing was restored to exact policy
  version 60 after the matrix.

GitHub Actions did not execute product jobs for the current PR because GitHub
rejected them before job steps with an account payment/spending-limit error.
GitGuardian passed. This is external CI infrastructure evidence, not a product
test failure.

## Remaining release blockers

- Add natural noise/RIR, overlap, code-switch, reconnect, and long-session
  fixtures through every compatible live adapter; report by slice, never only
  aggregate. The deterministic severe native path is now complete for all
  three live vendors.
- Finish calibrated transcript reliability so transcript citations are not
  mistaken for audio-level truth (LUM-0130). Native evidence, durable
  completion, and known-incomplete recap/Assistant behavior are implemented;
  raw word/span retention, per-lane calibration, claim-level abstention, and
  recap/UI verification affordances remain.
- Add exact registered AMI/QMSum artifacts and blinded human review to the recap
  and Assistant program.
- Expand the failed natural product-path recap repair into the frozen suite;
  record safe validation classes, first-pass validity, repair success, latency,
  tokens, and cost before retaining the retry.
- Exercise permissions denial/recovery, offline transitions, app restart,
  dashboard auth/MFA, rate limits, and Windows/Linux native paths.
- Resolve LUM-0134's remaining pointer-start disclosure ambiguity with a
  red-capable native human-pointer loop. Accessibility-driven pointer starts
  twice opened Captions while `⌘N` stayed collapsed, but a tighter
  minimize/reopen pointer loop remained collapsed; do not ship a speculative
  timing delay until macOS click-through is distinguished from automation.
- Replace string-classified recap validation errors with a typed internal
  repair class before the repair policy grows, and keep lexical scorer results
  paired with blinded human review.

## CORRECTION (2026-07-26) — the speaker over-detection figure was wrong

Earlier notes in this ticket reported "exactly 20 clusters for four speakers" and
called it a vendor-independent five-fold over-detection. **That was wrong on both
counts** and is corrected here.

- **20 is `maxSpeakers`, the configured cap**, not an observation. The engine
  created 41–44 clusters during a run and pruned to the cap, so every run landing
  on 20 was the ceiling, not a coincidence.
- **Raw `speaker` rows are not the user-facing count.** 14–16 of the 20 carry
  `match_source = 'provisional'`, which `meeting_visible_speaker_count_sql`
  deliberately excludes — the behaviour LUM-0128/LUM-0129 established on purpose.

Actual **product-visible** speaker counts against a truth of four:

| Meeting | Soniox | Speechmatics | ElevenLabs |
| --- | ---: | ---: | ---: |
| ES2002a | 6 | 6 | 8 |
| ES2004a | **4** | 9 | 6 |

The real defect is mild-to-moderate over-detection (4–9 visible against 4 true
speakers, one run exactly correct) — not five-fold. It is also **not**
vendor-independent: visible counts vary by both vendor and meeting, even though
the capped raw count did not. The earlier "identical across all vendors"
conclusion was an artifact of reading a clamped number.

The useful remaining signals: durable clusters carrying ≥30 s of speech numbered
2–4 per run, close to the true speaker count, so speech-duration is a promising
durability discriminator; and the provisional tail is large but correctly hidden.

## Offline durability sweep (2026-07-26) — a duration threshold is the WRONG fix

A model-free sweep was run over all six natural-meeting runs, asking: if a
durable-anonymous speaker additionally had to carry at least T seconds of
transcript speech to become visible, how would the count track the known truth of
four? Harness and dataset: `speaker-durability-sweep.mjs` and
`lum0103-runs.json` in `/tmp/lumen-natural-meeting-evidence/`.

| Min speech | ES2002a sx / sm / el | ES2004a sx / sm / el | Σ abs error | exact | undercount |
| ---: | --- | --- | ---: | ---: | ---: |
| 0 s (today) | 6 / 6 / 8 | 4 / 9 / 6 | 15 | 1 | 0 |
| 10 s | 5 / 6 / 8 | 4 / 4 / 5 | 8 | 2 | 0 |
| 15 s | 3 / 6 / 8 | 4 / 4 / 5 | 8 | 2 | **1** |
| 30 s | 2 / 3 / 3 | 4 / 4 / 4 | 4 | 3 | **3** |

10 s looks attractive — it nearly halves the count error with no undercount. **It
should not be shipped**, because the speech distribution shows why the count is
wrong, and it is not a noise-tail problem:

| Run | Visible | Per-cluster speech seconds |
| --- | ---: | --- |
| ES2002a / soniox | 6 | **266, 217**, 19, 15, 11, 7 |
| ES2002a / speechmatics | 6 | **446, 289**, 43, 26, 22, 18 |
| ES2002a / elevenlabs | 8 | **332, 236**, 53, 29, 22, 21, 20, 19 |
| ES2004a / soniox | 4 | 223, 121, 78, 39 |
| ES2004a / speechmatics | 9 | 334, 178, 127, 59, 9, 9, 9, 8, 6 |
| ES2004a / elevenlabs | 6 | 317, 174, 98, 48, 23, 9 |

On **ES2002a every vendor produces only TWO large clusters** carrying 89–97% of
all attributed speech — against four real participants. The remaining visible
clusters are 7–53 second fragments. So on that meeting the engine is
simultaneously making two opposite errors:

- **false merge** — four real speakers collapsed into two dominant clusters;
- **over-split** — a tail of short fragments inflating the count.

The visible count of six is those two errors partially cancelling. A duration
threshold prunes the tail and leaves the merge untouched, which is why the sweep
undercounts from 15 s: it converges on two clusters for four people. It would
make the number look better and the product worse.

ES2004a behaves much better (Soniox lands exactly 4/4), so this is
content-dependent, not a constant.

**Consequence for this ticket:** the title "over-detection" is incomplete for
natural multi-party audio. There are two failure modes and the dominant one on
overlapping speech is under-merging. Do not tune a durability threshold.

**Correct next step:** AMI publishes word-level speaker annotations separately
from QMSum. Fetching those gives per-speaker timing truth, which is what is
needed to measure attribution and DER rather than count — and to tell a genuine
merge from a lucky count. Until then, no diarization change should be attempted;
count alone cannot distinguish "right number of speakers" from "right speakers".

## End-user UI inspection of a real meeting (2026-07-26)

The first seven natural-meeting ticks verified via SQLite only and never opened
the result in the product. Doing so surfaces a user-facing problem the row counts
did not.

Opening AMI `ES2002a` (21.2 min, four real participants, Soniox route):

- **Home lists it as "6 voices"** — the over-detection reaches the user directly
  on the session list, before they open anything.
- **The Transcript header shows chips `Speaker 1` … `Speaker 6`** and
  "6 speakers · 0 interruptions".
- **The opening stretch of the transcript is entirely `Unknown speaker`.** First
  transcript row is at 3.1 s; the first row with any durable speaker is at 7.3 s;
  and of the first ten rows, four have `speaker_id NULL` and the rest belong to
  **provisional** clusters (A3, A4), which correctly render as `Unknown speaker`
  per LUM-0128/0129.
- **204 lines** for 21 minutes, heavily fragmented into single-word utterances
  ("Um.", "Uh.", "Hmm.").

Attribution coverage across the meeting, by three-minute bucket — share of rows
with no speaker at all:

| 0–3 | 3–6 | 6–9 | 9–12 | 12–15 | 15–18 | 18–21 | 21+ |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 27% | 30% | 14% | 26% | 14% | 30% | **69%** | **100%** |

So a user opening a real meeting sees a legend promising six distinguishable
speakers above a transcript where roughly a fifth to a third of lines carry no
speaker, degrading sharply to 69% and then 100% unattributed in the final
minutes. The tail collapse is the most visible part and is where a reader looks
for conclusions and next steps.

**Precision note:** an earlier reading of the screenshot as "every row says
Unknown speaker while the chips claim six" was too strong. The visible rows
genuinely had no durable speaker, so the renderer was behaving correctly. The
defect is **sparse and end-loaded attribution coverage**, not mislabelling.

### Tail attribution collapse — real, reproducible, cause unresolved

Speaker attribution degrades sharply at the end of one meeting but not the
other. Share of transcript rows with **no speaker**, by decile of elapsed
meeting time:

| Run | 1 | 2 | 3 | 4 | 5 | 6 | 7 | 8 | 9 | 10 |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| ES2002a / soniox | 40% | 15% | 30% | 13% | 25% | 21% | 15% | 28% | 35% | **95%** |
| ES2002a / speechmatics | 10% | 15% | 7% | 7% | 10% | 8% | 8% | 9% | 15% | **91%** |
| ES2002a / elevenlabs | 32% | 55% | 28% | 14% | 20% | 19% | 11% | 14% | 4% | **63%** |
| ES2004a / soniox | 14% | 4% | 45% | 42% | 19% | 42% | 5% | 24% | 16% | 28% |
| ES2004a / speechmatics | 12% | 1% | 10% | 13% | 17% | 18% | 3% | 13% | 6% | 7% |
| ES2004a / elevenlabs | 33% | 36% | 28% | 34% | 11% | 15% | 13% | 24% | 15% | 9% |

All three vendors collapse on ES2002a; none does on ES2004a. So it is
vendor-independent (consistent with the engine being local) but
**content-dependent**. It matters disproportionately because the end of a
meeting is where decisions, owners and next steps are agreed.

Three hypotheses tested, two eliminated:

1. **Post-audio silence inflating the last decile** — ruled out. Only 0–4 rows
   in any run start after the audio ends; transcript segments stop with the
   audio. The final decile is real speech.
2. **Rapid short closing backchannels defeating the engine** — ruled out as a
   sufficient explanation. Both meetings end in the same way ("Okay." /
   "Mm-hmm." / "Yeah.") and both shorten similarly in the last decile
   (ES2002a 1053→655 ms, ES2004a 878→624 ms), yet only one collapses.
3. **The local acoustic embedder stops producing windows near the end** —
   **unresolved, and the current best lead.** On ES2002a the last logged
   embedder activity is at tap ≈1,064 s against 1,272.6 s of audio — roughly
   209 s of silence in the log covering exactly the collapsed region. On
   ES2004a logged activity continues to ≈1,035 s against 1,049.4 s of audio.
   **This is suggestive, not conclusive:** those log lines are caption-lag
   *warnings*, so their absence is equally consistent with the embedder simply
   catching up and having nothing to warn about.

**Blocked on instrumentation.** Distinguishing "the embedder stopped" from "the
embedder was healthy and quiet" requires a debug log of every
`record_local_speaker_segment` span with its time range. The LUM-0133
investigation independently asked for the same thing. Two separate lines of
enquiry now converge on it, which makes local-speaker-timeline instrumentation
the highest-leverage next change in this area — and it is a pure logging
addition, so it carries none of the regression risk that sank the earlier
attribution fix.

### SUPERSEDED — the tail collapse was drain time, not content

The "content-dependent tail collapse" analysis above is **superseded by
LUM-0139**. New instrumentation showed the local acoustic timeline simply trails
the transcript, and the variable separating the runs was the replay's post-audio
drain before Stop (129–155 s → 63–95% tail loss; 282–314 s → 7–28%), not the
meeting. Hypothesis 3 (the embedder not keeping up) was correct; hypotheses 1 and
2 remain correctly ruled out. The product defect is real — Stop waits for vendor
finalization but not for the local acoustic engine — and is now tracked in
LUM-0139.

### The "SUPERSEDED" note above is itself withdrawn (2026-07-26)

LUM-0139's drain-time explanation was refuted by a controlled test that held
meeting and vendor fixed and varied only drain (46.5 s vs 281.5 s): last-decile
attribution was 32% vs 28% — no collapse — and the acoustic timeline reached
within 1.4 s of the end of audio, so the engine was not behind.

The earlier six-run correlation was a **confound**: drain time and meeting
identity were perfectly collinear across those runs. The tail collapse is
therefore meeting-specific after all, exactly as first recorded, and its cause is
**still unknown**. Hypotheses eliminated so far: post-audio silence, closing
backchannel shortening, embedder lag, and missing stop-time drain.

Three successive hypotheses in this area have now been wrong. The lesson is to
stop hypothesising from aggregate counts and get **per-speaker timing truth**
(AMI word-level annotations) so attribution can be measured directly instead of
inferred.

## MAJOR CORRECTION (2026-07-26) — the headline WER was inflated by unannotated speech

Per-speaker timing truth from the AMI manual annotations (now registered) shows
**ES2002a's annotated meeting ends at 1,109.5 s while its recording runs to
1,272.6 s** — 163 seconds of real post-meeting chatter ("Cool.", "How do you turn
this thing off?") that the annotators, correctly, did not annotate. ES2004a has
no such gap (speech to 1,048.7 s of 1,049.4 s).

Every ES2002a score reported before this note scored those 163 seconds as
**insertions against a reference that does not cover them**. Recomputed on the
annotated region only:

| Vendor | ES2002a as reported | **ES2002a corrected** | ES2004a |
| --- | ---: | ---: | ---: |
| Soniox | 0.3112 | **0.2079** | 0.2112 |
| Speechmatics | 0.2913 | **0.2103** | 0.1980 |
| ElevenLabs | 0.2482 | **0.1619** | 0.1606 |

Four earlier conclusions change:

1. **The natural-meeting headline is ≈0.16–0.21 WER, not ≈0.31.** Still roughly
   **8×** worse than the 0.025 on stitched read speech — a real and serious gap,
   but not the 12× previously claimed. Quote 0.16–0.21.
2. **Meeting-to-meeting variance is small, not large.** Each vendor now scores
   within 0.003–0.012 across the two meetings. The earlier "absolute difficulty
   varies by about a third between meetings" claim was the same artifact and is
   withdrawn.
3. **Speechmatics and Soniox are effectively tied** (0.210/0.208 and
   0.198/0.211), not Speechmatics clearly ahead. Only ElevenLabs separates.
4. **The Soniox "+11% word surplus" dissolves** — trimmed it is 2,475 words
   against a 2,458-word reference, +0.7%. There is no insertion problem.

What survives unchanged: ElevenLabs is the most accurate on both meetings; the
fragile-fact errors (`Craig`→`Greg`, currency, magnitudes) are real and
unaffected by any windowing; and the cost analysis stands, with the
accuracy-per-dollar trade now ElevenLabs 0.162 vs Soniox 0.208 for +225% cost.

**Method lesson:** always intersect the scoring window with the reference's own
annotated span. A recording is not a transcript's domain.

### RESOLVED (2026-07-26) — the tail collapse was an unannotated-region artifact

Cause found, using AMI per-speaker timing truth rather than another inference.
**ES2002a's annotated speech ends at 1,109.5 s but its recording runs to
1,272.6 s.** My decile analysis therefore placed 163 seconds of unannotated
post-meeting chatter into the final decile. The vendors transcribed it correctly
(it is real speech), and the acoustic engine largely declined to attribute it —
off-mic, overlapping, people packing up.

Recomputed over the **annotated** meeting only, the last decile of actual speech
is 35% / 12% / 5% unattributed for Soniox / Speechmatics / ElevenLabs — in line
with each run's mid-meeting rate. **There is no tail collapse and no defect
here.** ES2004a never showed one because its recording has no post-meeting tail
(0.7 s).

That closes a thread which produced four wrong explanations (post-audio silence,
closing-backchannel shortening, embedder lag, missing stop-time drain) and one
retracted P1 ticket (LUM-0139). All four were inferred from aggregate counts; the
answer came in one step from ground truth. The AMI annotations are now registered
and should be the first tool reached for in this area, not the last.

## First real speaker-attribution measurement (2026-07-26)

With AMI per-speaker timing truth registered, attribution can finally be measured
instead of inferred from cluster counts. Harness:
`attribution-score.mjs` in `/tmp/lumen-natural-meeting-evidence/`.

Share of scored speech time, restricted to each meeting's annotated span:

| Meeting / vendor | Correct | Confused | Unattributed | Clusters mapped to a real speaker | Unmapped clusters |
| --- | ---: | ---: | ---: | ---: | ---: |
| ES2002a / soniox | **82.4%** | 11.8% | 5.8% | 4 | 13 |
| ES2002a / speechmatics | 71.2% | 19.1% | 9.8% | 4 | 12 |
| ES2002a / elevenlabs | 69.1% | 23.8% | 7.1% | 4 | 15 |
| ES2004a / soniox | **84.9%** | 9.4% | 5.7% | 4 | 16 |
| ES2004a / speechmatics | 72.9% | 16.5% | 10.6% | 4 | 16 |
| ES2004a / elevenlabs | 75.0% | 18.5% | 6.5% | 4 | 15 |

Three results, in order of how much they change the picture:

1. **Roughly one line in five is attributed to the wrong person** (confused
   9.4–23.8%), with a further 5.7–10.6% unattributed. Correct attribution is
   **69–85%**. This is the first hard number for the speaker feature and it is
   well below what the clean read-speech fixtures implied.
2. **The engine does find the right four people.** In all six runs exactly four
   clusters map onto the four annotated speakers. Over-detection is real — 12–16
   further clusters exist — but the dominant clusters are correct, so the fix
   direction is absorbing fragments into the right owner, not finding speakers.
3. **Attribution accuracy inverts the transcription ranking.** Soniox is the
   *least* accurate transcriber (0.208/0.211 WER) but the *best* attributor
   (82.4%/84.9%); ElevenLabs is the best transcriber (0.162/0.161) and among the
   worst attributors (69.1%/75.0%). Identity is local-first and vendor-agnostic,
   so the vendor is influencing attribution only through how it segments rows —
   **the mechanism is not established and is deliberately not asserted here.**
   Row counts alone do not explain it: on ES2002a Soniox emitted 631 rows,
   Speechmatics 1,869 and ElevenLabs 261, which is not monotonic with accuracy.

**Method boundary.** This is not DER. AMI annotates overlapping speech; this
scores each transcript row once against the truth speaker holding the most time
in its span, which is what a user sees but penalises a system that correctly
picks the quieter of two simultaneous talkers. Rows outside the annotated span
are excluded, since there is no truth there.

**Consequence for routing.** The vendor trade is now two-dimensional: ElevenLabs
buys ~22% relative transcription accuracy for +225% cost but appears to *lose*
10–15 points of attribution accuracy against the cheapest option. Any routing
decision should weigh both, and the mechanism behind the inversion should be
understood first.

### How much is a fragment-absorption fix actually worth?

The measurement above says the engine finds the right four speakers and the
excess clusters are fragments, so the obvious fix is absorbing fragments into
their true owner. Before building that, an oracle bound: let **every** cluster
join whichever truth speaker it shares most time with — something no runtime
system can do, since it peeks at the answer. That is the ceiling.

| Meeting / vendor | Measured | Oracle ceiling | Headroom | Residual confusion | Unattributed floor |
| --- | ---: | ---: | ---: | ---: | ---: |
| ES2002a / soniox | 82.4% | 87.6% | 5.2 pt | 6.6% | 5.8% |
| ES2002a / speechmatics | 71.2% | 77.6% | 6.4 pt | 12.6% | 9.8% |
| ES2002a / elevenlabs | 69.1% | 82.6% | **13.5 pt** | 10.3% | 7.1% |
| ES2004a / soniox | 84.9% | 87.5% | 2.6 pt | 6.8% | 5.7% |
| ES2004a / speechmatics | 72.9% | 79.8% | 6.9 pt | 9.6% | 10.6% |
| ES2004a / elevenlabs | 75.0% | 82.7% | 7.7 pt | 10.8% | 6.5% |

Three conclusions, all decision-relevant:

1. **Fragment absorption is worth 2.6–13.5 points, averaging about 7.** Real, but
   not transformative. A perfect implementation moves attribution from 69–85% to
   78–88%.
2. **The ceiling is ~88% and remarkably flat across vendors and meetings.** Even
   with a perfect merge, 6.6–12.6% stays confused and 5.7–10.6% stays
   unattributed. **About one line in eight would still be wrong.** Anyone
   planning this work should not expect it to make speaker attribution feel
   solved; that needs a change to segmentation or embedding, not merging.
3. **ElevenLabs has by far the most to gain** (13.5 pt and 7.7 pt versus 2.6–6.9
   elsewhere). Its weak attribution is disproportionately fragmentation rather
   than genuine confusion — which is a concrete, testable lead on the still-open
   question of why the transcription and attribution rankings invert.

Harness: `oracle-merge.mjs` in `/tmp/lumen-natural-meeting-evidence/`. The oracle
is deliberately unachievable; treat it strictly as an upper bound, not a target.

### Mechanism found — row granularity caps attainable attribution

The open question was why transcription and attribution rankings invert. Answer:
a transcript row receives exactly one speaker, so any row spanning a real speaker
change is **structurally unattributable**, and vendors differ enormously in how
often that happens.

| Meeting / vendor | Avg row | Rows spanning 2+ real speakers | Speech time in those rows | Attribution |
| --- | ---: | ---: | ---: | ---: |
| ES2002a / soniox | 1.09 s | 20% | 50% | 82.4% |
| ES2002a / speechmatics | 0.55 s | 17% | 19% | 71.2% |
| ES2002a / elevenlabs | 3.48 s | **52%** | **73%** | 69.1% |
| ES2004a / soniox | 0.84 s | 19% | 51% | 84.9% |
| ES2004a / speechmatics | 0.54 s | 22% | 25% | 72.9% |
| ES2004a / elevenlabs | 2.87 s | **48%** | **64%** | 75.0% |

**More than half of every ElevenLabs row contains two or more people**, covering
64–73% of its speech time. That is not a clustering failure and no amount of
better embedding or fragment merging can repair it: the row is the wrong unit.

This reframes three tickets at once:

- **LUM-0133** (turn-boundary word leakage) is not an occasional boundary slip.
  On ElevenLabs it affects roughly half of all rows. The earlier attempt to fix it
  by sub-splitting Speechmatics finals was aimed at the smaller instance of the
  problem, and its regression is less surprising in this light.
- **LUM-0103** cannot reach good attribution on ElevenLabs-class segmentation by
  improving clustering, which is what the ~88% oracle ceiling was already hinting
  at. Row-level attribution has a hard limit set by the vendor's segmentation.
- **LUM-0130's schema-v3 lexical evidence is the enabler for the real fix.** Every
  final now persists bounded per-word timings, so attribution can be resolved
  **below** the row — assigning each word to the acoustic owner at its own
  timestamp and splitting the row where ownership changes. That capability was
  built for reliability calibration; it turns out to also be the prerequisite for
  fixing attribution properly.

Caveat: Soniox spends ~50% of its speech time in multi-speaker rows yet still
attributes best, so row-spanning is clearly not the only factor — it bounds
accuracy without fully determining it. Do not treat this as a complete model.

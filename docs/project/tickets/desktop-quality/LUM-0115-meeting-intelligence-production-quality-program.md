# LUM-0115 — Meeting-intelligence production quality program

**Status:** In Progress
**Track:** desktop-quality
**Priority:** P1
**Owner:** Product & Data
**Created:** 2026-07-19
**Updated:** 2026-07-26
**Issue:** #162
**Related:** LUM-0114; `briefs/0026-meeting-intelligence-workspace.md`;
`docs/project/audits/summary-template-assistant-evaluation-2026-07-19.md`;
`docs/project/research/core-feature-labelled-evaluation-corpus-and-scorecard-2026-07-26.md`

## Problem

LUM-0114 establishes a severity-weighted, labelled, reproducible quality gate and
passes its owner-machine release bar, but a small synthetic corpus cannot support a
public universal-accuracy claim or a contractual SLO. Natural meeting noise,
language mix, context length, provider changes, latency, and inference cost require
continuous measurement with licensed data and independent reviewers.

## Goals

- Measure recap and Assistant quality on a larger licensed natural-meeting corpus.
- Add blinded independent annotation, disagreement tracking, and inter-annotator agreement.
- Track latency, token use, cost, and quality by language, code-switch pattern, duration, and meeting job.
- Make prompt/model/template changes fail closed when critical quality slices regress.

## Non-goals

- Replacing the deterministic 16-fixture CI suite delivered by LUM-0114.
- Publishing a benchmark or accuracy claim before sample, licence, and reviewer requirements are met.
- Training a new foundation or transcription model.

## User stories

- As a user, I want meeting intelligence to remain trustworthy after model or prompt changes.
- As a product owner, I want quality, latency, and cost evidence before changing providers or making accuracy claims.

## Scope

### In scope

- Licensed, privacy-reviewed natural meeting samples across noisy, long, multilingual, and multi-speaker conditions.
- Two or more blinded reviewers per release slice, adjudication, and inter-annotator agreement.
- Versioned provider/prompt/template reports with segmented quality, latency, token, and cost distributions.
- A credentialed pre-release job using the LUM-0114 provider harness and critical release gates.

### Out of scope

- Cross-meeting retrieval or autonomous external actions.
- Collecting customer meetings without explicit consent and retention controls.

## Implementation plan

- `apps/desktop/src/lib/meetingIntelligenceProviderEval.test.ts` — add persisted run metadata and natural-corpus adapters without exposing credentials.
- `apps/desktop/src/lib/meetingIntelligence{Eval,Fixtures}.ts` — encode
  severity gates, semantic variants, and bounded timestamp validity.
- `apps/desktop/src-tauri/prompts/summarize/*.md` — keep recap action,
  citation, ownership, and timestamp instructions fail-closed.
- `apps/desktop/src-tauri/src/assemblyai_gateway_recap.rs` — validate recap
  structure/evidence and perform at most one security-safe repair attempt.
- `apps/desktop/meeting-intelligence/` — add versioned corpus manifests, licence/provenance metadata, and scorer configuration.
- `docs/project/audits/` — publish per-candidate quality, latency, cost, reviewer agreement, and limitations.
- CI/release workflow — run deterministic gates on every change and credentialed provider gates before a model or prompt rollout.

## Data model / migrations

No product database migration is planned. Evaluation artifacts must contain no raw
customer transcript unless the dataset licence and privacy review explicitly allow it.

## Rollout / migration

- No model or routing default changes in this slice.
- The repair request runs only after the existing built-in recap validator
  rejects the first response and is capped at one extra metered request.
- Before release, measure first-pass validity, repair success, added latency,
  tokens, and cost on the credentialed suite. If the bounded retry is not a net
  reliability gain, remove the retry while retaining the fail-closed validator.

## Acceptance criteria

- [ ] A licensed natural-meeting sample covers short/long, noisy/clean, multi-speaker, Bengali, English, and code-switched meetings.
- [ ] At least two blinded reviewers label every critical release slice; disagreement and inter-annotator agreement are recorded.
- [ ] Reports segment correctness, usefulness, evidence quality, latency, tokens, and cost by relevant cohort.
- [ ] Model, prompt, retrieval, and template changes run the severity-weighted critical gate before release.
- [ ] No external accuracy/SLO claim exceeds the evidence and confidence interval in the published report.

## Verification

- [ ] Deterministic LUM-0114 suite remains green.
- [ ] Credentialed provider run persists model/settings and per-fixture scores without secrets.
- [ ] Independent annotation export and agreement calculation are reproducible.
- [ ] Privacy/licence review is linked for every natural dataset.

## Risks / edge cases

- Dataset leakage can inflate results; hold out a release set and version every scorer.
- Reviewer expectations can drift; use written rubrics, blinded ordering, and adjudication.
- Aggregate scores can hide language regressions; keep severity gates and segmented reporting.
- Natural transcripts may contain personal data; minimise, consent, redact, encrypt, and retain only as approved.
- The deterministic scorer still represents semantic equivalence with curated
  phrases; provider paraphrases can cause false positives/negatives. Treat it as
  a critical regression tripwire, not a substitute for blinded human review.
- Repair guidance currently classifies the validator's internal string errors.
  Unknown wording safely falls back to generic guidance and still revalidates,
  but a typed validation-error enum is preferable before adding more repair
  classes.

## Notes / updates

- 2026-07-26 — Identical clean three-reader native replays exposed generation
  variance that the structural validator safely contains but the product
  program still needs to measure. The first ElevenLabs-backed session received
  a fast structurally valid recap with empty evidence sections; the fresh
  post-speaker-fix session received a populated, timestamp-grounded recap in
  41.495 s. Speechmatics and ElevenLabs also over-framed stitched public-domain
  readings as a collaborative brainstorm, while Soniox's recap was more
  conservative. Because the audio is a constructed ASR/diarization fixture,
  these observations are regression evidence, not a natural-meeting quality
  verdict. Add repeated generation and blinded natural-meeting review rather
  than tuning to this synthetic narrative.
- 2026-07-26 — Natural 270.24-second recap comparison showed prompt-only
  hardening is insufficient. A tightened `gpt-5-nano` run took 80.726 s
  (5,332 input / 14,988 output-or-reasoning tokens, `$0.006262`) and recovered
  the late product-announcements topic, but still misclassified the pre-existing
  GitOps cancellation and invented canceled syncs. GPT-4.1 produced a much
  stronger, concise recap in 9.499 s (5,333 / 1,099 tokens), but still
  overgeneralized some meeting agreement. One credentialed critical run scored
  recap 3/4 and Assistant 3/4 after genuine scorer/prompt corrections; variance
  and blinded review remain mandatory. No default was changed.
- 2026-07-26 — The Assistant natural-meeting path passed late-topic retrieval,
  contradiction handling, canonical one-call abstention, and timestamp evidence.
  It also exposed and then fixed an ended-session leak of provisional speaker
  label `A6`; see LUM-0126 and LUM-0128.
- 2026-07-26 — Recap validation failures now map to typed, content-free internal
  classes (action evidence, section evidence, timestamp, template shape,
  template content, schema). Logs and repair guidance use only those fixed
  labels. The successful natural reruns did not exercise repair, so repair-rate
  evidence remains open.
- 2026-07-26 — One clean post-fix `gpt-5-nano` invocation passed recap and
  Assistant release gates on all four critical fixtures (189.2 s wall time).
  This replaces the earlier combined affected/unaffected inference, but remains
  one generation per fixture; the three-generation variance gate and persisted
  latency/token/cost metadata are still open.
- 2026-07-26 — The bounded repair was exercised through the real desktop
  product path on a 270.24-second natural meeting and **failed closed**. The
  first `gpt-5-nano` gateway response remained invalid after 43.919 s; the one
  permitted repair also remained invalid after 45.634 s. The two calls used
  9,920 input and 21,639 output/reasoning tokens in total, with estimated cost
  `$0.009152`, and the UI returned no recap after about 89.6 s. This is useful
  safety behavior but poor availability and cost effectiveness. One failure is
  not a repair-rate estimate: persist safe validation-error classes and run the
  frozen natural suite before retaining this retry policy.
- 2026-07-26 — Structurally invalid recap output now gets one bounded repair
  attempt before the app returns an error. The repaired response passes through
  the unchanged template/evidence/action/timestamp validator; a second invalid
  response stays rejected. Repair guidance is fixed internal text selected by
  error class, so model or transcript content is not elevated into the system
  message. Seven focused Rust recap tests pass. Credentialed product-path repair
  rate, latency, and added cost remain to be measured.
- 2026-07-26 — Credentialed critical-slice evaluation now covers both configured
  AssemblyAI Gateway model routes. `gpt-5-nano` passed recap and Assistant
  across the four fixtures after scorer/prompt corrections. The post-fix
  `gemini-2.5-flash-lite` Assistant passed 4/4, but recap passed only 1/4:
  remaining failures were uncited factual prose and an invented legal-review
  task. The Gemini recap route is therefore below the release bar. Evidence and
  exact boundaries are recorded in
  `docs/project/audits/core-feature-all-vendor-hardening-run-2026-07-26.md`.
- 2026-07-26 — Program started with a primary-source corpus, licence, slice,
  mutation, metric, and release-gate decision record spanning transcription,
  diarization/identity/correction-learning, recap/templates, and Assistant.
  The minimum high-value portfolio is NOTSOFAR-1 + AMI + QMSum plus clean
  English/Bengali controls. Public data cannot validate Lumen's consented
  correction-and-learn lifecycle, so that lane requires a deterministic,
  consented internal event-log fixture. Corpus inclusion remains a candidate
  until the exact artifact is registered and run.
- 2026-07-19 — Follow-up created from LUM-0114's explicitly bounded owner-machine quality audit. This ticket owns ongoing evidence needed for public claims; it does not reopen LUM-0114's completed product redesign.

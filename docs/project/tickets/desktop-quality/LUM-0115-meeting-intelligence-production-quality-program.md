# LUM-0115 — Meeting-intelligence production quality program

**Status:** Todo
**Track:** desktop-quality
**Priority:** P1
**Owner:** Product & Data
**Created:** 2026-07-19
**Updated:** 2026-07-19
**Related:** LUM-0114; `briefs/0026-meeting-intelligence-workspace.md`;
`docs/project/audits/summary-template-assistant-evaluation-2026-07-19.md`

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
- `apps/desktop/meeting-intelligence/` — add versioned corpus manifests, licence/provenance metadata, and scorer configuration.
- `docs/project/audits/` — publish per-candidate quality, latency, cost, reviewer agreement, and limitations.
- CI/release workflow — run deterministic gates on every change and credentialed provider gates before a model or prompt rollout.

## Data model / migrations

No product database migration is planned. Evaluation artifacts must contain no raw
customer transcript unless the dataset licence and privacy review explicitly allow it.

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

## Notes / updates

- 2026-07-19 — Follow-up created from LUM-0114's explicitly bounded owner-machine quality audit. This ticket owns ongoing evidence needed for public claims; it does not reopen LUM-0114's completed product redesign.

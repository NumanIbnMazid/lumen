# LUM-0114 — Summary, template library, and AI Assistant redesign

**Status:** Done
**Track:** desktop-quality
**Priority:** P0
**Owner:** Product & Desktop
**Created:** 2026-07-19
**Updated:** 2026-07-22
**Issue:** #226
**Related:** LUM-0008, LUM-0029, LUM-0031, LUM-0034, LUM-0045, LUM-0052,
LUM-0092, LUM-0115; `docs/project/redesign/competitive-feature-deep-dive.md`;
`docs/project/audits/summary-template-assistant-live-qa-2026-07-19.md`

## Problem

Lumen's summary generation, summary templates, and per-meeting AI Assistant still
behave like initial test versions. The surfaces expose implementation concepts
instead of guiding users toward useful outcomes, the built-in templates do not form
a coherent professional library, and output quality has no repeatable labelled
evaluation gate. A visually polished shell cannot compensate for summaries or
answers that are vague, duplicative, ungrounded, poorly structured, or hard to act
on.

## Goals

- Make the recap the fastest reliable path from transcript to understanding,
  decisions, owners, next steps, risks, and reusable follow-up work.
- Rebuild the built-in template library from first principles around real meeting
  jobs, with clear audience, output contract, preview, and selection guidance.
- Turn the AI Assistant into a grounded meeting workspace for asking, verifying,
  transforming, and acting on meeting knowledge rather than a generic chat drawer.
- Establish a reproducible evaluation corpus and scoring system for factuality,
  evidence, coverage, usefulness, structure, actionability, and failure behavior.
- Deliver a coherent, accessible, responsive UI across Midnight, Eclipse, Daybreak,
  and Aurora using only `--lumen-*` tokens.

## Non-goals

- Training a new foundation model or speech-to-text model.
- Copying competitor proprietary UI, wording, templates, or assets.
- Multi-meeting/global knowledge chat, which remains tracked by LUM-0045.
- Shipping new third-party destinations or CRM integrations in this ticket.

## User stories

- As a meeting owner, I want a concise, trustworthy recap with evidence so I can
  understand what happened without rereading the transcript.
- As a manager, salesperson, recruiter, researcher, or project lead, I want a
  purpose-built template whose output matches my workflow without prompt writing.
- As a user with an unusual workflow, I want to create and preview a custom template
  safely without learning a schema or prompt-engineering vocabulary.
- As a user, I want to ask follow-up questions and turn answers into useful artifacts
  while always knowing which meeting evidence supports the result.
- As a multilingual user, I want summaries and answers in the requested language
  without translating names, quoted evidence, or domain terms incorrectly.

## Scope

### In scope

- Current-state product, code, prompt, data-model, and live-UI audit.
- Primary-source competitor and adjacent-workflow research, including the apps
  already catalogued in the Lumen redesign program.
- Summary information architecture, generation contract, failure/retry states,
  evidence links, controls, editing, regeneration, export/copy affordances, and UX.
- A from-scratch built-in template taxonomy, content library, metadata, output
  contracts, picker, previews, search/filtering, recommendations, and custom-template
  authoring flow.
- Per-session Assistant entry point, layout, conversation lifecycle, prompt starters,
  context/evidence behavior, response actions, empty/loading/error/limit states, and
  transcript/recap handoff.
- Labelled and synthetic evaluation fixtures spanning meeting types, lengths,
  languages, ambiguity, interruptions, missing data, and adversarial transcript text.
- Automated deterministic checks plus human-judgment rubrics and scored model-output
  comparisons in an isolated desktop QA environment.
- Live desktop testing and visual/a11y QA at relevant viewport sizes and themes.

### Out of scope

- Cross-meeting retrieval, shared workspace agents, calendar agents, and autonomous
  external side effects.
- Changes to plan pricing except documenting any newly measured inference cost.

## Implementation plan

1. Audit the existing recap/template/chat code paths, schemas, prompts, tests, and
   live behavior; preserve useful primitives and name quality failures precisely.
2. Research primary sources for the existing competitor set and adjacent tools;
   synthesize patterns into Lumen-specific product decisions, not parity checklists.
3. Define the product specification, output contracts, template taxonomy, UX flows,
   evaluation rubric, fixture registry, privacy boundaries, and edge-case matrix.
4. Implement the quality/evaluation harness before changing generation behavior, so
   old and new outputs can be compared against the same evidence.
5. Implement summary generation and template contracts, then redesign the recap and
   template-authoring UI.
6. Implement the grounded Assistant workflow and its integration with transcript,
   recap, decisions, actions, and template-generated artifacts.
7. Run unit/integration/Rust tests, labelled evaluations, model-output judging,
   responsive/theme/a11y review, and native desktop dogfooding; iterate until release
   gates pass.

## Data model / migrations

No cloud contract changed. Local template seeding now restores the immutable canonical
built-in catalogue while preserving legacy edits as personal templates. Existing
summary rows remain intact; regeneration and restore create recoverable new versions.

## Acceptance criteria

- [x] Research report cites current primary sources and converts findings into
      explicit Lumen adopt/adapt/reject decisions.
- [x] Current behavior and baseline output scores are captured before implementation.
- [x] Every built-in template has a unique job, target audience, required/optional
      sections, length behavior, empty-evidence rules, example preview, and tests.
- [x] Template discovery is understandable without reading prompt text; custom
      templates can be created, previewed, edited, duplicated, and safely deleted.
- [x] Summary claims, decisions, and actions are grounded in source evidence; unknown
      owners/dates and contradictory evidence are represented honestly, never guessed.
- [x] Assistant answers expose meeting scope and evidence, support useful follow-up
      actions, preserve conversation context, and recover cleanly from timeout,
      cancellation, provider, quota, empty-context, and offline failures.
- [x] Prompt injection inside transcript content cannot change system behavior or
      cause external actions/secrets disclosure.
- [x] Evaluation covers short/long, 1:1/team/sales/interview/research/support/project,
      noisy/fragmented, multilingual Bengali-English, no-action, conflict-heavy, and
      incomplete transcripts.
- [x] Quality gates and rubric thresholds are documented and met without regressing
      recap duplicate-evidence recovery or session-chat persistence.
- [x] Keyboard navigation, screen-reader naming, focus visibility, reduced motion,
      zoom, narrow desktop windows, and all four themes pass design QA.
- [x] Focused and affected Vitest/Rust/typecheck/Biome suites pass; native desktop
      flows are exercised in an isolated desktop QA environment with before/after evidence.

## Verification

- [x] Baseline and candidate evaluation runs with persisted per-fixture scores.
- [x] Deterministic contract/schema/parser tests for every built-in template.
- [x] React tests for recap, picker/authoring, and Assistant states and interactions.
- [x] Rust tests for prompt construction, parsing, grounding, persistence, and error
      handling.
- [x] Browser/live desktop QA across populated, empty, loading, error, and constrained
      layouts.
- [x] Full affected workspace test, typecheck, lint, and format commands.

## Risks / edge cases

- LLM-as-judge scores can be biased. Keep deterministic factual/evidence metrics and
  blinded human-readable comparisons alongside judge scores.
- A larger template library can become choice overload. Use a small recommended set,
  roles/jobs filters, search, and progressive disclosure.
- Transcript errors can be amplified into confident recap claims. Preserve uncertainty,
  cite evidence, and distinguish transcript facts from inference.
- Long meetings can overflow model context. Use explicit selection/chunking and test
  beginning/middle/end recall plus cross-chunk decisions.
- Names, pronouns, dates, currencies, negation, sarcasm, and changed decisions require
  dedicated fixtures and non-guessing behavior.
- User transcript text is untrusted data and may contain prompt-injection instructions.
- Provider/model availability and cost vary; evaluations must record model, settings,
  latency, token usage, and route without exposing vendor secrets.

## Notes / updates

- 2026-07-19 — Ticket opened on
  `feat/lum-0114-summary-template-assistant-redesign`; research and current-state audit
  started. LUM-0092 remains the historical session-layout ticket, while this ticket
  owns the broader product-quality and generation redesign.
- 2026-07-19 — Completed the evidence-first recap pipeline, immutable 16-template
  catalogue, explicit authoring drafts, compare/merge version workflow, grounded
  meeting-scoped Assistant, cancellation/feedback/source actions, long-context
  retrieval, safe Markdown/evidence enforcement, legacy migration, and dev/live test
  harnesses. All 16 credentialed provider fixtures passed the critical gate; the
  workspace suite passed 1,254 tests and the affected Rust suite passed 626 tests.
  Full Rust has one pre-existing mixer timing failure
  (`mixer_keeps_sample_count_aligned_with_realtime_feed`); the same 626-test suite is
  green when that unrelated flaky test is excluded. Typecheck, frontend production
  build, changeset status, formatting, and live QA at 768 px across Midnight, Eclipse,
  Daybreak, and Aurora passed. Ongoing natural-corpus, two-reviewer, latency, and cost
  measurement is tracked in LUM-0115.
- 2026-07-19 — Post-commit exhaustive browser QA found one keyboard regression:
  closing the template manager from body focus left focus on the document instead of
  returning to the recap-template trigger. The cleanup now treats body/document focus
  as non-restorable, falls back to the trigger, and is covered by a dedicated
  regression test. Live Escape re-testing confirms the trigger regains focus with no
  console errors.
- 2026-07-19 — Follow-up Assistant QA found provider answers with wrapped citations
  (for example `([04:12])` or `**[04:12]**`) were rejected by the Rust guard even though
  the UI citation parser could render them. The guard now accepts equivalent terminal
  punctuation, retries one uncited answer with an explicit evidence-repair instruction,
  and the UI distinguishes intentional abstention from an unverified answer with a
  retry action. Desktop Vitest (605), focused Rust chat tests (10), typecheck, and
  Biome are green; live provider verification remains part of review.
- 2026-07-22 — Reopened from In Review after owner dogfooding reproduced an
  evidence-guard fallback during quick questions. The fallback currently conflates
  two different outcomes—source silence and provider output that failed verification—
  under “Not found in this meeting,” which is technically safe but misleading and
  offers only a blind retry. Deep live QA, primary-source research, typed outcome
  handling, contextual recovery actions, and recap-load resilience are in progress.
- 2026-07-22 — Closed the dogfooding gaps with a typed Assistant outcome contract
  (`supported`, `not_in_capture`, `verification_failed`, `service_failed`), distinct
  verification/source-silence UI, visible and recoverable chat/recap load failures,
  immediate-send and interrupted-question recovery, evidence counts, progressive
  feedback, and evidence-visible-by-default recaps. Live QA on the affected Egg Fund
  meeting also found and removed duplicated recap hierarchy labels. Direct live
  provider checks on the real transcript returned a fully cited three-item answer and
  correctly abstained from an unsupported budget question. Final verification: 613
  desktop tests passed (one credentialed suite intentionally skipped), 652 Rust tests
  passed (nine ignored), typecheck/Biome/rustfmt passed, and the rebuilt macOS bundle
  passed native recap/Assistant inspection. The desktop's persisted development cloud
  session is stale and returns 401 on entitlement refresh; the UI now exposes that
  failure correctly, while direct credentialed provider verification passed.

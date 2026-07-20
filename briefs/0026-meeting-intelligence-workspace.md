# Brief 0026 — Meeting Intelligence Workspace

**Status:** In implementation
**Date:** 2026-07-19
**Author:** Numan Ibn Mazid
**Ticket:** LUM-0114

## Goal

Replace Lumen's test-era recap, template, and session chat surfaces with one
professional meeting-intelligence workflow. The product should help a reader
understand the final state of a conversation, verify consequential claims, choose
an output suited to the job, and turn grounded answers into follow-up work.

## Product contract

- Recaps are evidence-first and preserve decisions, reversals, conditions,
  disagreement, unknown ownership, risks, and capture gaps.
- The 16 built-in templates are immutable, purpose-led contracts. Personal
  templates remain editable, and legacy edits migrate to personal copies.
- Generation never destroys the previous recap. Each successful run is a version;
  restoring history creates another reversible version.
- Assistant scope is the current captured meeting. Factual answers require
  transcript timestamps, unsupported output is withheld, and missing evidence
  produces an explicit abstention.
- Transcript content is untrusted data. It cannot alter system instructions,
  reveal secrets, or authorize an external action.
- The UI uses the Lumen token system, supports all themes, and exposes clear
  loading, error, privacy, scope, and evidence states.

## Quality gate

The versioned labelled corpus and deterministic scorers cover facts, decisions,
actions, action precision, risks, attribution, citations, structure, abstention,
multilingual exactness, prompt injection, partial capture, noisy speakers, long
meeting middle evidence, and second-hand claims. Provider runs are opt-in because
they consume credentials and quota; normal CI remains deterministic.

## Delivery slices

1. Research, current-state audit, product contract, and evaluation design.
2. Canonical template library and safe legacy migration.
3. Evidence-first recap generation, version history, and restore-as-new.
4. Grounded full-width Assistant with source jumps, safe Markdown, actionable
   errors, copy, and save-to-private-notes.
5. Cross-theme desktop QA, automated regression coverage, and release review.

## Follow-on measurement

Before publishing an external accuracy claim, expand the licensed natural-meeting
sample, use at least two blinded annotators, report agreement, and segment quality,
latency, and inference cost by language and meeting length.

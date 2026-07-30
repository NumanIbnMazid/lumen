# LUM-0029 — Recap JSON duplicate evidence recovery

**Status:** Done  
**Track:** desktop-quality  
**Priority:** P0  
**Owner:** Unassigned  
**Created:** 2026-07-04  
**Updated:** 2026-07-04  
**Issue:** #69
**Related:** [LUM-0018](./LUM-0018-transcription-quality-and-latency.md), [summary template audit](../../../audits/summary-template-feature-audit-2026-05-17.md)

## Problem

Recap generation can fail after a valid LLM response when the JSON object contains a repeated `transcript_evidence` key inside a section. The typed Rust deserializer rejects duplicate struct fields with `duplicate field transcript_evidence`, even though the recap can be recovered by using the last emitted value.

## Goals

- Recover recap generation when LLM JSON contains duplicate object keys such as repeated `transcript_evidence`.
- Preserve existing handling for fenced JSON and raw control characters inside JSON string values.
- Add regression coverage for duplicate evidence fields.

## Non-goals

- Changing the recap prompt contract or LLM provider.
- Redesigning recap section persistence or transcript evidence UI.

## User stories

- As a desktop user, I want recap generation to succeed when the model emits harmless duplicate JSON keys, so that a meeting recap is not lost due to recoverable formatting noise.

## Scope

### In scope

- Make the AssemblyAI gateway recap parser tolerant of duplicate object keys by parsing through `serde_json::Value` before typed conversion.
- Add focused Rust unit tests for duplicate `transcript_evidence` and existing raw-newline recovery.

### Out of scope

- Network/provider retry behavior.
- Changes to summary templates or dashboard/admin configuration.

## Implementation plan

- `apps/desktop/src-tauri/src/assemblyai_gateway_recap.rs` — split JSON value parsing from typed shape conversion and allow duplicate keys to collapse via `serde_json::Value`.

## Data model / migrations

None.

## Acceptance criteria

- [x] Duplicate `transcript_evidence` fields no longer fail recap parsing.
- [x] The recovered transcript context is populated from the parsed evidence value.
- [x] Existing control-character recovery still works.

## Verification

- [x] `cargo test --manifest-path apps/desktop/src-tauri/Cargo.toml --bin lumen assemblyai_gateway_recap` — 4 passed.

## Risks / edge cases

- Duplicate keys are technically invalid for some strict consumers; collapsing to the last value matches `serde_json::Value` behavior and keeps recap generation resilient.

## Notes / updates

- 2026-07-04 — Ticket opened for user-reported recap JSON parse failure.
- 2026-07-04 — Parser now decodes JSON through `serde_json::Value` before typed conversion, collapsing duplicate keys to the last value. Added two regression tests (duplicate evidence + raw newline recovery). All recap parser tests green.

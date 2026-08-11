# LUM-0217 — Keep corrected transcript truth consistent in search, export, and recap

**Status:** Ready
**Issue:** #279
**Track:** desktop-quality
**Priority:** P1
**Type:** bug
**Owner:** Unassigned
**Created:** 2026-08-11
**Updated:** 2026-08-11
**Related:** LUM-0208 (speaker correction), LUM-0213 (text editing), LUM-0130
(reliability-aware meeting intelligence)

## Problem

The visible transcript can show corrected speaker ownership or edited text while search, exports, or
recap still read an older segment projection. A correction is trustworthy only when every
downstream reader uses the same durable truth.

## Goals

- Define one downstream projection keyed by immutable turn and canonical owner.
- Carry speaker corrections/user edits through persistence, search, exports, citations, and recaps.
- Keep raw provider controls and internal speaker identifiers out of public output.

## Non-goals

- Rewriting/deleting raw provider evidence.
- Changing recap style, templates, or model routing.
- Collaborative edit conflict resolution.

## Scope

### In scope

- Effective transcript projection after text/speaker corrections.
- Database/reload, search, every export, recap/Assistant evidence, and citations.
- Reconnect/epoch isolation and stable line/turn keys across vendors.
- Privacy and immutability regression fixtures.

### Out of scope

- Inline editor UI (LUM-0213) and correction range mechanics (LUM-0208).

## Implementation plan

1. Specify the canonical record: key/timing, canonical owner, effective text, raw-evidence reference,
   and revision.
2. Route downstream readers through it rather than provider rows.
3. Make indexing/cache invalidation revision-aware and meeting-scoped.
4. Add cross-reader parity and hostile privacy fixtures.

## Acceptance criteria

- [ ] Saved view, reload, search, every export, recap evidence, and Assistant citation agree on
  effective text, order, key, and canonical speaker.
- [ ] A provider snapshot/reconnect cannot resurrect superseded text or ownership.
- [ ] Search/index caches update once per revision and never mix meetings/epochs.
- [ ] Outputs contain no raw control, provider error, cluster id, embedding, credential, or private
  diagnostic field.
- [ ] Unknown ownership remains uncertain instead of becoming a false name.
- [ ] Speechmatics, Soniox, and ElevenLabs correction/edit/reconnect schedules pass one matrix.

## Verification

- [ ] Cross-reader contract tests over synthetic transcript documents.
- [ ] Rust database/export and TypeScript search/recap/citation tests.
- [ ] Privacy mutations for raw controls, internal ids, and reason channels.
- [ ] Typecheck, Cargo check/Clippy, Biome/rustfmt, privacy, and fixture gates.

## Risks / edge cases

- Re-indexing can race reload; revision checks must make stale work inert.
- Export formats differ; parity means equivalent truth, not identical presentation.

## Owner review / decision

None needed. Raw evidence remains local under the existing privacy model; public readers use the
canonical effective projection.

## Notes / updates

- 2026-08-11 — Skill selected: `ai-regression-testing` for equivalent-reader and ordering/conflict
  mutations.
- 2026-08-11 — This is the downstream dependency for LUM-0213; visible-only editing is incomplete.

# LUM-0172 — Recap content gate needs an evidence predicate

**Status:** In Progress
**Track:** desktop-quality
**Priority:** P2
**Owner:** Unassigned
**Created:** 2026-07-29
**Updated:** 2026-07-30
**Issue:** #229
**Landed:**
**Related:** LUM-0129, LUM-0167

## Problem

The recap gate accepted readable prose without requiring a section anchor,
transcript context, inline timestamp, or key timestamp. Unsupported prose could
therefore persist as an ordinary recap.

## Decision

Require at least one evidence anchor across a substantive recap while preserving
the honest thin-source abstention path. The predicate is intentionally
whole-recap rather than per-bullet because the output contract allows an
uncited bullet.

## Acceptance criteria

- [ ] Substantive prose with no evidence anchor is rejected.
- [ ] Thin-source abstention remains valid.
- [ ] Inline citations, key timestamps, section anchors, and transcript context
      each satisfy the predicate.
- [ ] Public-labelled and synthetic adversarial recaps show no supported-output
      regression.
- [ ] Structural evidence loss emits a diagnostic warning.

## Verification

Run focused parser tests and a registered AMI/QMSum-derived recap corpus whose
license and checksum appear in the fixture registry. Private recap exports are
prohibited.

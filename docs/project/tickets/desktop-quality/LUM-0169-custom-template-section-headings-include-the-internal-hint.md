# LUM-0169 — Custom-template section headings include the internal hint

**Status:** In Progress
**Track:** desktop-quality
**Priority:** P2
**Owner:** Unassigned
**Created:** 2026-07-29
**Updated:** 2026-07-30
**Issue:** #210
**Landed:**
**Related:** LUM-0167

## Problem

Custom recap templates store a short title and a separate details hint. The
prompt previously concatenated them, and returned section titles were persisted
without reconciliation. A model could therefore expose the authoring hint as
part of the user-visible heading.

## Plan

- Emit the quoted title and labelled hint on separate prompt lines.
- Reconcile returned headings positionally against stored titles.
- Preserve duplicate titles and section ordering.

## Acceptance criteria

- [ ] Every persisted custom section title equals the stored title byte-for-byte.
- [ ] Details remain prompt guidance and never render as headings.
- [ ] Duplicate titles and non-English recap output preserve the stored title.

## Verification

Use a fully synthetic custom template with canary titles and deliberately long
hints. Unit-test prompt construction and persistence, then run an isolated
provider test with only synthetic transcript content.

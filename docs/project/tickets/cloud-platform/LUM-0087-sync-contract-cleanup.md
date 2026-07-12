# LUM-0087 — Cloud sync: contract phase — remove dormant pre-redesign cursor/upsert code

**Status:** Todo
**Track:** cloud-platform
**Priority:** P2
**Owner:** Unassigned
**Created:** 2026-07-12
**Related:** LUM-0058 (parent design), `docs/project/redesign/cloud-sync-redesign-2026-07-12.md`
(phase 8), depends on LUM-0082 + LUM-0083 (all 12 tables cut over and soaked ≥30 days)

## Problem

Phases 2-3 (LUM-0082, LUM-0083) keep the old `_since_last_id`-ignoring cursor code and unconditional-
upsert fallback paths in place, dormant, so every flag flip is a pure rollback. Once all 12 tables are
cut over and stable, that dead code should be removed — the only phase in this design explicitly
marked as needing a deliberate go/no-go rather than a silent auto-cutover.

## Scope

### In scope
- Remove the pre-redesign cursor code paths and unconditional-upsert fallbacks once every table's flag
  has been on and stable for ≥30 days.
- Remove the per-table flags themselves once cleanup is confirmed safe.

### Out of scope
- Any behavior change — this is pure dead-code removal after the soak period.

## Acceptance criteria
- [ ] All 12 content tables confirmed on composite-cursor + OCC-guard for ≥30 days with no rollback
      events.
- [ ] Dead code removed; flags removed.
- [ ] Full sync test suite green post-removal.
- [ ] `docs/project/status-board.md` reflects the current status.

## Verification
- [ ] `cargo test -p lumen sync` full suite green.
- [ ] Explicit go/no-go note recorded in this ticket before the removal PR merges (per the design
      doc's review report — this is the one phase that isn't a pure flag-flip rollback).

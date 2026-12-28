# LUM-0080 — Deploy: apply acoustic-floor migration 0014 (0.70→0.45) to production

**Status:** Blocked — owner-run production DB change; cannot be executed by an autonomous session (no prod credentials, and a direct prod SQL write is exactly the class of action CLAUDE.md gates on owner sign-off). Migration 0014 shipped (commit be4a5a7); exact deploy + verify + rollback runbook posted to issue #119. This single deploy ships the proven vendor-independent enrolled-voice recognition (cosine 0.969) to ALL users — it works on the current default vendor identity source; only the stale 0.70 floor blocked it. Owner runs the prod SQL when ready.
**Track:** operations
**Priority:** P0
**Owner:** Owner (production deploy)
**Created:** 2026-07-11
**Issue:** #119
**Related:** LUM-0071, LUM-0073 (parent), commit be4a5a7 (the migration)

## Summary

Apply migration `0014_acoustic_match_threshold_recalibrate.sql` to the production Supabase DB so all
managed users receive the field-verified 0.45 acoustic floor instead of the stale CAM++-era 0.70.

## Problem

The code + migration shipped (be4a5a7), but until 0014 is applied to production, existing users still
receive `acoustic_match_threshold = 0.70` in their signed config, which gates the acoustic identity
layer off (a voice never re-matches itself) unless they set `LUMEN_ACOUSTIC_MATCH_THRESHOLD`. This is a
production DB change and is therefore owner-run.

## User stories

- As any managed user, my acoustic speaker recognition works without a dev env var because the server
  serves the 0.45 floor.

## Scope

### In scope

- Apply supabase migration 0014 to production.
- Verify `app_config.acoustic_match_threshold` now reads 0.45 (the equality guard leaves any
  deliberately-tuned value untouched — confirm intent).
- Confirm a fresh managed device session logs `acoustic match floor: 0.45` from managed config, with
  no env override set.

### Out of scope

- Code changes (shipped be4a5a7); the desktop env override (already available for dev).

## Acceptance criteria

- Migration applied to prod; `app_config.acoustic_match_threshold = 0.45`.
- A managed device with no env override logs floor 0.45.
- Rollback path documented (set back to 0.70 in the dashboard / config studio).

## Verification

- Query prod `app_config`; owner device session log shows 0.45 without the env var.

## Risks / edge cases

- Production DB change — owner-gated; this ticket exists to track it.
- The equality guard leaves a prod row deliberately set to a non-0.70 value as-is — verify that is
  intended before running.

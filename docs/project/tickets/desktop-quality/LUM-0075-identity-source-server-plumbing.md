# LUM-0075 — Server plumbing + default flip for `speaker_identity_source`

**Status:** In Progress
**Track:** desktop-quality
**Priority:** P0
**Owner:** Unassigned
**Created:** 2026-07-11
**Issue:** #114
**Related:** LUM-0073 (parent), LUM-0074 (gate before the flip), LUM-0071 (the threshold plumbing this mirrors)

## Summary

Make the local-first identity flag server/dashboard-tunable (it is currently desktop-env-only), then
flip its default to `local` once the DER gate (LUM-0074) is green.

## Problem

The desktop resolves `speaker_identity_source` from `LUMEN_SPEAKER_IDENTITY_SOURCE` then
`trusted_config().speaker_identity_source` (`apps/desktop/src-tauri/src/audio/mod.rs`), but the
**server never populates that field** — no shared-contracts field, no billing-core catalog value, no
`app_config` column, no dashboard editor. So local-first can ONLY be enabled via a dev env var; real
users cannot get it. This mirrors exactly the gap the acoustic threshold had before LUM-0071 plumbed it.

## User stories

- As a user on a plan with local-first enabled, my speakers are identified by the local engine
  regardless of vendor, with no env var.
- As the owner, I can toggle identity source per plan/user from the dashboard and roll back instantly.

## Scope

### In scope

- `shared-contracts`: `speakerIdentitySource: z.enum(['vendor','local'])` (default `vendor`) on the
  config + admin schemas.
- `billing-core`: config-merge chain + catalog + technical-profile carry the field.
- `app_config` column via a new supabase migration (default `'vendor'`); `apps/api` serves it in the
  signed `EffectiveManagedConfig`.
- Dashboard editors: PlanTechnicalProfileEditor + ConfigPage + UserConfigOverrideModal.
- Verify the desktop consumer (already reads the field) end to end.
- **Flip default → `local`** as a separate small catalog/migration change, ONLY after LUM-0074 is
  green; instant rollback via the dashboard.

### Out of scope

- The DER gate (LUM-0074); the attribution logic itself (already shipped).

## Acceptance criteria

- A plan/user set to `local` in the dashboard makes a fresh desktop session attribute locally with no
  env var (startup log: `speaker identity source: LOCAL`); set to `vendor` reverts.
- Default remains `vendor` until LUM-0074 passes; the env override still wins for dev.
- shared-contracts + billing-core typecheck/tests green.

## Verification

- Dashboard toggle → new desktop session logs `LOCAL`; untoggle → vendor.
- `pnpm --filter @lumen/billing-core test`; shared-contracts typecheck.

## Risks / edge cases

- Do not flip the global default before LUM-0074 (guard).
- Env override must keep winning for dev testing.
- Keep the vendor-label fallback when the local model is unavailable.

## Notes / updates

- 2026-07-14 — LUM-0074's first real-vendor gate passed on exact 2-speaker public ground truth:
  local **1.000** B-cubed F1 versus Soniox **0.826** and Speechmatics **1.000**. The server,
  dashboard, and desktop plumbing is already present, so the remaining implementation is the
  authoritative default change to `local`, a forward database migration for existing deployments,
  explicit vendor rollback coverage, and a fresh managed desktop verification.
- 2026-07-14 — **Default flip implemented and regression-tested.** Shared config/profile schemas,
  billing catalog/merge fallback, new-plan dashboard drafts, seed data, and the desktop's no-config
  runtime fallback now select `local`. Migration `0016_speaker_identity_source_local_default.sql`
  promotes existing guarded-default rows. Explicit `vendor` values still win at env, user, global,
  or plan scope and are labelled as rollback controls in the dashboard. Green verification:
  shared-contracts **39**, billing-core **74**, dashboard **53**, API **257**, desktop identity resolver
  **8**, live transcript buffer **18**, dashboard/shared/billing typechecks, Biome, `cargo fmt`, and
  `cargo check`. The real-vendor gate was rerun after the flip and passed unchanged for both vendors.
  Remaining before Done: apply migration in the target environment and capture a managed desktop
  session showing `speaker identity source: LOCAL`, then switch to vendor and verify rollback.

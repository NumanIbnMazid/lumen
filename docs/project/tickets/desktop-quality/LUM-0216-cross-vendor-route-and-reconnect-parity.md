# LUM-0216 — Make every live vendor route and reconnect path operationally equivalent

**Status:** Ready
**Issue:** #278
**Track:** desktop-quality
**Priority:** P0
**Type:** bug
**Owner:** Unassigned
**Created:** 2026-08-11
**Updated:** 2026-08-11
**Related:** LUM-0189 (routing fail-closed), LUM-0062 (managed/BYOK selection), LUM-0215
(task teardown)

## Problem

The same vendor can use direct credentials, a managed grant, a relay, or a regional endpoint. Those
paths can drift in configuration, reconnect behavior, event normalization, and failure reporting.
An advertised route must be executable and may not silently fall back to a different privacy or
billing path.

## Goals

- Make advertised routes distinct, observable, and fail-closed.
- Preserve one transcript/reconnect contract across route variants.
- Keep credentials, grants, routing reasons, and vendor errors private.

## Non-goals

- Choosing commercial vendor priority/pricing or adding a vendor.
- Paid route testing without explicit authorization.

## Scope

### In scope

- Speechmatics, Soniox direct/relay, and ElevenLabs route selection/startup.
- Managed grant mint/refresh, BYOK validation, region/endpoint parity, and reconnect epochs.
- Safe failures for missing capability, credential, region, grant, and vendor rejection.
- Normalized partial/final/terminal/privacy acceptance for every advertised route.

### Out of scope

- Dashboard redesign beyond route/config truth.
- Queue/task lifecycle implementation owned by LUM-0215.

## Implementation plan

1. Build a route matrix from configuration through native dispatch and adapter startup.
2. Remove implicit defaults/fallbacks that change route, credential mode, region, or billing.
3. Bind reconnect grants/events to a new epoch and invalidate prior authority.
4. Add content-free route fixtures and one normalized acceptance reader.

## Acceptance criteria

- [ ] Every displayed route starts the exact configured adapter and endpoint.
- [ ] Missing/expired credentials or grants fail closed with a safe reason and no silent switch.
- [ ] Reconnect refreshes authority as required and rejects all prior-epoch events.
- [ ] Region and direct/relay selection agree across dashboard, desktop, native dispatch, and safe
  diagnostics.
- [ ] Every route passes the same turn-key, paragraph, privacy, terminal, and reconnect suite.
- [ ] Evidence contains no credential, grant, raw provider error, text, or private id.

## Verification

- [ ] Contract/desktop route-matrix tests with synthetic credentials and grants.
- [ ] Locked/offline native dispatch/adapter tests and reconnect permutations.
- [ ] Dashboard/desktop typechecks, formatting, privacy, and ticket/project gates.
- [ ] Authorized one-shot external verification only after deterministic lanes pass.

## Risks / edge cases

- Region unavailability must differ from misconfiguration without exposing provider internals.
- Direct and relay shapes can differ; normalization must not erase a real terminal boundary.

## Owner review / decision

Paid external verification needs separate authority and a fixed no-retry preflight.

## Notes / updates

- 2026-08-11 — Skill selected: `ai-regression-testing` for distinct route, reconnect-epoch, and
  fail-closed mutations.
- 2026-08-11 — All-vendor acceptance must cover operational routes, not one adapter per name.

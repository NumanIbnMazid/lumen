# LUM-0189 — Vendor routing must be distinct, operational, and fail closed

**Status:** In Progress
**Track:** cloud-platform
**Priority:** P0
**Owner:** Unassigned
**Created:** 2026-07-30
**Updated:** 2026-07-30
**Issue:** #250
**Landed:**
**Related:** LUM-0043, LUM-0061, LUM-0062, LUM-0088, LUM-0188

## Problem

The routing editor can promote an existing fallback to primary while leaving
that same vendor in the fallback list. The API accepts and persists the policy,
and the resolver silently deduplicates it, so the displayed failover does not
exist.

The deeper live path is also not fail closed: session provisioning attempts
only the first resolved vendor, the configured failure threshold is unused,
and an unknown live vendor can receive a Speechmatics grant while routing and
audit attribution still name the unknown vendor. This creates privacy,
subprocessor-disclosure, data-residency, billing, and incident-forensics risk.

## Goals

- Make every enabled route structurally unambiguous and every fallback distinct.
- Make primary promotion preserve a real, ordered failover chain.
- Require exact live provisioner/grant attribution and fail closed on unknown
  vendors.
- Either execute supported pre-stream fallback in order or reject configurations
  the live runtime cannot honor.
- Ensure preview and audit surfaces describe every operational route change.

## Non-goals

- Implicitly switching processors after user audio has begun streaming.
- Silently rewriting stored policy without an auditable operator action.
- Claiming circuit-breaker behavior until it is implemented and tested.

## User stories

- As an operator, I want the saved primary/fallback order to be the chain that
  runtime actually attempts, so an outage cannot expose a hidden single point
  of failure.
- As a privacy owner, I want unknown or mismatched processors rejected before
  audio leaves the device, so policy, consent, billing, and audit attribution
  stay aligned.

## Scope

### In scope

- Unique capability routes, unique fallbacks, and primary-not-in-fallback
  validation for PUT and preview.
- Atomic primary promotion that places the former primary into the promoted
  fallback position and stable-deduplicates legacy malformed chains.
- Exact live vendor-to-provisioner and returned-grant attribution.
- Ordered pre-stream provisioning fallback where the configured vendors are
  explicitly supported; otherwise a stable configuration error.
- Validation of persisted policy before activation and an explicit safe failure
  path for invalid stored policy.
- Route diffs, previews, and audit details for fallback/order/canary/enabled and
  threshold changes.
- Optimistic policy version protection so concurrent edits cannot silently
  overwrite each other.

### Out of scope

- Mid-stream processor switching.
- Adding credentials or activating benchmark-only vendors.
- Making a vendor active before its labelled quality and privacy gates pass.

## Implementation plan

- `packages/shared-contracts/src/vendor-routing.ts` and
  `packages/ai-providers/src/vendor-seed.ts` — enforce structural route
  invariants and return descriptive problems.
- `packages/ai-providers/src/routing.ts` — preserve explicit route ordering and
  report all operational diffs.
- `apps/api/src/providers/live-provisioning.ts` — remove the unknown-vendor
  Speechmatics default and assert exact grant attribution.
- `apps/api/src/app.ts` — validate stored/edited policies, implement supported
  pre-stream attempts, return stable 409/422 errors, and audit the actual vendor
  and full change.
- `apps/api/src/db/port.ts`, memory/PostgreSQL stores — add atomic expected
  version persistence if the existing port cannot express it.
- `apps/dashboard/src/lib/vendor-routing-edit.ts` and
  `apps/dashboard/src/pages/VendorRoutingPage.tsx` — provide atomic promotion,
  visible chain errors, descriptive preview failures, and conflict recovery.
- Focused contract, provider, API, persistence, dashboard, and real-loopback
  tests — cover malformed policies and every configured live provisioner.

## Data model / migrations

Migration `0018_live_session_vendor_binding.sql` adds nullable
`live_session.vendor_id` and `live_session.generation_id`. The generation is
replaced whenever a closed session identifier is reused. After provisioning,
the API atomically finalizes every initial or reconnect grant only if that
exact generation is still active, binding the first vendor at the same
boundary. Request rollback is generation-scoped too, so an old request cannot
close a newer lifecycle. A null generation or vendor on an active migrated row
fails closed; closed/reopened rows receive a new generation and reset the
binding. The API bootstrap applies the same additive columns for
migration-lagged local/staging databases.

Optimistic routing-policy version persistence may require a separate additive
constraint or column in the later slice; it must be independently
migration-verified before rollout.

## Acceptance criteria

- [ ] Duplicate capability routes, repeated fallbacks, and primary-in-fallback
      policies are rejected by preview and PUT with descriptive 422 problems.
- [ ] Promoting a fallback atomically moves the former primary into its prior
      fallback position and saves a distinct ordered chain.
- [ ] Unknown live vendors and mismatched returned grants fail closed before a
      session is opened or audio can stream.
- [ ] Runtime never attributes a token, session, or usage event to a vendor
      different from the processor actually granted.
- [ ] Initial and reconnect grants finishing after close or close/reopen fail
      closed and cannot bind or close the newer session lifecycle.
- [ ] Every advertised live fallback is attempted in deterministic order for
      supported pre-stream failures, or the configuration is rejected.
- [ ] Invalid persisted policy is not activated or silently redirected.
- [ ] Preview and audit include fallback/order, selector, canary, enabled, and
      threshold changes.
- [ ] Concurrent stale policy saves return 409 and preserve the newer policy.
- [ ] All configured Speechmatics, Soniox, ElevenLabs, and relay provisioning
      paths pass positive, failure, mismatch, stop, and attribution tests.

## Verification

- [ ] Shared-contract and provider route/validator tests.
- [ ] API PUT, preview, persisted-policy, provisioning, attribution, and stale
      version tests.
- [ ] Dashboard helper/component and live save/reload tests.
- [ ] Crafted duplicate requests leave the prior policy byte-for-byte unchanged.
- [ ] Real-loopback pre-stream fallback tests prove order, bounded completion,
      exact actual-vendor attribution, and no audio egress before selection.
- [ ] Repository privacy, ticket, rule, and full verification gates.

## Risks / edge cases

- Automatically falling back after audio begins can change subprocessors without
  clear user awareness; this ticket permits only pre-stream selection.
- Existing malformed policies must remain visible for explicit repair but must
  never be activated.
- Server-owned versions and actors must not break old clients without a stable
  conflict response and reload path.
- Provider readiness includes a matching provisioner and configured credential,
  not only an `active` registry flag.

## Owner review / decision

None needed for fail-closed behavior. Enabling a new vendor or any mid-stream
processor switching remains a separate product/privacy decision.

## Notes / updates

- 2026-07-30 — Skills selected: accessibility for the associated operator
  controls; independent architecture/security, dashboard quality, and process
  reviews were delegated under the owner-requested agent workflow.
- 2026-07-30 — Live browser and API reproduction proved the same vendor can
  appear as live primary and fallback, preview returns HTTP 200, and no
  descriptive problem is shown. The security trace then proved unknown-vendor
  fail-open provisioning and dormant advertised failover. Ticket and Project
  synchronization precede implementation.
- 2026-07-30 — The first P0 implementation slice rejects duplicate capability
  routes, primary-in-fallback, and repeated fallback vendors in both the
  authoritative validator and dashboard draft. PUT and preview return
  descriptive 422 problems, and the crafted PUT test proves the prior stored
  policy is unchanged. Promoting an existing fallback atomically swaps the old
  primary into the promoted position and stable-deduplicates malformed legacy
  chains.
- 2026-07-30 — Live provisioning no longer defaults an unknown temp-token or
  relay vendor to a different processor. The session endpoint schema-parses and
  registry-validates persisted policy, rejects absent/disabled live routes,
  attempts configured known vendors in deterministic order before any audio,
  verifies the returned grant vendor, attributes the successful API call and
  session event to that vendor, and returns a stable content-free 503 while
  releasing the slot when all attempts fail.
- 2026-07-30 — Focused evidence passes: API provisioning/app tests 2 files /
  131 tests, AI-provider tests 5 files / 68 tests, dashboard tests 19 files /
  70 tests, API/dashboard typechecks, touched-file Biome, privacy, 188-ticket
  issue/status guards, 25 rule entrypoints, and diff check. Live browser
  readback proves Soniox promotion displays Speechmatics as the fallback without
  persisting the draft.
- 2026-07-30 — The ticket remains In Progress. Full fallback/order/canary/
  enabled/threshold diff and audit detail, optimistic versioned saves with 409
  recovery, malformed-policy repair UX, actual circuit-breaker enforcement,
  real-loopback order/no-egress evidence, and the complete Speechmatics,
  Soniox, ElevenLabs, and relay positive/failure/mismatch/stop/attribution
  matrix remain open. This slice does not claim any of those criteria.
- 2026-07-30 — The first uninterrupted full repository gate passes: 30/30
  agent-contract tests, Biome over 709 files, 14/14 typecheck tasks, 1,797
  Vitest tests with one intentional skip, Rust format/Clippy, and 965/965
  executed Rust tests with nine intentional skips. Dashboard production build,
  privacy, all 188 ticket issue/status checks, all 25 rule entrypoints, and diff
  check pass. This evidence append is tracked, so one final
  documentation-inclusive full gate is required before commit.
- 2026-07-30 — Frozen-tree review found three release blockers and the tree was
  reopened: a reconnect could implicitly switch processors and incorrectly
  close its existing concurrency slot, a malformed local dashboard draft could
  mark a select invalid without rendering its error, and canary vendors were
  not registry-validated. All three are repaired. New sessions explicitly opt
  into ordered pre-stream fallback; reconnects send and pin their current
  vendor, preserve the existing slot on failure, and never emit a second
  `session.open`. Unknown, inactive, or capability-mismatched canaries now fail
  closed. Configuration-build failures return stable content-free errors and
  roll back only newly opened slots.
- 2026-07-30 — Post-repair focused evidence passes: API provisioning/session
  tests 3 files / 145 tests, including production-mode missing-credential
  skips, successful Soniox re-grant, failed pinned reconnect, out-of-policy
  re-grant, and slot rollback; AI-provider validation 5 files / 71 tests;
  dashboard 20 files / 72 tests; API/dashboard typechecks; Rust cloud-client
  tests 6/6; Rust format and all-target/all-feature Clippy with warnings
  denied. Live PostgreSQL readback again proves policy v61 is valid and
  unchanged: Speechmatics primary, Soniox fallback, no canary, and no duplicate
  route. The earlier malformed-rollout concern was not reproduced.
- 2026-07-30 — Fresh privacy review found that the first reconnect repair still
  trusted a client-asserted `expectedVendor`, so an authenticated caller could
  name a different in-policy fallback or make the claim on a fresh session.
  Publication was blocked and the tree reopened. The successor now binds the
  first successful processor server-side on `live_session.vendor_id` before
  returning a grant. A refresh uses only that stored value; a fresh
  vendor-specific claim, different asserted vendor, missing binding, or vendor
  removed from current policy returns a stable 409 without switching processor
  or closing the ongoing slot. An atomic first-write-wins bind plus an
  initializing state prevents concurrent first mints.
- 2026-07-30 — Focused server-binding evidence passes: API
  session/provisioning/store tests 4 files / 152 tests. New regressions prove a
  malicious Speechmatics-to-Soniox request is rejected although both are in
  policy, a vendor assertion cannot create a fresh session, concurrent initial
  requests mint only one grant, in-memory and PostgreSQL first-write-wins
  bindings cannot be overwritten, a persistence failure never returns an
  unbound grant, and valid Speechmatics/Soniox re-grants remain pinned.
- 2026-07-30 — The server-binding successor passes the complete repository
  gate: 30/30 agent contracts, Biome over 710 files, 14/14 typechecks, 1,816
  Vitest tests with one intentional skip, Rust format/Clippy, and the complete
  native test suite. Because this evidence append changes the tracked tree, one
  final documentation-inclusive rerun and fresh exact-tree reviews remain the
  publication boundary.
- 2026-07-30 — Fresh core-quality review then found a close/reopen ABA race:
  a provisioner could finish after its reservation was closed and bind or
  return a grant for a newer reuse of the same session identifier; reconnects
  also lacked a final active-lifecycle check. Publication was blocked again.
  The successor adds an opaque generation to each reservation, generation-
  scoped cleanup, and one atomic active-generation finalization boundary for
  every initial and reconnect grant. Three deterministic API races prove
  opened-close-reopen, refreshed-close, and refreshed-close-reopen requests
  return no stale grant and preserve the correct count/binding. Focused API
  session/provisioning/store tests pass 4 files / 157 tests. A four-test
  PostgreSQL integration suite also passes against an isolated disposable
  schema, exercising concurrent old/new finalization and both refreshed close
  races on the real database implementation.
- 2026-07-30 — Final review then found that PostgreSQL finalization did not
  enforce the same 120-second heartbeat freshness predicate as concurrency,
  and that the integration suite could opt into an ordinary application
  database variable. The store now rejects finalization after heartbeat
  expiry, matching the in-memory contract, and the real PostgreSQL regression
  proves the stale generation cannot finalize while a fresh slot can open.
  Integration requires both a dedicated `LUMEN_TEST_DATABASE_URL` and explicit
  run flag, and refuses to run when that URL matches either ordinary app
  database variable. Successful finalization also resets `last_seen_at`, so
  the usable grant—not the start of a potentially slow mint—begins the
  heartbeat lease. Memory fake-time and real PostgreSQL regressions prove the
  session stays active beyond the original reservation TTL and expires only
  after the refreshed finalization lease. The earlier full-gate counts
  predate this repair and must be rerun before publication.
- 2026-07-30 — The first complete generation-repair gate passes: 30/30 agent
  contracts, Biome over 711 files, 14/14 typechecks, 1,820 Vitest tests with
  three intentional skips (the provider evaluation plus two environment-gated
  PostgreSQL integration cases that passed separately against the real
  database), Rust format/Clippy, and the complete native suite. This evidence
  append changes the tracked tree, so one documentation-inclusive rerun and
  fresh exact-tree reviews remain before publication.

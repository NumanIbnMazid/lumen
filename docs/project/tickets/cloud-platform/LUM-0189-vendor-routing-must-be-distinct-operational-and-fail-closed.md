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

Migration `0019_routing_policy_cas.sql` adds the server-owned
`routing_policy_version` scalar beside the raw policy JSON. It safely backfills
integral legacy versions, bounds the value to `0..Number.MAX_SAFE_INTEGER`, and
adds the same constraint. Invalid JSON remains stored for explicit repair, but
its contents never become the compare-and-set authority.

## Acceptance criteria

- [x] Duplicate capability routes, repeated fallbacks, and primary-in-fallback
      policies are rejected by preview and PUT with descriptive 422 problems.
- [x] Promoting a fallback atomically moves the former primary into its prior
      fallback position and saves a distinct ordered chain.
- [x] Unknown live vendors and mismatched returned grants fail closed before a
      session is opened or audio can stream.
- [x] Runtime never attributes a token, session, or usage event to a vendor
      different from the processor actually granted.
- [x] Initial and reconnect grants finishing after close or close/reopen fail
      closed and cannot bind or close the newer session lifecycle.
- [x] Every advertised live fallback is attempted in deterministic order for
      supported pre-stream failures, or the configuration is rejected.
- [x] Invalid persisted policy is not activated or silently redirected.
- [x] Preview and audit include fallback/order, selector, canary, enabled, and
      threshold changes.
- [x] Concurrent stale policy saves return 409 and preserve the newer policy.
- [ ] All configured Speechmatics, Soniox, ElevenLabs, and relay provisioning
      paths pass positive, failure, mismatch, stop, and attribution tests.

## Verification

- [x] Shared-contract and provider route/validator tests.
- [x] API PUT, preview, persisted-policy, provisioning, attribution, and stale
      version tests.
- [x] Dashboard helper/component conflict, repair, focus, and draft-preservation
      tests.
- [ ] Live Reload-discard and invalid repair against disposable PostgreSQL.
- [x] Crafted duplicate requests leave the prior policy byte-for-byte unchanged.
- [ ] Real-loopback pre-stream fallback tests prove order, bounded completion,
      exact actual-vendor attribution, and no audio egress before selection.
- [x] Repository privacy, ticket, rule, and full verification gates.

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
- 2026-07-30 — Independent review found and the successor repairs hidden policy
  bypasses: `/session/batch-token` now resolves the authoritative route;
  unsupported batch vendors cannot execute the Speechmatics adapter or receive
  audio through language detection; live/AI selectors and canaries now use the
  authenticated user, plan, region, and stable user bucket; non-AssemblyAI LLM
  routes fail closed; and preview/PUT reject first-choice vendors without an
  exact deployed adapter. Mounted dashboard tests now prove stale conflict
  locking, update reapply, invalid-state truth, editable safe-repair rows, full
  repair-candidate preservation, and focus restoration. Memory CAS clone
  failure and PostgreSQL first-install-only revision backfill have dedicated
  regressions.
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
- 2026-07-30 — The generation/lease successor is published at
  `a20c6dcedfed746f6365736739fc9dab9da3e3ea` on both retained branches and PR
  #242. Final evidence passes: focused API 157/157, dedicated PostgreSQL 4/4,
  full Vitest 1,821 plus five intentional skips, all 14 typechecks, Biome over
  711 files, Rust format/Clippy/native tests, commit-scoped privacy, the speaker
  harness, detached local CI parity, and independent exact-commit quality,
  privacy/security, and process reviews. GitGuardian passes. Required hosted
  Actions again received zero execution steps because of the recorded
  billing/spending allocation block; no merge exception is claimed.
- 2026-07-30 — Resumed the deliberately open policy-integrity slice. Capability
  selection: `ai-regression-testing` for memory/PostgreSQL and API/dashboard
  parity regressions; `accessibility` for conflict, invalid-policy, focus, and
  live-status behavior; delegated read-only code, standards, and operator-UX
  research under the established agent workflow. Refined unit:
  - **Goal:** concurrent operators cannot overwrite each other, preview and
    audit report every operational route change identically, and an invalid
    stored policy can be explicitly repaired without activating it.
  - **Scope:** expected-version persistence in memory and PostgreSQL; stable
    HTTP conflict behavior; complete fallback order, selector, canary, enabled,
    and threshold diffs; matching audit detail; accessible dashboard
    reload/reapply recovery; explicit validated replacement of invalid stored
    policy. Mid-stream switching, new vendor activation, circuit enforcement,
    and the full live-provider matrix remain out of this unit.
  - **Acceptance:** stale saves preserve the newer policy byte-for-byte and
    return a stable conflict; real PostgreSQL proves atomic concurrency;
    preview and audit share one complete semantic diff; invalid stored policy
    is visible to an administrator but never resolves for runtime; repair is
    explicit, validated, version-bound, keyboard-operable, and retains the
    unsaved draft until the operator chooses reload or reapply.
  - **Verification:** focused contracts/provider/store/API/dashboard tests,
    dedicated isolated PostgreSQL concurrency coverage, API/dashboard
    typechecks and production build, live dashboard conflict/repair exercise,
    privacy/ticket/rule/diff guards, full repository verification, and
    independent quality/privacy/process review.
  - **Assumptions:** existing authenticated administrator authorization remains
    authoritative; the current integer policy version is the concurrency
    token; conflicts disclose only the safe current version and stable problem
    code; no automatic merge or silent repair is permitted.
- 2026-07-30 — Implemented the policy-integrity slice. Migration 0019 and the
  memory/PostgreSQL ports now use a server-owned safe-integer revision and an
  atomic policy+audit compare-and-set transaction. The API owns version/time/
  actor metadata, returns stable RFC 9457-style stale-write conflicts, exposes
  a safe valid/invalid admin union, and requires a distinct version-bound repair
  action. Live, batch, recap, and Assistant reads share one validator and fail
  closed on invalid stored state.
- 2026-07-30 — Preview, response, and audit now share a complete semantic diff
  for route, primary, ordered fallbacks/selectors, canary, enabled, and
  threshold changes; price impact uses a separate vendor-move projection.
  Dashboard conflicts preserve the exact draft and require explicit Reapply or
  Reload-discard. Normalized duplicate selectors are rejected.
- 2026-07-30 — Focused evidence passes: API/store 156 tests with four guarded
  dedicated-PostgreSQL cases safely skipped in this shell, dashboard 14 tests,
  AI-provider 47 tests, four affected typechecks, Biome, and diff check. Live
  two-editor PostgreSQL exercise proved v61 stale draft preservation, explicit
  reapply/re-preview/save, and complete fallback-only preview; the original
  operational policy was restored and read back valid at v65. No malformed
  policy was written live. Circuit enforcement and the complete all-vendor
  live matrix remain open.
- 2026-07-30 — The first complete repository gate passes: 30/30 agent
  contracts, 714-file Biome, 14/14 typechecks, 1,842 Vitest passes plus nine
  intentional skips, Rust format/Clippy, and 965/965 executed native tests
  with nine intentional skips. Dashboard build, 188-ticket issue/status,
  25-rule, and diff guards pass. Privacy caught and prompted removal of one
  provenance-like phrase in the durable handoff; a final
  documentation-inclusive gate and privacy rerun remain before publication.
- 2026-07-30 — Final exact-tree reviews reopened publication again. Operator
  controls now lock during Preview/Save and conflict recovery, preview approval
  is fingerprint-bound to the exact draft, conflict focus moves to the first
  recovery action in real Chrome, non-primary repair changes remain previewable
  after a repair-to-valid race, and validity/reasons come from the exact
  revision being edited. Mounted dashboard evidence is 22/22.
- 2026-07-30 — Operational policy validation now covers every fallback and
  rejects selector kinds a runtime cannot evaluate. The default Batch route no
  longer advertises the unimplemented AssemblyAI fallback. Live token minting
  receives the desktop-selected language; Batch and AI resolution receive all
  accepted authenticated plan/language/region/canary inputs. PostgreSQL
  first-install column and constraint checks are advisory-lock serialized
  across replicas. Focused API/store evidence is 171/171; API/dashboard
  typechecks, Rust all-target/all-feature check, and dashboard production build
  pass.
- 2026-07-30 — The live PostgreSQL policy correctly became inactive at v65
  when the newly complete readiness check found its non-executable AssemblyAI
  Batch fallback. The explicit safe-repair preview and PUT committed v66 with
  Speechmatics as the Batch primary and no false fallback. API readback is
  valid with no problems. A fresh headless real-Chrome pass opened the v66
  editor, confirmed the Batch row, produced no page errors, and verified Cancel
  restores focus to `Edit routing`.
- 2026-07-30 — A final review caught two last regressions before publication.
  Desktop auto-language and reconnect payloads no longer serialize an absent
  language as JSON `null`; byte-exact native tests cover auto, manual Bengali,
  and reconnect bodies. Dashboard request focus now waits for idle, successful
  Preview moves to Save, failures return to their surviving trigger, and an
  already-current conflict reapply announces that no save is needed and
  focuses the first select.
- 2026-07-30 — Final documentation-inclusive evidence passes: 30/30 agent
  contracts, 715-file Biome, 14/14 typechecks, 1,869 Vitest passes plus nine
  intentional skips, Rust format/Clippy, and 966/966 native tests with nine
  intentional skips. Dashboard production build, privacy plus 20 privacy-guard
  tests, all 188 ticket issue/status checks, all 25 rule entrypoints,
  Plumbline (zero errors; one owner-config no-gates warning), and diff check
  pass.
- 2026-07-30 — The final focus audit added explicit HTTP 422 Preview recovery
  and identical repair-to-valid conflict coverage. Preview validation failures
  return focus to Preview; an already-applied full repair says no save is
  needed and focuses the first route control. Dashboard routing evidence is
  24/24.

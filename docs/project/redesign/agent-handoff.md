# Lumen redesign agent handoff

**Last updated:** 2026-07-05 (GitHub mirror + PR status automation)
**Branch:** `redesign/lumen-ai-meeting-platform`
**Current program ticket:** `LUM-0030`
**Current phase:** Phase 0 — Program setup + automation (AI loop)

## Read first, in order

1. `AGENTS.md`
2. `docs/project/README.md`
3. `docs/project/PROCESS.md`
4. `docs/project/ROADMAP.md`
5. `docs/project/status-board.md`
6. `docs/project/redesign/2026-lumen-ai-meeting-platform-redesign.md`
7. The specific `docs/project/tickets/**/LUM-####-*.md` ticket you are working on

## Current decision state

- Continue in the existing monorepo.
- Work is isolated on `redesign/lumen-ai-meeting-platform`.
- Use GitHub Issues + GitHub Projects v2 as the external/free automation board, while keeping repo-local tickets canonical.
- Keep Paddle as the default payment gateway/Merchant of Record unless onboarding/payout verification blocks it.
- Do not switch speech vendors yet. Build benchmarks first; measure Bengali, code-switching, live latency, diarization, and cost.
- Vendor management must be dashboard-configurable, hot-swappable, and multi-vendor-per-capability with full side-effect propagation. Architecture: `docs/project/redesign/vendor-routing-architecture.md` (`LUM-0043`, Ready).
- Use Supabase Postgres/Auth as the SaaS control plane; local SQLite + SQLCipher remains the desktop offline cache.
- Treat AI Loop Engineering as an operations system: small tickets, state on disk, verification logs, retryable loops, and explicit notification rules.

## How to resume after token/model/provider switch

1. Run `git status --short --branch`.
2. Open this handoff and the active ticket.
3. If no active ticket is obvious, choose the top `In Progress` ticket in `docs/project/status-board.md`.
4. Do not start implementation unless the ticket exists and is `Ready` or `In Progress`.
5. Before editing code, update the ticket note with what you are about to do.
6. After every meaningful milestone, update:
   - this file;
   - the active ticket `Notes / updates` section;
   - `docs/project/status-board.md` if status changed.
7. Run the narrowest verification command for the touched app/package.
8. If verification is too expensive or blocked, record the exact blocker and next command.

## Loop checkpoint template

Use this block at the bottom of the active ticket after each loop:

```markdown
- YYYY-MM-DD — Loop checkpoint:
  - Agent/model:
  - Files changed:
  - Verification run:
  - Result:
  - Remaining work:
  - Blockers:
```

## Autonomous decision protocol (owner delegated)

The owner is away for long stretches and has delegated ALL non-critical decisions. Standing rule:

1. **Keep working by yourself.** Never mark work "PAUSED — owner-gated" for a scope, product, or
   design decision. Decisions are not blockers — they are work.
2. **When a decision is needed, take it yourself via the matching gstack review skill**, log it,
   and proceed in the loop:
   - scope / strategy / positioning → `/plan-ceo-review`
   - architecture / data flow / build order → `/plan-eng-review`
   - UI / visual taste → `/design-consultation` or `/design-review`
   - product framing / "is this worth building" → `/office-hours`
   Record every such call in the decision log (`~/.gstack/projects/…/decisions` and/or the ticket
   `Notes`), then implement against it.
3. **A missing external ASSET is not a stop** — e.g. no real benchmark audio → build the harness +
   fixtures scaffold and note the validation gap; don't pause.
4. **On each scheduled wakeup:** re-check this queue / the agent scheduler and continue. If a
   decision surfaces, decide via a review skill instead of pausing. Then schedule the next wakeup.

## Notification policy

Interrupt the owner (WhatsApp + email) ONLY for genuinely critical blockers: **cost / credit /
billing issues, paid-provider limits, legal or payment-account setup, or a destructive/irreversible
action.** Everything else — scope, design, product decisions — you decide via the protocol above and
keep shipping. (Superseded the earlier "notify on any scope-changing decision" rule per owner
direction 2026-07-05.)

Preferred notification channels, in order:

1. Email to `numanibnmazid@gmail.com` via configured transactional email provider.
2. WhatsApp to `+8801685238317` only after the WhatsApp provider is configured outside the repo.

Never commit notification secrets. Use environment variables only.

Notification subject format:

```text
[Lumen AI Loop][<ticket id>][<branch>] <short blocker>
```

Notification body must include:

- repo path;
- branch;
- ticket;
- exact blocker;
- what was already tried;
- what the owner needs to do;
- safe command to resume.

## Open blockers

- External accounts are not configured from this session: Paddle, Supabase, Cloudflare, Google/Microsoft calendar, Zoom, Teams, Slack, email/WhatsApp notification provider.
- AI credit reset detection depends on provider-specific CLI/API error messages; no runner exists yet.
- Competitor admin panels are not publicly accessible without accounts; research should use public docs, screenshots, trial accounts when available, and user-provided credentials only when explicitly shared.

## Next best action

Research loop done for `LUM-0031`/`LUM-0032`/`LUM-0039`; findings in `docs/project/redesign/research-findings-2026-07-05.md`.

Next agent should:
1. Continue `LUM-0043`: add `packages/ai-providers` capability interfaces/registry and wrap current API providers behind adapters.
2. Build speech benchmark fixtures + harness (`LUM-0032`) and record measured WER/CER/DER/latency/cost.
3. Then run the `/autoplan` gate on the redesign plan before starting `LUM-0034` desktop UI code.

Reference docs added this session: `competitive-feature-matrix.md`, `vendor-routing-architecture.md`, `research-findings-2026-07-05.md`.

## Latest loop checkpoint

- 2026-07-05 — `LUM-0043` contracts slice complete:
  - Added `packages/shared-contracts/src/vendor-routing.ts`.
  - Exported vendor routing schemas from `packages/shared-contracts/src/index.ts`.
  - Extended `UsageEventMetadata` with `vendorId` + `capability` while keeping legacy `provider`.
  - Added shared-contract tests for open vendor IDs, vendor registry records, routing policies, usage metadata, and side-effect previews.
  - Verification passed: `pnpm --filter @lumen/shared-contracts test` and `pnpm --filter @lumen/shared-contracts typecheck`.

- 2026-07-05 — `LUM-0043` ai-providers slice complete:
  - `packages/ai-providers/src/index.ts` now defines capability interfaces and `ProviderRegistry`.
  - Fake adapters cover batch STT and recap/chat LLM for tests.
  - `packages/ai-providers/package.json` now depends on `@lumen/shared-contracts`.
  - Verification passed: `pnpm --filter @lumen/ai-providers lint`, `test`, `typecheck`.
  - Next: wrap current `apps/api/src/providers/*` implementations behind the registry/policy resolver, or add billing-core side-effect preview helpers.

- 2026-07-05 — `LUM-0043` billing side-effect preview slice complete:
  - `ProviderRateCard.provider` and `PricingAlert.provider` now accept open `VendorId`.
  - `packages/billing-core/src/vendor-change.ts` adds `previewVendorChangeSideEffects`.
  - Tests added in `packages/billing-core/src/vendor-change.test.ts`.
  - Verification passed: `pnpm --filter @lumen/shared-contracts test/typecheck`, `pnpm --filter @lumen/billing-core test/typecheck`, `pnpm --filter @lumen/ai-providers test/typecheck`, `pnpm --filter @lumen/api typecheck`, `pnpm --filter @lumen/dashboard typecheck`.
  - Next: API routing-policy persistence/resolution endpoints, then Dashboard Vendor Registry/Routing Policy UI.

- 2026-07-05 — AI Loop runner slice complete (`LUM-0040`, In Progress):
  - Added `scripts/ai-loop/` dependency-free runner: `run.mjs` + `lib/board.mjs`,
    `lib/budget.mjs`, `lib/context.mjs`, `lib/notify.mjs`, plus unit tests.
  - Commands: `pnpm loop`, `pnpm loop:next`, `pnpm loop:notify-test`, `pnpm loop:test`.
  - Behavior: selects next actionable ticket (In Progress > Ready, P0→P3, id),
    builds a bounded context bundle, estimates tokens, writes checkpoint + JSONL
    run log to `docs/project/redesign/loop-runs/` (gitignored), classifies
    rate/credit/auth/network blockers, and previews WhatsApp/email notifications.
  - Safety: default `--dry-run`; `--live` refuses unattended agent spawn until the
    human-gated checklist in `ai-loop-engineering.md` is satisfied.
  - Environment: OpenClaw gateway is running with WhatsApp+Anthropic (usable for
  - OpenClaw executor configured (2026-07-05): `lumen` agent on repo workspace,
    model `fugu-api-sakana-ai/fugu`, ACP harness `openclaw` (not Cursor). See
    `openclaw-setup.md`. GitHub auth is now valid and the ticket mirror is complete.
  - New docs: `openclaw-setup.md`, `project-board-automation.md`. New ticket `LUM-0044`; GitHub auth blocker later resolved.
  - Verification: `pnpm loop:test` → 12/12 pass; dry-run and notify-test verified.

## Owner actions needed (optional automation)

1. Optional GitHub PR status automation: add a repo secret `LUMEN_PROJECT_TOKEN` with `repo` + `project` scope. Without it, use `pnpm loop:github-pr-status:live` manually.
2. Optional: `openclaw configure` to enable a coding runtime + point a session at
   this repo so OpenClaw can run loop turns (see `openclaw-setup.md`).
3. Optional email alerts: set `LUMEN_NOTIFY_EMAIL_CMD` (and `LUMEN_NOTIFY_EMAIL_TO`)
   to a local send command; WhatsApp already works via OpenClaw.

## Verification + traceability (added 2026-07-05)

- Whole-repo verification is green on this branch:
  - `pnpm typecheck` → 14/14 packages/apps pass.
  - `pnpm test` → 85 files / 637 tests pass.
  - `pnpm biome check .` → 439 files clean.
  - `pnpm loop:test` → 12/12 pass.
- Requirement coverage across all three prompts is tracked in
  `docs/project/redesign/requirements-traceability.md`.
- Owner credential/setup index (what the agent can't do without a login) is in
  `docs/project/redesign/owner-setup-and-credentials.md`.


## Saved session — 2026-07-05 GitHub/OpenClaw automation pause

Stopped because the user asked to save and start a new session. Resume state:

- Branch: `redesign/lumen-ai-meeting-platform`.
- Working goal: `LUM-0044` GitHub board + PR automation, after `gh` auth refresh.
- `gh auth status` succeeds with repo + project scopes.
- GitHub Project **Lumen Redesign** exists as user project #2 and has 44 LUM items.
- The repo has 44 mirrored LUM issues.
- Example mirrored issue: `LUM-0001` → `https://github.com/NumanIbnMazid/lumen/issues/41`.
- First live sync command hit GitHub GraphQL rate limit after partial success; the resumed idempotent sync later completed all tickets.
- Code changes in this save add/refine:
  - `scripts/ai-loop/lib/gh-sync.mjs`
  - `scripts/ai-loop/github-sync.mjs`
  - `scripts/ai-loop/lib/gh-sync.test.mjs`
  - board parser legacy-ticket fix (`LUM-0001` onward)
  - `pnpm loop:github-sync:live`
  - `.gitignore` for local OpenClaw workspace files
- GitHub mirror is complete. Next command for board drift is `pnpm loop:github-sync:live`; it is idempotent.
- PR status manual fallback: `pnpm loop:github-pr-status:live -- --status in-review --text "Refs LUM-####"`. The optional workflow only runs when `LUMEN_PROJECT_TOKEN` is configured.
- Verification already run this session before save:
  - `pnpm loop:test` → 15 tests pass.
  - `pnpm exec biome check scripts/ai-loop` → clean.
  - Dry-run sync covers 44 tickets (`LUM-0001` through `LUM-0044`).

Do not commit local OpenClaw workspace template files (`HEARTBEAT.md`, `IDENTITY.md`, `SOUL.md`, `TOOLS.md`, `USER.md`, `openclaw-workspace-state.json`); they are now gitignored.


## Latest loop checkpoint — LUM-0044 mirror resume

- 2026-07-05 — GitHub mirror + PR status automation slice complete:
  - Ran `pnpm loop:github-sync:live`; all 44 tickets processed.
  - Verified GitHub Project #2 has 44 LUM items and the repo has 44 LUM issues.
  - Added `scripts/ai-loop/github-pr-status.mjs` and `scripts/ai-loop/lib/pr-status.mjs` for manual/free-mode PR status transitions.
  - Added `.github/workflows/project-automation.yml`; it is opt-in via `LUMEN_PROJECT_TOKEN` and skips without failing if the secret is missing.
  - Verification passed: `pnpm loop:test`, `pnpm exec biome check scripts/ai-loop`, and PR status dry-run for `LUM-0044`.
  - Remaining: create/ship PR when ready; real PR-event transition will be exercised by the first PR that references a `LUM-####` id and has `LUMEN_PROJECT_TOKEN` configured, or by the manual fallback command.


## Latest loop checkpoint — LUM-0010 first-run onboarding

- 2026-07-05 — First-run cloud onboarding implementation complete:
  - Added desktop IPC `cloud_claim_trial` for authenticated `/trial/claim` without exposing bearer tokens to the UI.
  - First-run wizard now embeds email/Google sign-in, claims or handles trial state, refreshes signed entitlement/config snapshots, triggers cloud sync, and shows a plan snapshot before Finish setup.
  - Added `FirstRunWizard.test.tsx` for the email sign-in → trial claim → refresh → finish path.
  - Verification passed: `pnpm --filter @lumen/desktop test -- src/components/FirstRunWizard.test.tsx`, `pnpm --filter @lumen/desktop typecheck`, Biome check for touched wizard files, `cargo fmt --check`, `cargo check -p lumen`.
  - Remaining: release QA smoke with real configured Supabase/API trial-claim account.


## Latest loop checkpoint — LUM-0017 named speaker fixtures

- 2026-07-05 — Speaker identification fixture slice complete:
  - Added named fixture catalog in `apps/desktop/src-tauri/src/speaker_engine/tests.rs` covering same-voice overlap, label churn, false wire echo, manual correction, and cross-session enrolled recognition.
  - Added fixture-driven runner so the LUM-0017 acceptance criteria are enforced by stable searchable fixture IDs.
  - Verification passed: `cargo test --manifest-path apps/desktop/src-tauri/Cargo.toml --bin lumen speaker_engine`, `cargo fmt --check`, `cargo check -p lumen`.
  - LUM-0017 moved to `In Review`; broader live multi-speaker QA should continue under release/design QA tickets.


## Latest loop checkpoint — LUM-0018 transcription QA harness

- 2026-07-05 — Transcription quality/latency harness complete:
  - Added `scripts/transcription-qa/metrics.mjs` for WER, CER, and p50/p95 caption-latency calculations.
  - Added smoke fixtures for trial/eu2/speed, pro/us1/balanced, and team/eu2/accuracy under `docs/project/redesign/quality-fixtures/`.
  - Added `docs/project/redesign/transcription-qa-harness.md` and package scripts `transcription:qa` / `transcription:qa:test`.
  - Verification passed: `pnpm transcription:qa:test`, `pnpm transcription:qa`, Biome check for scripts/package/fixtures.
  - LUM-0018 moved to `In Review`; live vendor QA can replace/extend fixture hypotheses without changing the harness.


## Latest loop checkpoint — LUM-0021 launch evidence summary

- 2026-07-05 — Launch readiness evidence hygiene slice complete:
  - Added `tests/e2e/scripts/launch-smoke-summary.mjs` and test.
  - Added package scripts `smoke:launch:summary` and `smoke:launch:summary:test`.
  - Updated launch checklist/setup guide with the summary command.
  - Verification passed: `pnpm smoke:launch:summary:test`, `pnpm smoke:launch:summary -- --limit 1`, Biome check for touched scripts/package.
  - LUM-0021 moved to `In Review`; strict staging smoke with real vendor/Paddle credentials remains required before `Done`.


## Latest loop checkpoint — LUM-0025 negative-learning QA protocol

- 2026-07-05 — Speaker negative-learning review slice complete:
  - Added `docs/project/redesign/speaker-negative-learning-qa.md` with wrong-match → manual correction → next-session recognition smoke steps and evidence template.
  - Verification passed: `cargo test --manifest-path apps/desktop/src-tauri/Cargo.toml --bin lumen reassign`, `cargo test --manifest-path apps/desktop/src-tauri/Cargo.toml --bin lumen speaker`, `pnpm --filter @lumen/desktop typecheck`.
  - LUM-0025 moved to `In Review`; live manual audio evidence remains before `Done`.


## Latest loop checkpoint — LUM-0030 command center review

- 2026-07-05 — Redesign command-center ticket moved to `In Review`:
  - Verified program plan, handoff, roadmap phase, status board, and gstack workflow docs exist and cross-reference the redesign tickets.
  - No code touched; child implementation continues in follow-up tickets.


## ACTIVE CONTINUATION — redesign execution (owner away, autonomous)

Prioritized queue (from the /autoplan review). Do these in order; each is a bounded, verifiable slice.
After each: package typecheck + tests, commit (lowercase-leading subject!), update this block.

1. [DONE] Route live batch handler through the resolver (apps/api /transcribe/batch).
2. [DONE] Read-only /admin/vendors endpoint (vendor seed + routing summary) for the dashboard.
3. [DONE] Persist routing policy: store get/setRoutingPolicy (port+memory+postgres via idempotent
   `add column if not exists routing_policy jsonb`); batch handler + /admin/vendors read it; validated
   PUT /admin/routing-policy (schema 400, validateRoutingPolicy 422, non-admin 403). 150 api tests, 14/14.
4. [DONE] Widened usage/observability `provider` field (ApiCallLogEntry/Query/Summary + admin
   VendorUsageKind/ProviderSummary) from the closed enum to open VendorId; dropped the app.ts
   narrowing. Superset change, whole-repo 14/14, 150 api + 24 contract tests.
5. [SWAPPED->DONE (audit slice)] Dashboard vendor view + billing-preview BOTH deferred as too
   risky unsupervised (frontend = visual taste, needs owner; billing preview = non-trivial SKU
   derivation, rate-card SKUs are channel-based not capability:vendor). Instead shipped: audit-log
   on PUT /admin/routing-policy (records actor + changed-capability diff). 151 api tests.
5b. [DONE (documented backend fallback)] POST /admin/routing-policy/preview — the read-only
   billing-preview endpoint deferred in 5. Diffs a candidate policy vs the active one
   (diffRoutingPolicies) and, per changed primary route, runs billing-core
   previewVendorChangeSideEffects → missing rate cards + margin-regression flags. requiredSkus
   defaults to the SKUs the replaced (from) vendor already prices (coverage the new vendor must
   match), overridable via requiredSkusByCapability; optional targetGrossMarginFraction. Never
   persists. admin-gated (403), schema 400, invalid-policy 422. 5 new tests, 158 api pass,
   typecheck clean, commit d29903f. NOTE: margin deltas stay 0 until per-capability COGS routing
   exists (billing-core limitation, documented in vendor-change.ts) — today's useful signal is
   rateCardsResolved / missingRateCardSkus. That completes the vendor-platform CRUD+preview lane.

BACKEND vendor platform (LUM-0043) is now essentially COMPLETE: registry, 3 adapters, resolver,
default policy, vendor seed, validation, diff, summary, PERSISTENCE (store get/set + validated PUT),
LIVE-PATH routing, /admin/vendors, recorder widened to open VendorId, audit trail. All verified.

6. [DONE] Seed-persist the default routing policy on server boot. Added
   `apps/api/src/services/seed-routing-policy.ts` (`ensureDefaultRoutingPolicy(store, at)` —
   writes the default only when `getRoutingPolicy()` is null; returns whether it seeded) and
   wired it into `buildDeps` after store creation. Idempotent: restarts and operator-edited
   policies are never clobbered. The editor/preview now always load a concrete versioned policy
   on a fresh DB. 2 new tests (seeds-when-empty, idempotent-never-overwrites), 160 api pass,
   typecheck clean, commit 57eeb05.

*** VENDOR-PLATFORM BACKEND (LUM-0043) IS FULLY COMPLETE — SAFE AUTONOMOUS RUNWAY DRAINED. ***
   Delivered this autonomous run: registry + 3 adapters, resolver, default policy, vendor seed,
   validation, diff, summary, persistence (get/set + validated PUT), live-path routing,
   GET /admin/vendors, GET/PUT/POST-preview /admin/routing-policy, audit trail, recorder widened
   to open VendorId, boot-time seed, operator/dev guide (vendor-platform.md). All verified, all
   committed, nothing pushed.

7. [CORRECTED — was wrongly marked "owner-gated/paused"] Owner direction 2026-07-05: DO NOT pause
   for decisions; take them via gstack review skills and keep shipping (see "Autonomous decision
   protocol" above). CEO-review lens applied: the SCOPE call was ALREADY DECIDED by the earlier
   autoplan (decision-log: "ship ONE paid path capture->transcript->correction->sync->billing,
   correction-trained multilingual positioning"), so it was never a real blocker — logged the
   reaffirmation (decision 65476a5c). Re-triaged the other "gated" items: (b) Bengali benchmark
   needs real audio = build the harness/fixtures scaffold, don't pause; (c)(d) UI = decide taste
   via /design-review and implement; (e) margin deltas = a scoped billing-core follow-up, not a
   stop. NOTHING here is owner-gated; only cost/credit/account issues would be.

8. [DONE] Routed the LLM path (`/recap` + `/chat`) through the resolver (commit 3a0170f). In
   `proxyAi`: resolves `llm.recap`/`llm.chat` via the active policy, attributes all recorder
   `provider:` fields + rate lookup (`llmRates` now takes the routed vendor) to the resolved
   vendor. Usage-event metadata keeps legacy closed `provider` and carries open `vendorId` +
   `capability` (per the UsageEventMetadata schema's own guidance). Closed `ApiCallOperation`
   enum untouched. 2 new tests via an injected capture recorder (store persistence is gated on
   UUID user ids in tests — isPersistableUserId). 162 api tests, typecheck clean. Resolver now
   covers stt.batch + llm.recap + llm.chat on the paid path.

9. [DONE] LUM-0032 Bengali benchmark CORE shipped (commit de1cebf):
   `packages/ai-providers/src/benchmark.ts` — normalizeTranscript (strips Bengali danda ।॥),
   wordTokens/graphemeTokens (Intl.Segmenter so ক+ি = ONE grapheme), editStats (two-row
   Levenshtein with S/D/I counts, honest empty-ref semantics), wer/cer, BenchmarkFixture
   manifest shape (language, codeSwitching, vendorId, latency/cost hooks, audioPath reserved),
   scoreFixture (DER=null placeholder), buildReport (micro-averaged overall + code-switching
   subset + by-vendor), renderReportMarkdown. 15 tests incl. Bengali vowel-sign graphemes and
   code-switch transliteration cases; 41 ai-providers tests, typecheck clean, no new deps.
   Real audio slots in later: the runner just fills `hypothesis` from a vendor call.

10. [DONE] Benchmark runner shipped (commit a915b1e). `parseFixtureManifest` (fixture-indexed
   validation errors) in benchmark.ts + 4 tests (44 total); thin `benchmark-cli.ts` (fs/argv
   only, logic stays unit-tested); `scripts/benchmark/run.mjs` runs the scorer via apps/api's
   tsx (`pnpm --filter @lumen/api exec tsx` — no new toolchain/deps); `--live` exits loudly
   (needs real audio + burns credits) instead of pretending. Sample manifest with 3 synthetic
   fixtures at docs/project/redesign/benchmarks/fixtures.sample.json. ACCEPTANCE VERIFIED:
   `node scripts/benchmark/run.mjs --offline` → report.json/md; code-switch fixture correctly
   shows the worst CER (32.5%) — the exact signal the benchmark exists to surface. When real
   Bengali audio arrives: record vendor hypotheses into a manifest and re-run, zero code changes.

11. [DONE] stt.live access provisioning shipped (commit 3073ecd). `LiveAccessProvisioner` /
   `LiveAccessRequest` / `LiveAccessGrant` capability interfaces in ai-providers (documented as
   token PROVISIONING, client-connects-direct); `SpeechmaticsLiveProvisioner` in apps/api
   registry wrapping the existing minter; `/session/token` resolves the stt.live vendor from
   the active policy, attributes ALL 8 call-log paths to the resolved vendor, mints through the
   capability seam for speechmatics, falls back to the direct minter for any routed vendor
   without a provisioner (grant still issued — no user-facing breakage). 2 attribution tests
   (default→speechmatics, phantom vendor→attributed + 200 via fallback). 44 ai-providers +
   164 api tests, both typecheck clean. RESOLVER NOW COVERS the full AI surface: stt.live,
   stt.batch, llm.recap, llm.chat.

12. [DONE] Speaker-correction cloud sync shipped (commit c2fe061). `SpeakerCorrection` +
   Write/SyncRequest/SyncResponse/Conflict contracts (revision 0 in a conflict = "no such row
   on server"); store port `upsertSpeakerCorrection`/`listSpeakerCorrections` with OCC INSIDE
   the store for per-backend atomicity — memory Map impl + postgres `speaker_correction` table
   (idempotent DDL, create/update split so baseRevision>0 against a missing row CONFLICTS
   instead of silently creating); retry-safety: a re-put whose content matches the server row
   is applied idempotently (lost-ack case). `GET/PUT /sync/speaker-corrections` (auth'd,
   per-user, meetingId filter; partial success — applied + conflicts, 409 when any conflict,
   server state included for rebase). 4 endpoint tests: roundtrip, conflict→409→rebase→rev2,
   idempotent retry, per-user scoping + 401. 24 contracts + 168 api tests, both clean.
   Desktop Rust hookup (read local corrections → PUT, pull on startup) is a later desktop slice.

13. [DONE] Named-speaker profile cloud sync shipped (commit e519622). `NamedSpeaker` contracts
   (embeddingRef nullable — embeddings stay LOCAL for privacy, only the label graph syncs) +
   Write/Sync/Conflict shapes; store port `upsertNamedSpeaker`/`listNamedSpeakers` with the same
   in-store per-row OCC (memory Map + postgres `named_speaker` table, idempotent DDL, create/
   update split, idempotent-retry on content match); `GET/PUT /sync/named-speakers`. 4 endpoint
   tests (roundtrip, conflict→409→rebase→rev2, idempotent retry, per-user scope + 401). 24
   contracts + 172 api tests, both clean. The correction leg's cloud backbone is now COMPLETE
   (corrections + named-speaker graph); desktop Rust push/pull hookup is a later desktop slice.

CORRECTION LEG (paid path) backend COMPLETE: /sync/speaker-corrections + /sync/named-speakers,
both per-row OCC, per-user scoped, retry-safe. Paid path status: capture (stt.live provisioning)
✓, transcript (stt.batch + llm routing) ✓, correction (sync backbone) ✓, sync ✓, billing
(entitlements/usage/Paddle) already built. The backend spine of the ONE paid path is in place.

DESIGN DOC (item 14): docs/project/redesign/vendor-routing-ui-design.md (shaped via /office-hours,
commit 686843e). Grounded finding: dashboard = React 18 + Vite + Tailwind v4 + react-router v7 +
@tanstack/react-table, mature component kit (Card/Button/Badge/PageHeader/StatCard/AdminTable/
Spinner/AdminGuidePanel) + admin-api.ts (adminGet/Post/Put). An existing VendorOpsPage already
covers usage/cost, so routing gets its OWN page (config != usage). Decision logged 71a8e34e.

14. [DONE] Read-only `VendorRoutingPage` shipped (commit f495cdc). apps/dashboard only:
   `admin-api.ts` `fetchVendors()` + local RoutingSummaryRow/AdminVendorsResponse types (mirrored
   so the bundle doesn't pull @lumen/ai-providers); `pages/VendorRoutingPage.tsx` (independent
   fetch w/ AbortController, StatCards for active-vendors/Bengali-routes/inactive-primaries,
   capability-routing AdminTable + vendor-registry AdminTable, loading/error/empty states,
   policyVersion in header); pure `lib/vendor-routing-view.ts` helpers (capabilityLabel,
   vendorStatusTone, vendorName, primaryHealthTone — inactive primary flagged DANGER) + 4 tests;
   nav.ts + App.tsx route + nav.test assertion. Reused the component kit, no new deps. 24
   dashboard tests, typecheck clean. FIRST frontend slice of the redesign landed.

15. [DONE] Vendor-routing EDITOR shipped (commit 500e3fd). apps/dashboard + admin-api only:
   admin-api `fetchRoutingPolicy()`, `previewRoutingPolicy(policy)`, `putRoutingPolicy(policy)`
   (discriminated result — 422 → { ok:false, problems } surfaced inline, not thrown). Editor on
   VendorRoutingPage: "Edit routing" loads the raw policy; per-capability primary becomes a
   Select of `eligiblePrimaryVendors` (active + advertises the capability — client mirror of
   validateRoutingPolicy so no pick can 422); every edit CLEARS the preview so Save is gated on a
   fresh Preview (preview-before-PUT enforced); Preview panel shows previewSummaryLine per change
   (unpriced SKUs / pricing-verification / plans-below-target); Save bumps version once
   (preparePolicyForSave), PUTs, re-fetches; 422 problems render in a rose panel. Fallbacks/
   selectors kept read-only (primary-swap only) to stay bounded. Pure helpers in
   vendor-routing-edit.ts + 5 tests. 29 dashboard tests, typecheck + biome clean. VENDOR-ROUTING
   UI (view + edit) COMPLETE — LUM-0043 is now fully operable from the dashboard.

16. [DONE] `GET /me/paid-path-status` diagnostic shipped (commit f61c289). Contract
   `PaidPathStatus` (userId, planSlug, status, minutesRemaining, aiCreditsRemaining, capabilities[
   key/label/enabled/level/reason]); billing-core `paidPathCapabilities(snapshot, {activeSessions,
   nowMs})` COMPOSES the real gates via a `worst()` combiner (canStartLiveSession for capture,
   checkFeature+canConsumeAiCredits for transcript.batch/ai, checkFeature('cloudSync')+account-live
   probe for correction.sync) so the diagnostic can never drift from actual enforcement; endpoint
   wraps it with active-session count. 6 billing-core tests (healthy/concurrency/minutes/credits/
   feature/expired/inactive) + 3 api tests (pro enabled, no-plan blocked, 401). 24 contracts + 66
   billing + 175 api tests, all typecheck clean. Desktop first-run + support now have one authed
   call for paid-path readiness.

PAID PATH backend spine is COMPLETE + observable end to end: capture (stt.live provisioning) ✓,
transcript (stt.batch + llm routing) ✓, correction (speaker-correction + named-speaker sync) ✓,
sync (per-row OCC) ✓, billing (entitlements/usage/Paddle) ✓, readiness diagnostic ✓. Vendor-routing
UI (view + edit) ✓. Bengali benchmark harness ✓ (awaits real audio). AI loop automation ✓.

17. [DONE] Paid-path e2e regression net shipped (commit e7f4b7b). `apps/api/src/paid-path.e2e.test.ts`
   drives the real app (self-contained harness, throwing Paddle proxy proves the path never calls
   billing) through capture (/session/token) → transcript (/transcribe/batch multipart) →
   correction (PUT /sync/speaker-corrections + /sync/named-speakers) → sync round-trip reads →
   readiness (GET /me/paid-path-status all-enabled) for a Pro user. 176 api tests, typecheck clean.
   The whole spine is now proven to compose end to end, guarded against regression.

18. [DONE] Landing hero + SEO reframed to the wedge (commit 9007bab). apps/landing is React 18 +
   Vite SPA. New `lib/landing-content.ts` (single source: hero eyebrow/headline/subhead/CTAs,
   4 value props, LANDING_META) + `lib/document-head.ts` (pure `buildHeadTags` + DOM `applyDocumentHead`,
   no jsdom dep). HomePage renders the new hero + "Why Lumen" value grid and applies the head on
   mount; index.html title/description reframed + OG/twitter tags added (crawlable baseline). Copy
   states the decided positioning (correction-trained, Bangla + code-switching, cross-device memory,
   managed/private). 5 new tests (content wedge keywords + CTA + meta; head-tag derivation), 9
   landing tests, typecheck + biome clean.

19. [DONE] Landing SEO part 2 shipped (commit 666f858). `lib/structured-data.ts` pure
   `softwareApplicationJsonLd(meta, offers?)` (schema.org SoftwareApplication, `inLanguage: [bn,en]`
   declaring the wedge, optional offers) + `injectJsonLd` DOM helper; HomePage injects on mount.
   Static `public/robots.txt` (allow-all + sitemap pointer) + `public/sitemap.xml` (/ + 4 legal
   routes, valid XML). 2 new tests (valid @context/@type/name/description, offers on/off). 11
   landing tests, typecheck + biome clean.

*** REDESIGN STATUS: the ONE paid path is COMPLETE end to end (capture→transcript→correction→sync→
billing, e2e-proven), the vendor-routing operator UI (view+edit) is COMPLETE, the Bengali benchmark
harness is COMPLETE (awaits real audio), the AI-loop automation is COMPLETE, and the landing wedge +
SEO are COMPLETE. What remains is DESKTOP (Rust) integration — connecting the built cloud backend to
the actual product — which needs the desktop surface. ***

20. [DONE] Desktop Rust correction-sync CLIENT shipped (commit a7567c2). The Tauri crate
   (apps/desktop/src-tauri, bin `lumen`) has a mature blocking-reqwest cloud client
   (cloud/api_client.rs). Added `cloud/sync.rs`: camelCase serde wire types (SpeakerCorrection[
   Write], NamedSpeaker[Write], SyncConflict, generic SyncOutcome), `push_speaker_corrections`/
   `pull_speaker_corrections`/`push_named_speakers`/`pull_named_speakers` against PUT/GET /sync/*,
   and a pure `parse_sync_outcome(status, body)` that treats 200 AND 409 as valid (409 carries
   applied + conflicts for rebase; 401→sign-in; else error). Exposed api_client `bearer_token`/
   `client` as pub(crate). 5 cargo tests (200 applied, 409 conflict-with-server-state, named-speaker
   parse, 401/500 mapping, write serialises baseRevision + omits revision). `cargo test cloud::sync`
   green, cargo-fmt clean. `#![allow(dead_code)]` until wired (client complete, wiring is the UX slice).

21. [DONE — designed, wiring deferred to owner] Investigated the sync↔desktop wiring. Local stores
   exist (`speaker`, `voice_profile`, `voice_profile_identifier` tables) + a 1024-line
   `speaker_engine` with monotonic/Manual-terminal/negative-learning semantics. Merging remote
   corrections in has speaker-relabel data-integrity stakes → NOT a safe unsupervised slice.
   Produced an eng-review design doc (commit 3afc6a8, decision 46cfd886):
   docs/project/redesign/desktop-sync-integration-design.md — full mapping (NamedSpeaker↔voice_profile,
   embeddings stay local; correction↔per-meeting alias re-point), push/pull triggers, offline-queue
   reuse, failure modes, AND three OWNER decisions that gate the code: D1 remote-vs-local Manual
   precedence, D2 409 conflict UX, D3 negative-learning sync scope.

*** AUTONOMOUS RUNWAY DRAINED. Everything substantive in the redesign is COMPLETE: paid path
(capture→transcript→correction→sync→billing, e2e-proven), vendor-routing operator UI (view+edit),
Bengali benchmark harness, AI-loop automation, landing wedge + SEO, and the desktop sync client.
Remaining work is all owner-gated: (1) desktop sync WIRING (needs D1-D3 product/data-integrity
decisions), (2) real Bengali audio for the benchmark, (3) account/infra setup (Supabase, Paddle,
Cloudflare, notification providers). None are cost/credit/account-blocking-NOW, so no interrupt was
sent per the notification policy — surfaced to the owner in-session instead. ***

22. [DONE] D1-D3 + strategic call DECIDED via /plan-ceo-review (owner-delegated) and IMPLEMENTED as
   tested pure reconcile logic (commit ce68c61). D1 last-writer-wins among Manual by timestamp,
   deviceId tie-break, newer un-pushed local wins, recognizer guesses never sync (69e0949c). D2
   silent last-write-wins rebase, no modal (52ff7fd5). D3 whole-label + profiles only, per-line
   detach local (d43cc1a9). Strategic: build now safe-first (28b3950f). `reconcile_named_speaker` /
   `reconcile_speaker_correction` + 5 tests in cloud/sync.rs (10 sync tests total, cargo green).
   Design doc updated with RESOLVED decisions.

23. [BLOCKED — architecture finding, decision cce57be9] Do NOT wire the reconciler into
   voice_profile. The desktop ALREADY has a live cloud-sync system (briefs 0014/0017,
   apps/desktop/src-tauri/src/sync/: push_tick/pull_tick → Turso/libSQL, Supabase-gated, per-table
   cursors + conflict model) that already syncs voice_profile/voice_embedding/voice_profile_identifier/
   meeting/transcript. The new LUM-0025 /sync/* (Postgres, revision-OCC) DUPLICATES this for the
   same tables — two conflict models on one table = corruption. This is LUM-0033 (P0 Todo, "define
   cloud source-of-truth boundaries BEFORE implementation"). See the CRITICAL FINDING in
   docs/project/redesign/desktop-sync-integration-design.md with options A/B/C. Interim call
   (Option B): the desktop correction leg is likely ALREADY cross-device via Turso; keep the new
   /sync/* + reconciler as the future mobile/web path; do not wire into desktop. Reconciler
   (ce68c61) is a harmless pure fn either way.

*** LUM-0033 RESOLVED (CEO review 2026-07-05, decision 9b2ff08e): ONE data plane — Postgres/apps-api
becomes the single content-sync source of truth, retiring Turso via a PHASED, flag-gated,
rollback-safe migration (voice_profile first: dual-write + read-verify behind LUMEN_SYNC_PLANE=
postgres, Turso fallback until verified, then retire). Interim: do NOT wire /sync/* into desktop
Turso tables. New endpoints serve mobile/web now. Full decision + phased plan in the LUM-0033
ticket (now Ready). This unblocks the migration DIRECTION; the migration itself is follow-up
tickets (a)-(d) in LUM-0033, each ≤1-3 days — larger than a single unsupervised heartbeat slice. ***

24. [DONE] Privacy-invariant Rust test (commit 2be8509) — sync push payloads carry only an opaque
   embeddingRef handle, exact-key allow-list, no voiceprint/vector/identifier keys. 11 sync tests.

POSITIONING CORRECTION (owner, 2026-07-05, decision 53c773e8): Lumen is MULTILINGUAL-FIRST —
support the most popular languages with AUTO-DETECT + manual selection; Bengali is a required
first-class language, NOT the identity; code-switching = ANY languages mixed in one session.
Landing hero/value-props/meta/OG + JSON-LD `inLanguage` reframed (commit below); routing `bn`
selector unchanged (a per-language quality route); benchmark sample gained a hi-en code-switch
fixture; NEW TICKET LUM-0051 (P0, Ready) = language auto-detect + manual selection end to end
(language.detect adapter, `auto` contract on batch, meeting language fields, routing tests).
LUM-0051 is a strong candidate next slice. Never re-drift copy to "Bangla-first" — a landing test
now guards the hero against it.

COVERAGE VERIFICATION (owner directive re-affirmed 2026-07-05, decision 2b87adaf): all 7 competitor
apps re-audited against the matrix — PASS after 2 gap tickets: LUM-0052 conversation analytics,
LUM-0053 collaborative annotations. Verified ALREADY BUILT: Granola-style note templates
(summary_custom_template + prompt library) and the full theme system (packages/ui tokens: glass +
8 accents; useTheme: system|midnight|eclipse|daybreak). Deferred ≠ cut — the roadmap now reads:
paid-path spine (DONE) → LUM-0034 phases B-F (IA + Live Meeting/Meetings Library/Speaker Studio/
Automations/Settings surfaces; run /plan-design-review first) → LUM-0051 language auto-detect →
LUM-0035 calendar/integrations → LUM-0045 multi-meeting chat → LUM-0052/0053 → LUM-0046/0047/0048.

DEEP DIVE DONE (owner directive, decision 92e28ce0): competitive-feature-deep-dive.md — 462-line
per-app inventory (small features, UX details, edge cases, exact limits, consent flows) for all 7
apps via 3 parallel research agents, plus an Adopt/Adapt/Skip plan mapping ~45 details onto
LUM-0017/0025/0033/0034/0035/0039/0041/0045/0047/0051/0052/0053. When implementing ANY of those
tickets, read the deep dive's relevant section first — it is the ticket-level UX requirements
source. LUM-0034's Live Meeting surface must include: meeting-detection popup (Granola-style),
capture dial (transcript/audio choice), pause widget, cap warnings, view-old-notes-during-call.

25. [DONE] LUM-0033 migration slice (a) shipped (commit 7c9c7c7). Eng call: dual-write does NOT
   live at the 6 DB write-sites (no HTTP in DbHandle hot paths) — it hooks the ONE clean seam,
   the background push worker (`sync/push_tick.rs`), right after a successful Turso
   `upsert_voice_profile_remote`. Added to cloud/sync.rs: `SyncPlane` + pure `parse_sync_plane`
   (only exact `postgres` opts in; default Turso), `rebase_conflicted_named_speakers` (pure
   last-write-wins rebase per D2 — our content re-sent on the server's revision), and
   `push_named_speakers_lww` (one rebase retry). push_tick shadow-push: gated on the flag,
   skips deleted profiles (no tombstone on the new plane yet), spawn_blocking, best-effort +
   non-fatal (log info/warn), Turso remains primary. `device_id_for_shadow` falls back to a
   constant. 3 new cargo tests (14 sync tests total), cargo check clean, fmt clean. Rollback =
   unset the env var. Next LUM-0033 slices (b) read-verify + (c) cutover remain owner-paced.

26. [DONE via devkit loop 2026-07-06] LUM-0051 first backend slice — batch `auto` language contract
   (commit 3de5980). `deps.languageDetector` (optional) + `FakeLanguageDetector`; `auto` → detect →
   DETECTED language drives resolveVendorChain (detected `bn` → bn selector) + attribution; manual
   honored, detector not called; no detector → fallbackLanguage; response gains declaredLanguage/
   detectedLanguage. 3 tests, 179 api pass. LUM-0051 → In Progress.

27. [DONE via devkit loop 2026-07-06] LUM-0034 phase B — five-surface IA design doc
   (docs/project/redesign/desktop-ia-design.md). Re-IA (not rewrite) into Live Meeting / Meetings
   Library / Speaker Studio / Automations / Settings, each mapped to existing components + deep-dive
   UX + states, with phase C-F build sequence. LUM-0034 → In Progress.

28. [DONE via devkit loop 2026-07-06] LUM-0034 phase C — five-surface nav shell (commit 352e730).
   Sidebar NAV reshaped to Live/Meetings/Speakers/Automations/Settings (exported `NAV_DESTINATIONS`
   for testable IA); kept existing route paths (Live=`/`, Meetings=`/sessions`, Speakers=
   `/voices-library`) + added new-IA aliases (`/live` `/meetings` `/speakers`) + `/automations`
   scaffold page with a designed empty state. No surface internals restyled (phases D-F). 5 files,
   +2 tests (nav IA + Automations render), 361 desktop tests pass, typecheck clean.

29. [DONE via devkit loop 2026-07-06] LUM-0034 phase D — LanguageChip (commit 5a4429b). Existing
   code leverage: desktop already has the transcriptionLanguage setting + picker; the real gap was
   SURFACING the detected language. Added `languageLabel()` (base-tag aware, unknown→upper-case) +
   read-only `LanguageChip` (manual → language; auto → "Auto" then "Auto · <detected>" per the
   Fireflies/deep-dive requirement). +6 tests, 367 desktop pass, typecheck clean. NOTE: the chip is
   built + tested but not yet PLACED on the Live/meeting-detail surface, and the pipeline doesn't
   yet thread `detectedLanguage` (from the LUM-0051 batch response) to the UI — that wiring is the
   next sub-slice.

30. [DONE via devkit loop 2026-07-06] Scope discovery + clean slice. Found the LanguageChip
   placement is BLOCKED: the desktop `meeting` table + `SessionRow` have NO language field, and
   using the global setting as a proxy would mislabel historical meetings → created LUM-0054
   (persist per-meeting declared+detected language; Rust DB + sync + TS — a real feature, not a
   one-turn slice). Instead took the clean on-focus slice: contract-parity test
   (apps/api/src/contract-parity.test.ts, commit 25978a9) — asserts /sync/speaker-corrections,
   /sync/named-speakers, /me/paid-path-status responses round-trip through the published zod
   schemas the desktop Rust client mirrors. 182 api tests pass.

31. [DONE via devkit loop 2026-07-06, commit 9ac2c99] LUM-0054 slice 1 — persisted the per-meeting
   language at the storage layer. Added `declared_language TEXT` + `detected_language TEXT` to the
   `meeting` table (fresh SCHEMA + idempotent `ALTER TABLE` migration) and mirrored them in the
   Turso bootstrap schema per the LUM-0033 plane decision. Added `set_meeting_languages` /
   `meeting_languages` DB accessors + a round-trip unit test (manual selection persists; auto+detected
   both persist; unknown meeting → `(None, None)`). `cargo test` green; lefthook cargo-fmt + typecheck
   + commitlint passed. **Blast radius kept minimal**: the 4 `MeetingRow` SELECT sites and `SessionRow`
   were deliberately NOT touched — surfacing on the read model is slice 2. Decided via /plan-eng-review
   lens (schema-additive, non-owner-gated, columns are nullable so no backfill needed).

32. [DONE via devkit loop 2026-07-06, commit 98bf28c] LUM-0054 slice 2(c) — surfaced the language on
   the read model. Added `declared_language` + `detected_language` (optional, camelCase serde,
   omitted when null) to `MeetingRow` (struct at db/mod.rs:596) and threaded the two columns through
   ALL FOUR query sites: `list_meetings`, `search_meetings` (both the `filtered` CTE inner select
   and the outer `f.` select), `get_meeting`, `list_trashed_meetings` — appended after the `{audio}`
   block as SELECT indices 13/14. Extended the round-trip test to assert `get_meeting` +
   `list_meetings` surface the persisted language. cargo test green single-threaded (118/118 db).
   ⚠️ Discovered a PRE-EXISTING parallel test-isolation bug: 2–3 db tests fail only under default
   parallel `cargo test` (shared process-global sign-in scope via `meeting_list_scope_user_id()`);
   all pass in isolation and with `--test-threads=1`, and one of them fails on committed HEAD too.
   Flagged as a separate task (task_b4d8fb37) — NOT a regression from this slice.

33. [DONE via devkit loop 2026-07-06, commit 41b65f1] LUM-0054 slice 2(a/b) — wired the WRITE sites.
   (a) `declared_language` persisted at record-start from `settings.transcription_language` in
   `ipc/recording.rs::start_recording` (right after `insert_meeting`, warn-on-error so a language
   write can't fail a recording). (b) `detected_language` persisted post-meeting in
   `speechmatics_batch::transcribe_from_json_root` — reused the already-computed `meta_lang`
   (`predominant_language_from_transcript_root`, populated only when the job ran `language:"auto"`),
   reading the existing declared first so the write preserves the user's choice. Dropped the
   `#[allow(dead_code)]` on both DB accessors (now used in prod). Added a Rust test locking the
   preserve-declared behavior. cargo test 119/119 db (single-threaded) + `pnpm --filter @lumen/desktop
   typecheck` green. The full storage→read-model→write path is now live; columns carry real data.

34. [DONE via devkit loop 2026-07-06, commit 789b8ff] LUM-0054 slice 3 — the UI. Added
   `declaredLanguage` / `detectedLanguage` to the `SessionRow` TS type (mirrors the Rust MeetingRow
   serde fields) and placed `<LanguageChip selected={session.declaredLanguage}
   detected={session.detectedLanguage ?? null} />` in the SessionDetail meta row (date · duration ·
   chip), guarded on `session.declaredLanguage` so legacy meetings render nothing. The chip (built
   commit 5a4429b) already renders "Auto · <detected>" / manual label and is token-themed → theme
   parity automatic (no design pass needed). exactOptionalPropertyTypes required `?? null` on the
   detected prop. Desktop typecheck + LanguageChip tests (3) green. **LUM-0054 → In Review**: whole
   storage→read-model→write→UI path shipped; all 3 acceptance criteria met in code, only live-QA
   (real audio, owner-gated per LUM-0032) remains.

35. [DONE via devkit loop 2026-07-06, commit 4001a17] LUM-0054 optional follow-up — Meetings Library
   language filter + card chips. Added a client-side "Language" dropdown to `SessionsList.tsx`
   (populated from the languages actually present; "N of M" count; no-match note) that narrows the
   list without a new query, plus the `<LanguageChip>` on each session card for SessionDetail parity.
   Filter/derivation logic extracted to a pure `lib/sessionLanguageFilter.ts`
   (`availableLanguageCodes` + `filterSessionsByLanguage`) with 7 unit tests (distinct-code
   collection, auto-sentinel/detected handling, case-insensitive matching). Typecheck + tests green.
   LUM-0054's feature surface is now fully built; ticket stays In Review pending live-QA only.

36. [DONE via devkit loop 2026-07-06, commit 653976b] LUM-0034 phase F — first real Automations rule.
   Turned `Automations.tsx` from an empty-state scaffold into a structured surface (Rules / Summary
   templates / Integrations) and wired the first real Rule: an "auto-transcribe after a meeting" switch
   backed by the existing `postMeetingBatchEnabled` setting (Speechmatics-cost caveat preserved in the
   card). Split into a pure props-driven `AutomationsView` (token-themed accessible `role="switch"`,
   renders without `SettingsProvider`) + a thin `AutomationsPage` wrapper wiring `useSettings`
   (save merges the flag). Templates + Integrations sign-posted "Coming soon". Rewrote the test against
   `AutomationsView` (4 tests: structure / state reflection / toggle callback / saving-disabled).
   typecheck + tests green. Cost note: the toggle is user-operated (mirrors the existing Settings
   control) — not flipped by the loop; default stays off.

37. [NEXT] LUM-0034 phase E — Speaker Studio (`/voices-library`). Read
   `docs/project/redesign/desktop-ia-design.md` + the competitive deep-dive's Speaker/voice sections,
   then take ONE bounded build slice. Candidates: (a) a voice-profile summary/overview card for the
   Speaker Studio surface (reuse `useSpeakers` — find the current `/voices-library` page/component and
   the `SpeakerManagementPanel`); (b) a speaker-merge confirmation UX; (c) the sound-clip naming
   affordance. Prefer (a) if a Speaker Studio page shell already exists but is thin — enrich it with a
   real, data-backed card. Reuse existing hooks/components; this is re-IA, not a rewrite. Route: UI
   slice → token/theme parity (midnight/eclipse/daybreak) + component test (extract pure logic to a lib
   if the component is hook-heavy, per the SessionsList/Automations pattern). Verify `pnpm --filter
   @lumen/desktop typecheck` + tests. Non-owner-gated; decide via /plan-design-review + /plan-eng-review
   lens. Owner-gated (do NOT auto-do): real Bengali/code-switch audio, account/infra, external
   integrations (LUM-0046), visual-taste calls. Also open: the LUM-0034 ticket's own phase checklist —
   keep its "phases C–F build remain" note current as surfaces land.

15. [AFTER 14] Vendor-routing EDITOR slice: edit mode on VendorRoutingPage (change primary/
   fallbacks/selectors per capability) → POST /admin/routing-policy/preview panel (show margin
   deltas + missing rate cards) → PUT /admin/routing-policy with optimistic update + validation
   (422) + conflict handling; surface the audit trail. Preview-before-PUT is mandatory (premise 4
   in the design doc). Then: correction-leg desktop Rust hookup (push local corrections/named
   speakers, pull on startup) OR entitlement-leg polish — pick per what's most load-bearing for a
   first paid cohort.
5. Then (skeleton, after live path): dashboard vendor UI (LUM-0037) consuming /admin/vendors.
6. Owner-gated / parallel: LUM-0032 Bengali benchmark (needs real audio).

Deferred by autoplan (do NOT start): mobile (0036), broad integrations (0035), programmatic SEO
(half of 0038), CRM/export (0046), clips (0047), noise (0048). Routing recap/chat through the
resolver is deferred too (10+ hardcoded assemblyai refs, one LLM vendor — low value now).

Quirks: commitlint rejects Capitalized/LUM-#### leading subjects — lead with a lowercase verb.
turbo typecheck (pre-commit) skips *.test.ts — always run `pnpm --filter <pkg> typecheck`.

## Latest loop checkpoint — autonomous session (owner away ~4-5h)

- 2026-07-05 — Claude Fable 5 worked autonomously. NO nested `claude -p` executor was
  spawned (owner asked not to burn credits); the launchd scheduler was UNINSTALLED. Direct
  implementation only.
  - **Vendor platform (LUM-0043) is a feature-complete pure backbone**: capability registry
    + 3 real adapters (batch STT, LLM recap/chat, diarization), resolver, default policy
    (Bengali wedge), vendor seed (9 vendors — honest verified-vs-pending), policy validation,
    policy diff, dashboard summary. Whole-repo `pnpm typecheck` 14/14; `@lumen/ai-providers`
    23 tests + `@lumen/api` provider tests pass.
  - **LUM-0050** (diarization adapter) done: the AI loop autonomously spec-authored it (chose
    `/spec` + Fable); implementation completed. In Review.
  - **Loop tooling**: added `pnpm loop:status` (view activity) + `pnpm loop:go` (live+allow-red,
    manual only); gate-notification dedup; spec-aware guard + design-doc detection +
    spec-turn-stays-In-Progress (so the loop can do spec→implement→review across turns); fixed a
    verification-parser bug (it executed backtick file paths). Launchd removed (no auto burn).
  - **Next (supervised)**: route the live batch handler through the resolver; persist/serve the
    routing policy in signed config; Dashboard Vendor Registry UI (LUM-0037). Detail in the
    LUM-0043 ticket checkpoint.
  - **Resume the loop manually**: run `pnpm loop:status`, then `pnpm loop:go -- --ticket LUM-####`
    on a ticket with runnable `## Verification` commands (set `LUMEN_NOTIFY_EMAIL_CMD` first).

## Latest loop checkpoint — first REAL autonomous turn (LUM-0049) + fixes

- 2026-07-05 — Ran a genuine unattended loop turn end to end and watched it.
  - Created green demo ticket `LUM-0049` (docs). The loop skipped the red In-Progress
    tickets, picked LUM-0049, spawned **Claude** (`claude -p`) which autonomously wrote
    `docs/project/redesign/loop-artifacts.md` (accurate — it read `scripts/ai-loop/` source),
    guards passed, committed `chore(ai-loop): autonomous turn for LUM-0049`, moved the ticket
    to In Review, notified. Commit `1b40466`. First true "agent works on its own" turn.
  - **Two bugs the live run caught and FIXED:** (1) the old `WIP:` commit message failed repo
    commitlint so nothing committed; (2) the runner reported DONE + moved the ticket + sent a
    false "committed" notification anyway. Now uses a Conventional-Commits message, verifies
    HEAD advanced, and on a rejected commit notifies honestly + leaves changes in the tree.
    Also scoped the executor bundle away from runner-owned files (board/handoff).
  - **Email reliability finding (open):** msmtp reads the Gmail app password from the macOS
    Keychain. During the loop run the Keychain read failed once (likely login keychain locked
    during the long executor turn); direct sends work. The local `notifications.log` fallback
    captured the alert (A2 net held) and WhatsApp works. For a reliable UNATTENDED loop, keep
    the login keychain unlocked, or switch msmtp to a 0600 file secret
    (`passwordeval "cat ~/.config/lumen/smtp-pass"`). Owner decision.
  - `pnpm loop:test` → **89 pass**.

## Latest loop checkpoint — LUM-0040 hardening + notifications live

- 2026-07-05 — Claude Fable 5 continued the loop hardening:
  - **Both notification channels now work.** WhatsApp confirmed received by owner. Email
    wired via **msmtp + Gmail SMTP** (app password in macOS Keychain, not on disk); real
    test email delivered (0 msmtp errors). `notify-email.sh` logs locally AND sends real
    email; a send failure never breaks the loop. Setup in `AUTOMATION.md` §6.
  - **New root doc:** `AUTOMATION.md` — full usage guide (modes, commands, safety, notify,
    troubleshooting).
  - **Skip-red-to-green selection:** the loop now advances on green work instead of halting
    when a red ticket sits on top (`pickRunnable`), tracking skipped reds for a starvation
    nudge after N green cycles. NOTE: right now ALL 6 actionable tickets classify red (real
    vendor/UI/infra work), so in `full` mode the loop correctly gates+stops — there is no
    safe green actionable ticket. Mark a docs/fixtures ticket `Ready` to give the loop green work.
  - **Assertion-integrity guard wired** (rejects turns that weaken/delete existing test
    assertions, via `git show base:path` vs worktree).
  - **Classifier fix:** word-boundary matching — "dashboard" no longer matches green keyword
    "board". Regression tests added.
  - New tested libs: `state.mjs` (persistent daily budget + starvation), `guard.mjs`,
    `git.mjs`, `orchestrate.mjs`, `executor.mjs`, `minimatch.mjs`, `policy.mjs`.
    `pnpm loop:test` → **88 pass**. 10 commits this session.
  - **Dedicated per-ticket worktree: deliberately deferred.** A fresh git worktree lacks
    installed deps (node_modules / cargo target), so verification can't run there without an
    expensive per-turn install. The clean-worktree preflight + per-ticket WIP commit already
    provide the isolation value for a solo, review-gated flow. Revisit as a per-ticket BRANCH
    (not worktree) if multi-turn parallelism is needed.

## Latest loop checkpoint — LUM-0040 first live run + fixes

- 2026-07-05 — Ran `node scripts/ai-loop/run.mjs --live` for real (Claude Fable 5).
  - Result: correctly GATED the top ticket LUM-0032 (red) and notified — no autonomous edits,
    zero git mutation on a gate. The live pipeline works.
  - **Critical finding: WhatsApp is NOT linked.** `openclaw message send` returns
    `OutboundDeliveryError: No active WhatsApp Web listener`. The independent email fallback
    (`scripts/ai-loop/notify-email.sh` via `LUMEN_NOTIFY_EMAIL_CMD`) is the ONLY working
    channel. To enable WhatsApp: `openclaw channels login --channel whatsapp`. Doc corrected
    in `openclaw-setup.md`.
  - **Bug fixed: notify shell-injection/breakage.** `sendEmail` ran the fallback via
    `shell:true` with an unquoted subject; real subjects contain `[]()—→` → shell exit 2 (no
    send) and a ticket title with `$()`/backticks could inject. Now runs without a shell;
    regression test added. Verified live: full notification now delivered intact.
  - Added persistent crash-safe daily token budget (`lib/state.mjs`, gitignored
    `loop-runs/loop-state.json`); dedupes retries, stops at `LUMEN_LOOP_DAILY_CAP`.
  - `pnpm loop:test` → **82 pass**. 5 commits landed on this branch (docs + 4 ai-loop).
  - Remaining hardening (not blocking): dedicated per-ticket worktree, wire
    `assertionIntegrityOk` + starvation nudge into run.mjs's live/gate paths.
  - To link WhatsApp OR run a real GREEN turn: set `LUMEN_NOTIFY_EMAIL_CMD`, keep a clean
    tree, `node scripts/ai-loop/run.mjs --live --ticket <green-Ready-ticket>`.

## Latest loop checkpoint — LUM-0040 autonomy policy core (eng-reviewed)

- 2026-07-05 — Claude Fable 5 ran `/office-hours` → `/plan-eng-review` → implement on the
  autonomous-loop plan:
  - Design doc (APPROVED, hardened): `~/.gstack/projects/NumanIbnMazid-lumen/numanibnmazid-redesign-lumen-ai-meeting-platform-design-20260705-125824.md`.
  - Autonomy = runtime mode `full`(default)/`hybrid`/`human`; `full` runs green unattended,
    red/unknown needs `--allow-red-unattended` (off). Fail-closed classifier (unknown→red).
  - Landed `scripts/ai-loop/lib/policy.mjs` + `policy.test.mjs`; backfilled `context.test.mjs`
    and `notify.test.mjs`. `pnpm loop:test` → 42 pass. Biome clean.
  - Executor policy (owner-confirmed 2026-07-05): **Claude-primary** (Claude Code headless /
    `claude -p`, or OpenClaw `claude` ACP harness), with **Fugu-via-OpenClaw and Codex as side
    fallbacks**. Supersedes the earlier Fugu-default assumption in `openclaw-setup.md`. Codex's
    only role elsewhere is gstack's optional review "outside voice" — NOT the loop executor.
  - Next agent: implement the 14 P1/P2 tasks in
    `~/.gstack/projects/NumanIbnMazid-lumen/tasks-eng-review-20260705-131546.jsonl` — start with
    A2 email fallback + clean-worktree/dedicated-worktree, THEN wire `run.mjs` executor spawn
    (Claude primary). Do NOT enable real `--live` agent execution until A2 (notify SPOF) is resolved.
  - Uncommitted: policy core + tests + docs are in the working tree; commit before the loop
    starts mutating files.

## Latest loop checkpoint — LUM-0031 competitive synthesis

- 2026-07-05 — Competitive synthesis moved to `In Review`:
  - Replaced future-ticket placeholders in `competitive-feature-matrix.md` with concrete backlog tickets.
  - Created `LUM-0045` multi-meeting AI chat/search, `LUM-0046` CRM/webhook/export packs, `LUM-0047` clips/shareable moments, and `LUM-0048` audio preprocessing/noise strategy.
  - Updated status board and roadmap ticket range.
  - GitHub mirror sync required for `LUM-0031` and `LUM-0045`-`LUM-0048`.

## Latest loop checkpoint — LUM-0043 vendor platform COMPLETE + runway paused

- 2026-07-05 — Claude Fable 5 closed the vendor-routing backbone end to end (44 session commits,
  whole-repo typecheck green, nothing pushed):
  - Capability registry + 3 real adapters, resolver (`resolveVendorChain`, selectors→primary→
    fallbacks, `bn`↔`bn-BD`), 9-vendor seed + `validateRoutingPolicy`, policy persistence
    (`app_config.routing_policy jsonb`), live batch-STT path routes through the resolver and
    attributes usage to the routed vendor, recorder widened to open `VendorId`.
  - Admin CRUD: `GET /admin/vendors`, `GET /admin/routing-policy`, `PUT /admin/routing-policy`
    (schema + registry validation, audit entry with changed-capability diff). 153 api tests pass.
  - Operator/dev guide: `docs/project/redesign/vendor-platform.md` (incl. how to add a vendor).
  - **Safe autonomous backend runway is now drained.** Everything left is owner-gated:
    (1) SCOPE decision — narrow one paid path vs full surface; (2) LUM-0032 Bengali benchmark
    needs real audio; (3) dashboard vendor UI + desktop themes are visual-taste work;
    (4) billing side-effect preview endpoint needs a capability→vendor SKU mapping.
  - Owner notified 2026-07-05 on WhatsApp + email. **Loop paused (no wakeup scheduled)** — an
    unattended re-fire would only re-discover owner-gated work and burn tokens. Resume on any of
    the four decisions above.

# Lumen 2.0 — AI meeting platform redesign program

**Status:** In Progress  
**Created:** 2026-07-05  
**Branch:** `redesign/lumen-ai-meeting-platform`  
**Primary ticket:** `LUM-0030`  
**Related:** `briefs/0009-app-redesign.md`, `briefs/0025-cloud-monetization-platform.md`, `docs/project/ROADMAP.md`, `docs/project/status-board.md`

## Executive decision

Continue in this monorepo on a dedicated redesign branch instead of creating a new repository.

Why:

- The repo already contains the contracts, billing core, desktop, API, dashboard, landing, docs, and project-management process that the redesign must preserve.
- A new repository would hide cross-app contracts from agents and make cloud/desktop/dashboard drift more likely.
- The right reset is product and architecture re-planning, not losing the existing security/billing/entitlement work.

## Product thesis

Lumen should become a **botless-first, cloud-synced AI meeting memory system** for multilingual knowledge workers and teams, with first-class Bengali support and a professional SaaS control plane.

The wedge is not “another meeting bot.” The wedge is:

1. **Botless capture by default** — desktop-native capture works even when a meeting bot is blocked or awkward.
2. **Bengali + multilingual accuracy as a first-class product requirement** — not a checkbox in a 100-language grid.
3. **Speaker identity that improves with correction** — reassignment trains durable voice memory, including negative examples.
4. **Cloud-synced memory** — meetings, summaries, action items, speakers, and user preferences follow the subscriber across devices.
5. **Professional operator tooling** — vendor routing, plan margins, usage, support exports, audit logs, and launch analytics are designed from day one.

## Competitor synthesis

The seven products should be treated as input, not as a feature checklist. Lumen should selectively combine the strongest patterns:

| Product | Useful patterns to borrow | What Lumen should avoid |
|---|---|---|
| Jamie | Bot-free meeting notes, privacy-forward positioning, simple capture mental model. | Being only a notes generator without deep transcript/speaker repair workflows. |
| Fireflies | Broad integrations, search across meetings, team knowledge base, AI Q&A, CRM/admin orientation. | Heavy bot-only feel and bloated workspace UX for solo users. |
| Fathom | Extremely clear capture/highlight/share flow; CRM workflows for sales users. | Overfitting the whole product to sales calls. |
| tl;dv | Multi-meeting insights, clips, CRM handoff, sales coaching-style extraction. | Making “clips and sales intelligence” the default for every persona. |
| Otter | Real-time transcript, collaboration, action items, enterprise/admin vocabulary. | Generic English-centric meeting notes experience. |
| Granola | Minimal, calm, personal notes augmented by AI; strong taste in lightweight UX. | Being too personal-only for team subscriptions/admin needs. |
| Krisp | Audio quality/noise removal adjacency, calendar/meeting assistant workflow. | Competing head-on in noise cancellation unless we can integrate or match quality. |

## Target product shape

### Desktop app

Primary surfaces:

- **Home / Today** — upcoming meetings, active recording state, recent meetings, quick capture.
- **Live Meeting** — low-latency transcript, waveform/levels, participant/speaker state, mute awareness, notes, highlights, action-item capture.
- **Meetings Library** — search, filters, tags, shared/private state, transcript/summary/action items.
- **Speaker Studio** — speaker profiles, voice matches, reassignment history, “learn from correction,” merge/split speakers, confidence review queue.
- **Automations** — calendar, Zoom/Meet/Teams, Slack/Notion/CRM/export destinations.
- **Settings** — capture devices, transcription language mode, privacy, cloud sync, billing/account, integrations.

Key UX principles:

- Live meeting UI should feel calm like Granola but with Fireflies/Otter-level power one click away.
- Speaker repair must be first-class, not hidden in transcript rows.
- Bengali/multilingual state must be visible: language detected, language confidence, code-switching segments, and fallback vendor route.
- Every destructive/privacy-sensitive action has clear copy and auditability.

### Themes and design system

Redesign all themes, but preserve token-driven implementation.

Required themes:

1. **Midnight** — primary dark theme; deep ink, luminous accent gradients, minimal chrome.
2. **Eclipse** — high-contrast professional dark theme; admin/operator-friendly dashboards.
3. **Daybreak** — bright, warm theme for long reading/editing sessions.

Design tokens must stay under the `--lumen-*` namespace. All new UI work must use tokens, not hard-coded colors.

### Cloud platform

Use the cloud as the authoritative managed SaaS plane:

- Auth, subscriptions, entitlements, plan revisions, usage ledger, provider routing, signed config, audit logs.
- Provider keys never reach desktop/mobile clients.
- Desktop/mobile clients receive signed entitlements and short-lived capability tokens.
- Cloud sync is user-visible, reliable, and conflict-aware.

### Admin dashboard

Redesign as an operator console, not a demo dashboard:

- Users/accounts/subscriptions/entitlements.
- Usage, COGS, margins, quota pressure, anomaly alerts.
- Vendor rate cards, routing rules, experiments, fallbacks, language coverage.
- Support tools: transcript/sync diagnostics export, refund/billing state, user audit trail.
- Content/landing configuration: pricing copy, comparison pages, SEO pages, legal versioning.

### Landing + marketing

Landing should support global subscription purchase and SEO-led acquisition:

- Core pages: homepage, pricing, downloads, security/privacy, languages, integrations, comparison pages, Bengali AI transcription page, AI meeting notes page, speaker diarization page.
- Programmatic SEO plan: language pages + integration pages + competitor alternative pages, but only publish pages with honest differentiation.
- Conversion path: website → checkout → auth → desktop download/onboarding → first meeting success.

### Mobile/tablet roadmap

Do not start mobile as the first implementation slice. Design contracts now, build later.

Recommended sequence:

1. Ship desktop + cloud sync + responsive dashboard/landing.
2. Build mobile companion for reading/searching/sharing meetings, notifications, and light notes.
3. Add mobile recording only after legal/OS capture constraints are fully understood per platform.

## Speech/vendor strategy

Do not choose a final speech vendor from marketing claims. Build a benchmark harness first.

Short-term recommendation:

- Keep existing Speechmatics and AssemblyAI wiring behind the managed provider abstraction.
- Add a vendor benchmark harness with curated Bengali, English, code-switching, noisy audio, multi-speaker, and long-meeting fixtures.
- Evaluate at least Speechmatics, AssemblyAI, Deepgram, Gladia, Soniox, Google, and Azure for the same inputs.
- Pick primary/fallback routes per use case:
  - live low-latency transcription;
  - batch high-accuracy transcript repair;
  - diarization;
  - language detection/code-switching;
  - summary/action extraction.

Decision criteria:

| Dimension | Minimum bar |
|---|---|
| Bengali support | Must handle Bengali speech, not only Bengali script in docs. |
| Multilingual/code-switching | Must handle English+Bengali mixed meetings without forcing one language. |
| Latency | Partial transcript target under 1.5s, finalization under 3s in normal network conditions. |
| Accuracy | Measured WER/CER on Lumen fixtures, not vendor examples. |
| Speaker quality | DER/JER measured; correction UX must reduce repeated mistakes. |
| Cost | Per-hour COGS must preserve target margins at expected monthly usage. |
| Privacy | Clear retention controls, DPA/subprocessor story, opt-out from training. |
| Operations | Usage APIs, error codes, observability, retry/fallback behavior. |

## Vendor routing architecture

Vendors must be modular, dashboard-configurable, hot-swappable, and multi-vendor-per-capability, with automatic propagation of all side effects (pricing pull, COGS recompute, margin preview, plan-pricing flags, entitlement/quota remap, usage accounting, dashboard reflection, canary rollout, audit).

User flows bind to capabilities (e.g. `stt.live`, `stt.batch`, `diarization`, `llm.recap`), never to a concrete vendor. A dashboard-owned routing policy selects primary/fallback vendors per capability with language/plan/region/experiment selectors. See `docs/project/redesign/vendor-routing-architecture.md` and `LUM-0043`.

## Speaker identity strategy

Use a hybrid model:

1. Vendor diarization for turn boundaries and initial speaker labels.
2. Local/cloud-managed voice embeddings for durable speaker identity.
3. User correction creates positive and negative training examples.
4. Reassignment is auditable and reversible.
5. Speaker profiles sync across user devices, but raw voice artifacts are encrypted and access-controlled.

Required capabilities:

- Reassign speaker for one segment, future segments, or all similar segments.
- Merge/split speakers.
- “Do not match this voice to this person again” negative learning.
- Confidence indicators and review queue.
- Per-workspace voice library with privacy controls.

## Database and sync direction

Recommended direction:

- **Local:** SQLite + SQLCipher remains the offline cache and recording-time write target.
- **Cloud:** Supabase Postgres remains the primary control plane. Meeting-data sync should move toward Postgres-backed cloud source of truth behind `apps/api`, not direct arbitrary client writes.
- **Storage:** encrypted media/artifact blobs can live in object storage; metadata stays in Postgres.
- **Realtime:** sync status and lightweight collaboration can use server-mediated realtime events; do not expose privileged tables directly to clients.

Why not “new database from scratch” immediately:

- The existing cloud monetization brief has already locked safe trust boundaries.
- Supabase Auth/Postgres/RLS is sufficient for early SaaS scale and fastest to ship.
- A premature migration to a more complex stack would slow the product reset without improving the user-facing redesign.

## Payment gateway recommendation

Keep **Paddle as the default Merchant of Record** for global subscriptions from Bangladesh.

Rationale:

- The existing Lumen plan already assumes Paddle.
- Merchant-of-Record handling reduces tax/VAT/GST burden for a solo/small team selling globally.
- Stripe should be revisited only if a supported business entity/country setup is available and the tax/compliance overhead is acceptable.
- Lemon Squeezy can remain a backup MoR candidate, but switching now creates more work than value unless Paddle blocks onboarding or payouts.

## Project management choice

Use **GitHub Issues + GitHub Projects v2 + repo-local tickets**.

Reasoning:

- Free enough for this project.
- Best automation surface for PRs, branches, commits, Actions, and `gh` CLI.
- Keeps issue state close to code and docs so AI agents can update it.
- Avoids introducing Jira/Asana/Trello permissions, billing, and API complexity.

Repo-local tickets remain mandatory in `docs/project/tickets/`. GitHub Issues/Projects can mirror them for external visibility and automation.

## AI Loop Engineering operating model

The redesign must be built as resumable loops, not one giant agent session.

Loop unit:

1. Pick one ticket.
2. Read `AGENTS.md`, project docs, ticket, and latest handoff.
3. Implement or review only that ticket’s scope.
4. Run verification.
5. Update ticket, status board, and handoff.
6. Commit/push/PR when ready.
7. Notify the owner only for real blockers.

Token-limit safety:

- Every loop writes state to `docs/project/redesign/agent-handoff.md` before expensive work and after every meaningful milestone.
- Tickets include exact files, acceptance criteria, verification commands, and remaining work.
- Do not rely on conversation history as the only state store.

Credit-limit safety:

- Agents cannot bypass provider credit limits. The loop runner should detect rate/credit-limit exits, record the blocker, and schedule a retry after the provider reset window if known.
- If reset timing is unknown, notify the owner with exact provider/model/session details.

Human notification policy:

- Email is preferred first because it is easy to implement safely with a transactional email provider.
- WhatsApp requires a WhatsApp Business/Twilio/Meta setup and should be configured only with secrets in the deployment environment, never in the repo.
- All notifications must include: repo, branch, ticket id, blocker, exact requested action, and safe retry command.

## Phased execution plan

### Phase 0 — Program setup and research

Tickets: `LUM-0030`, `LUM-0031`, `LUM-0032`, `LUM-0040`

Deliverables:

- Redesign program plan.
- Competitor/vendor/payment/loop-engineering research.
- Ticket map and status board.
- Agent handoff protocol.

### Phase 1 — Product/design foundation

Tickets: `LUM-0034`, `LUM-0037`, `LUM-0038`

Deliverables:

- Final information architecture.
- Design tokens/themes.
- Desktop/dashboard/landing mock implementation skeletons.
- Design QA baseline.

### Phase 2 — Speech quality foundation

Tickets: `LUM-0032`, `LUM-0042`

Deliverables:

- Vendor benchmark harness.
- Bengali/code-switching/speaker fixtures.
- Provider routing decision doc.
- Speaker Studio data model and correction loop.

### Phase 3 — Cloud sync and subscription productization

Tickets: `LUM-0033`, `LUM-0039`, `LUM-0041`

Deliverables:

- Cloud sync architecture update.
- Payment/account lifecycle review.
- Privacy/security/compliance checkpoints.

### Phase 4 — Integrations and automations

Tickets: `LUM-0035`, `LUM-0036`, `LUM-0040`

Deliverables:

- Calendar integrations.
- Zoom/Meet/Teams integration strategy and API limits.
- Loop runner prototype and notification setup docs.
- Mobile/tablet technical plan.

### Phase 5 — QA, ship, and launch

Tickets: existing `LUM-0021`, `LUM-0022`, plus follow-up tickets created from implementation.

Deliverables:

- QA evidence.
- Security review.
- Performance/design review.
- PR and deployment workflow.

## Non-negotiables

- No vendor API keys in desktop/mobile clients.
- No UI color outside `--lumen-*` tokens.
- Every non-trivial code change has a ticket and status-board update.
- Every speech/vendor decision is benchmark-backed.
- Every cloud data shape starts in `packages/shared-contracts`.
- Every billing/economics decision flows through `packages/billing-core`.
- Every loop is resumable from docs and tickets without relying on chat history.

---

## /autoplan review (2026-07-05, autonomous — owner delegated)

Ran CEO + Eng + Design + DX review with a consolidated Codex outside voice. Both models
converged. Decisions auto-made per the 6 principles; scope-cut flagged as a USER CHALLENGE
(owner's "redesign everything" direction is preserved as default — override on return).

### Cross-model consensus (Claude + Codex CONFIRMED)
- **Reframe (positioning):** the wedge is "correction-trained multilingual meeting memory,"
  with Bengali as the proof point — not "Bengali transcription." Sharper, defensible.
- **Architecture is sound but at risk of "control-plane theater":** the vendor platform
  (registry + dashboard-owned policy + adapters + billing preview) is the right primitive,
  but it is DECORATIVE until the live request path uses the resolver. Wire it immediately.
- **Biggest risk is NOT architecture — it's unproven Bengali/speaker advantage.** Routing
  optimizes hypothetical margin/coverage while real WER/DER/latency/cost are unmeasured
  (LUM-0032 has not run).

### USER CHALLENGE — hard scope cut (both models; owner decides on return)
Owner said "redesign everything (desktop, dashboard, landing, mobile, payments, integrations)."
Both models recommend shipping ONE paid path first and DEFERRING the rest:
- **Ship:** desktop capture → transcript/summary → speaker correction → cloud sync → billing entitlement.
- **Defer:** mobile (LUM-0036), broad meeting integrations (LUM-0035), programmatic SEO +
  competitor pages (part of LUM-0038), CRM/export packs (LUM-0046), clips (LUM-0047),
  heavy admin-console polish (keep LUM-0037 skeleton-only for now).
- **Cost if wrong:** if the owner's broad direction was right, we lose parallelism — but the
  models judge the bigger risk is boiling the ocean before proving the wedge.

### Reversed decision (mine, this session)
I earlier deferred "route the live batch handler through the resolver" as too risky to do
unattended. Codex + this review make it the **#1 next slice** — the platform is worthless
until production traffic exercises it. Correct call: do it SUPERVISED (in-session, with the
`@lumen/api` test suite), not via the unattended loop. Decision reversed.

### Prioritized plan for remaining work
1. **Route the live batch-transcription handler through `resolveAdapter`** (LUM-0043 finish) —
   makes the platform real; attribute usage to the resolved vendorId. Verify: `@lumen/api` tests.
2. **Persist/serve the `VendorRoutingPolicy`** in the signed managed-config snapshot (store + endpoint).
3. **Harden the ONE paid path** (capture → transcript → correction → sync → entitlement) — shippable core.
4. **LUM-0032 Bengali benchmark** (owner-gated: needs real audio) — blocks positioning/pricing/default
   routing/language-confidence UI; runs in PARALLEL with 1-3, does not block plumbing.
5. **Skeleton** desktop themes (LUM-0034) + dashboard vendor view (LUM-0037) — after the live path.
6. **Deferred:** LUM-0036, 0035, 0046, 0047, 0048, programmatic-SEO half of 0038.

### DX + Design notes
- AI loop DX (LUM-0040) is strong (status/notify/spec-aware). Vendor API is clean/capability-based.
- Desktop themes (Midnight/Eclipse/Daybreak, token-driven) sound — but skeleton-first; language-confidence
  UI must wait for measured LUM-0032 data.
- Dashboard vendor UI: backend helpers exist (`summarizeRouting`, `validateRoutingPolicy`); build the UI
  against real operational needs after the live path + config persistence, not imagined knobs.

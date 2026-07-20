# Lumen whole-project roadmap

**Updated:** 2026-07-05  
**Primary program:** Lumen 2.0 AI meeting platform redesign + cloud monetization hardening  
**Canonical ticket board:** [status-board.md](./status-board.md)

## Product direction

Lumen is moving from a BYOK local-first desktop app to a managed SaaS while preserving local recording, encrypted media, and smooth desktop UX. The cloud platform owns vendor secrets, metering, billing, entitlements, managed config, admin operations, and checkout/account flows. The desktop consumes signed entitlements/config, remains responsive during long meetings, and must provide high-quality transcription, speaker identification, cloud sync, and intuitive UX.

## Roadmap phases

### Phase A — SaaS trust boundary and billing correctness

**Objective:** Make the managed cloud platform safe to operate in production.

**Tickets:** LUM-0001 through LUM-0008, LUM-0020, LUM-0021  
**Status:** Mostly Done; launch QA remains.

Key outcomes:

- production auth fails closed;
- entitlements/config are signed and verifiable;
- suspended/deleted users are blocked;
- quota/concurrency are enforced server-side;
- usage ingest is idempotent and durable;
- Paddle webhook/checkout/account flows are safe enough for beta;
- vendor keys stay server-side.

### Phase B — Managed desktop integration and user onboarding

**Objective:** Make the desktop SaaS flow clear, smooth, and consistent.

**Tickets:** LUM-0007, LUM-0009 through LUM-0011, LUM-0016, LUM-0018, LUM-0019  
**Status:** In Progress.

Key outcomes:

- first-run sign-in/trial path is not a dead end;
- managed config shown in UI is exactly what runtime uses;
- BYOK fields are hidden/ignored in managed release builds;
- cloud sync feedback is reliable;
- recording/start/stop/transcription remains responsive;
- UX uses Lumen design tokens consistently.

### Phase C — Dashboard and landing completeness

**Objective:** Make operator and customer web apps complete enough for paid users.

**Tickets:** LUM-0012 through LUM-0015, LUM-0022  
**Status:** In Progress.

Key outcomes:

- admin user management is complete and searchable;
- dashboard data loading is cancellable and scalable;
- landing checkout has explicit auth modes and OAuth;
- existing subscribers change plans through the billing portal/subscription flow;
- launch/legal/runbook docs match production behavior.

### Phase D — Transcription and speaker-quality hardening

**Objective:** Improve core product quality: transcription accuracy, speaker identity, latency, and UX.

**Tickets:** LUM-0017, LUM-0018, LUM-0019, LUM-0023  
**Status:** In Progress / Todo.

Key outcomes:

- speaker identification has measurable regression tests and manual repair UX;
- managed speaker thresholds are applied and visible;
- long-session performance remains smooth;
- problematic transcript/speaker scenarios become test fixtures.

### Phase E — Release readiness and operations

**Objective:** Prepare the system for beta/production launch.

**Tickets:** LUM-0020 through LUM-0024  
**Status:** Todo / In Progress.

Key outcomes:

- launch checklist is executable;
- observability and diagnostics cover key cloud/desktop paths;
- CI verifies affected apps;
- support runbooks exist for auth, billing, usage, transcription, and sync incidents.

### Phase F — Lumen 2.0 AI meeting platform redesign

**Objective:** Redesign the product from strategy through ship using the gstack loop, with durable tickets and agent handoff so work can continue across AI models/providers.

**Tickets:** LUM-0030 through LUM-0048
**Status:** In Progress / Todo.

Key outcomes:

- competitive research from Jamie, Fireflies, Fathom, tl;dv, Otter, Granola, Krisp, and adjacent products is converted into Lumen-specific product decisions;
- desktop, dashboard, landing, themes, integrations, mobile strategy, and admin/operator tooling are redesigned coherently;
- Bengali and multilingual speech quality are benchmarked before final vendor selection;
- cloud sync, payment, privacy, security, and project automation are reviewed before implementation;
- AI Loop Engineering makes each work unit resumable by another agent after token/model/provider switches;
- vendors are dashboard-configurable and hot-swappable per capability, with automatic pricing/COGS/margin/plan/usage side-effect propagation (`LUM-0043`).

## Current priority order

1. Stabilize the Lumen 2.0 redesign command center and handoff (`LUM-0030`).
2. Complete competitive/product synthesis and speech vendor benchmark planning (`LUM-0031`, `LUM-0032`).
3. Maintain the completed recap/template/Assistant redesign and expand its production-quality evidence program (`LUM-0114` done; `LUM-0115` follow-up).
4. Lock the remaining desktop UI/theme redesign and dashboard/landing IA before broad implementation (`LUM-0034`, `LUM-0037`, `LUM-0038`).
5. Review cloud sync, payment, privacy/security, and loop automation choices (`LUM-0033`, `LUM-0039`, `LUM-0040`, `LUM-0041`).
6. Continue launch QA and observability hardening for existing managed cloud flows (`LUM-0021`, `LUM-0022`).

## Maintenance rules

- Update this roadmap when phases, priorities, or scope change.
- Every roadmap item must map to tickets.
- Tickets are the source of truth for implementation status; this roadmap is the executive view.

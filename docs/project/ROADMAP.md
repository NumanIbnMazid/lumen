# Lumen whole-project roadmap

**Updated:** 2026-06-27  
**Primary program:** Cloud monetization platform + desktop quality hardening  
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

## Current priority order

1. Complete launch QA and smoke scripts for managed cloud flows (`LUM-0021`).
2. Finish full first-run trial activation inside desktop, not only route-to-sign-in (`LUM-0010`).
3. Add high-signal transcription/speaker QA fixtures (`LUM-0017`, `LUM-0018`).
4. Improve dashboard scalability beyond current pagination/cancellation baseline (`LUM-0013`).
5. Add observability/diagnostics dashboards and support export (`LUM-0022`).

## Maintenance rules

- Update this roadmap when phases, priorities, or scope change.
- Every roadmap item must map to tickets.
- Tickets are the source of truth for implementation status; this roadmap is the executive view.

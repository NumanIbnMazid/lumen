# Design doc: desktop speaker-sync integration (LUM-0025, correction leg)

Shaped via engineering-review rigor (autonomous, owner away). The cloud sync CLIENT is done +
tested (`apps/desktop/src-tauri/src/cloud/sync.rs`, commit a7567c2). This doc specs how it wires
into the desktop's local speaker model — the step that makes the correction leg real in the
product.

## ⚠️ CRITICAL FINDING (2026-07-05, decision cce57be9) — do NOT wire yet

While scoping the DB wiring (item 23) I found the desktop **already has a live cloud-sync
system** (briefs 0014/0017, `apps/desktop/src-tauri/src/sync/`): `push_tick`/`pull_tick` against a
**Turso/libSQL** remote, Supabase-auth-gated (`LUMEN_CLOUD_SYNC_URL`), with per-table cursors,
dependency ordering, tombstones, and a conflict model (`row_version` + `sync_state`). Its push
order already includes **`voice_profile`, `voice_embedding`, `voice_profile_identifier`,
`meeting`, `transcript_document`, `summary`**.

So the new LUM-0025 `/sync/*` endpoints I built (apps/api, **Postgres**, `revision`-OCC) are a
**second, parallel sync path for tables the desktop already syncs via Turso.** Wiring
`pull_named_speakers()` into `voice_profile` would have two systems with different conflict models
writing the same rows → data corruption. Implication: **the correction leg is likely ALREADY
cross-device on desktop** via the existing Turso sync; my `/sync/*` backend may be redundant for
desktop (its real value is a future mobile/web client that has no Turso replica).

This is precisely **LUM-0033** ("Cloud sync and data platform reset", P0, Todo): *"Review local
SQLite/Turso/Supabase split. Define cloud source-of-truth boundaries and sync conflict model.
Update shared contracts BEFORE implementation."* That boundary is unresolved, so the wiring is
blocked on it.

### Options (LUM-0033 — needs the owner; large + data-integrity stakes)
- **A (recommended long-term): one data plane.** Migrate desktop content sync onto the redesign's
  Postgres/apps-api control plane; retire Turso. Coherent with the redesign's unified-control-plane
  thesis, but a large migration with a data-move + rollback plan (LUM-0033's stated non-goal is a
  destructive migration without rollback).
- **B (recommended interim): clean two-plane boundary.** Turso keeps content sync
  (meetings/transcripts/voice profiles); Postgres owns the control plane (entitlements, usage,
  billing, vendor routing). Then the LUM-0025 `/sync/*` endpoints are **desktop-redundant** →
  repurpose them as the **mobile/web** cross-client path (no Turso there), and do NOT wire them
  into the desktop. Lowest risk; ships nothing that collides.
- **C: retire LUM-0025 `/sync/*`.** If Turso is the sole content-sync path for all clients, the new
  endpoints are dead code; keep only if mobile/web is imminent.

**Interim autonomous call:** treat the desktop correction leg as ALREADY served by Turso; keep the
`/sync/*` endpoints + reconciler as the mobile/web path (Option B), and do NOT wire them into the
desktop until LUM-0033 picks A vs B. The reconciler (commit ce68c61) is a harmless pure function
either way. Full LUM-0033 reset is owner-gated (P0, explicit "define before implementing").

---

The wiring notes below are RETAINED for reference but are BLOCKED by the finding above.

## The two sides

**Cloud (built, LUM-0025):**
- `SpeakerCorrection` — `id, meetingId, segmentRef, fromLabel→toLabel, namedSpeakerId?, correctedAt, deviceId, revision`. Per-meeting label re-point.
- `NamedSpeaker` — `id, displayName, embeddingRef?, createdAt, updatedAt, deviceId, revision`. Cross-meeting label graph. **`embeddingRef` is an opaque local handle — voice embeddings never leave the device.**
- Per-row OCC: writes declare `baseRevision`; 200 applies, 409 returns server state to rebase.

**Local (desktop, existing):**
- Table `speaker` (per meeting; `speaker_label`, `voice_profile_id?`) — the per-meeting attribution.
- Table `voice_profile` (cross-meeting) + `voice_profile_identifier` (voiceprints) — the identity/enrollment store. Voiceprints stay local.
- `speaker_engine::SpeakerEngine` (per-meeting, in-memory): alias graph with **monotonic priority** (priority only moves up), **`Manual` is terminal** (recognizer can never rename a user-set label), negative learning via `correction_detached`.

## Mapping

| Cloud | Local | Notes |
|-------|-------|-------|
| `NamedSpeaker.id` | `voice_profile.id` | Same uuid space; the label graph syncs. |
| `NamedSpeaker.displayName` | `voice_profile` display name | The synced field. |
| `NamedSpeaker.embeddingRef` | `voice_profile_identifier` (LOCAL) | Never synced; ref only, embeddings stay on device. |
| `SpeakerCorrection` | per-meeting `speaker` alias re-point + engine `Manual` assertion | A synced correction replays as a Manual rename. |

## Data flow

```
  RENAME (user) ──> engine Manual assertion ──> persist speaker/voice_profile
                                            └──> enqueue sync_state(pending_push)   [PUSH]
  BOOT / sign-in ──> refresh_platform_cache ──> sync::pull_* ──> reconcile by id+revision  [PULL]
  PUSH drain ──────> sync::push_* ─── 200 ─────> store server revision
                                  └── 409 ──────> REBASE (see decision D1)
```

- **Push triggers:** a Manual rename or a per-line correction (engine emits the effect today). Enqueue into the existing `ipc/sync_queue.rs` `sync_state` rows (add `speaker_correction` / `named_speaker` kinds) so push is offline-safe + retryable — do NOT push inline on the hot path.
- **Pull trigger:** `cloud/api_client.rs::refresh_platform_cache` (already called on boot/sign-in). Add best-effort `sync::pull_speaker_corrections(None)` + `pull_named_speakers()`, non-fatal on error, reconcile into `voice_profile` / `speaker` by `id` + `revision` (apply when remote `revision` > local last-synced).

## Decisions — RESOLVED 2026-07-05 (owner-delegated, decided via /plan-ceo-review)

**D1 — Precedence [RESOLVED].** Last-writer-wins among **Manual** assertions, compared by
`correctedAt`/`updatedAt` with `deviceId` as a deterministic tie-break. A newer un-pushed local
Manual edit wins over an older remote one. Recognizer guesses never sync, so only user-set Manual
labels ever cross the device boundary. Implemented + tested as pure `reconcile_named_speaker` /
`reconcile_speaker_correction` (`cloud/sync.rs`, commit ce68c61). Decision 69e0949c.

**D2 — 409 UX [RESOLVED].** Silent last-write-wins rebase, logged for diagnostics, **no blocking
modal in v1** (label re-correction is cheap; matches cloud-sync-v2 posture). Decision 52ff7fd5.

**D3 — Negative-learning [RESOLVED].** v1 syncs **whole-label renames + named-speaker profiles
only**; per-line `correction_detached` stays device-local, revisit later. Decision d43cc1a9.

**Strategic [RESOLVED].** Build now, safe-first: ship the tested reconcile logic + pull-into-profile-
store (no live-engine mutation) before push-on-rename conflict UX. Decision 28b3950f.

## Bounded slices (once D1–D3 are decided)

1. **Pull-on-boot (read-only, lowest risk):** wire `pull_*` into `refresh_platform_cache`, upsert
   `voice_profile` display names by id+revision, log counts, non-fatal. No engine mutation of live
   meetings. This is the one slice that could be *nearly* autonomous — but even the upsert needs D1
   (what if a local Manual name differs from the pulled one?).
2. **Push-on-rename:** enqueue on Manual assertion; drain via sync_queue; store returned revision.
3. **Conflict handling:** apply D1/D2 on 409.

## Failure modes (eng-review)

- Pull fails on boot → non-fatal, app works offline (corrections already local).
- Push 401 (signed out) → leave `pending_push`, drain after sign-in (queue already does this).
- Embedding never in a sync payload (privacy invariant — assert in a test).
- Clock skew on `correctedAt`/`updatedAt` for D1 last-writer-wins → tie-break on `deviceId` for determinism.

## Status

DONE_WITH_CONCERNS — integration designed; **D1–D3 are owner/product decisions with speaker-
relabel data-integrity stakes and must be answered before the wiring code lands.** The cloud client
and API backend are complete and tested; this is the last mile and it is deliberately not
auto-implemented. Autonomous redesign runway is otherwise drained (paid path, operator UI, landing,
benchmark, AI loop all complete); remaining work is this product/UX wiring, real Bengali audio, and
account/infra setup — all owner-gated.

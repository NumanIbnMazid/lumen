# Design doc: desktop speaker-sync integration (LUM-0025, correction leg)

Shaped via engineering-review rigor (autonomous, owner away). The cloud sync CLIENT is done +
tested (`apps/desktop/src-tauri/src/cloud/sync.rs`, commit a7567c2). This doc specs how it wires
into the desktop's local speaker model — the step that makes the correction leg real in the
product. It is a design doc, not code: the wiring touches a 1024-line identity engine with
data-integrity stakes, so the merge-precedence rules must be decided before code lands.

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

## Decisions that gate the wiring (OWNER / product — data integrity)

**D1 — Precedence: does a remote rename override a local `Manual` label?**
The engine treats `Manual` as terminal on-device. Cross-device, a newer remote Manual rename is
also user intent. Proposed: **last-writer-by `correctedAt`/`updatedAt` wins among Manual assertions**;
a remote *recognizer* guess never overrides a local Manual (it can't cross the device boundary as
non-Manual anyway, since only corrections sync). Needs an explicit owner call — getting it wrong
silently relabels speakers.

**D2 — Conflict UX on 409.** Silent last-write-wins rebase, or surface "this speaker was renamed on
another device" to the user? Proposed: silent for the label graph (low stakes, cheap to re-correct),
consistent with the cloud-sync-v2 last-write-wins posture. Owner/product call.

**D3 — Negative-learning interaction.** A `correction_detached` (per-line "only some lines were
this speaker") has no cloud representation yet — the sync model is whole-label. Proposed: sync only
whole-label renames + named-speaker profiles in v1; leave per-line detach local-only. Revisit if
cross-device per-line fidelity is needed.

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

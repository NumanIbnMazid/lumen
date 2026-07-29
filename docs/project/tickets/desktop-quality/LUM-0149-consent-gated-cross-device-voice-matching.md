# LUM-0149 — Cross-device voice matching: default OFF, consent-gated, user-reachable

**Status:** In Progress
**Track:** desktop-quality
**Priority:** P0
**Owner:** Unassigned
**Created:** 2026-07-28
**Updated:** 2026-07-29
**Issue:** #190
**Related:** LUM-0078, LUM-0079, LUM-0122, LUM-0145, **LUM-0155**, decision 0002

> **2026-07-29 — the three blockers that made this unshippable are now fixed in
> [LUM-0155](./LUM-0155-voiceprint-consent-copy-erasure-and-name-scoping.md).**
> Read that ticket before re-auditing anything here. In short: the pinned consent
> copy was false about `voice_profile_identifier` (resolved by narrowing the CODE,
> so the copy is byte-identical and **no re-consent is owed**); withdrawal did not
> delete pushed prints and silently skipped its second statement on any failure;
> and `voice_profile.name` pushed unscoped on the primary Turso plane while the
> identical field was scoped on the off-by-default shadow plane.
>
> **One claim in this ticket must be read narrowly.** "Voices/names of other people
> never leave the device" is **still not true**: `transcript_document.content` is
> gzipped-but-unencrypted JSON that carries speaker `name` and
> `pending_speechmatics_identifiers`, and pushes with no consent scoping at all.
> Measured on the owner's DB: 183 named speakers, 1 non-empty vendor print.

## Problem

The owner decided how cross-device voice matching must work:

> "Cross device voice matching could be like this for safety and privacy
> purposes - by default it will off. User can enable it and is so then it will
> sync those data to cloud database and then sync, so it needs to provide user
> enough details about the feature and also the privacy concern and get
> approval."

Recorded as **decision 0002**. Auditing the code against that decision found the
consent machinery is **mostly already built** (LUM-0078/0079/0122) and is
genuinely good — but it had **two bypasses around it** and **one gap in front of
it**.

### The consent model that already exists (verified, keep it)

`voiceprint_egress_scope` (`crypto/voiceprint_key.rs:64`) is the real gate for
sealed-embedding egress. It returns at most **one** profile id and requires
**all** of:

1. the dark env flag `LUMEN_VOICEPRINT_SYNC`,
2. an **active consent record** for the user (`voiceprint_sync_consent`),
3. the **self-profile marker** (`app_meta.self_voice_profile_id`), profile alive.

Third-party profiles are unreachable **by construction** — it returns a single
id, never a list to filter. The consent record carries `consent_version`,
`consent_text_sha256`, `app_version` and `granted_at`, satisfying Art. 7(1)
demonstrability, and a pinned SHA-256 test fails on any byte change to the copy.
Withdrawal (Art. 7(3)) is a first-class path with a durable remote-wipe outbox.

**This meets the owner's bar.** It should not be rebuilt.

### Bypass 1 — vendor speaker prints (fixed here)

`voice_profile_identifier_row_for_cloud_push` took **no egress scope** and
pushed `voice_profile_identifier.identifier` to Turso as plaintext `TEXT`, for
**every** profile including third parties. This routed around the entire consent
path that guards the sealed embedding on the sibling column.

### Bypass 2 — third-party display names (fixed here)

`cloud::sync::push_named_speakers` PUT speaker **display names** to
`/sync/named-speakers` with no consent scoping. For a third-party profile that
is another person's name.

### Gap — the feature is not actually reachable by a user

`egress_armed` depends on `LUMEN_VOICEPRINT_SYNC`, a **dark dev env flag**. So
today the product is default-OFF in the strongest possible sense: a user who
grants consent in the UI still gets no egress. That satisfies "default off" but
**not** "User can enable it" — the second half of the owner's decision is
unshipped.

## Goals

- The owner's decision is true of the shipped product, end to end.
- Every voice-derived egress path shares **one** gate. No path has its own.
- Fail closed: missing or unreadable consent means *do not send*.

## Non-goals

- Rebuilding LUM-0079's consent surface. It is correct.
- Changing local recognition quality.

## Scope

### In scope

- Scoping identifier and named-speaker egress to the existing gate.
- Separating "the owner labelled this cluster" from "the data subject consented".
- Retiring the dark env flag once the surface is shipped.

### Out of scope

- Vendor `speaker_identifiers` sent to Speechmatics at session start — that is
  **vendor** egress, tracked in LUM-0145. Different destination, same consent
  question.

## Acceptance criteria

- [x] `voice_profile_identifier` pushes only within the consented egress scope,
      and is ACKed rather than retried when suppressed. **Superseded by LUM-0155:
      the scope is necessary but NOT sufficient — the row is additionally withheld
      while the column ships as plaintext, because the pinned copy promises the
      server cannot read it.**
- [x] **(LUM-0155)** `voice_profile.name` is scoped on the PRIMARY Turso path, not
      only on the postgres shadow plane; out-of-scope rows are ACKed, and deletions
      still propagate via a tombstone-only statement that never writes `name`.
- [x] **(LUM-0155)** Consent withdrawal deletes the user's pushed
      `voice_profile_identifier` rows, attempts every wipe leg even when one fails,
      and reports an incomplete erasure at `error!` level and in the UI.
- [x] `push_named_speakers_lww` requires a `NamedSpeakerEgressScope` that cannot
      be constructed without going through the gate; an empty scope makes **no
      HTTP request at all**.
- [x] `voice_profile_has_user_confirmation` is documented as a labelling signal
      and explicitly **not** a legal basis.
- [ ] `LUMEN_VOICEPRINT_SYNC` is retired so consent alone arms egress, once the
      consent surface ships in the UI.
- [ ] Vendor enrollment (`build_speechmatics_enrollments`) is consent-gated —
      see the patch in LUM-0145.

## Verification

- [x] **Fail-closed unit tests** — with no consent record, every identifier is
      `Suppressed` and every named-speaker push returns 0 with no request
      attempted. Also asserts that a **self-profile marker without consent**
      releases nothing (labelling ≠ consent), and that withdrawal re-closes the
      gate.
- [x] Tier-1 check against the owner's real DB (read-only copy):
      `voiceprint_sync_consent` = 0 rows, `self_voice_profile_id` unset,
      `voice_profile_identifier` = 0 rows, and **no** `voice_profile` row
      carries ciphertext. The gate is closed on the owner's machine today.
- [ ] Capture a push tick with consent granted and confirm exactly one profile's
      identifier reaches Turso.

## IPC contract for the consent surface

Already implemented and registered in `main.rs`; the frontend can build against
it as-is.

| Command | Args | Returns |
| --- | --- | --- |
| `get_voiceprint_sync_state` | — | `VoiceprintSyncState` |
| `enable_voiceprint_sync` | `{ selfProfileId: string }` | `VoiceprintSyncState` |
| `disable_voiceprint_sync` | — | `VoiceprintSyncState` |
| `set_voiceprint_recovery_passphrase` | `{ passphrase: string }` | `VoiceprintSyncState` |
| `restore_voiceprint_dek` | `{ passphrase: string }` | `VoiceprintSyncState` |

`VoiceprintSyncState` (camelCase over the wire):

```ts
{
  consentText: string;        // render VERBATIM — do not reword or truncate
  consentVersion: string;
  consented: boolean;
  grantedAtMs: number | null;
  consentedAppVersion: string | null;
  selfProfileId: string | null;
  profiles: { id: string; name: string; isSelf: boolean }[];
  egressArmed: boolean;       // false while the dark flag is off
  pendingWipes: number;
  escrowSet: boolean;
}
```

**Rules the surface must follow:**

1. Render `consentText` **verbatim**. It is pinned by SHA-256; any reword
   invalidates the consent record's evidentiary value.
2. The `☐` line in the copy backs a **real checkbox that starts unticked**.
   Enable stays disabled until it is ticked **and** a profile is picked.
3. Never pre-select a profile, never default the toggle on, never bundle this
   with another setting.
4. `disable_voiceprint_sync` must be reachable in the same number of clicks as
   enabling (Art. 7(3)).
5. Show `escrowSet` honestly — without a recovery passphrase, a new device
   cannot restore, by design.

## Risks / edge cases

- Cross-device recognition of third parties stops working. **Intended** — it is
  what makes the pinned promise true.
- Suppressed rows are ACKed, not retried. If the gate is ever wrongly closed,
  rows are dropped from the queue rather than queued forever; re-granting
  consent re-enqueues on the next local change, it does not replay history.

## Notes / updates

- 2026-07-29 — The `is_allowed` dead-code warning is **settled and no longer
  present**: the deny path enforces by matching the enum variant directly in
  `push_tick`, which is stronger than a helper; the predicates were test-only and
  are now `#[cfg(test)]`-gated. The gate is enforcing on the sealed embedding,
  `voice_profile_identifier`, `voice_profile.name` (as of LUM-0155) and the shadow
  plane — and **not** on `transcript_document` or vendor enrolment. Full path
  enumeration in `docs/project/handoffs/session5/W4-consent.md` §4(b).
- 2026-07-29 — The doc comment on `voice_profile_has_user_confirmation` used to
  direct readers to `Self::voice_profile_vendor_enrollment_allowed` for vendor
  egress. **That function has never existed** (grep returned only the comment).
  Corrected. The trap it describes is still live on the vendor path and is
  out of scope here by design (line 86 below) — LUM-0145 / LUM-0155 carry the patch.
- 2026-07-28 — Audit corrected a wrong pointer in the originating brief: the
  cross-device gate is **not** `audio/mod.rs:620`. That line is
  `resolve_speaker_identity_source`, which picks local-vs-vendor **diarization
  authority** and has nothing to do with egress.

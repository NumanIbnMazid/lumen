# LUM-0155 — Voiceprint consent: make the copy true, make withdrawal erase, scope names on the primary plane

**Status:** In Progress
**Track:** desktop-quality
**Priority:** P0
**Owner:** Unassigned
**Created:** 2026-07-29
**Updated:** 2026-07-29
**Issue:** #196
**Related:** LUM-0078, LUM-0079, LUM-0122, LUM-0145, LUM-0149, decision 0002

## Problem

LUM-0149 built a real consent gate and shipped it on some paths. Three defects made
the feature unshippable, all confirmed still live before this ticket:

1. **The pinned consent copy was false.** `db/mod.rs:9547-9549` promises Lumen's
   servers "can never read it — we don't hold the key", while
   `sync/turso.rs::upsert_voice_profile_identifier_remote_inner` binds
   `voice_profile_identifier.identifier` — a vendor speaker print, voice-derived —
   as **plain `TEXT`** on both the OCC and non-OCC paths. Explicit Art. 9(2)(a)
   consent must be *informed*; consent obtained under a false description is not
   consent.
2. **Withdrawal was not erasure.** `wipe_voiceprint_remote` cleared the ciphertext
   columns and the key escrow, and nothing else. Already-pushed plaintext prints
   stayed on the server permanently, so grant-then-withdraw was an **irrevocable
   disclosure**. Separately, the two statements were chained with `?`, so a failure
   on the first meant the second **never ran at all** — one transport error silently
   reduced the erasure to zero, reported only as a `warn!`.
3. **Third-party name scoping landed on the wrong plane.** `NamedSpeakerEgressScope`
   gates `/sync/named-speakers`, which only runs under `LUMEN_SYNC_PLANE=postgres`
   (off by default). The **primary, always-on Turso path** pushed `voice_profile.name`
   for every profile with no scope at all — the identical datum, twenty lines away in
   the same function, under the opposite rule.

## Goals

- Every user-facing privacy sentence is true of the shipped code.
- Withdrawal erases what the consent released, and says so loudly when it cannot.
- The two sync planes agree about the same field.

## Non-goals

- Rebuilding LUM-0079's consent surface (correct).
- Sealing `voice_profile_identifier` (deferred — see Decisions).

## Decisions taken

**D1 — narrow the code, not the copy.** `identifier_egress_is_sealed()` returns
`false`, ANDed into the identifier egress gate, so a consented in-scope self print is
still withheld. Rationale: widening the copy permanently weakens the product's
strongest privacy promise and costs a `consent_version` bump + a re-ask of every user,
to enable a path that ships nothing today (identifiers are only harvested on the vendor
path, which early-returns under `local_first()`; **0 rows** measured on the owner's DB).
**Consequence: the pinned text is byte-identical, so no new `consent_version` and
nobody is owed a re-ask.** Re-arming identifier egress *without* sealing REQUIRES the
version bump + re-ask — recorded in the predicate's doc comment.

**D2 — suppress, do not redact.** Out-of-scope `voice_profile` rows are withheld from
the push, not pushed with a redacted name. The pull has **no origin-device filter**
(`turso::fetch_voice_profiles_changed_since_remote`) and applies `name = excluded.name`,
so a redaction sentinel would round-trip and **overwrite the user's real local name**.
Do not "simplify" this back into a redaction.

**D3 — tombstones still propagate.** A dedicated UPDATE-only statement that never
writes `name` and never INSERTs, so suppressing out-of-scope pushes does not create a
new Art. 17 gap ("deleted locally, kept forever remotely").

## Acceptance criteria

- [x] A consented, in-scope self print is `Suppressed` while the column ships as
      plaintext, and the pinned consent copy is unchanged (hash test still passes).
- [x] `wipe_voiceprint_remote` deletes the user's `voice_profile_identifier` rows,
      including rows written before the `user_id` stamp existed.
- [x] Every wipe leg is attempted even when an earlier one fails; the first error is
      returned so the outbox stays pending; failure logs at `error!` naming the leg.
- [x] The queued-wipe UI states that the cloud copy has **not** been erased yet, in
      warn styling rather than muted grey.
- [x] `voice_profile.name` is withheld on the primary Turso path for profiles outside
      the consented scope, and `Suppressed` rows are ACKed rather than retried.
- [x] Deleting an out-of-scope profile still propagates the deletion, without writing
      `name` and without creating a remote row that did not exist.
- [x] Granting consent re-enqueues the self profile, so opting in is not a no-op.
- [x] The doc comment on `voice_profile_has_user_confirmation` no longer names a gate
      that does not exist; it states plainly that **vendor egress is ungated**.
- [ ] `transcript_document` stops carrying `pending_speechmatics_identifiers` — the
      fourth egress path, which bypasses the identifier gate entirely (see Risks).
- [ ] `build_speechmatics_enrollments` stops letting "the owner typed a name" lower the
      enrolment threshold for a third party's prints (`transcription/**`, not owned here).
- [ ] `/sync/named-speakers` gains a DELETE route so withdrawal can erase the shadow
      plane (`apps/api/**`, not owned here).

## Verification

- [x] **Fails before / passes after**, exercising the real egress functions:
      reverting `identifier_egress_is_sealed()` to `true` gives
      `test result: FAILED. 892 passed; 3 failed; 11 ignored`; the fix gives
      `test result: ok. 897 passed; 0 failed; 11 ignored`. The Blocker-2 and Blocker-3
      tests execute the **pre-fix statements inline** and assert the leak, then assert
      the fix — self-evidencing and permanent.
- [x] Withdrawal and tombstone tests execute the **production SQL constants** against
      rusqlite (the project's no-drift discipline), not a hand-written mock.
- [x] Wiring proven at compile time: the new consts/functions are private or `pub` in a
      bin crate, so a test-only reference would raise `never used`. `cargo check
      --all-targets` raises none — **no new dead-code warnings, and one pre-existing one
      (`IdentifierPushDecision::is_allowed`) removed** by `#[cfg(test)]`-gating the
      test-only predicates.
- [x] Tier-1 no-regression check on the owner's DB (read-only copy, before **and**
      after): `voice_profile_identifier` 0, `sync_state` 0, `voiceprint_sync_consent` 0,
      ciphertext rows 0, `self_voice_profile_id` UNSET.
- [x] `npx vitest run VoiceprintSyncSection.interaction.test.tsx` → 8 passed; `biome
      check` clean; `tsc --noEmit` clean.
- [ ] **Not verified end to end against a real remote.** `libsql` is declared
      `default-features = false, features = ["core","remote","tls"]` — there is **no local
      builder**, so `wipe_voiceprint_remote` cannot be executed in-process against a real
      libSQL database. Settling this needs that crate feature or a live Turso credential.

## Risks / edge cases

- **The biggest remaining hole is not in this ticket's code.**
  `db/transcript_document.rs:31-56` `TranscriptSpeakerJson` carries `name` **and**
  `pending_speechmatics_identifiers`; `transcript_document.content` is **gzipped JSON,
  not encrypted**, and pushes on the primary plane with **no consent scoping of any
  kind**. Measured tier-1 on the owner's DB: **183 speaker rows carry a name; 1 carries
  a non-empty vendor print.** Until that is closed, **do not claim "other people's names
  never leave your device"** — say "the `voice_profile` channel is closed".
- Cross-device recognition and library naming for third parties stop working. Intended
  (LUM-0149 Risks) — it is what makes the pinned promise true.
- Suppressed rows are ACKed, not retried; re-granting consent does not replay history.
  Mitigated for the one case that matters by re-enqueuing on `set_self_voice_profile`.

## Owner-gated — do not act

- Remote Turso inspection (`sync_pull_cursor` shows the remote
  `voice_profile_identifier` table has held ≥1 row for this account; confirming needs
  credentials).
- Speechmatics ToS §10.3 and the frozen sign-in privacy copy (`SignInPage.tsx:34`,
  rendered `:342`).
- A `/sync/named-speakers` DELETE route (API change on the billed plane).
- Whether a Speechmatics `speaker_identifier` is a biometric template or an opaque
  handle — still unverified, no sample exists. Decides how urgent sealing is.
- What `transcript_document` should legitimately carry (product + copy consequences).

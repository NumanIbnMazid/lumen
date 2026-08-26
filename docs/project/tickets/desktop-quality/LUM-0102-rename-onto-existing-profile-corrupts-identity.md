# LUM-0102 — Renaming an auto-recognized speaker onto an existing name corrupts voice identity

**Status:** Fixed (loopdriver iter 62 adversarial review + iter 63 fix)
**Track:** desktop-quality
**Priority:** P1 (data-corruption of the voice library; undermines "learn from correction")
**Owner:** Unassigned
**Created:** 2026-07-13
**Issue:** #219
**Related:** LUM-0017 (speaker-ID quality), LUM-0101 (SC2 rename merge-confirm), `ipc/pipeline.rs` `speaker_rename`

## Symptom (found by adversarial code-review of the "learn from correction" flow)

When a speaker row is ALREADY linked to a voice profile (the auto-recognized case), `speaker_rename`
unconditionally renamed **that** profile in place (`update_voice_profile_display_name(existing_vp, …)`) —
it never checked whether a DIFFERENT profile already owned the typed name.

**Failure scenario (the exact "two speakers under one" + "learn from correction" case the owner reported):**
1. Prior sessions enrolled Bob as profile `P_bob` and Alice as `P_alice`.
2. In a new recording Speechmatics false-positives Alice's voice onto Bob's enrollment → the cluster is
   auto-linked to `P_bob`, shown as "Bob".
3. The user corrects it, renaming to **"Alice"** (an existing profile).
4. Old behavior: `P_bob` is renamed to "Alice" in place — now TWO profiles named "Alice", **the real Bob's
   profile is destroyed** (relabeled + later re-embedded with Alice's centroid), and Alice's recognition is
   split across two profiles. The correction actively DEGRADES learning instead of sticking. This also
   silently defeated the SC2 "merge with Alice?" confirm (LUM-0101) — the user confirms a merge, but the
   backend renames instead of merging.

The rest of the flow was verified CLEAN by the review: rename-before-SpeakersResult, the un-linked
`upsert_by_name` merge branch, `INSERT OR IGNORE` de-dup, enrollment reads, OCC-guard (pull-only, local
writes not gated), and the wire-echo recognition round-trip all correct.

## Fix (iter 63)

`speaker_rename` now resolves the typed name with a new read-only `DbHandle::find_voice_profile_id_by_name`
(scoping mirrors `upsert_voice_profile_by_name` but NEVER creates). When the name belongs to a DIFFERENT
existing profile, `profile_id` becomes that TARGET — the existing downstream `link_speaker_to_voice_profile`
+ `enroll_speaker_voice_prints` then link the speaker to the target and attach THIS session's prints to it,
and the speaker's current profile is left untouched. Rename-in-place is kept only for a brand-new name (or
the profile's own name — a no-op). Reuses vetted downstream logic; no new merge semantics.

+`find_voice_profile_id_by_name` unit test (detects the Bob≠Alice collision, case-insensitive, never
creates); `cargo check` + speaker/voice tests green. (Pre-existing shared-`supabase_auth`-global parallel
flake in `upsert_..._scopes_per_actor` is unrelated — the new test is isolated via orphan profiles.)

## Acceptance
- [x] A rename onto a different existing profile links the speaker to that profile (merge), never renames the
      current one.
- [x] A rename to a brand-new name still renames in place; a rename to the own name is a no-op.
- [x] Unit-tested collision detection; no regression in voice-profile tests.
- [ ] Owner live confirm (B1): correct an auto-recognized speaker to an existing name; verify one profile, no
      duplicate, real owner's profile intact.

# LUM-0025 — Speaker correction: negative learning (un-teach wrong matches)

**Status:** In Review
**Track:** desktop-quality  
**Priority:** P0  
**Owner:** Unassigned  
**Created:** 2026-07-01  
**Updated:** 2026-08-19
**Issue:** #65
**Landed:** commits 1250520, 339cc3f, 9359349, ccf26ef, 672e92c (merged to `main`)
**Related:** briefs/0024-speaker-engine-rewrite.md; briefs/0019-speaker-misidentification-analysis.md; docs/audits/speaker-identification-feature-audit-2026-06-11.md; docs/project/tickets/desktop-quality/LUM-0017-speaker-identification-quality.md

## Problem

Speaker identification mislabels people and the mistake **compounds across
sessions** because the cross-session learning loop is one-way: it can *teach*
(enroll voice-prints onto a profile) but can never *un-teach* (move prints off a
profile that was matched wrongly).

Proven root cause:

- `voice_profile_identifier` enforces `UNIQUE(vendor, identifier)`
  (`apps/desktop/src-tauri/src/db/mod.rs`), so a Speechmatics voice-print can
  belong to exactly one profile.
- Every enrollment write is `INSERT OR IGNORE`
  (`insert_voice_profile_identifier`; auto-recognition writes in
  `transcription/speechmatics.rs`).
- Auto-recognition writes a session's prints under whatever profile it matched,
  **including a wrong one** (vendor biometric echo or an overlap-gate false
  positive).
- When the user corrects the attribution (rename / merge / assign-voice /
  per-line), the correction re-enrolls the same prints onto the *correct*
  profile — but because the print is already bound to the wrong profile, the
  `INSERT OR IGNORE` is a **silent no-op**. The wrong profile keeps the print,
  so `strongest_voice_profile_match_top_two` keeps returning the wrong profile
  next session. There is no primitive anywhere to move, delete, or demote an
  identifier.

User impact: "it detects a speaker wrongly and labelling under a wrong speaker
from voices library" and corrections do not stick across sessions ("learn from
mistakes" fails).

Secondary UI defect: `useSpeakers.ts` maps recognition provenance by checking
`match_source === 'auto'`, but the backend writes `'voice_library'` for
auto-recognized speakers. Auto-guesses therefore render as "unknown", so users
cannot tell which attributions are machine guesses that need review vs. ones
they confirmed.

## Goals

- Make manual corrections **authoritative and corrective**: a correction
  re-points the session's vendor prints to the chosen profile, moving them off
  any profile they were wrongly bound to (negative learning).
- Keep auto-recognition strictly additive: it may fill gaps but must never
  steal a print already bound to another profile (asymmetry: manual moves, auto
  only fills).
- Surface recognition provenance honestly in the UI so users know which
  attributions to verify (auto/recognised vs. manual/confirmed).
- Preserve every existing `SpeakerEngine` invariant, cloud-sync semantics, and
  theme-token rules. No engine rewrite.

## Non-goals

- Do not rewrite the `SpeakerEngine`, recognition gates, or identity lattice
  (brief 0024 already delivered these).
- Do not attempt client-side auto-splitting of a vendor over-merge (one
  Speechmatics `S{n}` covering two physical voices). That remains vendor-bound
  (audit SEV-7); the supported recovery is the existing per-line correction +
  future-word routing. Documented here as the standard managed path.
- No new cloud/vendor contracts.

## User stories

- As a user, when I correct a speaker that was labelled as the wrong person from
  my voice library, the next session recognises the corrected voice — the
  mistake does not come back.
- As a user, I can see at a glance which speakers were auto-recognised (and
  should be double-checked) vs. ones I confirmed.

## Scope

### In scope

- New DB primitive to authoritatively (re)bind a set of vendor identifiers to a
  target profile, moving them off any other profile and reviving tombstones.
- Route every manual correction path (rename, per-line correction, whole-cluster
  merge, assign-to-voice) through the new primitive instead of `INSERT OR
  IGNORE`.
- Fix the frontend recognition-status mapping so `voice_library`/`auto` render
  as auto-recognised.
- Rust unit tests for the primitive and the compounding-misidentification
  scenario.

### Out of scope

- Historical backfill that retroactively purges every past print of a voice
  from a wrong profile (self-heals per session as corrected prints move over).
- Vendor over-merge auto-split.

## Implementation plan

- `apps/desktop/src-tauri/src/db/mod.rs` — add
  `reassign_voice_profile_identifiers(target_profile_id, vendor, identifiers) ->
  moved_count`; enqueues sync push; revives tombstoned rows; verifies target is
  live.
- `apps/desktop/src-tauri/src/ipc/pipeline.rs` — `enroll_speaker_voice_prints`,
  `promote_speechmatics_identifiers_after_line_correction`, and
  `reassign_meeting_speaker_impl` re-point via the new primitive.
- `apps/desktop/src/hooks/useSpeakers.ts` — treat `voice_library`/`auto` as the
  `auto` provenance status.

## Data model / migrations

No schema change. Uses the existing `voice_profile_identifier` columns
(`voice_profile_id`, `updated_at`, `deleted_at`, `user_id`) and the sync push
table already registered for `VoiceProfileIdentifier`.

## Acceptance criteria

- [x] A print bound to the wrong profile is moved to the correct profile by a
      manual correction, and `strongest_voice_profile_match_top_two` returns the
      corrected profile afterward.
- [x] Re-pointing is idempotent (no-op and moved=0 when already on target).
- [x] A tombstoned identifier is revived onto the target on re-point.
- [x] Auto-recognition never moves a print already bound to another profile.
- [x] Auto-recognised speakers render with the recognised/auto status in the UI.
- [x] `cargo test` for touched modules passes; frontend typecheck passes.
- [x] `docs/project/status-board.md` updated.

## Verification

- [x] `cargo test reassign` + `cargo test speaker` (engine + db + speechmatics tests).
- [x] `pnpm --filter @lumen/desktop typecheck`.
- [ ] Manual smoke: recognise wrong → correct → confirm next-session match flips. Protocol added at `docs/project/redesign/speaker-negative-learning-qa.md`; live audio evidence remains before `Done`.

## Risks / edge cases

- `UNIQUE(vendor, identifier)` spans tombstones: re-point must UPDATE the single
  existing row (clearing `deleted_at`) rather than INSERT, or the insert would be
  ignored and leave the print deleted.
- Cloud sync last-write-wins: re-point bumps `updated_at` and enqueues a push so
  the move propagates.
- Must not resurrect a deleted target profile — re-point verifies target live.

## Notes / updates

- 2026-07-09 — **Acoustic negative learning landed (with LUM-0055).** The DB-level print-reassign correction now has a true acoustic counterpart: when the user reassigns a wrongly auto-matched cluster (`redirect_diarization_label_to_speaker`), the cluster's acoustic centroid is recorded as a negative example for the wrong profile — in-engine immediately (`record_correction_negative`) and persisted to the new `voice_profile_negative_embedding` table (`reassign_meeting_speaker_impl` drains + inserts). Sessions seed negatives at start; `acoustic_library_match` and the recognition gate refuse any candidate whose voice sits in negative territory for that profile (`gates::negative_evidence_blocks_match`), so the same wrong match cannot recur — this session or later ones. Regression tests: `lum_0025_correction_negative_blocks_repeat_mistake` (two-session shape) + gates negative tests. Verification rides `scripts/verify-speaker-acoustic.sh`.

- 2026-07-05 — Manual QA protocol added and ticket moved to `In Review`. Automated negative-learning checks are green; live wrong-match correction evidence remains before `Done`.

- 2026-07-05 — Loop checkpoint:
  - Agent/model: fugu via Codex, manual AI Loop mode.
  - Files changed: `docs/project/redesign/speaker-negative-learning-qa.md`.
  - Verification run: `cargo test --manifest-path apps/desktop/src-tauri/Cargo.toml --bin lumen reassign`; `cargo test --manifest-path apps/desktop/src-tauri/Cargo.toml --bin lumen speaker`; `pnpm --filter @lumen/desktop typecheck`.
  - Result: added repeatable manual QA protocol for the remaining wrong-match → correction → next-session recognition smoke; automated checks passed.
  - Remaining work: capture live manual audio evidence before `Done`.
  - Blockers: live multi-speaker/manual audio evidence is external; local automated verification is complete.

- 2026-07-01 — Root cause proven (one-way learning loop + `INSERT OR IGNORE`
  under `UNIQUE(vendor, identifier)`). Implementing the negative-learning
  primitive and wiring it into all manual correction paths; fixing the UI
  provenance mapping. Complements LUM-0017 (over-detection thresholds already
  wired there).
- 2026-07-02 — `reassign_voice_profile_identifiers` landed with six db unit
  tests (move, idempotent, tombstone revive, deleted-target guard, cloud user
  restamp, additive-insert no-steal) plus pipeline line-correction integration
  test. Manual correction paths (rename, merge/assign-voice, per-line) wired.
  `speakerRecognitionStatus` maps `voice_library` → `auto`. Automated verification
  green; live multi-speaker QA remains before closing the ticket.

## Status audit — 2026-08-19

- `**Landed:**` filled in with the commits that carry this ticket's implementation and are
  ancestors of `main`, so the `In Review` status is now backed by merged code rather than by
  assertion. Status left at `In Review` because the ticket still records an outstanding
  review or owner-verification step.

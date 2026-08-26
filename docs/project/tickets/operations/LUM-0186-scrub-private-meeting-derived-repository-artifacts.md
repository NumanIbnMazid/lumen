# LUM-0186 — Scrub private meeting-derived repository artifacts before merge

**Status:** In Progress
**Track:** operations
**Priority:** P0
**Owner:** Numan Ibn Mazid
**Created:** 2026-07-30
**Updated:** 2026-07-30
**Issue:** #246
**Landed:**
**Related:** PR #161, PR #242, LUM-0140, LUM-0154, LUM-0181,
`.rules/security-and-privacy.mdc`

## Problem

Independent merge review found that the phase-hardening PR stack contains:

- a speaker-display fixture derived from private meetings that preserves
  timing, topology, assignment order, and other meeting structure;
- internal handoff documents containing owner-local paths and private runtime
  metadata;
- prohibited AI co-author trailers in the feature-branch history.

The repository is private, which limits exposure, but the material still
violates Lumen's rule that private meeting data never enters commits, tickets,
PRs, or publishable agent artifacts. Neither GitGuardian nor the existing
repository guards detected it. No affected PR is eligible to merge.

## User impact

Merging the current history would make private meeting-derived evidence part of
the permanent product history and would train future development against one
private meetings instead of reproducible public or synthetic truth. A clean
recovery protects privacy and improves the quality of the regression harness.

## Goals

- Contain the violation before any affected commit reaches `main`.
- Preserve legitimate product fixes without preserving private evidence or
  prohibited attribution.
- Replace owner-derived tests with deterministic synthetic or registered
  public-labelled fixtures.
- Add a mechanical guard so the same class of repository artifact fails before
  review.
- Produce a clean, independently reviewed merge candidate with complete
  verification evidence.

## Non-goals

- Reading, modifying, copying, or deleting private local meeting stores.
- Publishing the removed material in an incident report, issue, or PR comment.
- Weakening authorship, privacy, review, CI, or ticket gates.
- Treating GitHub's billing outage as a code failure or as automatic permission
  to merge.

## Scope

### In scope

- `apps/desktop/src/lib/__fixtures__/` and its speaker-display regression tests.
- Repository-only handoff and test documentation introduced on the affected
  branches.
- Feature-branch history for PRs #161 and #242.
- A deterministic privacy/artifact guard under `scripts/` and its CI wiring.
- PR descriptions, tickets, status board, issues, and Project records affected
  by the recovery.

### Out of scope

- Non-test local application data and macOS privacy databases.
- Product behavior unrelated to the scrub.
- A provider billing change; only the owner can restore hosted Actions.

## Implementation plan

1. Inventory the affected files and commits without copying private contents to
   new artifacts.
2. Remove repository handoff dumps that are not a durable, scrubbed product
   record. Replace the core handoff with a concise public-fixture-only
   continuation guide if needed.
3. Replace the meeting-derived speaker fixture and exact owner-meeting
   assertions with a deterministic synthetic fixture that exercises the same
   rendering, provisional-speaker, correction, and no-demotion invariants.
4. Scrub or rewrite tickets that disclose private meeting titles, identities,
   UUIDs, timings, transcript facts, or absolute owner paths.
5. Add a guard that scans tracked merge-candidate content for prohibited
   owner-local paths, private-store references, private-meeting fixture markers,
   and attribution trailers. Include focused tests and wire the guard into the
   repository/CI verification path.
6. Construct clean replacement history from `main`. Do not force-update a
   remote branch until its clean tree, diff, and verification results are
   independently reviewed.
7. Re-run `git diff --check`, TypeScript/Rust tests, ticket/rule guards,
   privacy scanning, CI parity, and the speaker harness when its workflow is
   triggered.
8. Update the PR stack with clean owner-only metadata, record the private-repo
   remote-history remediation, then re-run independent security and QA review.

## Acceptance criteria

- [ ] No owner-derived meeting audio, transcript, title, timing, topology,
      identity, UUID, or local-store metadata remains in a merge candidate.
- [ ] Speaker regression coverage uses synthetic or registered public-labelled
      data only and still exercises unknown/provisional/named display behavior.
- [ ] No prohibited AI/tool attribution appears in the final branch history,
      PR text, or squash metadata.
- [ ] Repository handoff material is concise, durable, and scrubbed; raw agent
      transcripts and private-runtime dumps are absent.
- [ ] A tested automated guard rejects the forbidden artifact patterns that
      caused this incident.
- [ ] `git diff --check` is clean.
- [ ] All relevant product and repository tests pass at the immutable final
      candidate commit.
- [ ] An independent reviewer confirms privacy, authorship, fixture provenance,
      and merge readiness after the rewrite.
- [ ] The GitHub issue and Project item remain synchronized with this ticket and
      the status board throughout the recovery.

## Verification plan

- `pnpm tickets:issues`
- `pnpm tickets:check`
- `pnpm rules:check`
- the new privacy/artifact guard and its unit tests
- `pnpm --filter @lumen/desktop test`
- `pnpm --filter @lumen/desktop typecheck`
- `git diff --check origin/main...<candidate>`
- `pnpm ci:parity --commit <candidate>`
- `bash scripts/speaker-harness.sh` when the final diff triggers that workflow
- independent review of the final diff and branch history

## Rollout / migration notes

- No user data migration is involved.
- The current PRs remain unmerged during containment.
- Because the repository is private and the affected commits have not reached
  `main`, the first remediation is a clean branch rewrite. After the clean refs
  are ready, assess whether GitHub object/cache removal is proportionate; do not
  claim that force-pushing alone deletes server-retained objects.

## Risks / edge cases

- Removing the fixture without replacing its behavioral coverage can hide a
  real speaker-display regression.
- A text-pattern guard can overfit to this incident; combine explicit forbidden
  markers with provenance rules for fixtures and handoffs.
- The two existing PRs are large and stacked. Rewriting them independently can
  reintroduce stale content unless the clean replacement is built once and
  reviewed before remote mutation.
- The blocked-CI protocol does not cover the separate speaker-harness workflow;
  run that gate explicitly when applicable.

## Notes

- **2026-07-30 — Containment:** no PR was merged. Hosted checks on #161 and
  #242 failed before running any step because of the GitHub account billing
  block; this is infrastructure evidence, not a code result.
- **2026-07-30 — Capability selection:** GitHub operations were used for the
  synchronized issue and Project record. Fresh independent reviewers audited
  #161, #240, and #242 because the author-bias rule forbids self-review. The
  installed `incident-response` skill was selected for containment but its
  `SKILL.md` is a broken symlink, so it was not used; the fallback is
  `.rules/security-and-privacy.mdc`, this ticket, and independent security
  review.
- **2026-07-30 — Merge audit:** #240 also remains unmergeable on correctness
  grounds; its old watchdog can falsely report completion, does not enforce
  budget ceilings or single ownership, and lacks the later hardening tests.
- **2026-07-30 — Clean replacement verification:** the fresh
  `feat/core-hardening-clean` worktree passed `pnpm verify` (30 agent-harness
  tests, 706-file Biome check, 14/14 TypeScript tasks, 1,782 Vitest tests,
  Rust format/Clippy, and 958/958 executed Rust tests), the privacy guard and its 20
  tests, all ticket/rule guards, and `git diff --check`. The public speaker
  first harness run used generated 20-speaker LibriSpeech at 15.95% DER /
  0.980 pipeline B3-F1. Independent review rejected the unofficial VoxConverse
  mirror leg; it has been removed and replaced with authoritative AMI ES2004a
  720–840 s at 32.78% DER / 0.934 pipeline B3-F1. Exact-commit local parity
  passed on the first final candidate, and
  issues #186, #201, and #247 plus their Project fields were synchronized.
  That pre-publication checkpoint is superseded by canonical draft PR #242;
  current successor evidence is recorded in later updates below.
- **2026-07-30 — Verification fixes:** full verification caught and repaired
  one semantic regression introduced by a mechanical Clippy rewrite in recap
  action validation, plus a scheduler race in the plaintext-permission test
  observer. The complete Rust suite passed after both fixes.
- **2026-07-30 — Successor liveness hardening:** the clean successor adds a
  producer-side 10-second PCM ceiling, shared receive-first cancellation
  accounting, stop-aware bounded connect/write/final-control waits, correct
  Speechmatics tail/EOS ordering, sender-error cancellation, and one-use relay
  ticket semantics across Speechmatics, ElevenLabs, Soniox, and relay. The
  focused Rust evidence passed 52/52 Speechmatics, 17/17 ElevenLabs, 12/12
  Soniox, 6/6 relay, four shared real-loopback zero-window regressions, and 9/9
  end-to-end stop-wedge injector cases. The successor then passed the complete
  repository gate, including all 958 executed Rust tests. Immutable privacy
  scan, exact-commit parity, speaker gates, and three independent reviews
  remain required on the successor SHA before publication.
- **2026-07-30 — Exact-SHA review blockers repaired:** independent privacy
  review found an ephemeral local worktree path in the tracked handoff; the
  path is gone and a nineteenth guard regression rejects that artifact class.
  Independent core review found an ElevenLabs Stop seam where successful tail
  audio followed by final-commit failure did not mark the transcript
  incomplete. Stable final-commit/final-flush/Stop-completion signals and a
  synthetic sink regression now cover it. All immutable gates and reviews must
  be repeated on the successor commit.
- **2026-07-30 — Managed-governance boundary:** Plumbline's managed workflow
  uses one owner-safety sentence that is not private evidence. The scanner
  removes only that exact sentence for the provenance check; no directory is
  exempt. A twentieth privacy regression permits the sentence while proving
  that private-meeting provenance in the workflow, Plumbline core/commands,
  Cursor commands, and ephemeral paths still fails closed.
- **2026-07-30 — Plumbline-integrated verification:** after reconciling the
  owner-installed governance framework additively with Lumen's canonical rules,
  `pnpm verify` passed again (30 agent-harness tests, 708-file Biome check,
  14/14 TypeScript tasks, 1,782 Vitest tests, Rust format/Clippy, and 958/958
  executed Rust tests with 9 intentional skips). The earlier 706-file result
  remains the pre-integration checkpoint rather than being retroactively
  rewritten.
- **2026-07-30 — Canonical publication and fresh review:** the safe history is
  published on `feat/phase1-app-hardening` through draft PR #242. PRs #161,
  #240, and #248 are closed without merge. Immutable privacy, both labelled
  speaker legs, and detached local parity passed on the Plumbline-integrated
  candidate; hosted jobs remained zero-step infrastructure failures. Fresh
  review then found the managed-policy provenance exemption was directory-wide
  and this handoff still described the obsolete PR topology. Both are repaired
  in the successor; every immutable gate and review must repeat on its new SHA.
- **2026-07-30 — Ownership boundary:** this containment ticket records the
  privacy-safe publication evidence but does not own unrelated product
  behavior. All-vendor liveness acceptance remains with LUM-0157, labelled
  speaker-harness runnability with LUM-0119, and recap/Assistant quality with
  LUM-0140.

# LUM-0126 — Assistant safe-abstention canonicalization

**Status:** In Progress (demoted from In Review by the 2026-08-19 tracker audit: no commit implementing it is reachable from the integration branch, which this repository's status guard requires before In Review)
**Track:** desktop-quality
**Priority:** P1
**Owner:** Desktop & AI
**Created:** 2026-07-26
**Updated:** 2026-08-19
**Issue:** #167
**Related:** LUM-0115; `docs/project/audits/core-feature-all-vendor-hardening-run-2026-07-26.md`

## Problem

The Assistant prompt tells a model to begin an unanswerable response with
`Not found in this meeting.` and optionally explain what is missing. The
evidence guard accepts only two exact full strings. On a natural-meeting owner
and deadline question, the configured model therefore made a second metered
repair call and still returned the generic verification-failed state instead
of the safe source-silence outcome.

A fresh all-vendor replay exposed a second verifier defect: Soniox split the
last utterance into a segment beginning at `00:44` and ending at `00:51.960`.
The model correctly cited evidence inside that span (`00:44-00:47`), but the
guard treated the last segment *start* as the source ceiling and rejected both
the original and repaired answers as impossible.

## Goals

- Recognize the canonical abstention prefix without requiring a citation.
- Discard all model-authored text after the safe prefix so an uncited or
  speculative tail can never reach the UI.
- Avoid an unnecessary evidence-repair call for a valid abstention.
- Bound supported citations by the captured segment end, not the last segment
  start shown in the prompt.

## Non-goals

- Treating arbitrary uncited answers as abstentions.
- Inferring that source silence proves the requested fact is false.
- Changing the supported-answer citation gate.

## User stories

- As a user, I want Lumen to say that an owner or deadline was not found when
  the captured meeting is silent, rather than showing a verification failure.
- As an auditor, I want any uncontrolled prose after the abstention sentinel
  removed before display or persistence.

## Scope

### In scope

- A single helper shared by the evidence check, guard, and outcome classifier.
- Canonical output of exactly `Not found in this meeting.` for recognized
  source-silence responses.
- Focused Rust tests and native natural-meeting verification.

### Out of scope

- Model routing changes or cross-meeting Assistant behavior.
- Relaxing citations for supported factual content.

## Implementation plan

- `apps/desktop/src-tauri/src/session_chat_ai.rs` — recognize and canonicalize
  safe source-silence responses before the repair path.
- `docs/project/audits/core-feature-all-vendor-hardening-run-2026-07-26.md` —
  record latency, call count, and native result.

## Data model / migrations

None. Existing chat history remains readable.

## Acceptance criteria

- [x] `Not found in this meeting.` and an extended sentinel response both
      produce the exact canonical abstention.
- [x] Any tail after the sentinel is removed, including an uncited guess.
- [x] The internal verification-failed sentinel remains a distinct outcome.
- [x] Supported factual answers still require valid in-range citations.
- [x] The natural owner/deadline question completes in one provider call and
      displays source silence rather than verification failure.
- [x] A citation inside the final segment is accepted through that segment's
      captured end, while a citation beyond the captured end is still rejected.
- [x] The exact Soniox native question produces a supported answer in one
      provider call.

## Verification

- [x] Focused `session_chat_ai` Rust tests.
- [x] Full affected Rust gate.
- [x] Rebuilt native desktop product-path question.
- [x] Exact rebuilt Soniox product-path retry renders both in-range evidence
      ranges and avoids the repair call.

## Risks / edge cases

- A model could prefix a guess with the sentinel. Canonicalization must discard
  every trailing character rather than trust or display it.
- Legacy verification-failed text that begins with a similar phrase must keep
  its existing classification.

## Notes / updates

- 2026-07-26 — Ticket opened from a natural 270.24-second meeting. The
  unanswerable owner/deadline question made two successful gateway calls
  (3.371 s and 2.428 s) but the app still withheld the answer as unverifiable.
- 2026-07-26 — The shared recognizer now accepts the safe prefix, preserves the
  legacy verification-failed sentinel, and canonicalizes every recognized
  abstention to the exact single sentence before display or persistence.
  Focused tests include a malicious guessed tail. The exact rebuilt app
  answered “Was a named person assigned … with a stated due date?” with the
  canonical source-silence state in one 3.283-second provider call. The
  contradiction probe also correctly distinguished a continuing two-week GTM
  cadence from the canceled GitOps sync with two citations.
- 2026-07-26 — Reopened from the three-vendor native pass. Two raw Soniox
  gateway calls returned grounded ranges ending at `00:47`; Lumen rejected
  them because `transcript_max_timestamp_s` saw only the last prompt line's
  `00:44` start even though the persisted source segment ends at `00:51.960`.
  The repair instruction cannot correct an erroneous verifier ceiling.
- 2026-07-26 — The Assistant now derives its impossible-future ceiling from
  the maximum captured segment `end_ms` for both live snapshots and ended
  SQLite sessions. A focused regression accepts `00:44-00:47`, rejects a range
  ending at `00:52`, and preserves the legacy prompt-stamp fallback. On the
  rebuilt app the exact Soniox retry displayed the grounded answer and both
  evidence ranges in one 3.544-second provider call. Full Rust passed 776/776
  with 10 ignored; JS/TS passed 1,519 with one expected skip; typecheck passed
  14/14.

## Status audit — 2026-08-19

- Status corrected from `In Review` to `In Progress`. `main` sits at `95b44b8` and has not moved
  since 2026-07-25; no commit implementing this ticket is reachable from it, so there is nothing
  for a reviewer to review and `scripts/check-ticket-status.mjs` would refuse the claim. The work
  itself was not re-scoped — only the status was made checkable.

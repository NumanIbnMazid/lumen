# LUM-0138 — A mid-meeting reconnect is blocked by the concurrency slot it already holds

**Status:** In Progress (demoted from In Review by the 2026-08-19 tracker audit: no commit implementing it is reachable from the integration branch, which this repository's status guard requires before In Review)
**Track:** cloud-platform
**Priority:** P0
**Owner:** Unassigned
**Created:** 2026-07-26
**Updated:** 2026-08-19
**Issue:** #179
**Related:** LUM-0013, LUM-0060, LUM-0121, LUM-0130, LUM-0137,
`docs/project/audits/core-feature-all-vendor-hardening-run-2026-07-26.md`

## Problem

When a live vendor stream drops mid-meeting, the desktop re-mints a session
token for the **same** `sessionId` and resumes. `POST /session/token` gated that
request on:

```ts
const active = await deps.store.getActiveSessionCount(user.userId);
const decision = canStartLiveSession(entitlement, active, now());
```

`getActiveSessionCount` counts every open session for the user — **including the
one being reconnected**, which still holds its slot. So on a plan with
`concurrencyLimit: 1`, every reconnect saw `active (1) >= limit (1)` and was
refused with `concurrency_limit`. The session cannot re-grant because it is
itself occupying the only slot: a self-deadlock.

The desktop retries six times with backoff, every attempt is refused, and the
stream dies permanently. The rest of the meeting is never transcribed.

This is not theoretical. It was found by replaying a real 17.5-minute AMI
meeting (LUM-0137). ElevenLabs hit `queue_overflow`, the adapter attempted to
reconnect, and the log shows:

```
[elevenlabs] managed re-grant failed (attempt 5): quota_blocked: {"error":"blocked","reason":"concurrency_limit"}
[elevenlabs] managed re-grant failed (attempt 6): quota_blocked: {"error":"blocked","reason":"concurrency_limit"}
[elevenlabs] stream failed: ElevenLabs reconnect exhausted after 6 attempts
```

Persisted evidence: `sent_audio_ms: 970900` against 1,049,400 ms of audio, last
covered segment at 952.3 s. **97 seconds — 9% of the meeting — was lost.**

The entry plan is exactly the concurrency-1 case, so the users most likely to hit
this are the ones least able to absorb it.

## What worked

The reliability machinery built under LUM-0130 behaved correctly throughout: the
typed vendor error was captured as the bounded code `elevenlabs:queue_overflow`,
`completion_state` was recorded as durable `incomplete` rather than `unknown`,
and that is the state that makes recap and Assistant treat the transcript as
known-incomplete. The loss was detected and surfaced; it simply should not have
happened.

## Goals

- A reconnect for an already-open session must never be refused for concurrency.
- A genuinely new session must still be refused when the account is full.
- Keep concurrency enforcement atomic — no check-then-act race.

## Non-goals

- Changing plan concurrency limits.
- Vendor-side reconnect/backoff behaviour.
- Reprocessing audio already lost to a dropped stream.

## User stories

- As a user on the entry plan whose network or vendor blips mid-meeting, I want
  the recording to resume, so I do not silently lose the rest of my meeting.

## Scope

### In scope

- The concurrency gate on `POST /session/token`.

### Out of scope

- `tryOpenSession` itself, which was already correct.

## Implementation plan

- `apps/api/src/app.ts` — defer the concurrency arm of the decision to
  `tryOpenSession`, which is the authoritative atomic reservation and is already
  documented idempotent for a repeated `sessionId`. The pre-check keeps every
  other entitlement reason.

## Data model / migrations

None.

## Acceptance criteria

- [x] A token request for an already-open `sessionId` succeeds even when the
      account is at its concurrency limit.
- [x] A token request for a new `sessionId` is still refused with 429
      `concurrency_limit` when the account is full.
- [x] Non-concurrency entitlement blocks (minutes exhausted, inactive
      subscription, expired snapshot) still return 402 with their own reason.
- [x] Concurrency remains decided by the single atomic reservation, so two
      simultaneous new sessions cannot both win the last slot.

## Verification

- [x] `apps/api/src/app.test.ts` — 115/115, including the two new LUM-0138 cases.
- [x] Full JS/TS suite 1,528 passed / one expected skip.
- [x] `pnpm typecheck` 14/14, `pnpm lint` 13/13, `git diff --check` clean.
- [x] The seam is bracketed by tests on both sides: `app.test.ts` proves the API
      now grants a re-mint for an already-open session at the limit, and the
      existing `reconnect_injector` test
      (`socket_drop_mid_stream_reminfs_once_and_captions_resume`) proves the
      desktop re-mints exactly once and resumes captions when a grant succeeds.
- [ ] The **composition** is still unverified: the injector serves its own mock
      API, so no test drives a real drop through the real concurrency gate. This
      is the only remaining gap and it is narrow.

## Risks / edge cases

- Deferring the concurrency arm means the pre-check no longer reports
  `concurrency_limit`; the reservation path does, with the same 429 and the same
  audit `errorCode`, so external behaviour is unchanged for a full account.
- A stale session that was never closed still occupies a slot until the liveness
  TTL reaps it. That is pre-existing, and this change makes it strictly less
  harmful: the owning session can now always reconnect into its own slot.
- Removing the pre-check's concurrency arm made an inner `? 429 : 402` ternary
  unreachable; TypeScript caught it and it was simplified rather than left as
  dead code.

## Notes / updates

- 2026-07-26 — Found while running the second natural meeting for LUM-0137, not
  by a targeted reliability test. Long real meetings surface failure modes that
  52-second read-speech fixtures cannot: this needed a mid-session vendor drop,
  which had never occurred in any prior run.
- 2026-07-26 — The LUM-0137 ElevenLabs score for `ES2004a` is **not comparable**
  to the other legs because of this: its transcript is missing the final 97
  seconds. Rerun that leg after this fix before using the number.
- 2026-07-26 — Post-fix replay of the exact fixture that lost 97 s: **full
  coverage restored** (1,054.6 s persisted against 1,049.4 s of audio, previously
  952.3 s), zero `concurrency_limit` re-grant refusals, zero `queue_overflow`,
  and `completion_state` back to the expected `unknown` rather than `incomplete`.
  **Precision note:** no vendor drop occurred in this run, so the reconnect path
  itself was never exercised. This is strong circumstantial evidence, not proof
  that a re-grant now succeeds — the forced-drop acceptance item stays open. The
  existing reconnect injector (`transcription/reconnect_injector.rs`) is the
  right seam for that test and needs no vendor quota.
- 2026-07-26 — Scope correction on the remaining gap. The injector uses a mock
  API that always grants, so it never exercised the concurrency gate — which is
  why this bug survived it. With the API-side tests added, the seam is now
  covered from both directions and only the live composition is untested. That
  is a materially smaller gap than "the fix is unverified", and it is recorded
  precisely so nobody either over-trusts or over-fears it.

## Status audit — 2026-08-19

- Status corrected from `In Review` to `In Progress`. `main` sits at `1b01946` and has not moved
  since 2026-07-25; no commit implementing this ticket is reachable from it, so there is nothing
  for a reviewer to review and `scripts/check-ticket-status.mjs` would refuse the claim. The work
  itself was not re-scoped — only the status was made checkable.

# LUM-0144 — An unclean shutdown never releases the live-session slot, so the next recording is refused

**Status:** Todo  
**Track:** cloud-platform  
**Priority:** P0  
**Owner:** Unassigned  
**Created:** 2026-07-28  
**Updated:** 2026-07-28  
**Issue:** #185
**Related:** LUM-0121, LUM-0130, LUM-0138, LUM-0145

## Problem

When the desktop app terminates uncleanly, the server-side `live_session` row it
opened is **never closed**. The slot stays occupied until the 120-second liveness
TTL reaps it. A user who restarts the app and presses record inside that window
is refused with `concurrency_limit`, and live captions never start.

This is not the LUM-0138 reconnect self-deadlock. LUM-0138 fixes a re-mint for an
**already-open** `sessionId`; this is a **genuinely new** session being refused by
a slot nobody released. LUM-0138's own Goals require that refusal, and its Risks
section names this exact cause and dismisses it as "pre-existing":

> A stale session that was never closed still occupies a slot until the liveness
> TTL reaps it. That is pre-existing, and this change makes it strictly less
> harmful.

That dismissal is the error. It is the failure the user actually hits.

### Reproduced in a real meeting

Owner report, 2026-07-28: *"Multiple times when I started recording — no
transcription were appearing and was stuck, also in vendor section it was showing
unknown."* He retried six times before one session worked.

Desktop log, `~/Library/Logs/app.lumen.desktop/`, local time:

```
20:04:08  marked 1 session(s) as interrupted after unclean shutdown   <- app died, restarted
20:04:14  new recording started (new meeting_id)
20:04:16  [recording] live captions blocked: concurrency_limit        <- 8 s after the crash
20:04:36  another unclean-shutdown restart
20:04:43  blocked again
```

The same signature appears on 2026-07-26 (restart 04:56:22 → blocked 04:56:44).

The orphaned row's `last_seen_at` was **16–46 s old** at the moment of refusal.
The reap at `apps/api/src/store/postgres.ts:1137-1142` only closes rows older than
`STALE_LIVE_SESSION_TTL_MS = 120_000` (`port.ts:12`), so the orphan survived and
was counted at `postgres.ts:1158-1164` — a count that filters only
`closed_at is null` with **no staleness filter of its own**.

Resulting database state for the refused session
(`548df061-87e9-4033-b632-6e0cf1d5415e`): zero transcript segments, `user_id`
NULL on the `recording` row, no `encrypted_path`, and `meeting.status` stuck at
`'recording'` with no `ended_at` — permanently.

### The missing release

The only `close_session` call site in the entire desktop is
`apps/desktop/src-tauri/src/ipc/recording.rs:473`, inside the clean finalize path.
Startup orphan recovery (`main.rs:293-299` →
`db/mod.rs:4535-4582`) repairs local `meeting` and `recording` rows to
`interrupted` and enqueues sync pushes, but **never calls `close_session`** — even
though it already holds the affected ids at `db/mod.rs:4537-4543`.

No TTL tuning fixes this. An 8-second-old orphan is not stale under any defensible
TTL. Only an explicit release works.

## Goals

- An unclean shutdown must release the live-session slot it held.
- Restarting and recording immediately must work.
- A refusal that does happen must fail loudly and leave recoverable state.

## Non-goals

- Changing plan concurrency limits (trial/starter 1, pro 2, team 5).
- The LUM-0138 reconnect path, which is a separate, real, and correct fix.
- Lowering the liveness TTL, which does not address an 8-second-old orphan.

## User stories

- As a user whose app crashed, I want to restart and record immediately, because
  the meeting is happening now and will not wait 2 minutes.
- As a user on the entry plan (`concurrencyLimit: 1`), I want a crash not to lock
  me out of my own product.

## Scope

### In scope

- Explicit server-side session release during startup orphan recovery.
- Auditing the abnormal-stop paths in `ipc/recording.rs` for the same gap.
- Making a `concurrency_limit` refusal fail loudly on the desktop instead of
  leaving a session that records audio with no transcription.
- Leaving no meeting permanently stuck in `status='recording'`.

### Out of scope

- Vendor reconnect/backoff behaviour.
- The `llm_rate_card_missing` change sharing the same working tree.

## Implementation plan

- `apps/desktop/src-tauri/src/db/mod.rs:4535-4582` —
  `recover_orphaned_meetings_after_unclean_shutdown` returns the recovered ids.
- `apps/desktop/src-tauri/src/main.rs:293-299` — for each recovered id, call
  `crate::cloud::api_client::close_session(&id)`. Best-effort and non-blocking:
  startup must not hang on a network call, and the TTL remains the backstop.
- `apps/desktop/src-tauri/src/ipc/recording.rs` — audit every abnormal-stop path
  for the same missing release.
- Desktop response to a `concurrency_limit` refusal: stop recording loudly with a
  recovery action rather than continuing to capture audio that will never be
  transcribed.

## Data model / migrations

None.

## Acceptance criteria

- [ ] After an unclean shutdown, the next recording starts without
      `concurrency_limit`, with no 120-second wait.
- [ ] A genuinely concurrent session on a full account is still refused with 429.
- [ ] A refused session does not leave `meeting.status='recording'` with no
      `ended_at`, and does not leave a `recording` row with NULL `user_id`.
- [ ] The user is told the recording did not start, and is given a next action.
- [ ] Startup is not blocked or measurably slowed when the release call fails.

## Verification

- [ ] Reproduce first: kill the desktop mid-recording, restart, record within
      120 s, and observe `concurrency_limit`. This must fail before the fix.
- [ ] Re-run after the fix and confirm captions start.
- [ ] Confirm the server row is closed, not merely aged out, by checking that a
      restart at t+5 s succeeds.
- [ ] Unit tests are **not** sufficient for this ticket; the failure only appears
      across a real process boundary.

## Risks / edge cases

- The release call runs at startup when the network may be unavailable. It must be
  best-effort; the TTL stays as the backstop.
- A crash loop must not spam release calls.
- Releasing a slot for a session that is somehow still alive elsewhere would be
  harmful; scope the release strictly to ids that local recovery has just marked
  `interrupted`.

## Notes / updates

- 2026-07-28 — Found by triaging six owner-reported defects from two real
  meetings. The `concurrency_limit` line was in the owner's own log; this is
  tier-1 evidence, not a replay.
- 2026-07-28 — The LUM-0138 patch was **live in the working tree** during this
  incident (`apps/api/src/app.ts` mtime 2026-07-26 17:00:09; the desktop points at
  `http://127.0.0.1:8787` per `apps/desktop/.env`, served by `tsx watch`). The
  owner therefore hit `concurrency_limit` *with that patch active*, which is what
  proves the two defects are distinct.
- 2026-07-28 — `tryOpenSession` was independently re-verified as genuinely atomic
  (`pg_advisory_xact_lock`) and genuinely idempotent for a repeated `sessionId`
  (`postgres.ts:1116-1186`), from the implementation rather than the comment. The
  LUM-0138 premise holds for its own defect.
- 2026-07-28 — Not verified: the owner's actual plan row and the server-side
  `live_session` rows for the incident. The mechanism is established from code and
  desktop logs; server-side row inspection would confirm it directly.
- 2026-07-28 — **Second defect found in the same repair path, and fixed
  (security/privacy pass).** `recover_orphaned_meetings_after_unclean_shutdown`
  filtered on `deleted_at IS NULL`, so a **soft-deleted** meeting stuck in
  `recording` was skipped on every launch — unrecoverable by design. The owner's
  session `548df061-…` is exactly this: `status='recording'`,
  `deleted_at=1785247500509`, `ended_at=NULL`. Proven against a read-only copy of
  his real DB: the old query returns **zero** rows and never sees it; with the
  filter dropped it returns exactly that session. Repair leaves `deleted_at`
  untouched, so the row stays in Trash — it simply stops being permanently stuck
  if restored.
- 2026-07-28 — Added a **second pass** for `recording` rows whose meeting already
  reached a terminal state (`done`/`interrupted`/`failed`). The meeting-driven
  pass cannot see these because the meeting status is already terminal. The
  owner's DB has **3** such rows (`57daaafa-…`, `ac90eb47-…`, `17ed5fae-…`), each
  advertising an active capture that does not exist. This is the local half of
  this ticket; releasing the **server** slot remains open and is still the
  ticket's primary defect.
- 2026-07-28 — Same session `548df061-…` also left **729 KB of unencrypted
  meeting audio** on disk at 0644 — one root cause, several harms. Tracked as
  LUM-0148.

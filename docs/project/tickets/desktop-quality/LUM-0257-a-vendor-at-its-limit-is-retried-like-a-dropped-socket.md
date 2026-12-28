# LUM-0257 — A vendor at its limit is retried like a dropped socket

**Status:** In Review
**Track:** desktop-quality
**Priority:** P1
**Type:** bug
**Owner:** Numan Ibn Mazid
**Created:** 2026-08-28
**Updated:** 2026-08-28
**Landed:** commit 6cce4788
**Issue:** #324
**Related:** LUM-0004, LUM-0065, LUM-0138, LUM-0144, LUM-0248

## What happens

Asked for as *"think and research about concurrent limit — speechmatics, soniox, elevenlabs and
others and adjust and resolve"*.

Much more already existed than expected. Two recordings cannot run at once inside one Lumen process
(a three-layer singleton), and Lumen's **own** account-level concurrency is complete — per-plan caps,
an atomic reservation under an advisory lock, stale-session reaping, HTTP 429 with reason
`concurrency_limit`, and a user-facing message.

What is missing is the **vendor's** no. Every vendor error was sorted into exactly two buckets:
terminate now, or retry blind. There was no third category, so a vendor saying *"you are at your
concurrent session limit"* was treated as a dropped socket.

The consequence is specific. The retry ceiling is 40 consecutive attempts at up to 8 s — about five
minutes — and it was sized in its own comment for "a Wi-Fi handover, a VPN reconnect or a laptop
waking up". A capacity cap is none of those. It will very likely still be full in five minutes, and
every attempt in between is another request against the limit that is already the problem.

## The part that stings

**The vendors already say why.** Soniox reports HTTP 429 with `error_type: "limit_exceeded"`, and
`soniox.rs` already parses both and puts them in the error string. Speechmatics uses error type
`quota_exceeded` and websocket close code `4005`. Every one of those strings was reaching the
classifier. Nothing read them.

## A second bug, found on the way past

Speechmatics spells its auth error the British way — `not_authorised`. The classifier tested only
`not authorized` and `unauthorized`, American spelling, with a space. So a genuinely **bad
Speechmatics key** did not match, was treated as transient, and was retried forty times over five
minutes instead of failing immediately with a message the user could act on.

## The fix

One shared `classify_live_error` with three outcomes — `Auth`, `Capacity`, `Transient` — replacing
three near-identical auth-only classifiers in Speechmatics, Soniox and ElevenLabs.

- **Auth is checked first**, because being wrong about auth is the worse error: it retries a
  credential that can never work. A message carrying both a 403 and the word "concurrent" is auth.
- **Capacity waits at least 10 s**, against the loop's 500 ms opening step. Speechmatics' own
  guidance for its over-quota close is a client retry interval of at least 5–10 seconds.
- Both spellings of *authorised* are recognised, with and without the underscore.

## Evidence

- Five tests: every documented capacity shape per vendor, both spellings of the auth error, ordinary
  drops staying transient, auth winning an ambiguous message, and the capacity floor applying only
  to capacity while leaving a grown backoff alone.
- Rust suite 1492 passed / 0 failed.

## Deliberately not done, and why

**Stress and load testing of the concurrency limit was requested and is not in this ticket.** Doing
it honestly means opening real vendor sockets against a real account, which spends money and, by
design, trips the very limits it measures. There is also a distinct gap it would expose that is a
server change rather than a desktop one:

> Nothing sums live sessions **across users** against the vendor's own quota. On a managed plan the
> vendor keys are Lumen's, so N users times their per-plan limit is unbounded against a vendor
> account cap. An audit already named this in 2026-06 — the per-user hole was closed, the aggregate
> one was not.

That is the more valuable half of the request and it needs a decision about spend before it starts.
The classification fix above is what makes the eventual test meaningful: without it, a capacity
refusal and a network drop are indistinguishable in the logs.

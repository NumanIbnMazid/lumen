# LUM-0248 — A network blip ends transcription for the whole meeting

**Status:** In Review
**Track:** desktop-quality
**Priority:** P1
**Type:** bug
**Owner:** Numan Ibn Mazid
**Created:** 2026-08-27
**Updated:** 2026-08-27
**Landed:** commit 730e82b8
**Issue:** #313
**Related:** LUM-0121

## What happens

Reported as *"Soniox reconnect exhausted — after internet connection restored"*. The session gives
up permanently and does not come back when the network does. The rest of the meeting is recorded
with no transcript.

## The mechanism

Two facts together, both read from the code rather than inferred.

**The attempt counter is never reset.** `reconnect_attempt` is declared once at
`transcription/soniox.rs:241` and incremented on every reconnect. Nothing sets it back to zero when
a reconnect *succeeds*. So it is not "six consecutive failures" — it is **six reconnects for the
entire meeting**. A two-hour call that survives five brief blips has one attempt left for the sixth.

**Six attempts is about twenty-four seconds.** `reconnect_backoff_ms` (`live_common.rs:1690`) is
`500ms * 2^(attempt-1)`, capped at 8 s:

| attempt | 1 | 2 | 3 | 4 | 5 | 6 | total |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| backoff | 0.5 s | 1 s | 2 s | 4 s | 8 s | 8 s | **23.5 s** |

So the budget is spent inside half a minute. A hotel Wi-Fi drop, a VPN reconnect, or a laptop
waking from sleep all outlast it. Once spent, the stream ends with a hard error and there is no path
back — which is exactly the reported symptom of "exhausted, and the internet is fine now".

**It is not a Soniox bug.** The identical shape is in `elevenlabs.rs:224`, `speechmatics.rs:327`
(`RECONNECT_MAX_ATTEMPTS = 8`) and `relay.rs:195`. None of the four resets the counter. Soniox is
simply where it was noticed.

## What "fixed" means

1. A reconnect that **succeeds** resets the budget, so the count means *consecutive* failures.
   Success must mean the stream actually carried data, not merely that a socket opened — otherwise a
   connect/drop loop resets forever and never surfaces a real outage.
2. While a recording is still running, a restored network **recovers the session**. An outage longer
   than the retry window must not be terminal; the ceiling on retrying should be the user stopping
   the recording, not a fixed count.
3. The user can see the state. A stream that is retrying is different from one that has given up,
   and right now both look like a transcript that stopped moving.
4. Audio recorded during the outage is not silently lost — or, if it cannot be recovered, the gap is
   stated rather than left as an unexplained hole in the transcript.

## Open questions to settle while implementing

- Should the outage window feed the existing post-meeting batch path (`speechmatics_batch.rs`,
  `assemblyai_gateway_recap.rs`) so the gap is filled after the fact?
- Does the managed single-use credential re-grant path (LUM-0121, `soniox.rs:299-350`) hold up
  across a long outage, or does it need its own backoff ceiling?

## Evidence required

A test that survives a simulated outage longer than the current 23.5 s window and resumes, and a
test that a genuinely dead endpoint still terminates rather than retrying forever.

## Done, and one correction

`ReconnectBudget` (`live_common.rs`) replaces the per-meeting counter in **Soniox**, **ElevenLabs**
and **Speechmatics**. A recovery returns the whole budget; the ceiling is 40 consecutive failures,
roughly five minutes at the 8 s backoff cap against about 23 s before. A recovery counts only if the
stream carried vendor traffic *and* lasted five seconds, so a socket that opens and dies cannot
refill the budget forever. Each vendor's managed re-grant failure spends from the same budget, since
during an outage the credential API is unreachable too.

**The relay was not affected, and this ticket said it was.** Re-reading `relay.rs`: every successful
connection leaves the loop (`ConnectedThenClosed` and `ConnectedError` both break), so the loop only
iterates on pre-connection failures and its counter was already a consecutive-failure count. The
original claim came from matching the shape of the code rather than its control flow. Its window is
still the shorter one, but that is a separate question from this defect and has been left alone
rather than changed without a reason to.

Five tests on the budget itself, including 500 blip-and-recover cycles that never exhaust it, a dead
endpoint that still terminates, and an assertion that the retry window outlasts four minutes.

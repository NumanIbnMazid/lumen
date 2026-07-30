# ADR 0001 — Bound the live uplink ring over strict losslessness

**Status:** Accepted
**Date:** 2026-07-29
**Decider:** Product owner (acting CEO)
**Related:** LUM-0090, LUM-0157

## Context

An unbounded producer/consumer queue cannot preserve realtime behavior when a
vendor socket is slower than capture. Delay and memory grow until the meeting
ends, while Stop can remain blocked behind stale audio. Synthetic slow-consumer
replays reproduce this mechanism without private meeting data.

## Decision

- Every live vendor adapter must enforce a finite audio-backlog cap.
- On overflow, discard the oldest queued audio, report the loss as typed
  degradation, and resume near the live edge.
- Stop and finalization must have hard cancellation deadlines.
- “Lossless” delivery may be an explicit diagnostic mode, never the silent
  production default.
- Speechmatics, Soniox, and ElevenLabs must share equivalent liveness tests.

## Consequences

The app may lose bounded audio during a sustained transport failure, but it
cannot silently turn a live meeting into an ever-growing delayed replay.
Diagnostics must show the shed duration so downstream transcript, recap, and
speaker-identity confidence can reflect the loss.

## Verification

Each adapter needs deterministic slow-socket and wedged-stop tests that assert:

1. backlog never exceeds the configured cap;
2. loss is surfaced;
3. Stop returns within its deadline; and
4. a subsequent recording can start.

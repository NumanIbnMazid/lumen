# LUM-0214 — Measure and bound visible live-caption freshness across vendors

**Status:** Ready
**Issue:** #276
**Track:** desktop-quality
**Priority:** P0
**Type:** bug
**Owner:** Unassigned
**Created:** 2026-08-11
**Updated:** 2026-08-11
**Related:** LUM-0090 (live latency), LUM-0191 (stable captions), LUM-0215 (queue bounds)

## Problem

Provider response time is not the delay a user sees. Audio can wait in a native queue, Tauri event,
React store, virtualizer, or paint scheduler. Vendor partial/final shapes also differ, so a
provider-side metric cannot prove equivalent live UX.

## Goals

- Measure queue-to-visible-paint freshness with privacy-safe counters.
- Give all vendors one shared partial-delivery and visibility-flush contract.
- Report provider finalization separately so it cannot hide UI lag.

## Non-goals

- Requiring every vendor to finalize at the same speed.
- Recording text, identifiers, audio, or raw vendor payloads in telemetry.
- Paid reruns without a separately authorized one-shot verifier lane.

## Scope

### In scope

- Bounded timestamps/counters at audio queue, vendor event, Tauri emission, store apply, DOM commit,
  and next paint.
- Shared coalescing, hidden/visible flush, stale-generation cancellation, and 10,000-line delivery.
- Speechmatics, Soniox direct/relay, and ElevenLabs normalized schedules.
- Synthetic jitter, burst, stall, reconnect, finalization, and backpressure replays.

### Out of scope

- Acoustic speaker thresholds, vendor pricing, and raw transcript observability.

## Implementation plan

1. Define a content-free revision clock carried across queue → native event → store → DOM → paint.
2. Instrument counts/durations only and prohibit text, keys, paths, and secrets.
3. Share partial scheduling/visibility rules and split partial/finalization summaries.
4. Add deterministic vendor-shaped backlog/visibility replays, then browser/native proof.

## Acceptance criteria

- [ ] Every visible partial has one correlated content-free queue-to-paint measurement.
- [ ] Deterministic p95 visible freshness is at most 250 ms and maximum below 500 ms.
- [ ] Finalization is reported separately and cannot make partial freshness pass.
- [ ] Hidden work stays bounded and return-to-visible paint occurs within 100 ms.
- [ ] Reconnect/meeting generations reject stale measurements and UI writes.
- [ ] A 10,000-line transcript has no full-document scan or unbounded DOM.
- [ ] Evidence contains no text, participant, audio, path, key, token, credential, or private id.

## Verification

- [ ] Pure timing/correlation tests with a fake monotonic clock.
- [ ] Cross-vendor synthetic queue/backpressure/visibility replays.
- [ ] Browser performance/paint observation at 10,000 lines.
- [ ] Desktop/Rust type, format, privacy, and bounded-output scans.
- [ ] Native disposable-root replay; paid evidence only under separate authority.

## Risks / edge cases

- Browser paint timing is approximate; deterministic clocks remain the correctness contract.
- Coalescing must not starve short interjections or terminal events.

## Owner review / decision

Any production telemetry rollout requires a separate privacy/retention decision; local content-free
acceptance instrumentation does not.

## Notes / updates

- 2026-08-11 — Skill selected: `ai-regression-testing` for equivalent vendor/visibility paths and
  stale-generation mutations.
- 2026-08-11 — LUM-0090 is Soniox-titled; this ticket makes screen-visible acceptance explicitly
  cross-vendor.

## Where the slow-connection lag comes from — read from the code, 2026-08-19

The owner reported that on a slow connection live transcription "is getting delayed and not
running realtime", and asked for the app to stay smooth on a poor link and on low-end hardware
(finding 2, and finding 7's other half).

The uplink is **already bounded**, so this is not an unbounded queue growing without limit:

- `LIVE_UPLINK_RING_CAP_SECONDS = 4.0` — retained audio the sender may fall behind by.
- `LIVE_UPLINK_RING_CEILING_SECONDS = 10.0` — hard ceiling, shed regardless of recovery.
- `uplink_ring_cap_seconds` clamps the user's setting into `[4.0, 10.0]`.
- Loss above the bound is typed and durable via `report_hard_limit_drops`, not silent.

**So the lag is a deliberate trade, and 4 seconds is its floor.** On a link that cannot keep up,
captions may sit up to four seconds behind before anything is shed, because the design prefers
keeping the audio to keeping up. The comment at the ceiling says so directly: shedding is "the
same loss, made visible and made early".

The consequence for this ticket: **a reader who would rather lose a little audio than fall four
seconds behind has no way to say so.** `clamp` raises any smaller setting to 4.0, so the floor is
not reachable from the settings surface. That single constant is the knob finding 2 is asking
about.

Whether to lower it is the owner's call, not an agent's: it trades transcript completeness for
freshness, and the right answer differs between a recorded meeting somebody will read later and a
live conversation somebody is following now. Worth noting that "low hardware resources" and "slow
internet" pull the same lever here — both show up as the uplink failing to drain in real time.

### Correction: the ring floor is not the cause, and lowering it was tried and reverted

The section above named the 4 s floor as the knob finding 2 is asking about, and offered it to
the owner as a tradeoff. The owner chose to make it a reader setting. Implementing that surfaced
the constant's own derivation, which refutes the premise:

> **Liveness.** Soniox holds ≈4.1 s of provisional context before a stable final. Capping the
> uplink at 4 s keeps this link at most equal to the vendor's own irreducible term, so the uplink
> stops being the dominant contributor.

The ring was **already** sized so it is not the dominant source of lag. A reader who dropped it
to 1 s would shed audio on every jitter and still watch captions arrive ≈4.1 s late, because the
vendor's own context window sets that floor. "Reads as faster, behaves as broken."

The recovery half is equally load-bearing: at a conservative 1.16× recovery rate a backlog of C
seconds needs `C / (rate − 1)` to clear, and 4 s was chosen because it clears in 25–46 s — inside
a meeting. It is a bound on how far behind the uplink may fall, not a preference.

The change was implemented, the suite failed
(`ring_cap_floors_at_the_measured_recovery_bound_and_honours_a_larger_request`, whose comment says
plainly *the cap exists to keep the stop-time barrier solvent, not to express a preference*), and
it is reverted. Nothing about the transport changed.

**So finding 2 does not live here.** The lag a reader sees on a slow link is dominated by the
vendor's provisional-context window, and shortening Lumen's own buffer cannot move it. Anything
that does move it has to act on when a *provisional* caption is shown, not on how much audio is
retained — which is this ticket's actual subject, visible-partial freshness.

**One real defect was found and kept.** `default_live_transcript_uplink_max_seconds` returned
`2.0` while `uplink_ring_cap_seconds` raised anything below `4.0` to `4.0`, so the stated default
was fiction — no session ever ran at two seconds, and a comment in `speechmatics.rs` repeated the
wrong number. The default now says 4.0, which is what sessions have always done. Behaviour is
unchanged; the documentation stopped lying.

**The measurement already exists.** `UplinkDrainMeter` tracks audio seconds delivered per wall
second, both over the last interval and since the stream opened (`UplinkDrainReading`), which is
exactly the "am I keeping up" signal this ticket wants to bound. What is missing is not
instrumentation but a decision about what to do when it reads below 1.0, and whether the reader
is told.

Read from the source, not measured on a live slow link — that part still needs a real session on
a throttled connection.

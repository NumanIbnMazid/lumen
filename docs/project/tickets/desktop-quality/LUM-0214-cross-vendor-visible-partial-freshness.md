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

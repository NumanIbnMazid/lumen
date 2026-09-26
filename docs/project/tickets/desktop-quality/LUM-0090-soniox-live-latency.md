# LUM-0090 — Soniox live transcription latency must remain realtime

**Status:** Todo
**Track:** desktop-quality
**Priority:** P0
**Owner:** Unassigned
**Created:** 2026-07-12
**Updated:** 2026-09-26
**Issue:** #129
**Related:** LUM-0062, LUM-0063, LUM-0088, LUM-0103

## Problem

Soniox captions can accumulate enough end-to-end delay that the live transcript
no longer feels live. The relay, provider-final timing, local buffering,
speaker processing, persistence, and rendering clocks must be measured
separately; a single UI timestamp cannot identify which stage caused a spike.

Historical private-runtime measurements were removed under LUM-0186. They are
not acceptable regression evidence. The durable evidence for this ticket must
come from registered public-labelled audio and isolated synthetic fault
injection.

## User impact

During interviews, support calls, and fast meetings, delayed captions make
speaker corrections confusing and can cause users to stop recording or assume
speech was lost.

## Goals

- Keep partial captions responsive and final captions bounded under normal load.
- Attribute latency to capture, relay, provider, local processing, persistence,
  and render stages.
- Preserve transcript order and finality when the network stalls or reconnects.
- Compare Soniox with Speechmatics and ElevenLabs using the same replay corpus.

## Non-goals

- Hiding latency by rendering stale partial text as final.
- Changing speaker thresholds without a labelled DER measurement.
- Using private recordings as committed fixtures.

## Implementation plan

1. Emit monotonic stage timestamps for capture, relay send/receive, provider
   partial/final, local ingestion, persistence, and first render.
2. Extend the isolated desktop replay harness with deterministic jitter,
   packet-delay, reconnect, and provider-final delay profiles.
3. Replay the registered LibriSpeech, authoritative AMI, multilingual, and adverse
   fixtures through all implemented live vendors.
4. Report p50, p95, p99, maximum, transcript loss, duplicate-final count, and
   out-of-order count per stage and vendor.
5. Add a long-session soak and bounded-memory assertion.
6. Surface an honest degraded/reconnecting state when the latency budget is
   exceeded.

## Acceptance criteria

- [ ] Median partial-caption latency is at most 1.0 s on the standard replay.
- [ ] P95 final-caption latency is at most 3.0 s and no unexplained sample is
      above 5.0 s on the standard replay.
- [ ] Reconnect and jitter profiles produce no lost or duplicated final words.
- [ ] Timestamps remain monotonic and final rows remain ordered.
- [ ] The UI distinguishes listening, degraded, reconnecting, and stopped.
- [ ] The all-vendor report uses the same registered labelled inputs.
- [ ] No private audio, identifiers, paths, or meeting-derived fixtures enter
      repository artifacts.

## Verification

- `bash scripts/speaker-harness.sh`
- isolated native desktop replay for Soniox, Speechmatics, and ElevenLabs
- long-session replay with injected jitter and reconnect
- desktop unit, integration, typecheck, and Rust tests
- `pnpm privacy:check`

## Rollout and risks

Instrumentation must avoid transcript text and participant identity. Provider
timestamps use different semantics, so the report must retain raw stage clocks
and document each derived metric. Threshold changes require before/after WER,
CER, DER, latency, and stability comparisons.

## Notes

- **2026-07-30:** private-runtime evidence was removed. Status remains In
  Progress until a final immutable candidate passes the public-fixture
  all-vendor gate and native UI verification.

## Board sync — 2026-09-26

Todo: Nobody is working on this now, so it moves out of In Progress. All acceptance boxes unchecked; 8 weeks stale; the redesign explicitly leaves vendor finalization speed unchanged

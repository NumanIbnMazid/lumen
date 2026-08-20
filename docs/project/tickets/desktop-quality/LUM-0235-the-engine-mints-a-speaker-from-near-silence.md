# LUM-0235 — The engine mints a speaker from near-silence

**Status:** Todo
**Track:** desktop-quality
**Priority:** P2
**Type:** bug
**Owner:** Unassigned
**Created:** 2026-08-19
**Updated:** 2026-08-21
**Issue:** #296
**Related:** LUM-0193, LUM-0206, LUM-0231

## What happens

All three vendors' Leg A condition tests fail identically on 30 s of near-silence:

```
[live soniox near-silence] rows=0 characters=0 unattributed=0 durable_speakers=0/0 engine_speakers=1
[live-speakers Soniox] engine=1 projected_durable=0
Soniox originated 1 speaker cluster(s) from near-silence — the engine invented a participant
nobody spoke as
```

Identical on Speechmatics and ElevenLabs. The input is measured and above the floor:
`peak=192 rms_dbfs=-49.4 silence_floor_dbfs=-54.9 saturated=0 nonzero=478818` — low-level dither,
not digital silence.

Every leg proved it was measurable first: `worker_started=true`, `embedder_loaded=true`,
`acoustic_settled=true`, and Soniox additionally `uplink_wire_audio_ms=30000`.

## Confirmed pre-existing

Verified by running the same paid leg in a detached worktree at commit `ab0254b8`, immediately
before this session's work: **identical `engine_speakers=1` and the same assertion failure.** Nothing in
LUM-0227, LUM-0231, LUM-0232 or LUM-0233 causes it.

## Why it matters even though the user sees nobody

`projected_durable=0`, so on this session a reader sees no participant. The test gates on the
engine's own cluster count deliberately, and says why
(`live_vendor_conditions.rs:628-634`):

> The projection drops every cluster that owns no committed row, so on a session that commits
> nothing it reads zero however many participants the local acoustic path minted from the dither —
> it cannot observe this defect.

A cluster born from noise is only invisible while it owns no row. In a real meeting the same
dither arrives *between* turns, and a cluster minted there can then absorb speech and become a
phantom participant — which is the "Speaker N nobody recognises" class of report.

## Scope

The local acoustic path should not originate a cluster from audio that never crosses a speech
threshold. Look at the VAD gate and `degenerate_audio.rs` — a degenerate or near-floor window
should be rejected before it can seed a cluster, not merely fail to become durable.

## Out of scope

- The UI projection. It is already correct; making the engine honest is the fix.
- Weakening the assertion. The test is right and its reasoning is recorded in the file.

## Acceptance

- `{soniox,speechmatics,elevenlabs}_near_silence_invents_no_speakers` pass with `engine=0`.
- No regression in the other six condition legs, which currently pass.
- Speaker gates (`bash scripts/speaker-harness.sh`) hold their published DER/F1 floors.

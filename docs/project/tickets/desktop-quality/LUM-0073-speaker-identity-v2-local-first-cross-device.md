# LUM-0073 — Speaker identity v2: local-first diarization + cross-device recognition

**Status:** Blocked
**Track:** desktop-quality
**Priority:** P0
**Created:** 2026-07-11
**Issue:** #212
**Design doc:** `docs/project/redesign/speaker-identity-v2-design-2026-07-11.md`
**Related:** LUM-0067/0068/0069/0070/0071/0072 (the acoustic engine this re-owns), LUM-0033 (data plane)

## Summary

Owner-approved (Option B): make the LOCAL acoustic pipeline the sole source of speaker
identity (vendor = ASR text only), and add cross-device recognition of enrolled voices.
Eng-review lens splits this into two independently-shippable tracks with opposite risk:

- **Track A (LUM-0073a) — local-first attribution.** Safe, reversible, feature-flagged,
  DER-gated. Fixes the reported over-splitting + vendor-switch inconsistency. **Buildable now.**
- **Track B (LUM-0073b) — cross-device encrypted voice-library sync.** Biometric data to
  cloud → privacy/legal one-way door. **Gated on owner decisions D1–D4 + /cso + GDPR review.**
- **Track C (LUM-0073c) — on-device acoustic diagnostic surface.** Cheap, ships now,
  de-risks A/B by making the pipeline observable.

See the design doc for the target architecture diagram, per-slice breakdown, edge cases,
test plan, rollout/reversibility, and the D1–D4 decision briefs.

## Owner decisions blocking Track B

- D1 privacy posture (opt-in biometric-to-cloud, GDPR special-category).
- D2 cross-device key management (user-scoped key; server holds ciphertext only).
- D3 centroid conflict resolution (count-weighted merge, not last-write).
- D4 model-generation migration (tag guard; re-enroll CAM++ voices once).

## Next actions

1. Build Track C (diagnostic) + Track A1 (local speaker-timeline query) — no gates.
2. DER-gate Track A before flipping `identity_source` default to `local`.
3. Resolve D1–D4 via /cso before Track B code.

## Board sync — 2026-09-26

Blocked: Needs an owner decision: The local-engine half is proceeding and largely landed; the cross-device half explicitly waits on 4 named decisions (privacy posture, key management, conflict resolution — likely already resolved by LUM-0078 — and model migration)

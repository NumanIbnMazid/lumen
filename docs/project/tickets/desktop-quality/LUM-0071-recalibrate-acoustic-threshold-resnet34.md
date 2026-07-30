# LUM-0071 — Recalibrate acoustic match threshold for ResNet34 (0.70 → 0.45)

**Status:** Blocked (needs owner on-device verification — see the GitHub issue comment)
**Track:** desktop-quality
**Priority:** P0
**Created:** 2026-07-11
**Updated:** 2026-07-11
**Issue:** #111
**Related:** LUM-0067 (ResNet34 embedder — the swap that invalidated the old threshold), LUM-0069/0070 (engine-fork + vendor-relabel-heal fixes that this gate was silently blocking), LUM-0056 (DER bakeoff that measured 0.45), LUM-0055 (speaker identity core)

## Problem

THE root cause of the persistent speaker over-splitting across three owner live
tests (Host repeatedly becomes "Speaker 2/3/4" and never re-matches himself).

Every acoustic gate — turn assignment (`assign_turn_acoustically`), library
recognition (`acoustic_library_match`), and the LUM-0070 consolidation/heal — is
cosine-gated at `MIN_ACOUSTIC_COSINE_FOR_MATCH = 0.70`. That value was tuned for the
old **CAM++** embedder. The shipped **WeSpeaker ResNet34-LM** (LUM-0067) produces
same-speaker cosines of **~0.45–0.55**, drifting lower on short turns — so 0.70 sits
*above the same-speaker signal*. Consequences:

- No turn ever matches an existing voice → label-less vendors spawn a new cluster per turn.
- No cluster is ever acoustically recognized → enrolled names never re-attach.
- No split ever consolidates/heals → every vendor re-label is permanent.

A physical voice literally cannot re-match itself. This is why LUM-0069 and LUM-0070
(both real fixes) were invisible on-device: this gate blocked them. Their unit tests
use orthogonal vectors (cosine 0.99 same / 0.0 different), nowhere near the real
0.45–0.55 regime, so the suite stayed green while the device stayed broken.

The LUM-0056 DER bakeoff measured this precisely
(`docs/audits/speaker-diarization-der-findings-2026-07-10.md`): "0.70 over-splits
2–15×; label-free optimum ~0.45–0.50" and recommended shipping 0.45 — but the default
was never actually lowered (desktop const, managed catalog, and dashboard all stayed 0.70).

## Fix (landed 2026-07-11)

- `gates.rs`: `MIN_ACOUSTIC_COSINE_FOR_MATCH` 0.70 → **0.45**;
  `MAX_ACOUSTIC_COSINE_FOR_DISTINCT` 0.45 → **0.30** so a real "unsure" band
  (0.30–0.45) survives below the new match floor (else veto/fork collapses onto match).
- `mod.rs`: consolidation auto-merge now uses the **managed** `match_threshold`
  (calibrated, live-tunable), not a fixed 0.70 const (removed
  `MIN_CENTROID_COSINE_FOR_AUTO_MERGE`). D-SPK-1 veto + authority guards unchanged.
- `packages/billing-core/catalog.ts` + dashboard `PlanRevisionModal`: managed default
  0.7 → **0.45** (this is the value that actually reaches the device via `trusted_config`).
- der_eval doc + the one boundary unit test recalibrated.

Tests: speaker_engine 106 + full desktop lib 444 (serial) + billing-core 73 +
shared-contracts green.

## Remaining / risk

- **Owner on-device re-verify.** Expected: the Host stays one identity; a vendor
  re-label may flash "Speaker N" for ~2 turns, then merge back.
- The threshold is **live-tunable via the dashboard** (no rebuild) — if 0.45 is still
  off for this hardware/mic, sweep it without shipping code.
- **If it STILL over-splits after this**, the next hypothesis is that the acoustic
  embedding pipeline is not running on-device at all (ResNet34 / pyannote-seg model
  not downloaded or failing to load) — in which case no threshold helps. That needs
  on-device logs or a diagnostic surface (candidate follow-up: expose
  "acoustic engine active / N turns embedded" in the app so this is observable without
  reading Rust logs).

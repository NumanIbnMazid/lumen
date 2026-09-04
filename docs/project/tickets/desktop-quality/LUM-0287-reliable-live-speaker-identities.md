# LUM-0287 — Reliable live speaker identities and turn boundaries across vendors

**Status:** In Progress
**Issue:** #419
**Created:** 2026-09-05
**Updated:** 2026-09-05
**Landed:**
**Owner:** Numan Ibn Mazid
**Track:** desktop-quality
**Priority:** P0
**Type:** bug

## Problem
Live captions sometimes swap people, assign trailing words to the next speaker, leave known voices unnamed, and resolve identities too slowly. Prior saved-row improvements do not establish live correctness; some identity benchmarks reuse enrollment excerpts and cannot support held-out recognition claims.

## Goal and scope
Trace and reproduce these failures, repair the shared acoustic identity and attribution pipeline, and verify Soniox, Speechmatics, and ElevenLabs using labeled clean and adverse inputs. Preserve vendor independence, manual corrections, privacy, and normal account and routing controls. Scope includes a trustworthy held-out evaluation path, short-turn and boundary regressions, live correction latency, and native desktop validation. Unrelated UI redesign, production data changes, and universal accuracy guarantees are out of scope.

## Acceptance and verification
- Regression cases prove each repaired mechanism fails before and passes after.
- Report wrong attribution, unnamed share, speaker count/fragmentation, boundary contamination, and correction latency separately for live and saved output.
- Evaluate no-library and held-out-library conditions; do not claim recognition from reused enrollment audio.
- Exercise labeled clean, short-turn, noisy/codec, and natural overlap conditions across all three real vendor APIs; record untested conditions honestly.
- Run focused Rust/TypeScript tests, applicable acoustic harnesses, native replay and UI observations, ticket guards, independent review, and full clean-commit `pnpm ci:parity` before merge.

## Delivery authorization
The owner explicitly requested this repair, real vendor API usage, test-account replay and normal admin bonus grants when needed, and merge to main without waiting for GitHub CI because billing/usage prevents it. This specific change will use the recorded local-verification protocol, with independent review and the full parity report attached before merge. Existing billing follow-up LUM-0243 remains applicable.

## Plan
1. Audit live engine, row attribution, vendor adapters, and evaluation provenance.
2. Reproduce root causes and capture baseline metrics.
3. Implement bounded fixes with regression tests, integrating overlapping modules sequentially.
4. Run real vendor and desktop matrix; review independently; fix any demonstrated regressions.
5. Record clean-commit parity, merge via PR, and synchronize tracking.

## Working assumptions and capabilities — 2026-09-05
M1 supervised work, one accountable root with up to three bounded workers. Discovery reviewed available skills, agents, and governed commands. Selected debugger and explorer agents for independent failure mechanisms; reviewer/verifier roles at their phase boundaries. Use repository live testing runbook and fixture registry; add database or provider skills only when those domains are touched. Budget follows repository ceilings, with checkpoints per unit. Perfect accuracy on arbitrary audio cannot be promised; observed failures and coverage gaps remain explicit.

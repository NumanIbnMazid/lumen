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

## Progress — 2026-09-05
Implemented and locally tested: recognition after acoustic evidence arrives even before vendor finals; reconsideration of an automatic name when a decisive library challenger appears; preservation of unlabeled Speechmatics words and their timing. Focused engine tests passed 112 cases with one ignored; worker tests passed 68; Speechmatics tests passed 73, including two review regressions that failed before their fixes.

Added separate synthetic enrollment and meeting utterances, five evaluation voices including an unseen control, seven short turns, and a frozen clean/adverse pair. Four generator tests pass. All six real-vendor baseline legs completed with loaded/settled acoustic engines and no dropped input. The independently reviewed scorer has 26 passing tests and refuses invalid provenance or failed captures. Known-speaker accuracy ranges from 0% to 46.6% across the clean/adverse baseline: several voices collapse into one cluster before naming. These are headless native-core results, not desktop UI acceptance. A separate ideal-utterance diagnostic correctly matches all 12 longer known-speaker turns in both variants and rejects the long unseen-speaker control; the seven short turns produce no standalone embedding. This isolates live assignment as a remaining failure and does not establish short-turn or live accuracy.

The next repair addresses late acoustic evidence for a committed mixed-speaker sentence. It spans the shared Rust buffer/worker, frontend snapshot and delta reconciliation, and coherent saved row/word evidence. Corrections must preserve all source text, retain the parent row ID, protect manual edits, and reject stale responses. Frontend reconciliation passed 101 focused tests and independent review. Structural Rust and persistence work remain in progress; review found stop/receipt edge cases that are being repaired. The incoming-library assignment draft reproduces cross-speaker centroid contamination and delayed first identification, but is not accepted until all assignment writers, negative corrections, borrowed audio, and bounded Soniox planning obey the same evidence policy.

Native permission preflight found Accessibility and Screen Recording unavailable to the automation host. The owner has been asked to enable them; acoustic and code work continues. No native UI result is claimed. Browser design QA checked synthetic live captions in Daybreak and Midnight and verified collapse removes transcript rows; this does not prove native or acoustic correctness. The dedicated replay API is healthy and the test account has allowance; no bonus grant was needed.

## Working assumptions and capabilities — 2026-09-05
M1 supervised work, one accountable root with up to three bounded workers. Discovery reviewed available skills, agents, and governed commands. Selected debugger and explorer agents for independent failure mechanisms; reviewer/verifier roles at their phase boundaries. Use repository live testing runbook and fixture registry; add database or provider skills only when those domains are touched. Budget follows repository ceilings, with checkpoints per unit. Perfect accuracy on arbitrary audio cannot be promised; observed failures and coverage gaps remain explicit.

# LUM-0287 — Reliable live speaker identities and turn boundaries across vendors

**Status:** In Progress
**Issue:** #419
**Created:** 2026-09-05
**Updated:** 2026-09-06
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

The late-boundary repair is integrated on the working branch after independent review: 183 buffer tests, 68 worker tests and 27 ElevenLabs tests passed. It preserves source text and word evidence, rejects stale/manual/conflicting changes, and uses bounded retained receipts. The save consumer now snapshots rows and word evidence atomically; 15 document tests and the existing rebuild regression passed, including a race reproduced before the fix. Frontend reconciliation passed 101 focused tests. None of these results establishes correct acoustic clustering by itself.

All six empty-library clean/adverse vendor legs also completed with valid capture provenance and no unexpected names/profile links. They expose only two or three visible clusters against five reference voices; optimal anonymous source-interval correctness ranges from 26.7% to 52.1%. This is a failing headless baseline, not word DER or release acceptance. The intermediate real desktop binary completed an isolated managed Soniox recording and save: its saved document and relational rows agree, but the post-recording pass still merges one reference voice into another. Live and post-recording assignment require separate fixes. Incoming-library guards and the independent saved-row attribution path are now under repair and review.

Added a separate frozen short-turn fixture with 15 utterances and ten naturally spoken turns between 1.27 and 1.92 seconds, covering early and returning voices including the unseen control. Five generator tests and the focused capture tests passed; the generator refuses to overwrite an existing generation. Final measured vendor comparisons remain pending the acoustic fixes.

Native Accessibility and Screen Recording remain unavailable to the automation host on recheck. The earlier request to enable them is pending; no native button or screenshot acceptance is claimed. Browser design QA checked synthetic live captions in Daybreak and Midnight and verified collapse removes transcript rows. The dedicated replay API remains healthy; no bonus grant was needed. Hosted CI billing does not stop local verification, and the owner-authorized PR merge remains planned after actual acceptance and clean-commit parity.

## Current measured result — resumed 2026-09-05
The incoming library guard, saved local separation constraints, and preservation of source-specific uncertainty are integrated on the working branch after independent review. In six new clean real-vendor headless runs, all captures passed provenance and health checks. With a held-out library, correctly named source intervals increased to 51.4–55.9 seconds across vendors, compared with 26.3–30.2 seconds in the earlier intermediate runs. An unfamiliar voice still received false names for 2.2–3.5 seconds. Without a library, all three vendors still expose only two visible speakers against five reference voices. These results identify remaining failures; they do not establish release acceptance.

Fresh natural-audio captures completed across all three vendors. Terminal attribution of transcribed rows scored 90.3–96.8% against their dominant reference speaker; this conditional measure excludes missing transcription and is not diarization error rate. A separate saved-output comparison exposed a row-size dependency: word-sized Speechmatics rows produced 127 clusters. Saved attribution is being rebuilt around independent acoustic spans while preserving original transcription rows. Live source-specific correction and anonymous separation remain in progress. The fresh caption replay suite has 12 failures out of 118 tests, concerning settled-row migration and missing provisional-capture evidence; unknown-speaker dwell checks passed in these fresh captures. Final gates have not passed.

The interrupted session preserved committed changes and all six vendor results, but temporary uncommitted worker changes were lost. Remaining workers now use durable worktrees and will rerun verification on reconstructed source. The scoped debugger, implementer and independent reviewer roles are continuing; the previously selected repository verification skill remains applicable at the final gate. Main has not been updated yet.

## Current repair and review — 2026-09-06
Source-specific caption rendering is integrated after independent review. It preserves an explicitly withdrawn identity, applies a newer correction only to its source fragment, rejects stale snapshots, and keeps repeated words and partial text intact. The final focused frontend suite passed 242 tests across 13 files; desktop typechecking passed. Browser checks covered the changed caption states in Daybreak and Midnight. This does not establish native UI or acoustic accuracy.

The new saved acoustic-span candidate sharply reduces wrong assignments, but rejects too many coarse caption rows. On frozen natural-audio inputs, correctly attributed source intervals changed from 8.2 to 91.5 seconds for Speechmatics, 84.2 to 66.1 for Soniox, and 107.6 to 56.9 for ElevenLabs. The denominator is 139.45 source-speaker seconds, counting overlapping speakers separately. These are failing candidate results. Further diagnostics will separate acoustic support from row-level refusal; the candidate is not approved for release.

Independent review caught an unreachable original-source correction predicate and a short-evidence case that could invent separate speakers from noisy local boundaries. Both are under repair with concrete regression controls. The shared strict frame-support helper is reviewed and integrated. A separate caption replay investigation found one lossless late-boundary repair causing visible line reflow; the existing stability gate remains failed. Final cross-vendor, short/adverse, native, and clean-commit parity checks remain outstanding. Main has not been updated.

The saved-session evaluation lane is now committed and independently reviewed. It runs the real acoustic algorithm over unchanged frozen vendor rows, with separate enrollment audio or no library, and checks exact capture provenance. All 131 transcription QA script tests passed, as did five focused Rust fixture tests. Both real-model smoke runs completed and scored successfully, while exposing existing accuracy failures: four clusters against five reference voices and 14.8 seconds assigned the wrong known name. Successful evaluation does not mean the feature passed. Review of live recovery also found a second proof gap: its component test paired a row and job that the production caller does not create. The actual queue path is now being tested before accepting that fix.

New short-turn recordings completed through all three real vendor APIs using the committed, reviewed word-evidence capture. All captures passed health and provenance checks, and every final row retained lexical evidence: 28 rows for Soniox, 103 for Speechmatics and 29 for ElevenLabs. The current live baseline still exposes four speakers against five reference voices; the unfamiliar voice received a saved name for 5.6–6.0 seconds. These are failing headless results, not native desktop acceptance.

The saved acoustic trace now separates two causes: a clean source from one reference voice is merged into another during initial clustering, and some model spans marked as a single speaker contain actual speaker changes. Word splitting alone cannot fix either bank error. The proposed overlap recovery also adds incorrect attribution, so it remains on its measurement branch. A real live worker regression now verifies withdrawal of a wrongly inherited name and preservation of a same-speaker continuation; review is fixing a later merge case before integration. Full library-policy consistency, anonymous separation, saved persistence and native verification remain open.

Complete voice-library loading is now committed after independent review. Live and saved callers no longer publish positive voiceprints when reading previous corrections fails; a live refresh retains its last complete state. Current-meeting corrections also survive a stale refresh after their persistence queue drains. Three concrete failure cases were reproduced before repair and pass afterward. Verification includes 229 database tests, 37 saved-replay tests, both existing enrollment-refresh tests and 364 engine tests; the existing thin-observation assertion still fails and is being assessed against the source-specific attribution contract. The live matcher has also been extracted without changing its decisions, ready for consistent saved naming. No full-feature acceptance or main merge is claimed.

## Working assumptions and capabilities — 2026-09-05
M1 supervised work, one accountable root with up to three bounded workers. Discovery reviewed available skills, agents, and governed commands. Selected debugger and explorer agents for independent failure mechanisms; reviewer/verifier roles at their phase boundaries. Use repository live testing runbook and fixture registry; add database or provider skills only when those domains are touched. Budget follows repository ceilings, with checkpoints per unit. Perfect accuracy on arbitrary audio cannot be promised; observed failures and coverage gaps remain explicit.

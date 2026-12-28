# Provider continuity and PR integration run

Snapshot: September 14, 2026. Status: unfinished. Tickets LUM-0287–0291, issues #419–422 and #424. Draft PR #423 is stacked on #418.

## Goal and decisions

Allow local or vendor diarization independently of live transcription, preserving permanent profiles and corrections. Add managed AssemblyAI and Muse, repair speaker attribution, and verify real recording/save behavior. The owner subsequently authorized review and merge of all six open PRs (#345, #347, #348, #349, #418, #423) with billing-blocked hosted CI bypass and requested versioned run records.

Use independent reviews and local verification before integration. Keep credentials server-side, scope temporary labels per connection, and retain unsupported words as unknown. Preserve historical captures and thresholds. Public or synthetic fixtures and disposable stores remain the test boundary.

## Implemented before September 9 review

Provider adapters and signed relays; source-scoped identity updates and enrollment guards; unconditional release-build cluster insertion; terminal boundary repair; persisted caption lineage and atomic manual edits; owner-scoped correction controls; explicit admin inheritance clear; partial-unknown word partitioning and saved-unknown protection. Details are in PR #423 and the synchronized tickets.

## Measured verification

- Full local verification passed 30 harness checks, formatting, version checks and 14 typechecks, then retained 14 TypeScript failures: 2,861 passed and 45 skipped. The separate native suite retained one failure: 1,775 passed and 71 skipped. Full acceptance remains open.
- AssemblyAI direct probe retained all 131 reference words, with zero normalized word/character errors, but returned two labels for five synthetic voices.
- A four-reader native headless local replay improved rough duration attribution from 57.99% to 77.46%, with five unknown rows. This is not DER, a deterministic same-output benchmark, or native UI acceptance.
- The final driven desktop binary recorded and saved the registered 48-second fixture. All 22 rows matched the saved document and presentation lineage. Word/character errors were zero; four speakers were assigned against five references. This does not pass speaker accuracy.
- September 9 Muse direct vendor-mode probe completed all 48.0515 seconds: 131/131 words, zero normalized word/character errors, five returned labels, no unlabelled final rows, and 444 ms final drain. Protocol test only; label count alone does not prove correct ownership.
- September 9 Accessibility and Screen Recording preflights both passed; Muse key presence passed without exposing its value. Native interactive verification resumes.
- Hosted speaker CI executed zero steps due to billing/spending limits. GitGuardian passed at the prior published head. No hosted-CI pass is claimed.

## September 9 review and work in progress

Independent reviews identified account/key and escrow concurrency defects in transcript sync, incomplete organisation cursors/retry and filing watermarks, test-lock inversion, ignored negative speaker examples in saved attribution, and unbounded/non-cancellable saved clustering. Repairs and fresh reviews precede merges. The older handoff is being marked historical. A test cleanup helper was also found to reach real credential persistence; older-candidate parity was stopped before its Rust tests, and unit-test persistence isolation is being repaired.

No PR has been merged in this resumed boundary. Updated per-PR reports accompany this record. Raw runtime files remain local. Cost is unmetered, not zero.

### 2026-09-09 — first integration completed
PR #349 merged to main as `ad262f6a5a63d8b357e952c5a3fc8d68a786e0ff`. The squash tree exactly matches the independently reviewed and fully verified `51a18337cbee58022b6cb19794a472d85793e333`: local parity passed all applicable jobs, with TypeScript2639 passed/84skipped and Rust1591 passed/51skipped. Evidence: https://github.com/NumanIbnMazid/lumen/pull/349#issuecomment-5590097945. Hosted CI remains billing-blocked; #390 tracks the hosted rerun. Five other PRs remain in progress.

PR #348 merged to main as `912eb1d690d8386980e0dd19c999c6f28ab79a43` after independent review and complete local parity at9371f57d6b8a85853644788f792d68a796853d10. TypeScript2639/Rust1591 passed; documented skips and host coverage gaps remain. Four PRs remain:345,347,418,423. Evidence: https://github.com/NumanIbnMazid/lumen/pull/348#issuecomment-5590221742.

## September 14 earlier repair checkpoint

Two of the six original PRs are merged (#348 and #349). Four remain open (#345, #347, #418 and draft #423); none of the following branch changes is a main-branch release claim.

Reviewed commits on the speaker branch:

- d5ffe409: clean new voices cannot contaminate a prior speaker after refused admission. Typed admission teaches each source once; constrained first sources stay out of unconstrained deferred recovery. Current source remains unresolved when evidence is insufficient.
- edc88f99: saved attribution respects negative-only profiles and selected evidence, with bounded/cancellable processing and no partial persistence.
- f179b717: thin identity regressions distinguish later different voices from corrections supported by the original source audio.
- dda5adb1: witnessed legacy caption containers stay stable while text and current speaker ownership remain exact.
- 0057c09d: missing provider pricing defers the entire usage batch with an explicit retriable response. No free or substitute vendor rate is invented.
- 746424c0: recording clocks retain seconds beyond an hour; paused/saving/saved states are scoped to the meeting; captions survive saving; notes cannot inherit another recording's clock; estimated seek times and ranges are qualified. Pulse uses backend caption-refusal authority rather than a stale account snapshot.

Verification: current speaker/live-buffer/saved-attribution selection passed644 tests; independent same-window review passed5. Original time/lifecycle focused gate passed182 tests, paragraph estimate gate52, and independent lifecycle review19. A subsequent native-found stale Pulse refusal passed3 independent component tests. Full desktop package remains failed:1899 passed,11 frozen caption-quality failures,37 skipped;23 test-bridge errors were repaired. API/packages passed896 tests with8 existing database skips; parent independently ran9 pricing-related checks. These selections are not complete clean-commit merge parity.

Native interactive observations: a fresh bundled app used an empty disposable store, normal test-account trial/plan flow, English and system audio off. A 15-second Muse diagnostic produced transcript rows while Pulse falsely claimed exhausted minutes; that display error was reproduced and repaired. A rebuilt full-fixture attempt visibly showed the correct Live state, but its controls were changed during playback. It is an interrupted run, not an accuracy pass. No full current vendor/local portability matrix has passed.

Remaining: resolve current backend/presentation quality against frozen source receipts; complete uninterrupted native/live/saved acceptance; repair PR345's guarded materialization deadlock, legacy overwrite risk, missing backup reconciliation and first-use setup; review/integrate PR347; provide audited admin creation of verified live rate cards; run exact clean-commit parity and independent review before the four remaining authorized merges. Historical zero-Unknown assertions must not be satisfied by guessing neighboring identities. Raw recordings, snapshots, runtime logs and machine paths stay local and ignored.

## September 14 integration and pricing update

Three original PRs are now merged: #345, #348 and #349. PR #345 landed as commit SHA `a741e52af7e85680e03e435071260309ce4188de`, with a tree identical to reviewed candidate `1988f4f3280fe88352ff5b5165f4534a042452c2`. All applicable clean-commit local parity jobs passed: TypeScript2651 passed/84 skipped and Rust1639 passed/51 skipped. The absent Python sidecar jobs skipped just as they do in the hosted workflow. Current hosted run34775306873 executed zero steps because of billing. The PR records the full report, owner authorization and coverage gaps, with rerun follow-up #390. Real two-device restoration remains untested; LUM-0269 and both board status fields are In Review.

Commit SHA `f1bddd9b` adds audited admin creation of verified hourly live speech rates, transactional rate/audit persistence, duplicate protection shared with startup seeds, and clear stored-price details. After review repairs the API/dashboard/shared package selection passed1015 tests with8 existing database skips. A separate disposable browser test verified synthetic price creation, one audit record, stored-price readback, and duplicate rejection without changing the existing rate. No actual vendor price was invented or entered into production; native usage delivery and real PostgreSQL concurrency remain unverified.

PR #347 independent review confirmed two remaining blockers: same-account duplicate folder/tag names can cause endless child hydration retries, and client timestamp cursors miss older offline writes or accepted equal-time updates. Repairs are active. PRs #418 and #423 also remain open; the overall integration ticket stays In Progress.

A free headless replay reconstructed267 original Speechmatics finals and502 frames from immutable registered evidence. Its current terminal output still has17 unknown-owner rows and a provisional roster entry. Independent review required stronger insertion bindings, ignored destination safety and bounded WAV ingestion. It is diagnostic evidence under repair, not an accuracy or native pass. Frozen quality tests and source artifacts are unchanged. Native capture was interrupted by control changes and is unscored; automated input remains paused pending coordination.

## September 14 save-state and replay acceptance

Commit SHA `9017bbc0` fixes save failures disappearing on reopen, contradictory audio/processing status, and false success after metadata errors. Failure and duration persist transactionally; durable saved audio cannot be downgraded by a delayed event. Independent review accepted four database and fifteen hook regressions. Parent focused frontend26 passed; full native package1804 passed with71 skipped and two process-leak classifications. Full frontend1924 passed,11 unchanged frozen quality failures,37 skipped. No native failure-injection or clean merge parity is claimed for this branch.

Commit SHA `a310391b` replaces the earlier diagnostic replay with the reviewed free Speechmatics evidence producer. Exact original inputs, insertion receipts, clocks, file/model/source hashes and separate conservation diagnostics are verified. Outputs stay in ignored fresh directories and WAV ingestion is bounded before decoding. Parent/reviewer122 tests passed with one existing capability skip; three independent WAV tests and one author model replay passed. The canonical generation06 preserves267 finals and502 frames but still ends with17 unattributed rows and one provisional speaker. This establishes evidence integrity, not accuracy. Frozen capture generations and quality thresholds are unchanged.

PR347 convergence repairs passed the author's1588 native tests with 48 existing skips and are undergoing independent review. PR418 is being prepared separately with the reviewed negative-evidence and bounded-clustering repair. Issue417's five missing Project fields were filled and read back; both statuses remain In Progress. All current run work remains unfinished. The interrupted isolated native recording is still awaiting human-control coordination for cleanup; it is never reported as a valid full replay.

## September 14 convergence review and current speaker diagnosis

PR #347's recovered repair is independently accepted: duplicate names preserve
physical records, receipt-based discovery handles delayed writes/backfill, and
filing cannot overwrite newer meeting metadata. The author ran 1,591 native
package tests with 48 existing skips; independent review ran 47 focused tests.
Integration onto current main and exact clean parity are next; real two-device
cloud QA remains outstanding. Issue #334 and all six Project fields read back
with the expected values, including both statuses In Progress. The local
ticket now matches that state.

PR #418 review has reproduced two additional original-algorithm defects in short
row overlap exclusion and manual-lock handling during all-short fallback. Both
require repair before integration. Previously passing focused tests do not
waive these findings.

The current headless replay still leaves 17 rows unidentified for 9.8 seconds.
Pinned reference words show 4.37 seconds with one speaker, 4.25 seconds with overlap,
and 1.18 seconds with no annotated lexical word. This is a diagnostic breakdown,
not a full accuracy score. Source-path investigation continues. The native test
remains interrupted and unscored while control/cleanup coordination is pending.
Three original PRs remain merged and three remain open.

## PR #347 landed; speaker repair remains active

PR #347 merged as commit `2101cdb2d356c19e345b455611204882a4e87133`, exactly
matching the reviewed and tested tree at candidate
`cc5c2be471380d373eb5ea27cfbc975602bb8230`. Full clean local parity passed:
2,651 TypeScript tests/84 skipped; 1,676 Rust tests/51 skipped. All applicable
jobs passed locally. Hosted run 34778057417 ran zero steps in all 12 jobs due to
the verified billing annotation. The PR includes the complete parity report,
coverage gaps, specific authorization and follow-up #390. Issue #334 and both
Project statuses read back In Review; real two-device QA remains outstanding.
The remote PR branch was deleted; recovery evidence remains local. Four original
PRs are merged; #418/#423 remain open.

The next diagnostic replay reproduced the same 17 unknown rows and established
two underlying cases: a successfully embedded 1.704-second sample at 56 seconds is refused
with nearest cosine 0.3923 (inside the existing gray zone); a 1.485-second first sample
at 74.514 seconds is pending with a separation constraint, followed by a new cluster
at 76 seconds. The current recovery path cannot safely retain that constraint. Temporary
identifier-free test instrumentation was restored byte for byte after measurement.
Its dirty build provenance is recorded separately; no threshold changed.

PR #418's new overlap/manual-lock/profile-naming regressions now pass, and its
author reports 1,691 package tests passed/59 skipped. Independent review and
integration verification remain pending. The interrupted native recording is
still parked for human-control coordination and is not an acceptance result.


## September 14 final saved-speaker repair checkpoint

PR #418 candidate `879ef26aaaf6c23fec47280f61555bf5ae87e390` is committed
and independently accepted. All 24 reviewed file hashes match the commit.
The final package passed 1,693 tests with 59 skips; the independent focused
review passed 77. Both anonymous and profile-linked rejected owners remain
excluded through saved database persistence, with manual and valid-alternative
controls preserved. Earlier changes-required reports refer to superseded hashes.

The candidate still needs integration from its `a741e52a` base onto current
main `2101cdb2`, integration review and full clean-commit parity. Four original
PRs are merged; #418 and #423 remain open. Eleven frozen caption quality checks
still fail on #423. Native capture cleanup is parked after human controls
changed; no scored native acceptance is claimed. The exact local resume file
and the public September 14 checkpoint preserve continuation details.


## September 15 redesign and first reading unit

The live report still describes merged voices, fragmented sentences and repeated
speaker/time controls. The redesign plan is now tracked under LUM-0287/#419 in
`docs/project/plans/speaker-transcript-redesign-20260915.md`. Its contract separates
source receipts, identity evidence and readable turns, with explicit correction
scope and equivalent live/saved presentation.

The first reviewed unit replaces blanket metadata barriers with qualified
homogeneous ownership. Known speech can read as one sentence without repeated
fragment chips; precise source correction remains available on demand. Different
acoustic IDs remain separate through shared names/profile aliases. Three tests
failed before the repair. Final independent44 and shared-surface88 tests passed.
Final desktop suite:1931 passed,11 unchanged frozen quality failures,37 skipped.
Browser component QA passed for the changed reading/correction flow in both
light and dark themes, including keyboard focus and source targeting. No new
native or acoustic quality pass is claimed. The full redesign, voice separation
and integration of PR418/423 remain pending.

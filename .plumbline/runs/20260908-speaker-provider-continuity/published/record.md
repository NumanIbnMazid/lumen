# Provider continuity and PR integration run

Snapshot: September 9, 2026. Status: unfinished. Tickets LUM-0287–0291, issues #419–422 and #424. Draft PR #423 is stacked on #418.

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

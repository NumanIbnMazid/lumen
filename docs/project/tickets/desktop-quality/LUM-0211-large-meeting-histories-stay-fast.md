# LUM-0211 — Large meeting histories stay fast and lightweight

**Status:** In Progress
**Track:** desktop-quality
**Priority:** P0
**Owner:** Unassigned
**Created:** 2026-08-09
**Updated:** 2026-08-09
**Issue:** #268
**Landed:**
**Related:** LUM-0055 (speaker-library matching), LUM-0191 (live caption stability)

## Problem

The desktop becomes progressively laggy as meetings and transcript segments accumulate. The same
screens should remain responsive after months or years of normal use, but the current sessions query
loads every meeting and aggregates transcript data across the full history before the React list
applies client-side pagination. The Home screen takes the same all-history path and then keeps only
five rows. This makes ordinary navigation, search, and live-caption rendering compete with work that
grows with the entire local database.

## Goals

- Keep launch, Home, Sessions, search, and live-caption interaction smooth as local history grows.
- Bound database, IPC, allocation, and React work to the page or recent rows the user can see.
- Measure the result with public/synthetic data at realistic large-history sizes.

## Non-goals

- Deleting or archiving user meetings to hide the performance cost.
- Uploading private transcript content for profiling.
- Replacing SQLite or redesigning the Sessions screen.
- Approximate search results without an explicit, measured product decision.

## User stories

- As a long-term Lumen user, I want the app to feel as light after thousands of meetings as it did
  after installation, so that keeping my history does not make daily use slower.
- As a user recording a meeting, I want live transcription to remain smooth while the history pane
  contains a large local archive.

## Scope

### In scope

- Profile query plans and UI render/update cost using deterministic synthetic databases at 10, 100,
  1,000, and 10,000 meetings with representative transcript-segment counts.
- Replace all-history meeting loads with server-side pagination, a bounded recent-meetings path, and
  an exact total/count contract where the UI needs it.
- Add or adjust indexes only when `EXPLAIN QUERY PLAN` and repeatable timing demonstrate the need.
- Keep search, sort, visible speaker count, duration, deletion, and incremental refresh semantics
  correct across page boundaries.
- Prove that live-caption commits do not invalidate or recompute the whole meeting-history list.

### Out of scope

- Cloud sync performance, semantic cross-meeting search, and remote database migrations.
- Speaker-embedding library matching performance, which remains tracked in LUM-0055.

## Implementation plan

- `apps/desktop/src-tauri/src/db/mod.rs` and meeting-query modules — introduce bounded page/recent
  query contracts and inspect/index the actual plans.
- `apps/desktop/src/hooks/useSessions.ts` and session consumers — request only the required page or
  recent rows and preserve stable cache/update behavior.
- Sessions/Home components — remove client-side slicing of an already unbounded IPC result.
- Focused Rust and TypeScript benchmark/regression fixtures — generate content-free synthetic rows
  and assert both correctness and bounded work.

## Data model / migrations

No destructive migration. Additive indexes are allowed only with before/after query-plan evidence
and must preserve the existing SQLite compatibility contract.

## Acceptance criteria

- [ ] Home fetches at most the recent-row limit instead of every stored meeting.
- [ ] Sessions fetches one bounded page plus exact pagination metadata; changing pages does not
  materialize all transcript segments in Rust or React.
- [ ] Search and sort return the same correct rows across page boundaries, including concurrent
  meeting updates and deletions.
- [ ] Deterministic 10/100/1,000/10,000-meeting benchmarks record query, IPC payload, and render
  costs; the 10,000-meeting case stays within an agreed interactive budget and does not scale work
  with off-page transcript rows.
- [ ] Live-caption updates do not refetch or rerender the full history list.
- [ ] No private meeting text, title, participant identity, or normal application database enters
  fixtures, logs, tickets, or benchmark artifacts.
- [ ] A fresh isolated desktop data root with a synthetic large history remains responsive through
  launch, Home, Sessions pagination/search, opening a meeting, and starting/stopping a replay.

## Verification

- [ ] Focused Rust query correctness and synthetic scale benchmarks.
- [ ] Focused desktop hooks/components tests and desktop typecheck.
- [ ] `EXPLAIN QUERY PLAN` evidence for each changed database query.
- [ ] Browser design-QA render/update profiling on synthetic history.
- [ ] Native interactive replay on a fresh disposable data root; never the owner's normal database.
- [ ] Relevant formatting, lint, privacy, ticket, and repository gates.

## Risks / edge cases

- Pagination can omit or duplicate rows when sort keys tie or meetings update between requests;
  use a deterministic secondary key and mutations around boundary rows.
- A count query can recreate the original full-scan cost; measure it separately and cache only when
  invalidation remains correct.
- Optimizing for synthetic data can miss expensive speaker/transcript joins; fixtures must include
  representative segment and speaker cardinalities without containing private content.

## Owner review / decision

None needed. The implementation must measure before choosing indexes or caching and must preserve
exact search/sort behavior.

## Notes / updates

- 2026-08-09 — Skills selected: `agentic-engineering` and `ai-regression-testing` — this is a
  cross-layer performance defect that needs measured query/UI baselines and adversarial regression
  fixtures. Multi-agent work is limited to disjoint implementation and independent review units.
- 2026-08-09 — Repository trace found that Home and Sessions both call an all-history query; Home
  discards all but five results after the database and IPC have already done the growing work.
- 2026-08-09 — Implemented the bounded contract in the working tree. SQLite computes exact filtered
  and pre-language totals plus available languages, caps pages at 50, clamps stale/oversized page
  numbers, and enriches transcript/device/speaker metadata only for selected rows. Newest ordering
  uses additive `(created_at, id)` index `idx_meeting_created_id`; `EXPLAIN QUERY PLAN` shows that
  index for page selection and an indexed correlated transcript seek with no transcript scan or temp
  sort. Sessions sends search/date/language/sort/page to IPC and guards stale responses; Home asks
  for five newest rows. Focused Rust page/search/sort/language tests, 27 adjacent desktop tests, and
  desktop typecheck pass. One debug synthetic run measured legacy→bounded at 2.20→3.44 ms (10),
  1.87→3.61 ms (100), 6.34→4.04 ms (1,000), and 48.87→9.43 ms (10,000); the 10,000-row IPC payload
  stayed 9,752 bytes because it contained only 50 rows. These are diagnostic local timings, not a
  native responsiveness claim. Independent review and fresh native scale replay remain open.
- 2026-08-09 — Independent review found three blockers and each now has a red-before regression.
  An idle mount issues one page IPC, and a recording-to-stopped-to-idle sequence issues one refresh
  rather than two. Name pagination uses one deterministic native/browser title key plus date/id
  ties, so accented and non-Latin titles cannot change page membership between runtimes. The first
  per-comparison NFKD implementation breached the new 100 ms offline 10,000-row query budget at
  222 ms and was later superseded by the strictly non-expanding key described below. Tests explain
  the exact production count, language, and page statements; the
  no-query path contains no ranked/FTS CTE, page selection uses `idx_meeting_created_id`, transcript
  enrichment seeks by meeting id, and all page payloads remain below 64 KiB. Browser/native render
  profiling and the isolated desktop replay remain required before acceptance.
- 2026-08-09 — A security review found that a 50-row result was not yet a resource bound: one
  legacy/synced title could be arbitrarily large before Unicode decomposition, and language
  metadata was unbounded. The repaired contract keeps legacy values in storage but projects at
  most 160 Unicode scalars before title search/sort/FTS/page output; rejects local titles over 160
  and queries over 256; caps synced titles on both pull and legacy push; validates language codes
  as at most 32 ASCII bytes; reads at most 256 distinct language candidates and returns 64; and
  fail-closes any successful page above 64 KiB serialized. Both rename surfaces and search clamp by
  Unicode scalar (not UTF-16 code unit), mirroring the native title/query limits.
  Red-before mutations cover a 300 KB U+FDFA legacy title (11x NFKD expansion before the repair),
  256 distinct languages, invalid/oversized local inputs, and oversized sync input. The final
  hostile page completed in about 30 ms; the 10,000-row newest/filtered/name diagnostics measured
  22.04/32.39/53.93 ms with a 9,752-byte normal page. Focused Rust pagination is 7/7 and focused
  desktop pagination/history is 35/35; check, Clippy, typecheck, formatting, Biome, and diff checks
  pass. Independent security/correctness re-review is in progress; native disposable-root proof
  remains open.
- 2026-08-09 — A second hostile mutation showed why bounding title length alone was insufficient:
  10,000 individually valid 160×U+FDFA titles produced about 53 MB of NFKD keys and took 2.856 s.
  The final cross-runtime key is strictly non-expanding: only the first 16 title scalars
  participate, each produces exactly one output scalar, common Latin accents use an explicit shared
  fold table, and all other scalars use scalar lowercase/ordinal order. SQLite receives only that
  16-scalar prefix. The direct Unicode-normalization dependency was removed. Two consecutive exact
  `paged_` runs passed 8/8; the maximum-expansion 10k page measured 68.63/68.69 ms, while the normal
  10k name page measured about 40.8 ms. This creates headroom under the 100 ms debug-profile gate
  without a data migration or full-title normalization allocation.
- 2026-08-09 — Final independent correctness/performance and security/privacy/dependency re-reviews
  both APPROVE the non-expanding contract. Reviewers mechanically matched all 178 Rust/TypeScript
  Latin-fold entries, ran the exact hostile lane twice (about 69–71 ms), and confirmed native,
  TypeScript, and browser-mock page/tie parity plus pre-decode sync caps. The repository-wide
  `tickets:check` command remains red only on the pre-existing unrelated LUM-0210 Ready/Todo status
  mismatch; this ticket remains honestly In Progress because browser/native disposable-root proof
  has not run. Final independent verification also PASSed: Rust pagination 8/8, remote projection
  1/1, desktop 6 files/37, typecheck, Biome, locked/offline check, Clippy, rustfmt, and diff checks.
  Its run measured the hostile 10k page at 70.306 ms/31,746 B and normal newest/filtered/name at
  22.607/34.035/41.091 ms. Native UI/disposable-root replay remains the only acceptance lane open.

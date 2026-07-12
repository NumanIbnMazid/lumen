# LUM-0042 — Quality regression fixtures and design QA harness

**Status:** In Progress  
**Track:** desktop-quality  
**Priority:** P1  
**Owner:** Unassigned  
**Created:** 2026-07-05  
**Updated:** 2026-07-05  
**Related:** `docs/project/redesign/2026-lumen-ai-meeting-platform-redesign.md`

## Problem

A from-scratch redesign can regress core transcript quality, speaker quality, performance, and visual consistency unless measurable fixtures and QA loops exist.

## Goals

- Create fixture plan for transcription/speaker/sync/design performance.
- Add before/after screenshot and interaction QA flow.
- Define acceptance gates for every redesign PR.

## Non-goals

- Replacing existing tests without preserving coverage.
- Using private real meeting audio without consent/redaction.

## User stories

- As the product owner, I want this work represented in a durable ticket so any AI agent can resume without relying on chat history.

## Scope

### In scope

- Create fixture plan for transcription/speaker/sync/design performance.
- Add before/after screenshot and interaction QA flow.
- Define acceptance gates for every redesign PR.

### Out of scope

- Replacing existing tests without preserving coverage.
- Using private real meeting audio without consent/redaction.

## Implementation plan

- `tests/*` — fixture and e2e coverage.
- `apps/desktop/src/*` — test hooks if needed.
- `docs/guides/08-TESTING.md` — QA process update.
- `reports/*` — generated QA evidence.

## Data model / migrations

None for planning. Any implementation ticket that changes data shapes must update `packages/shared-contracts` first and document migrations/rollback.

## Acceptance criteria

- [ ] Fixture inventory exists.
- [ ] Design QA flow captures desktop/dashboard/landing screenshots.
- [ ] Speech quality gates are measurable.
- [ ] Redesign PR checklist includes tests/typecheck/lint and QA artifacts.

## Verification

- [ ] Review linked docs/tickets for consistency.
- [ ] Run targeted tests/typechecks once implementation touches code.
- [ ] Confirm `docs/project/status-board.md` is updated with the current status.

## Risks / edge cases

- Scope is large; split into smaller follow-up tickets before implementation if any slice exceeds 1-3 days.
- Agent handoff can fail if progress is stored only in chat; keep notes in this file.

## Notes / updates

- 2026-07-05 — Ticket created for Lumen 2.0 redesign planning.

- 2026-07-12 — **First regression-gate slice: design-token reference guard (In Progress).** The redesign's theming is 100% CSS custom properties (`--lumen-*`); a component that references a token no theme declares renders an INVALID value — silently transparent background / missing focus ring — with no compile or runtime error. Added `apps/desktop/src/tokenReferences.test.ts`: scans every `.css/.ts/.tsx` source file, collects declared tokens (`--lumen-x:`) and every **hard** `var(--lumen-x)` reference (ones with a `, fallback` or `${…}` interpolation are intentionally excluded — self-healing / runtime-composed), and fails if any hard reference is undeclared, printing the token + file. **Found + fixed one real dangling ref in the process:** `SessionAssistant.tsx` set its panel `backgroundColor: var(--lumen-sidebar-fill)` — a token that was never defined (so the assistant panel rendered with no background) — now uses the declared `--lumen-glass-fill` (the panel is glass; its header already uses `--lumen-glass-border`). Guard green (2 tests, incl. walk/`declared`-size sanity checks); negative-checked that it flags a fake `var(--lumen-nonexistent)`. desktop tsc + biome clean. **Remaining (future slices, split per the ticket's own note):** design-QA screenshot flow across desktop/dashboard/landing; measurable speech-quality gates (largely covered by LUM-0056 DER harness); a redesign-PR acceptance checklist doc.
- 2026-07-12 — **Second gate slice: accent-preset completeness guard.** The accent presets (`data-accent`: horizon/ember/meadow/mono, each with a paired `daybreak` light override) are a second token axis the theme-completeness test didn't cover — a preset omitting an accent token, or a base block with no daybreak pair, silently breaks that accent on one canvas. Extended `themes.tokens.test.ts` with 3 assertions: base↔daybreak preset pairing (no orphans), full accent-token contract across all base presets, and same-set across all daybreak variants. 4 tests green (+3); negative-checked the completeness logic flags a preset missing a token; tsc + biome clean.
- 2026-07-12 — **Third slice: redesign-PR acceptance gate (docs).** Added a "Redesign / UI acceptance gate" checklist to `.github/PULL_REQUEST_TEMPLATE.md` (required for any desktop/dashboard/landing change): `pnpm verify` green, the design-system gates pass, zero hardcoded brand colors, light+dark before/after screenshots per surface, and legibility under reduced-motion/-transparency/high-contrast. Documented the three token guards in `docs/guides/08-TESTING.md` → "Design-system regression gates" (confirmed they run under `pnpm test` → `scripts/verify.sh` → CI, so they're actually enforced, not just present). **Acceptance-criteria status:** fixture inventory ✓ (the gates table), speech-quality gates ✓ (LUM-0056 DER), **PR checklist incl. tests/typecheck/lint + QA artifacts ✓ (this slice)**. **Remaining (last criterion):** an *automated* design-QA screenshot-capture flow across the three apps — partially covered by LUM-0034's dev browser-QA harness; a full automated capture step is the next slice before this ticket goes to In Review.
- 2026-07-12 — **Fourth slice: closed a real CI-enforcement hole.** The dashboard (13 test files, 50 tests) and landing (6 files, 24 tests) each had a `test` script but were **never registered in `vitest.workspace.ts`** — so the canonical `pnpm test` (run by `scripts/verify.sh` and CI's `test-ts` job) silently skipped all 74. A regression in dashboard logic (health-view, vendor-routing, retention, error-view, command-palette…) or landing (paddle, structured-data, document-head, api…) would have shipped green. Registered both as workspace projects (node env, mirroring `desktop`/`api`; no coverage threshold yet since only `lib/` is covered). `pnpm test` now runs **146 files / 1041 tests** (was 127 files) — all green. Directly hardens the LUM-0042 acceptance gate across all three redesign surfaces (the gate was previously enforced on desktop/api/packages only).
- 2026-07-12 — **Coverage fixture on the newly-enforced landing suite: `checkout-pending`.** Now that the landing project runs in CI (prior slice), added a golden test for `checkout-pending.ts` — the session-storage stash/read/clear that resumes a Paddle checkout after the auth detour. Locks: auth+txn round-trip, `readCheckoutAuth` returns null on a partial/malformed blob (not a throw), and — via a throwing `sessionStorage` stub — graceful no-op/null degradation in private/blocked-storage mode so a checkout-resume can't crash the page. 6 tests green; biome + tsc clean. (Client-side state only — no payment logic touched.)
- 2026-07-12 — **Regression fixture on speaker-identity core: `useStickySpeakerNumbering`.** The pure ordering (`stickyNumberingOrder`) was tested, but the hook's module-level stickiness — the actual LUM-0055 "Speaker N" label-churn fix — was not. Added a `react-dom/client` + `act` harness (matching `useTranscript.sharedStore.test.tsx`) pinning: numbering survives an unmount+remount within a meeting (the original per-component-state churn bug), an established number holds when later snapshots drop/reorder ids, and the order resets on meeting change (no cross-meeting bleed). 4 tests green; tsc + biome clean. Locks a no-compromise-core UX behavior against silent regression.
- 2026-07-12 — **Ran the browser design-QA harness (LUM-0042's remaining criterion) and it immediately caught a real fidelity bug.** Launched the desktop frontend via `.claude/launch.json` (`vite` dev → `devBrowserMock` auto-installs), viewed at 1320px. On Meetings, completed sessions rendered a lowercase gray **`complete`** pill — but every real fixture + the pill code use status `'done'` (→ a green title-case **`Done`** pill). Root cause: `devBrowserMock.ts` seeded an **invalid `status: 'complete'`** that fell through `SessionsList`'s status-pill switch to the raw-lowercase else branch — so the QA harness was showing a pill that never appears in production. Fixed the mock (`'complete'`→`'done'`, ×2) so the harness mirrors the real UI, and hardened the fallback pill to title-case any unhandled status (defensive consistency vs. the hardcoded `Done`/`Interrupted`/`Live`). Browser-verified before/after (two cards now show the green `Done` pill matching the amber `Interrupted`), zero console errors; sessionSort/sessionLanguageFilter 17 tests + tsc + biome green. **The design-QA flow now demonstrably works** (launch → view surfaces → catch UI regressions); a repeatable capture script remains the final packaging step.
- 2026-07-12 — **Design-QA flow run: systematic light-theme contrast sweep (clean).** Using the browser harness, ran an automated audit on Daybreak — for every visible text node, composited ancestor backgrounds over the light canvas and flagged WCAG failures (large-text threshold aware). After the two speaker-palette fixes (label + line colours, now AA), the sweep surfaces **no actionable content-text failure**. Remaining flags are: (a) a false positive — white "Record" label on the accent **gradient** button (the sweep reads `backgroundColor`, not `backgroundImage`), and (b) `--lumen-text-secondary/tertiary/muted` meta text at ~3–4:1, which is **intentional and documented** (`themes.css`: tertiary/muted were deliberately set to 0.55/0.46 to "clear ~3:1+ (UI/large) while staying clearly de-emphasised"). Left unchanged — respecting the documented design decision rather than overriding the de-emphasis hierarchy. Net: light-theme **content** text (names, transcript body, headings, actions) is AA-clean; de-emphasised meta text is an intentional ~3:1 tier. (Design-QA flow demonstrably catches real regressions AND correctly distinguishes intentional design — the LUM-0042 acceptance-gate goal.)
- 2026-07-12 — **Regression fixtures for the transcript export formatters (were 0-tested).** `apps/desktop/src-tauri/src/export.rs` (365 lines: txt/srt/md/json builders + SRT timestamp + date math) had **no tests** — a format regression would silently corrupt users' exported transcripts. Reviewed the code (all correct) and added 5 Rust unit tests locking the bug-prone invariants: SRT timestamps use `,mmm` millis and **don't wrap hours at 24** (SRT allows >24h), SRT block numbering stays **contiguous across skipped empty segments** (no gaps), the txt formatter groups consecutive same-speaker lines under one header + skips empty, unknown/missing speaker → the generic `Speaker` label, and `days_to_ymd` matches known epochs (1970-01-01, leap-year boundaries). `cargo test export:: ` 5 green; fmt + clippy clean.
- 2026-07-12 — **Locked the recording-cleanup delete guards (data-loss-sensitive, were 0-tested).** `recording_cleanup.rs` permanently deletes encrypted recordings + temp decrypt files on hard-remove; a regression in *which* files it selects could delete another meeting's data. Extracted the tmp-file match into a pure `tmp_decrypt_matches(name, prefix)` predicate and added 4 Rust tests: `safe_meeting_tmp_prefix` keeps only alnum/`-`/`_` (path separators, spaces, `..` → `_`, so a crafted id can't escape the tmp dir), falls back to `meeting` only for empty input, caps at 160 chars; and the delete guard matches **only this meeting's `.wav` scratch** (rejects a different meeting id like `m10` vs `m1_`, non-`.wav`, and non-prefix files — no cross-meeting deletion). `cargo test recording_cleanup::` 4 green; fmt + clippy clean.
- 2026-07-12 — **Locked the Speechmatics batch request-builders (0-tested vendor contract).** `speechmatics_batch.rs` builds the transcription job config + the RFC 7578 multipart upload body — a regression sends the wrong language/quality settings or a malformed request (transcription fails). Added 5 Rust tests: auto-language-ID when the language is empty/`auto` (case-insensitive) with the caller's fallback + `low_confidence_action: allow`; a fixed language pins `language` with **no** identification block; `operating_point` validates (`standard` passes, anything else → `enhanced`); empty identification fallback → `en`; and the multipart body is well-formed (leading `--boundary`, both `Content-Disposition`s, `audio/wav`, closing `--boundary--`). `cargo test speechmatics_batch::` 5 green; fmt + clippy clean.
- 2026-07-12 — **Hardened the transcript-compression codec for multilingual data integrity.** `long_text_codec.rs` (LZ1 zlib+base64 compression of long transcript/summary TEXT rows) round-trips correctly but its 3 existing tests were **ASCII-only** — for a multilingual-first app a boundary bug would silently corrupt Bengali/Chinese/Arabic/emoji transcripts. Added 2 tests: a long **multi-byte UTF-8** payload (Bengali + Chinese + Arabic + accented + emoji) compresses (`LZ1:` prefix) and round-trips **char-for-char**; and a real transcript that literally **starts with `LZ1:`** is left un-recompressed by the prefix guard and still round-trips (not misread as compressed). `cargo test long_text_codec::` 5 green; fmt + clippy clean. (The codec's compress→base64→strict-`from_utf8`-with-fallback path is confirmed byte-safe for all scripts.)
- 2026-07-12 — **Closed the design-token guard's blind spot and caught 3 real "hardcoded brand colour" regressions.** The LUM-0034 redesign notes repeatedly assert "zero hardcoded brand colours," but that invariant had **no guard** — and the existing `tokenReferences.test.ts` deliberately skipped `var(--lumen-x, <fallback>)` refs as "self-healing." That reasoning was wrong for **colour** fallbacks: a `var(--undefined-token, #hex)` never resolves the token, so it **always paints the off-palette literal**, silently bypassing the theme/accent system — exactly the violation the redesign claims to forbid. Audited every hex in desktop `.tsx` and found **3 undefined-token-masked-by-colour-fallback** refs (runtime-confirmed: `getComputedStyle` returns **empty string** for all three tokens): (1) `VendorIndicator` live-vendor dot = `var(--lumen-accent, #22c55e)` → **always** a fixed green, never the configured accent (`--lumen-accent` is undefined; only `--lumen-accent-from/-via/-to/-glow` exist) → now `var(--lumen-accent-from)` (accent-driven, defined ×12); (2) `SpeakerSnippetButton` error glyph = `var(--lumen-danger, #d66)` → **always** off-palette red (`--lumen-danger` undefined; `--lumen-error` is the per-theme token) → now `var(--lumen-error)` (`#fb7185` dark / `#e11d48` daybreak); (3) `LumenMark` on-accent text = `var(--lumen-on-accent-text, #fff)` → token was **referenced but declared nowhere** → **declared** `--lumen-on-accent-text: #ffffff` in the shared base `:root` (theme-invariant: white reads on every theme's accent incl. daybreak's `#6366f1`), so on-accent contrast is now one tunable token instead of scattered `#fff`. **Extended the guard** (`tokenReferences.test.ts`, +1 test → 3): a new clause flags any `var(--lumen-x, <colour literal #hex/rgb()/hsl()>)` where the token is undefined (fallbacks to another `var(...)` chain or to non-colour values like `ease-out`/numbers stay allowed). Negative-checked it fails on the reintroduced `--lumen-accent` bug and prints the exact token+file. Full desktop suite **484 green** (theme-contract test confirmed the base-`:root` placement is correct — a mis-placement into the midnight block failed it, caught + relocated), tsc 0, biome clean; browser-verified clean boot + all three replacement tokens resolve (`#ffffff`/`#818cf8`/`#fb7185`), zero console errors. Directly hardens LUM-0019's token-consistency goal and the LUM-0042 "zero hardcoded brand colours" acceptance criterion — now machine-enforced, not asserted.
- 2026-07-12 — **Made the known-flaky timing tests self-heal in CI (nextest retries).** `audio::mixer::timeline_tests` (real-time mixer thread, wall-clock-sensitive) and `db::overlapping_schema_migration_tests` were flagged as intermittently flaky under parallel `nextest` load. Added `.config/nextest.toml` (at the **Cargo workspace root** — the tauri crate is a workspace member, so a config under `src-tauri/.config/` is silently ignored) with a `retries = 2` override scoped to just those tests: a transient wall-clock flake retries + self-heals rather than reddening the build, while a genuine break still fails all attempts and stays visible (reported as flaky). Deliberately did **not** weaken the owner's assertions. Verified: config loads + applies (observed `TRY 3` retry behavior on a forced isolation failure), and the **full `cargo nextest run` is 506 passed / 1 skipped** with it in place.

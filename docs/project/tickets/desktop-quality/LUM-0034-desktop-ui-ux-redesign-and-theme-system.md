# LUM-0034 — Desktop UI/UX redesign and theme system

**Status:** In Progress (themes built; phase B IA design done; phases C–F build remain)  
**Track:** desktop-quality  
**Priority:** P0  
**Owner:** Unassigned  
**Created:** 2026-07-05  
**Updated:** 2026-07-05  
**Issue:** #74
**Related:** `docs/project/redesign/2026-lumen-ai-meeting-platform-redesign.md`

## Problem

The current app does not meet the desired professional product quality. Desktop IA, live meeting UX, speaker repair, settings, and all themes need a cohesive redesign.

## Goals

- Redesign desktop information architecture.
- Implement token-driven Midnight, Eclipse, and Daybreak themes.
- Create Live Meeting, Meetings Library, Speaker Studio, Automations, and Settings surfaces.
- Retire or reconcile conflicting current setup.

## Non-goals

- Mobile app implementation.
- Vendor benchmark implementation except surfaces needed to expose decisions.

## User stories

- As the product owner, I want this work represented in a durable ticket so any AI agent can resume without relying on chat history.

## Scope

### In scope

- Redesign desktop information architecture.
- Implement token-driven Midnight, Eclipse, and Daybreak themes.
- Create Live Meeting, Meetings Library, Speaker Studio, Automations, and Settings surfaces.
- Retire or reconcile conflicting current setup.

### Out of scope

- Mobile app implementation.
- Vendor benchmark implementation except surfaces needed to expose decisions.

## Implementation plan

- `apps/desktop/src/*` — React app routes/components.
- `packages/ui/src/*` — tokens/components.
- `apps/desktop/src-tauri/*` — window/state integration only as needed.
- `briefs/0009-app-redesign.md` — supersede/update.

## Data model / migrations

None for planning. Any implementation ticket that changes data shapes must update `packages/shared-contracts` first and document migrations/rollback.

## Acceptance criteria

- [ ] All new colors use `--lumen-*` tokens.
- [ ] Navigation works across redesigned surfaces.
- [ ] Live meeting UX handles active/idle states.
- [ ] Speaker repair UX supports reassign/merge/split flows at design level.
- [ ] Design review screenshots are captured before marking done.

## Verification

- [ ] Review linked docs/tickets for consistency.
- [ ] Run targeted tests/typechecks once implementation touches code.
- [ ] Confirm `docs/project/status-board.md` is updated with the current status.

## Risks / edge cases

- Scope is large; split into smaller follow-up tickets before implementation if any slice exceeds 1-3 days.
- Agent handoff can fail if progress is stored only in chat; keep notes in this file.

## Notes / updates

- 2026-07-05 — Ticket created for Lumen 2.0 redesign planning.
- 2026-07-05 — Coverage verification (decision 2b87adaf): the THEME SYSTEM goal is ALREADY BUILT —
  `packages/ui/src/tokens.ts` (glass aesthetic + 8 accent colors) and desktop
  `useTheme`/`documentTheme` with `system|midnight|eclipse|daybreak` keys (Phase A/A.5 work).
  Remaining scope = information architecture + the five surfaces (Live Meeting, Meetings Library,
  Speaker Studio, Automations, Settings) — phases B–F. This is the active next phase after the
  paid-path spine; run `/plan-design-review` on the surface plan before implementation, and keep
  copy multilingual-first (decision 53c773e8). Status Todo → Ready.
- 2026-07-06 — Phase B DONE (devkit loop, decision 2026-07-06 design pass): five-surface IA design
  doc at docs/project/redesign/desktop-ia-design.md — Live Meeting / Meetings Library / Speaker
  Studio / Automations / Settings, each with job/reuse-map/deep-dive-UX-requirements/states, plus
  the phase C-F build sequence. Key call: re-IA reusing existing components under new routes (NOT a
  rewrite). Phase C = nav shell + five routes + surface scaffolds (first buildable slice). Status
  Ready → In Progress.
- 2026-07-06 — Phase C DONE (devkit loop, commit fb21c17): five-surface nav shell — Sidebar reshaped
  to Live/Meetings/Speakers/Automations/Settings (exported NAV_DESTINATIONS), existing route paths
  kept + new-IA aliases added + /automations scaffold with empty state. 361 desktop tests pass.
  Next: phase D Live Meeting surface (language chip first).
- 2026-07-06 — Phase D (start, devkit loop, commit 6a42522): LanguageChip built — languageLabel()
  helper + read-only chip surfacing the detected language for auto ("Auto · Bengali"). 367 desktop
  tests. Next: place it on session detail + thread detectedLanguage from the LUM-0051 batch response.
- 2026-07-09 — **Phase E (start): Speaker Studio identity surfacing.** With the
  LUM-0055 acoustic engine now producing a real **Unknown** state (below-threshold voices are never
  guessed), the `/speakers` surface was renamed "Voices Library" → **Speaker Studio** (matches IA
  doc §3) and given a token-driven `SpeakerIdentityLegend` component that surfaces the engine's three
  identity states to users — Recognised (auto acoustic match) / Confirmed (user-named, engine trains
  against it) / Unidentified (confidence gate declined to guess). Reuses the existing
  `matchStatusLabel` vocabulary (`speakerDisplay.ts`) so the strip, transcript chips, and Studio all
  speak one language. Pure presentational (renders in tests) + `SpeakerIdentityLegend.test.tsx`
  mirroring the Automations view-test pattern. Per D2 this is re-skin + surfacing, not a rewrite —
  `VoicesLibraryPage` logic untouched. **Verification pending (desktop QA runtime):** the Cowork sandbox
  shell is disk-wedged this session so vitest/tsc could not run; the new test rides
  `scripts/verify-speaker-acoustic.sh` / `pnpm --filter @lumen/desktop typecheck`. **Remaining phase E:**
  the low-confidence **repair queue** (needs a new IPC surfacing per-attribution confidence + a
  per-speaker audio-snippet command — today only whole-meeting WAV playback exists) and the
  sound-clip one-click naming UX.
- 2026-07-09 — **Phase E cont'd: Speaker Studio first-run empty state.** Implements the
  "empty states are features" design principle (desktop-ia-design.md §Cross-cutting):
  `SpeakerStudioEmptyState` renders only when the library is genuinely empty (0 profiles, not a
  search miss) with a record → name → recognise onboarding that explains how the acoustic engine
  builds the library, plus an optional "Go to Live meeting" CTA. Gated the master/detail grid behind
  it in `VoicesLibrary.tsx`; the existing "No matching profiles" copy now correctly means only a
  search miss. Pure presentational + `SpeakerStudioEmptyState.test.tsx`. Still owner-verify-pending
  (**the acoustic-engine + Speaker
  Studio work remains UNCOMMITTED on `redesign/phase-2` and the GitHub board is NOT yet updated**
  because git/gh need the shell). First action next working session: commit + push, then mirror to
  the GitHub "Lumen Redesign" board.
- 2026-07-10 — **Phase F direction + motion foundation (aefe9dd).** Ran ui-ux-pro-max (AI-Native UI):
  it VALIDATES the existing glass + indigo→fuchsia system (matches the recommended "AI purple +
  generation pink"), so the redesign is refinement, not re-palette. Wrote the competitor-informed
  redesign direction `docs/project/redesign/desktop-redesign-direction-2026-07-10.md` (Granola/Otter/
  Fathom/Fireflies/tl;dv/Krisp/Jamie → per-surface elevation specs). Shipped the verifiable foundation:
  theme-independent motion tokens (`--lumen-motion-fast/base/slow`, `--lumen-ease-out/in/spring`) +
  global `prefers-reduced-motion` safety net + `.lumen-tabular-nums` utility, applied to the live
  recording timer (SparkButton). Token contract test green, desktop typecheck clean. **Remaining
  (phase F build):** surface-by-surface component elevation per the direction doc — Live Meeting
  (streaming reveal + active-speaker pulse tied to LUM-0068 acoustic turns), Library cards, Automations,
  Settings — each driven with `/design-review` screenshots on the running app (owner-in-loop visual QA).
- 2026-07-10 — **Phase F build (start): first surface elevations (5562aea, 0efc27d).** Meetings Library
  `SessionCard` now adopts the motion tokens (`--lumen-motion-fast` + `--lumen-ease-out`) and tabular
  numerals on its duration (SessionDetail header matches). Added **`ActiveSpeakerIndicator`** — the visible
  payoff of the LUM-0068 diarization work: a token-driven "who's speaking now" chip using the shared
  match-status vocabulary (Recognised/Confirmed/Unidentified) + an ambient speaking pulse (reduced-motion
  safe) + semantic `<output>` aria-live; pure-presentational + 4 unit tests, built to the phase-E pattern
  (build → wire during QA). typecheck + biome + tests green; pushed. **Remaining phase F:** wire
  ActiveSpeakerIndicator above the Live Meeting transcript + the layout/hierarchy elevations that need the
  running app for visual iteration.
- 2026-07-10 — **ActiveSpeakerIndicator WIRED into Live Meeting (432fec4).** New `LiveActiveSpeaker` wrapper
  renders the "who's speaking now" chip in the transcript header while recording, deriving the current
  speaker (name + identity state) from the stable `finalSegments` via a pure, tested `currentLiveSpeaker()`
  helper (5 tests). Subscribes to the transcript store in isolation so it re-renders only the chip, never
  the perf-sensitive transcript tab. **Full desktop suite 399 green** (no regression), typecheck + biome
  clean, pushed. This closes the diarization → UI loop end-to-end. **Remaining phase F:** visual placement
  QA of the chip on the running app + the broader layout/hierarchy elevations (Library grid, Automations
  cards, Settings groups) that need visual iteration.
- 2026-07-11 — **Phase E cont'd: repair-queue selector.** `lib/speakerRepairQueue.ts` — pure `speakersNeedingReview` / `needsReviewCount`: surface voices the confidence gate left unidentified (S1/S2, no auto/manual name), ordered earliest-seen first to match the "Speaker N" numbering. Feeds the recompute-on-correction analytics (LUM-0052). 5 unit tests; tsc + biome clean. **Next:** the Speaker Studio repair-queue UI (list + inline naming via existing `saveSpeakerDisplayName`) + per-speaker audio-snippet IPC.
- 2026-07-11 — **Phase E cont'd: repair-queue UI.** `SpeakerManagementPanel` now surfaces a "N voices need a name" section on top (non-compact), listing only the unidentified voices from `speakersNeedingReview`, each with the existing inline naming/assign chip — fix attributions in one place instead of scanning the transcript. DRY'd the panel's unnamed-count onto the shared selector. tsc + biome clean; speakerRepairQueue + speakerDisplay 19 tests green. **Browser QA pending** (visual pass of the section in a session with unidentified speakers). Still open: per-speaker audio-snippet IPC for the one-click listen-then-name UX.
- 2026-07-11 — **Repair-queue UI browser-verified** (dev mock, `/sessions/mock-1/echo`): the panel renders "1 voice needs a name" + the single unidentified Speaker 3 chip above the full four-speaker list, exactly as designed. No console errors attributable to the change (a pre-existing `useCloudEntitlements` null-deref on the mock's null cloud status is unrelated — flagged separately).
- 2026-07-11 — **Phase E cont'd: audio-snippet extractor core.** `audio/wav_slice.rs` — pure, I/O-free `extract_wav_range_ms(bytes, start_ms, end_ms)` returning a standalone WAV for a speaker's turn window, the foundation for the "listen before naming" affordance. Frame-aligned cuts, past-EOF clamp, and tolerance for the recorder's 0-length `data`-chunk quirk (length taken from the file tail, not the header field — hound/Python otherwise read Lumen WAVs as empty). 4 unit tests over a synthetic WAV, all green (`cargo test --bin lumen wav_slice`). Commit 6862cc5. **Next:** the `get_speaker_snippet` IPC command (decrypt via existing `get_meeting_playback_path` → slice → return a temp WAV path/bytes) + a ▶ control on the repair-queue chip.
- 2026-07-11 — **Phase E cont'd: `get_speaker_snippet` IPC command.** `ipc/pipeline.rs` — Tauri command `get_speaker_snippet(meeting_id, start_ms, end_ms)` returning `{ path, ready, message }`: an asset-protocol URL to a short standalone WAV of one turn, built by slicing the meeting recording (`write_speaker_snippet` → `wav_slice`). Deliberately reuses the **playback decrypt cache** and serves only already-decrypted plaintext — on a cache miss it returns `ready: false` ("open playback first") rather than kicking off a second full decrypt, so playback keeps sole ownership of the decrypt lifecycle + progress UI. Filesystem-safe per-window cache key. 3 unit tests (pure helper over a synthetic WAV on disk) + compiles/registers in the invoke handler. Commit d077a44. **Next (frontend, closes phase E):** a ▶ control on the repair-queue chip → `invoke('get_speaker_snippet')` → play via a small `<audio>`; if `ready:false`, trigger `get_meeting_playback_path` then retry on `playback-ready`.
- 2026-07-12 — **Phase E DONE (end-to-end): listen-before-naming ▶ control.** `lib/speakerSnippetWindow.ts` (pure `snippetWindowForSpeaker` — picks a voice's longest turn as the clearest sample, capped 6s; 5 unit tests) + `components/SpeakerSnippetButton.tsx` (fetches `get_speaker_snippet`; on a cold decrypt cache kicks `get_meeting_playback_path` and retries once when `playback-ready` fires; reuses `resolvePlaybackSrc` asset/loopback/blob fallback + `playHtmlAudio`; idle→loading→playing→error states) wired into the repair queue in `SpeakerManagementPanel` (new optional `segments` prop, passed from `SessionDetail` for non-live sessions). Now each unidentified voice can be **heard before it's named**, in one place. tsc + biome + vitest green; **browser-verified** (dev mock, `/sessions/mock-1/echo`): ▶ "Play a sample of Speaker 3" renders beside the Speaker 3 repair chip and the panel renders without crashing (the storming `useCloudEntitlements` managedMode modal is the pre-existing, unrelated dev-mock null-deref, tracked separately). Commit 539062c. On-device audio playback of a snippet is owner-verifiable only (dev mock has no real recording). **Phase E (Speaker Studio identity surfacing) is complete.**
- 2026-07-12 — **Theme-system bug fixed via browser QA: light theme left the gutter/sidebar dark.** `theme-boot.js` paints an *inline* `background-color` on `<html>`+`<body>` before the bundle loads (FOUC guard, keyed to the OS scheme). That inline style wins over the theme-reactive CSS (`body { background: var(--lumen-bg-deep) }` + `html[data-theme] body` rules), and nothing cleared it on an in-app theme switch — so switching a dark theme → Daybreak left the ambient gutter behind the floating panels stuck dark, making the translucent sidebar read dark on a light canvas. Fixed in `documentTheme.ts`: `applyDocumentAppearance`/`applyDocumentTheme` now **drop** the boot inline background (once the bundle is live the themed CSS is loaded), so the `var(--lumen-bg-deep)` rules govern and follow every switch — including the live-preview path that sets `data-theme` directly. **Browser-verified:** on a fresh dev server, switching midnight→Daybreak now makes `body` compute to `#f7f5f0` (light) and the whole shell (gutter + sidebar) goes light; +2 regression tests (documentTheme 8 green), tsc + biome clean.
- 2026-07-12 — **Light-theme speaker-name contrast fixed (WCAG AA) via browser QA.** In Daybreak, transcript speaker names are coloured from the `--lumen-speaker-label-*` palette. That palette is a 30-colour hue wheel at constant lightness, and the green→cyan arc reads too light on the `#f7f5f0` canvas — **13 of 30 labels failed WCAG AA** (Ada-green 2.79:1, others as low as 2.43:1), making those names hard to read. Darkened those 13 minimally + hue-preserving (scaled toward black to the AA threshold); all 30 now ≥4.5:1, colours stay distinct. **Browser-verified** on the transcript (Ada 2.79→4.58, Kai 3.71→4.51; screenshot shows readable, still-distinct names). Added a `themes.tokens.test.ts` guard computing WCAG contrast for every daybreak speaker-label so a future palette edit can't silently reintroduce an unreadable colour. Token tests 5 green, tsc + biome clean. (Dark themes unaffected — their palette already contrasts on the dark canvas.)
- 2026-07-12 — **Completed the light-theme speaker-palette a11y fix: transcript BODY text.** The prior slice AA-fixed `--lumen-speaker-label-*` (speaker names); browser QA then showed the transcript *sentence* text uses `--lumen-speaker-line-*` (transcript.ts `lineStyle`), a lighter palette variant — **14 of 30 line colors failed WCAG AA on the light canvas (as low as 1.98:1)**, so the primary reading content (whole colored sentences) was hard to read in Daybreak. Darkened those 14 minimally + hue-preserving (all now ≥4.5:1); darkening also makes the talk-time bars/rings (same token) clearer on the light track. **Browser-verified** on the transcript (Rashid red 6.61:1, Ada green line 4.61:1 — was ~2.3). Extended the `themes.tokens.test.ts` contrast guard to cover **both** label + line families (>40 colors). Token tests 5 green, tsc + biome clean. Light-theme speaker colours (names + body text) are now fully AA-compliant.
- 2026-07-12 — **Fixed a midnight off-by-one in the session date labels (correctness bug across every session surface).** `formatSessionDate` — the "Today HH:MM / Yesterday HH:MM / Mon D" label used on Home, Meetings (SessionsList), Session detail, Voices Library, Trash, and note timestamps — computed the day difference as a **rolling 24-hour window** (`Math.floor((now - d) / 86400000)`). So a session recorded at 23:50 and viewed at 00:10 the next day (a 20-minute gap) was mislabeled **"Today"** instead of "Yesterday"; more generally, anything from late the previous calendar day read as "Today" in the early hours. Rewrote it to diff **local calendar days** (`Math.round` over each timestamp's local midnight — `Math.round` keeps it correct across DST's 23h/25h days). Extracted the two pure formatters (`formatDuration` + `formatSessionDate`) into `lib/sessionFormat.ts` (Tauri/React-free) and re-exported them from `hooks/useSessions` so the 6 importing pages are unchanged; `formatSessionDate` gained an injectable `nowMs` param for deterministic tests. New `sessionFormat.test.ts` (7 tests) locks the fix — the late-yesterday-after-midnight case now asserts "Yesterday" (would have failed on the old rolling-24h code) — plus `formatDuration` edge cases (m:ss padding, Hh Mm ≥1h, no 24h wrap, `—` for zero/null/NaN). desktop suite 505 green (+7), tsc 0, biome clean.
- 2026-07-12 — **Fixed a multilingual export-filename bug (found by reading the export flow).** `ExportMenu.safeTitleSlug` — the default filename stem for transcript/summary exports — used `[^a-zA-Z0-9\s-]`, which strips ALL non-ASCII letters. So a Bengali/Chinese/Arabic/Hindi meeting title (Lumen's *required* languages) collapsed entirely → every non-Latin export saved as the generic "session-transcript.srt", silently losing the title. Switched to a Unicode-aware strip (`[^\p{L}\p{M}\p{N}\s-]/gu` — keeps letters/marks/numbers in any script, incl. Bengali/Devanagari combining vowel-signs via `\p{M}`; still strips path-dangerous `/ \ : * ? " < > |`, punctuation, emoji). Drops the orphaned emoji variation-selector (U+FE0F) first so emoji titles don't leave a stray mark. Exported the fn + added `ExportMenu.slug.test.ts` (Latin, Bengali/Chinese/Arabic/Hindi preserved, dangerous/emoji stripped, "session" fallback, 40-char cap). UTF-8 filenames are safe on macOS/Linux/Windows. desktop 511 green (+4), tsc 0, biome clean.
- 2026-07-12 — **Multilingual-strip bug-class sweep (closure).** After fixing `safeTitleSlug` (export filenames), swept the codebase for the same ASCII-only-regex-on-user-text pattern. **The export slug was the sole real instance.** Verified the other candidates are correct-by-design, NOT bugs: `RecapTemplatePicker.optionDomId` (`[^a-zA-Z0-9_-]→_`) sanitizes an internal DOM `id` attribute (must be selector-safe; the visible label is separate); Rust `sanitize_recap_template_id` only lowercases to match a fixed vendor-slug set and otherwise **preserves** the raw id; the `db/mod.rs` `is_ascii_*` checks validate a structured ID format (6-digit/4-digit/4-alnum), not user text; `safe_meeting_tmp_prefix` already uses Unicode-aware `is_alphanumeric()`; the Rust export formatters pass title/transcript text through as UTF-8 (no byte-slicing). Class closed — no further multilingual filename/slug bugs outstanding. Also QA'd the Automations page (browser): renders clean (auto-transcribe toggle with a clear Speechmatics-cost warning + two intentional "Coming soon" placeholders), no render bugs.

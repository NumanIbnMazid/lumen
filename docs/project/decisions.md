# Decision Log — Lumen

Every autonomous decision the loop takes, newest first. Owner: to overturn a
decision, edit its entry with your ruling — the loop re-plans on its next turn.
Historical decisions predating this log live in
`docs/project/redesign/agent-handoff.md`.

<!-- Template:
## YYYY-MM-DD — <question>
- **Ticket**: LUM-####
- **Role**: product | engineering | design | security
- **Review skill**: /plan-ceo-review | /plan-eng-review | /plan-design-review | /cso
- **Decision**: <what was decided>
- **Rationale**: <why — including alternatives rejected>
- **Reversible**: yes/no + how
-->

## 2026-07-06 — Fully retire scripts/ai-loop; devkit is the sole automation
- **Ticket**: (migration — chore/adopt-devkit, merged to redesign)
- **Role**: engineering
- **Decision**: Removed the vendored `scripts/ai-loop/` runner (40 files)
  entirely. Devkit is now Lumen's only automation layer. Everything still needed
  was adopted into it: (1) `pnpm loop*` scripts + CI now call the installed kit
  runner through a tiny locator `scripts/devkit.mjs`; (2) GitHub sync + PR-status
  automation run on the devkit runner's `github-sync.mjs`/`github-pr-status.mjs`,
  configured via `devkit.config.json` `github` block (owner NumanIbnMazid,
  project "Lumen Redesign" #2, field "Lumen Status" — derived automatically from
  project name); (3) `.github/workflows/project-automation.yml` clones the kit in
  CI and invokes it. Config maps Lumen's conventions (LUM- prefix, tracks,
  Ready/In-Progress queue, risk keywords, 1.5M cap, contacts).
- **Rationale**: Two parallel runners are a maintenance trap. The devkit runner
  is a faithful superset — verified identical selection (`LUM-0013 red gate`) and
  identical GitHub-sync plan (Project "Lumen Redesign", field "Lumen Status", all
  53 tickets) via dry-run — and adds the decision engine, Reflexion retries,
  learning→skillify, and cross-platform scheduler. No behavior lost.
- **Reversible**: yes — `git revert` the merge restores `scripts/ai-loop/`.
- **Not done live**: GitHub Project mutation was verified dry-run only; the first
  live `github-sync` / CI PR-status run mutates the real Project — left to run in
  Lumen's own CI on real PR events (owner-controlled), not triggered here.

## 2026-07-06 — LUM-0051 language auto-detect first slice (devkit loop)
Decided (eng, auto): resolve `auto` language BEFORE vendor routing in the batch handler so the
detected language drives selectors + attribution, via the existing `LanguageDetector` capability
seam (optional `deps.languageDetector`, `FakeLanguageDetector` for tests). Manual language never
calls the detector; no detector → fallbackLanguage. Real Speechmatics language-ID adapter deferred
to a follow-up (needs the vendor API shape — research before coding). Commit 3de5980.

## 2026-07-06 — LUM-0034 desktop five-surface IA (devkit loop, design pass)
Decided (design, auto): five surfaces — Live Meeting / Meetings Library / Speaker Studio /
Automations / Settings — as a RE-IA reusing existing components under new routes (not a rewrite);
Automations is a new top-level surface. Full spec + deep-dive UX mapping + phase C-F build sequence
in docs/project/redesign/desktop-ia-design.md. Phase C (nav shell + five routes + scaffolds) is the
first buildable slice. /design-shotgun visual variants deferred (theme tokens already constrain the
visual language).

## 2026-07-06 — defer LanguageChip placement to LUM-0054 (devkit loop)
Decided (eng, auto): the meeting record carries no language field, so placing the LanguageChip
correctly requires persisting per-meeting declared+detected language (new ticket LUM-0054, Rust
DB + sync + TS). A global-setting proxy would mislabel historical meetings — rejected. This turn's
clean slice was the contract-parity test guarding the sync/paid-path wire schemas. Commit 25978a9.

## 2026-07-06 — LUM-0054 slice 1: schema-first, minimal blast radius (devkit loop)
Decided (eng, auto): land the per-meeting language as an additive storage slice first — new nullable
`declared_language` + `detected_language` columns on `meeting` (fresh SCHEMA + idempotent ALTER,
mirrored in Turso per LUM-0033) plus DB accessors + a round-trip test — WITHOUT touching the 4
`MeetingRow` SELECT sites or `SessionRow`. Rationale: nullable additive columns need no backfill and
can't regress reads; deferring the read-model + write-site wiring to slice 2 keeps each turn
independently verifiable and reviewable. Non-owner-gated (no cost/billing/data-loss surface).
Commit 9ac2c99.

## 2026-07-06 — LUM-0054 slice 2(c): read-model surfacing before write sites (devkit loop)
Decided (eng, auto): surface `declared_language`/`detected_language` on the `MeetingRow` read model
(all 4 query sites) as an independent slice BEFORE wiring the write sites. The columns read null
until slice 2(a/b) writes them, but exposing them on the read model is additive, verifiable, and
unblocks the LanguageChip UI + a language filter independently of the record-start/post-meeting
plumbing (which touches more entangled command handlers). Verified single-threaded (118/118 db);
the parallel failures are a pre-existing test-isolation bug (task_b4d8fb37), not a regression.
Commit 98bf28c.

## 2026-07-06 — LUM-0054 slice 2(a/b): reuse existing detected-language extraction (devkit loop)
Decided (eng, auto): for the post-meeting `detected_language` write, REUSE the already-computed
`meta_lang` in `speechmatics_batch::transcribe_from_json_root` (via
`predominant_language_from_transcript_root`, which reads Speechmatics' `language_identification`
metadata) rather than plumbing a new detected-language field up from the API/LUM-0051 batch response.
Rationale: the desktop batch path already extracts the detected language for per-segment tagging, and
that metadata is only present when the job ran `language:"auto"` — so a present `meta_lang` is exactly
"detection ran," which is the semantics `detected_language` needs. Record-start writes `declared_language`
from `settings.transcription_language` (warn-on-error, never fails a recording). The post-meeting write
reads declared first to preserve the user's choice. Commit 41b65f1.

## 2026-07-06 — LUM-0054 → In Review (not Done): live-QA gates closure (devkit loop)
Decided (eng, auto): with slice 3 (LanguageChip on SessionDetail, commit 789b8ff) the whole
storage→read-model→write→UI path is shipped and all three acceptance criteria are met in code. Move
LUM-0054 to In Review rather than Done because criteria 1 & 2 assert observable UI behavior on a
recorded meeting, which needs a live-QA pass with real audio — and real multilingual/code-switch
audio is owner-gated (LUM-0032). This matches the board convention (In Review = code complete, live
evidence remains). The Meetings Library language filter is logged as an optional, non-blocking
follow-up (search_meetings already carries the columns).

## 2026-07-06 — LUM-0054 Library filter is client-side (devkit loop)
Decided (eng, auto): implement the Meetings Library language filter client-side (filter the already
-loaded `sessions` array) rather than adding a `language` param to the `search_meetings` SQL. The
list page already loads the full result set for client pagination, and `search_meetings` already
SELECTs the language columns, so a server-side WHERE would add query surface + a Rust round-trip for
zero UX gain at current scale. Extracted the filter/derivation to a pure lib (`sessionLanguageFilter`)
so the logic is unit-tested without mounting the hook-heavy SessionsList. Revisit only if the library
moves to server-side pagination. Commit 4001a17.

## 2026-07-06 — LUM-0034 phase F: Automations mirrors an existing setting, no new backend (devkit loop)
Decided (eng+design, auto): the first real Automations rule surfaces the EXISTING
`postMeetingBatchEnabled` setting as an "auto-transcribe after a meeting" toggle rather than inventing
a new automation store. Rationale: it's a genuine "set it and it happens" rule, already persisted and
plumbed, so phase F ships something real with zero new backend/schema (keeping the slice green-adjacent
and low-risk). The setting is cost-adjacent (batch transcription can incur Speechmatics cost), so the
card preserves the existing cost caveat and the loop does NOT flip it — it's a user-operated control,
default off. Templates/Integrations remain sign-posted for their own tickets. Commit 653976b.

- 2026-07-26 **LUM-0119 fixtures/CI** (superseded 2026-07-30): commit derived
  LibriSpeech excerpts (~5 MB, CC BY 4.0 + ATTRIBUTION) under
  `fixtures/audio/librispeech/`. The natural-meeting leg now uses authoritative
  AMI ES2004a audio and annotations; the unofficial Vox mirror was removed.
  Harness runs in a scheduled + dispatch CI lane with cached token-free
  sherpa-onnx model downloads; the same
  `scripts/speaker-harness.sh` doubles as the release-checklist gate. Supersedes the local-only
  `--ignored` status quo.
- 2026-07-26 **LUM-0087 sync-flag defaults** (delegated decision, eng+CEO review): flip default-ON
  pre-launch — composite cursor for all tables, OCC guard for the loop-safe `voice_profile` pair
  (remaining LUM-0083 tables default-ON as they land). Env vars become kill-switches/scoping
  overrides. The 30-day soak clock starts at the flip on the designated canary install. Supersedes
  wait-for-prod-soak, which structurally could never start while defaults were OFF.
- 2026-07-26 **Voiceprint cloud sync LUM-0057/0078/0079** (delegated decision, CSO/GDPR+CEO review):
  PROCEED-BEHIND-CONSENT per the existing D1 GO-WITH-CONDITIONS
  (`docs/project/redesign/gdpr-voiceprint-sync-d1-2026-07-11.md`). C1 self-voiceprint-only scope,
  C2 keychain DEK, C3 versioned consent record with D1 §2 copy verbatim are BUILD requirements;
  C4 (Turso DPA/region/RoPA) + C5 (full DPIA) are GA launch blockers, not build blockers. Parked
  status lifted.

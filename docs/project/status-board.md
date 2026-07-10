# Lumen ticket status board

**Updated:** 2026-07-10 (phase-2: LUM-0056 DER scorer + diarization bakeoff delivered — offline `der_eval.rs` harness, configurable `acousticMatchThreshold` shipped desktop+dashboard, findings `docs/audits/speaker-diarization-der-findings-2026-07-10.md`. New Todo lead tickets **LUM-0067** (embedder → WeSpeaker ResNet34-LM) + **LUM-0068** (speaker-aware segmentation) co-ship as one PR — DER proved segmentation is the #1 lever. Prior: LUM-0055 moved Todo → In Progress — full acoustic speaker engine implemented end-to-end: Rust fbank (numerically verified vs kaldi-native-fbank) + ort/ONNX CAM++ embedder + mixer PCM tap + embedding worker + engine acoustic authority (fork / merge-veto / recognition-veto / library confidence gate → Unknown) + LUM-0025 acoustic negative learning persisted + session-sticky "Speaker N" numbering fix (vitest 14/14, tsc clean); owner-machine Rust verification pending via `scripts/verify-speaker-acoustic.sh`)
**Rule:** Update this board whenever a ticket status changes.

## Done

| Ticket | Title | Track | Priority |
|---|---|---|---|
| [LUM-0001](./tickets/cloud-platform/LUM-0001-production-auth-fail-closed.md) | Production auth must fail closed | cloud-platform | P0 |
| [LUM-0002](./tickets/cloud-platform/LUM-0002-signed-entitlements-and-config.md) | Signed entitlement/config snapshots | cloud-platform | P0 |
| [LUM-0003](./tickets/cloud-platform/LUM-0003-user-status-enforcement.md) | Enforce suspended/deleted user status | cloud-platform | P0 |
| [LUM-0004](./tickets/cloud-platform/LUM-0004-live-session-concurrency.md) | Live-session concurrency enforcement | cloud-platform | P0 |
| [LUM-0005](./tickets/cloud-platform/LUM-0005-usage-ingest-ledger.md) | Usage ingest idempotency and rollups | cloud-platform | P0 |
| [LUM-0006](./tickets/cloud-platform/LUM-0006-paddle-webhook-idempotency.md) | Paddle webhook idempotency | cloud-platform | P0 |
| [LUM-0007](./tickets/cloud-platform/LUM-0007-managed-batch-transcription-proxy.md) | Managed batch transcription proxy | cloud-platform | P0 |
| [LUM-0008](./tickets/cloud-platform/LUM-0008-managed-recap-chat-proxy.md) | Managed recap/chat proxy fails safely | cloud-platform | P0 |
| [LUM-0009](./tickets/desktop-quality/LUM-0009-managed-config-runtime-parity.md) | Managed config runtime parity | desktop-quality | P0 |
| [LUM-0011](./tickets/desktop-quality/LUM-0011-managed-release-byok-cleanup.md) | Managed release BYOK cleanup | desktop-quality | P1 |
| [LUM-0012](./tickets/dashboard-landing/LUM-0012-dashboard-user-management.md) | Dashboard user management | dashboard-landing | P0 |
| [LUM-0014](./tickets/dashboard-landing/LUM-0014-landing-checkout-auth.md) | Landing checkout auth and trial hardening | dashboard-landing | P1 |
| [LUM-0015](./tickets/dashboard-landing/LUM-0015-subscription-switching.md) | Subscription switching safety | dashboard-landing | P1 |
| [LUM-0016](./tickets/desktop-quality/LUM-0016-cloud-sync-ux-consistency.md) | Cloud sync UX consistency | desktop-quality | P1 |
| [LUM-0020](./tickets/operations/LUM-0020-supabase-migrations-and-rls.md) | Supabase migrations and RLS hygiene | operations | P0 |
| [LUM-0024](./tickets/operations/LUM-0024-project-management-enforcement.md) | Project-management enforcement | operations | P1 |
| [LUM-0026](./tickets/dashboard-landing/LUM-0026-managed-config-studio-and-vendor-ops.md) | Managed config studio & vendor ops | dashboard-landing | P0 |
| [LUM-0027](./tickets/dashboard-landing/LUM-0027-vendor-sync-rollouts-utilization.md) | Vendor sync, rollouts, utilization margins | dashboard-landing | P0 |
| [LUM-0028](./tickets/dashboard-landing/LUM-0028-api-call-observability-and-vendor-channels.md) | API call observability & vendor channels | dashboard-landing | P0 |
| [LUM-0029](./tickets/desktop-quality/LUM-0029-recap-json-duplicate-evidence.md) | Recap JSON duplicate evidence recovery | desktop-quality | P0 |

## In Progress

| Ticket | Title | Track | Priority | Notes |
|---|---|---|---|---|
| [LUM-0067](./tickets/desktop-quality/LUM-0067-embedder-swap-wespeaker-resnet34.md) | Swap embedder → WeSpeaker ResNet34-LM (DER drop-in) | desktop-quality | P0 | **Code landed (75a399b).** 256-d, same front end; production DER B3-F1 1.000 on Bengali ref. Co-ships with LUM-0068; on-device verify remains. |
| [LUM-0068](./tickets/desktop-quality/LUM-0068-speaker-aware-segmentation-live-pipeline.md) | Speaker-aware segmentation + vendor-independent live diarization | desktop-quality | P0 | **Segmentation built + offline-validated (7857715):** pyannote-seg ONNX → single-speaker turns; full pipeline B3-F1 0.855–1.000 (matches/beats reference ceiling). **Remaining:** live-path wiring + prod model download/extract + on-device verify. |
| [LUM-0032](./tickets/desktop-quality/LUM-0032-speech-vendor-benchmark-and-routing-decision.md) | Speech vendor benchmark and routing decision | desktop-quality | P0 | Vendor landscape captured; measured fixture benchmark remains. |
| [LUM-0043](./tickets/cloud-platform/LUM-0043-vendor-abstraction-and-routing-platform.md) | Vendor abstraction, capability routing, hot-swap side effects | cloud-platform | P0 | Contracts-first implementation started; shared-contracts slice passing. |
| [LUM-0013](./tickets/dashboard-landing/LUM-0013-dashboard-performance-and-data-loading.md) | Dashboard performance and data loading | dashboard-landing | P1 | Cancellation/pagination baseline done; bulk summaries remain. |
| [LUM-0019](./tickets/desktop-quality/LUM-0019-ui-ux-consistency-pass.md) | UI/UX consistency pass | desktop-quality | P1 | Token usage improving; full UX review remains. |
| [LUM-0065](./tickets/cloud-platform/LUM-0065-live-session-slot-self-heal.md) | Live-session concurrency slot self-heal (fix permanent `concurrency_limit` lockout) | cloud-platform | P0 | **Fixed 2026-07-09 (e36216d):** an ungraceful desktop exit orphaned the `live_session` slot forever (no TTL/reaper) → account bricked with `concurrency_limit`. Added `last_seen_at` heartbeat + stale reap in `tryOpenSession`/`getActiveSessionCount`, `POST /session/heartbeat`, desktop 30s heartbeat loop. Backfill makes existing orphans self-heal on deploy. api suite 194 green (+5). **Remaining:** redeploy API + rebuild desktop; owner to confirm unblock. |
| [LUM-0034](./tickets/desktop-quality/LUM-0034-desktop-ui-ux-redesign-and-theme-system.md) | Desktop UI/UX redesign and theme system | desktop-quality | P0 | Themes + 5-surface IA built; phases A–C done; phase D (language surfacing via LUM-0054) done; phase F Automations first real rule landed (653976b). **Phase E started 2026-07-09:** `/speakers` renamed → **Speaker Studio**; `SpeakerIdentityLegend` surfaces the LUM-0055 acoustic identity states (Recognised/Confirmed/Unidentified); `SpeakerStudioEmptyState` first-run onboarding (record→name→recognise); both pure-view + tested. Remaining phase E: low-confidence repair queue + sound-clip naming (need new IPC). **Phase F direction 2026-07-10 (7d0941e):** ui-ux-pro-max redesign direction doc (competitor-informed) + motion/rhythm token layer (`--lumen-motion-*`, reduced-motion net, `.lumen-tabular-nums` on the live timer); typecheck+token test green. **Phase F increments 2026-07-10 (2ea98c1, ff40b30):** Library enriched rows — sortable Sessions (newest/oldest/name/longest) + date-group headers (`sessionSort.ts`), **participant count** end-to-end (`speaker` COUNT subquery in list/search/get/trashed meetings → `SessionRow.speakerCount` → "N voices" on Sessions + Home, Rust in-mem tests green); Live/transcript — `SpeakerAvatar` colour-initials avatars + **acoustic identity-status corner dot** (Recognised/Confirmed/Unidentified) on transcript chips, `ActiveSpeakerIndicator` + `LiveActiveSpeaker` "who's speaking now" chip wired into EchoTab; `formatVoiceCount` extracted + tested (9d9f8a9); **colour-initials avatars in Voices Library** rows + detail header (3ab21f5) — speaker-identity avatar vocabulary now consistent end-to-end (transcript chip → live chip → library); unified page-title scale on Automations + Speaker Studio (d8c64f5); **distinct no-results states** for search/date + language filters with one-tap clear escapes (02cefee, ad528b7) — filtered-to-empty no longer masquerades as first-run. All vitest (416) + typecheck green. **Configurable Liquid Glass shipped 2026-07-10 (569ade3, owner directive superseding "re-skin only"):** research-grounded (Apple WWDC25 material anatomy + beta-3 frosted-default lesson; Warp/Raycast/Linear settings patterns) — `.glass` material gains specular sheen + rim; **glass level** off/subtle/standard/prominent (`data-glass`, off = accessibility-opaque; OS `prefers-reduced-transparency`/`prefers-contrast` outrank); **transparency slider** 0-100 (`--lumen-glass-alpha-mult`, midpoint = authored look, clear end WCAG-bounded); **5 accent presets** (`data-accent`, daybreak-deep variants); **new aurora theme** (parity-tested); Settings → Appearance panel with live preview; persisted in Rust settings + synced to all webviews. vitest 422 + tsc + biome + cargo green. **Full-window redesign in progress 2026-07-10 (owner directive "redesign all windows/tabs incl. Pulse"):** surface-layout research doc (`surface-layout-recipes-2026-07-10.md` — Pulse two-state, transcript-as-nav detail, list-default library, privacy-first sign-in, grouped settings); shared **UI primitive kit** `components/ui` (PageHeader/GlassCard/Section/Segmented/Pill/EmptyState/Stat/Button, 6118046); **Home** redesigned with a primary Start-recording CTA (8dc97fb); **Meetings** header unified + "Sessions"→"Meetings" naming (57ec7cc); **zero hardcoded brand colors** — recorder chrome (sidebar Record button, Pulse waveform + all checkboxes), About, pagination now follow the configurable accent (f25f991); **PageHeader** adopted on Automations/Speaker Studio/Account (7ef6267); **Sign-in** privacy-assurance chips (9cbf94d); **browser design-QA harness** (dev Tauri mock, verified every surface in-browser). **Remaining:** Session detail reading view (transcript-as-nav two-pane, largest piece) + TranscriptOverlay + Settings tab-grouping. |
| [LUM-0022](./tickets/operations/LUM-0022-observability-and-diagnostics.md) | Observability and diagnostics | operations | P1 | Partial diagnostics exist; cloud metrics/tracing remain. |
| [LUM-0061](./tickets/cloud-platform/LUM-0061-vendor-routing-strategy-and-mid-subscription-economics.md) | Vendor routing strategy (per-language + mid-session pin) + mid-subscription cost economics | cloud-platform | P0 | Pure-logic economics chain done + tested (billing-core 73, ai-providers 49): vendor-aware COGS, real vendor-change delta (zero-delta bug fixed), mid-subscription two-cohort preview + guardrails, `resolveVendorForCapability` routing→pricing seam, selector precedence. **Remaining:** dashboard console UI + **A2 Rust live wiring** (live path still hardcodes `active_backend="speechmatics"` and has only a Speechmatics streamer — needs a verified 2nd live streamer + owner live-test). |
| [LUM-0060](./tickets/operations/LUM-0060-error-handling-reporting-logging.md) | Error handling + safe error reporting + structured logging (app/dashboard/landing) | operations | P0 | Redaction foundation hardened: closed a real transcript/PII leak in `observability-core` `redactMetadata` (key+value default-deny, deep-walk; 15 tests). **Remaining (design-gated /spec + /plan-eng-review):** error taxonomy/codes in shared-contracts, one-click report flow, per-surface boundaries + structured logs, self-hosted GlitchTip. |
| [LUM-0056](./tickets/desktop-quality/LUM-0056-transcription-quality-scorer-and-bakeoff.md) | Transcription quality scorer (WER/CER/DER) + multilingual vendor bakeoff | desktop-quality | P0 | Scorer + 4 verified vendor adapters + recording-ingest (now resumable via probe-cache) + autonomous compare harness landed. Embedding-model track: CAM++ zh/en picked provisionally; Rust fbank verified vs kaldi-native-fbank. **Remaining:** stratified 21-clip bakeoff on the dev machine + human spot-check before any routing-default migration. |
| [LUM-0055](./tickets/desktop-quality/LUM-0055-speaker-embedding-space-unification.md) | Speaker embedding-space unification + match-confidence gate (fix merge/wrong-label) | desktop-quality | P0 | Full acoustic engine implemented 2026-07-09: fbank + ort/ONNX embedder + turn tap + worker + engine authority (fork/merge-veto/recognition-veto/`acoustic_library_match`→Unknown) + persistence + sticky Speaker-N fix. **8-angle `/code-review high` run:** 21 confirmed defects. Fixed + verified green (`verify-speaker-acoustic.sh`): round 1 (1ce05b0) — SYNC-WIPE cloud-pull voiceprint wipe, NEG-OLDEST, EMB-DIM guard, sticky-numbering share, VoicesLibrary error-vs-empty; round 2 (5541244) — REKICK-NEG negative dedup, DOUBLE-COUNT one-time enrollment claim. **Spun off + LANDED** three vendor-agnostic speaker slices (code-complete + verified green, awaiting on-device DER): **LUM-0063** (44287a1 — tap fed from STT ring drain so skip-to-live can't desync the embedding window), **LUM-0064** (ce28ecd — wired the dead acoustic library-match so enrolled voices auto-name on Soniox/ElevenLabs/relay, not just Speechmatics), **LUM-0066** (7bd2a02 — acoustic-first clustering: the engine now originates speakers from embeddings when the vendor gives no/poor labels, fixing ElevenLabs which had zero speakers). **Remaining:** live 2/3-speaker DER validation on Soniox + ElevenLabs + LUM-0056 threshold tuning. |

## In Review

| Ticket | Title | Track | Priority | Notes |
|---|---|---|---|---|
| [LUM-0031](./tickets/dashboard-landing/LUM-0031-competitive-product-research-and-feature-synthesis.md) | Competitive product research and feature synthesis | dashboard-landing | P0 | Competitive matrix and child backlog tickets `LUM-0045`-`LUM-0048` created. |
| [LUM-0030](./tickets/operations/LUM-0030-lumen-2-redesign-program-command-center.md) | Lumen 2.0 redesign program command center | operations | P0 | Program plan, handoff, roadmap phase, status board, and gstack workflow are in place. |
| [LUM-0025](./tickets/desktop-quality/LUM-0025-speaker-correction-negative-learning.md) | Speaker correction: negative learning | desktop-quality | P0 | Manual QA protocol added; automated reassign/speaker/typecheck verification passes; live wrong-match evidence remains before Done. |
| [LUM-0021](./tickets/operations/LUM-0021-launch-qa-and-release-readiness.md) | Launch QA and release readiness | operations | P0 | Launch smoke evidence summarizer added; strict staging vendor/Paddle smoke remains before Done. |
| [LUM-0018](./tickets/desktop-quality/LUM-0018-transcription-quality-and-latency.md) | Transcription quality and latency | desktop-quality | P0 | WER/CER + p50/p95 latency harness and trial/pro/team smoke fixtures added; live vendor captures can feed same harness. |
| [LUM-0017](./tickets/desktop-quality/LUM-0017-speaker-identification-quality.md) | Speaker identification quality | desktop-quality | P0 | Named fixtures added for same-voice, label churn, false wire echo, manual correction, and cross-session recognition; targeted Rust checks pass. |
| [LUM-0010](./tickets/desktop-quality/LUM-0010-first-run-cloud-onboarding.md) | First-run cloud onboarding | desktop-quality | P0 | Embedded sign-in, trial claim, entitlement/config refresh, and plan snapshot implemented; live environment smoke remains. |
| [LUM-0044](./tickets/operations/LUM-0044-github-board-and-pr-automation.md) | GitHub board + PR automation | operations | P1 | GitHub mirror complete; PR status updater/workflow implemented. Needs first real PR-event verification or manual live status transition evidence. |
| [LUM-0054](./tickets/desktop-quality/LUM-0054-persist-per-meeting-language.md) | Persist per-meeting transcription + detected language | desktop-quality | P1 | Feature fully built: columns+Turso (9ac2c99), read model (98bf28c), write sites (41b65f1), SessionDetail chip (789b8ff), Library filter + card chips (4001a17). All acceptance criteria met in code; only live-QA (real audio, owner-gated) remains. |

## Todo

**Phase 2 (branch `redesign/phase-2`) — quality-first lead tickets, start here:**

| Ticket | Title | Track | Priority |
|---|---|---|---|
| [LUM-0057](./tickets/desktop-quality/LUM-0057-cross-device-voiceprint-sync-e2e.md) | Cross-device voiceprint sync (E2E-encrypted, zero-knowledge) — after LUM-0055 | desktop-quality | P1 |
| [LUM-0058](./tickets/cloud-platform/LUM-0058-cloud-sync-redesign-from-scratch.md) | Cloud sync + data platform: redesign from scratch (absorbs LUM-0033) | cloud-platform | P0 |
| [LUM-0059](./tickets/dashboard-landing/LUM-0059-meeting-ai-live-and-post-redesign.md) | Meeting AI: live Q&A + post-meeting chat, redesigned (absorbs LUM-0045) | dashboard-landing | P1 |
| [LUM-0062](./tickets/cloud-platform/LUM-0062-managed-vendor-selection-and-byok-permission-server.md) | Managed-mode vendor selection (dashboard-driven) + BYO-key permission (server side) | cloud-platform | P0 |
| [LUM-0063](./tickets/desktop-quality/LUM-0063-acoustic-tap-vendor-clock-alignment.md) | Acoustic tap ↔ vendor clock alignment (fix wrong-window turn embeddings) — from LUM-0055 review | desktop-quality | P1 |
| [LUM-0064](./tickets/desktop-quality/LUM-0064-wire-acoustic-library-match-recognition.md) | Wire acoustic library-match into recognition (vendor-agnostic voice recognition) — from LUM-0055 review | desktop-quality | P1 |

**Backlog:**

| Ticket | Title | Track | Priority |
|---|---|---|---|
| [LUM-0033](./tickets/cloud-platform/LUM-0033-cloud-sync-data-platform-reset.md) | Cloud sync and data platform reset | cloud-platform | P0 |
| [LUM-0035](./tickets/dashboard-landing/LUM-0035-meeting-calendar-and-app-integrations.md) | Meeting calendar and app integrations | dashboard-landing | P1 |
| [LUM-0036](./tickets/desktop-quality/LUM-0036-mobile-tablet-and-cross-platform-strategy.md) | Mobile, tablet, iOS, and Android strategy | desktop-quality | P2 |
| [LUM-0037](./tickets/dashboard-landing/LUM-0037-admin-dashboard-redesign-operator-console.md) | Admin dashboard redesign as operator console | dashboard-landing | P0 |
| [LUM-0038](./tickets/dashboard-landing/LUM-0038-landing-seo-growth-and-checkout-redesign.md) | Landing, SEO, growth, and checkout redesign | dashboard-landing | P0 |
| [LUM-0039](./tickets/cloud-platform/LUM-0039-payment-gateway-and-global-subscription-review.md) | Payment gateway and global subscription review | cloud-platform | P0 |
| [LUM-0041](./tickets/operations/LUM-0041-privacy-security-compliance-redesign-review.md) | Privacy, security, and compliance redesign review | operations | P0 |
| [LUM-0042](./tickets/desktop-quality/LUM-0042-quality-regression-fixtures-and-design-qa-harness.md) | Quality regression fixtures and design QA harness | desktop-quality | P1 |
| [LUM-0045](./tickets/dashboard-landing/LUM-0045-multi-meeting-ai-chat-and-search.md) | Multi-meeting AI chat and semantic search | dashboard-landing | P1 |
| [LUM-0046](./tickets/dashboard-landing/LUM-0046-crm-webhook-and-export-automation-packs.md) | CRM, webhook, and export automation packs | dashboard-landing | P2 |
| [LUM-0047](./tickets/dashboard-landing/LUM-0047-meeting-clips-and-shareable-moments.md) | Meeting clips and shareable moments | dashboard-landing | P2 |
| [LUM-0048](./tickets/desktop-quality/LUM-0048-audio-preprocessing-and-noise-reduction-strategy.md) | Audio preprocessing and noise reduction strategy | desktop-quality | P2 |
| [LUM-0023](./tickets/desktop-quality/LUM-0023-regression-fixtures-for-core-quality.md) | Regression fixtures for transcription/speaker/sync | desktop-quality | P1 |
| [LUM-0051](./tickets/desktop-quality/LUM-0051-language-auto-detect-and-manual-selection.md) | Language auto-detect + manual selection (multilingual-first) | desktop-quality | P0 |
| [LUM-0052](./tickets/dashboard-landing/LUM-0052-conversation-analytics.md) | Conversation analytics (talk-time, speaker stats) | dashboard-landing | P1 |
| [LUM-0053](./tickets/dashboard-landing/LUM-0053-collaborative-annotations.md) | Collaborative annotations (comments, highlights, action items) | dashboard-landing | P1 |

## Blocked

| Ticket | Title | Track | Priority | Blocker |
|--------|-------|-------|----------|---------|
| [LUM-0032](./tickets/desktop-quality/LUM-0032-speech-vendor-benchmark-and-routing-decision.md) | Speech vendor benchmark and routing decision | desktop-quality | P0 | Harness built; needs owner-provided real multilingual/code-switch audio. |

## Deferred

_No deferred tickets at this time._

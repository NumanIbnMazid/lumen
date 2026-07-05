# Competitive feature matrix → Lumen requirements

**Created:** 2026-07-05  
**Owner ticket:** `LUM-0031`  
**Input products:** Jamie, Fireflies, Fathom, tl;dv, Otter, Granola, Krisp AI Note Taker

This matrix converts competitor observations into Lumen decisions. It is not a clone list.

## Legend

- **Must match** — table stakes for a paid AI meeting product.
- **Differentiate** — Lumen should exceed the market here.
- **Later** — useful but not needed for the first redesigned ship.
- **Reject** — avoid because it conflicts with Lumen's wedge or adds bloat.

## Feature decisions

| Area | Competitor signal | Lumen decision | Priority | Ticket owner |
|---|---|---|---|---|
| Bot-free capture | Jamie/Granola/Krisp show strong demand for no visible meeting bot. | **Differentiate.** Desktop bot-free capture is default; bot integrations are optional fallback. | P0 | `LUM-0034`, `LUM-0035` |
| Meeting bot / auto-join | Fireflies/Otter/Fathom/tl;dv use bots for calendar auto-join and cloud capture. | **Must support later/optionally.** Use integrations where useful, but do not make bot presence required. | P1 | `LUM-0035` |
| Live transcript | Otter and Fathom normalize live transcript/highlight UX. | **Must match.** Live transcript with low-latency partial/final states and speaker confidence. | P0 | `LUM-0034`, `LUM-0032` |
| AI summary | All major products provide summary/action items. | **Must match.** Recap, action items, decisions, risks, follow-ups. | P0 | Follow-up from `LUM-0034` / cloud LLM tickets |
| Personal notes + AI enhancement | Granola's taste advantage is calm personal notes augmented by AI. | **Differentiate.** Private notes are first-class and can guide recap generation without exposing raw notes by default. | P0 | `LUM-0034` |
| Team searchable archive | Fireflies/Otter provide workspace search and knowledge base. | **Must match.** Search meetings, speakers, decisions, action items; cloud synced. | P0 | `LUM-0033`, `LUM-0034` |
| Multi-meeting AI chat | Fireflies/tl;dv trend toward meeting knowledge Q&A. | **Differentiate later.** Build after sync/search foundation. | P1 | `LUM-0045` |
| Speaker identification | Market has labels, but repair UX is weak. | **Differentiate.** Speaker Studio: reassign, merge/split, negative learning, voice match, confidence queue. | P0 | `LUM-0034`, `LUM-0032`, existing `LUM-0017/0025` |
| Bengali + code-switching | Category appears broad-language but shallow for Bengali/code-switching. | **Differentiate.** Bengali and multilingual spoken situations are core benchmark gates. | P0 | `LUM-0032`, `LUM-0043` |
| Vendor routing | Competitors hide vendor choices. Owner requires configurability. | **Differentiate internally.** Dashboard hot-swap per capability; multi-vendor routing; margin-safe. | P0 | `LUM-0043`, `LUM-0037` |
| CRM workflows | Fireflies/Fathom/tl;dv target sales. | **Later / persona-specific.** Ship generic webhooks/exports first; CRM packs later. | P2 | `LUM-0046` |
| Clips/reels | Fathom/tl;dv use clips for sharing moments. | **Later.** Useful after transcript timestamps and permissions are robust. | P2 | `LUM-0047` |
| Noise cancellation | Krisp owns this category. | **Partner/integrate later.** Do not build deep noise cancellation now; support pre-processing hook. | P2 | `LUM-0048` |
| Calendar notifications | Krisp/Fathom/Fireflies all use meeting context. | **Must match.** Upcoming meetings, start notifications, auto-title. | P0 | `LUM-0035` |
| Mute-state reflection | Owner request; platform-specific and fragile. | **Investigate.** Support where official APIs/OS state allow; never promise universal control. | P1 | `LUM-0035` |
| Admin/operator console | Fireflies/Otter enterprise expectations; Lumen has vendor/billing ops needs. | **Differentiate.** Vendor routing, margin, usage, support export, audit. | P0 | `LUM-0037`, `LUM-0043` |
| Public docs/help | All mature SaaS need docs/security pages. | **Must match.** VitePress docs + landing support/security/legal. | P1 | `LUM-0038`, docs tickets |
| Programmatic SEO | Competitor alternative/language pages are acquisition paths. | **Must match carefully.** Honest pages for multilingual transcription, meeting notes, integrations, alternatives. | P1 | `LUM-0038` |
| Conversation analytics | Fireflies/tl;dv/Fathom surface talk-time, speaker stats, topic trackers, team dashboards. | **Must match (gap found in 2026-07-05 verification).** Per-meeting talk-time/speaker share first; team trends later. | P1 | `LUM-0052` |
| Collaborative annotations | Otter/tl;dv/Fathom let teams comment, highlight, and assign action items inside the transcript. | **Must match (gap found in 2026-07-05 verification).** Comments + highlights + action-item assignment on synced transcripts. | P1 | `LUM-0053` |
| Note templates | Granola's template-driven notes are its core loop. | **Already built ✓** (desktop `summary_custom_template` + prompt library). Keep parity when redesigning surfaces. | Done | `LUM-0034` surfaces |
| Language auto-detect + manual | Otter/Fireflies auto-detect; owner requires auto + manual + mixed-language sessions. | **Must match.** Multilingual-first: popular languages, auto-detect, manual pick, code-switching in general. | P0 | `LUM-0051` |

> **Granular companion:** `competitive-feature-deep-dive.md` (2026-07-05) — per-app inventory of
> small features, UX details, edge cases, exact plan limits, and consent flows for all 7 apps,
> with an Adopt/Adapt/Skip plan mapping ~45 details onto tickets. This matrix stays strategic;
> the deep dive is the ticket-level requirements source.

### Coverage verification (2026-07-05, CEO/eng review pass)

All 7 input products re-audited feature-by-feature against this matrix: Jamie (bot-free ✓, assistant
chat → 0045), Fireflies (bots ✓, search ✓, AskFred → 0045, CRM → 0046, soundbites → 0047,
**analytics → 0052 NEW**), Fathom (instant summaries ✓, clips ✓, Ask → 0045), tl;dv (clips ✓,
multi-meeting reports → 0045, coaching folded into 0046/0052), Otter (live transcript ✓, channels/
search ✓, **in-transcript collaboration → 0053 NEW**), Granola (personal notes ✓, **templates
already built ✓**), Krisp (bot-free ✓, noise → 0048). Verdict: coverage complete after adding
LUM-0052 + LUM-0053. Sequencing: paid-path spine (DONE) → UI/UX surfaces (LUM-0034 phases B-F;
theme system Midnight/Eclipse/Daybreak + accents ALREADY BUILT in packages/ui + useTheme) →
feature waves 0035 → 0045 → 0052/0053 → 0046/0047/0048. Deferred ≠ cut: every row above remains
roadmap-committed per the owner's "all best features" directive.

## First redesigned desktop IA from matrix

1. **Today** — upcoming meetings, active capture, recent meetings.
2. **Live Meeting** — transcript, notes, highlights, participants, language/speaker confidence.
3. **Meetings** — searchable synced archive.
4. **Speaker Studio** — profiles, corrections, confidence queue.
5. **Automations** — calendar, meeting apps, exports, webhooks.
6. **Settings** — account, capture, privacy, language/vendor mode, themes.

## First redesigned dashboard IA from matrix

1. **Overview** — MRR, active users, usage, COGS, incidents.
2. **Users & Accounts** — user state, support export, entitlements, config overrides.
3. **Plans & Pricing** — plan revisions, quotas, utilization/margin bands.
4. **Vendor Registry** — vendors, capabilities, regions, languages, status, credentials metadata.
5. **Routing Policy** — primary/fallback vendors per capability, selectors, canary rollout, margin preview.
6. **Usage & Vendor Ops** — current spend, internal vs vendor reconciliation, drift alerts.
7. **Content & SEO** — landing copy, pages, pricing, legal versions.
8. **Audit & Security** — admin actions, auth, privacy operations.

## First redesigned landing IA from matrix

1. Homepage — bot-free, Bengali/multilingual, speaker memory, synced meeting intelligence.
2. Pricing — transparent usage limits + plan quality tiers.
3. Languages — Bengali, English, multilingual/code-switching pages.
4. Integrations — Zoom, Google Meet, Teams, Calendar, Slack/Notion/export.
5. Security & privacy — bot-free capture, encryption, retention, no client-side vendor keys.
6. Comparisons — honest alternatives to Fireflies/Otter/Fathom/tl;dv/Granola/Jamie/Krisp.
7. Download / onboarding — choose plan, install desktop, first meeting success.

## Follow-up implementation tickets

- Desktop Today + Live Meeting shell.
- Desktop Meetings search/archive.
- Desktop Speaker Studio.
- Desktop Automations/settings.
- Dashboard Vendor Registry + Routing Policy (`LUM-0043` implementation slices).
- Landing SEO page map and first content pages.
- Calendar integration proof of concept.
- Multi-meeting AI chat/search after sync foundation (`LUM-0045`).
- CRM/export automation packs (`LUM-0046`).
- Meeting clips/shareable moments (`LUM-0047`).
- Audio preprocessing/noise-reduction strategy (`LUM-0048`).


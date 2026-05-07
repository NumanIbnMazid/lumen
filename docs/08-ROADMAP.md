# 09 — Roadmap

> Beyond v1. What we're explicitly **not** building yet, and the shape of how we'll build it later.

---

## v1 → v2 → v3 trajectory

```mermaid
gantt
    title Multi-version Roadmap
    dateFormat YYYY-MM
    axisFormat %b %Y

    section v1
    Build & Beta            :v1, 2026-05, 5M
    Public release          :milestone, after v1, 0d

    section v2
    Auth + cloud sync       :v2a, after v1, 2M
    Calendar integration    :v2b, after v2a, 1M
    Linux desktop           :v2c, after v2a, 1M

    section Pricing
    Subscription launch     :p1, after v2a, 1M
    Team plans              :p2, after p1, 2M

    section v3
    Mobile (iOS/Android)    :v3a, after p2, 4M
    Public API              :v3b, after p2, 3M
    Plugin marketplace      :v3c, after v3b, 3M
```

---

## v2 features (the "after-launch" wave)

### Cloud sync & accounts (8 weeks)

- Supabase Auth (email + Google + Apple + Microsoft SSO)
- Per-user encrypted backup of meetings + voice profiles
- Sync conflict resolution (last-write-wins with history)
- "Sign in on a new device, see your library" UX
- Crucially: **app remains fully usable offline without an account**

### Calendar integration (4 weeks)

- Read-only access to Google Calendar / Apple Calendar / Outlook
- Auto-suggest "Record this meeting?" 5 min before scheduled events
- Auto-tag meetings with calendar event title and attendees (matched against voice profiles)
- Privacy: read scopes only, no write

### Linux desktop (4 weeks)

- Tauri builds Linux out-of-the-box; the work is in audio capture
- PipeWire-based loopback (modern Linux) with PulseAudio fallback
- Distributions: AppImage, .deb, .rpm, Flatpak

### Live translation **(stretch)**

- Real-time translation overlay during the meeting
- English ↔ Bengali, plus 5 most-requested languages
- Powered by NLLB-200 (local) or Claude/GPT for cloud users

### "Ask my meetings" chat **(stretch)**

- Chat with your meeting library: *"What did we decide about pricing in March?"*
- RAG over the embedding index already built for semantic search
- Local LLM or cloud, user's choice

---

## Pricing strategy (planned for after v2 cloud sync)

```mermaid
flowchart LR
    Free[Free<br/>Local-only<br/>10 meetings/mo cap on cloud<br/>BYO API keys] --> Pro
    Pro[Pro $9/mo<br/>Unlimited cloud sync<br/>Hosted summarization quota<br/>All export formats<br/>Calendar integration] --> Team
    Team[Team $19/user/mo<br/>Shared library<br/>Admin controls<br/>SSO<br/>Audit log]
    Team --> Enterprise[Enterprise custom<br/>Self-host backend<br/>SCIM<br/>SLA]
```

### Tier feature gates

Implemented via `packages/core/feature-flags.ts`:

```typescript
export const FEATURES = {
  CLOUD_SYNC: { tiers: ['pro', 'team', 'enterprise'] },
  HOSTED_SUMMARIZATION: { tiers: ['pro', 'team', 'enterprise'], quota: { pro: 60, team: 'unlimited' } },
  EXPORT_PPTX: { tiers: ['pro', 'team', 'enterprise'] },
  CALENDAR_INTEGRATION: { tiers: ['pro', 'team', 'enterprise'] },
  TEAM_LIBRARY: { tiers: ['team', 'enterprise'] },
  SSO: { tiers: ['team', 'enterprise'] },
  // ...
} as const;
```

Use cases call `requireFeature('CLOUD_SYNC', user)` at the **entry point** — never scattered if-checks throughout UI.

### Free tier philosophy

Free tier remains generous and useful so the local-first promise holds. Free users can:
- Record unlimited meetings
- Use any local model
- Use cloud APIs **with their own key**
- Export to all formats
- Search

What free **doesn't** get:
- Hosted summarization quota (i.e., we pay the API bill for them)
- Cloud sync to our servers
- Calendar integration (stretch)
- Team features

This keeps the local-first ethos intact while creating a real value gradient toward paid.

### Billing infrastructure (when ready)

- **Stripe** for subscriptions (Stripe Checkout + Customer Portal — minimal custom UI)
- **License keys** generated on subscription, validated on app start (offline-tolerant: cached license valid 14 days)
- **Webhook listener** in the Supabase Edge Functions for sub.created / canceled / payment_failed
- Subscription state in the cloud DB; mirrored to local for offline access

---

## v3 features (12+ months out)

### Mobile apps (16 weeks)

- React Native or Capacitor — both can reuse `packages/core` and `packages/ai-providers` as-is
- Recording on mobile is a different beast: in-call audio capture is tightly OS-restricted
  - iOS: Voice memo style recording, post-meeting transcription
  - Android: more flexible
- Sync with desktop: meetings created on phone show up on desktop and vice versa

### Public API (12 weeks)

- Headless `lumen-core` deployed as a service: upload audio → get transcription + summary
- Authenticated via API keys
- Same hexagonal architecture, no UI
- Pricing: per-minute or per-token, separate from desktop subscription
- Targeted at devs building meeting-aware products

### Plugin marketplace (12 weeks)

- Third-party AI provider adapters (e.g., a niche language model)
- Custom export formats (e.g., Notion, Linear, Jira)
- Custom summary templates
- Signed plugin format; loaded at runtime
- Revenue share with plugin authors

### Enterprise / self-host (parallel track)

- Dockerized backend
- Helm chart for k8s
- SCIM provisioning
- SAML SSO
- Audit logging
- Air-gapped mode (no outbound network at all)

---

## What we'll deliberately **never** do

These come up in feedback often. Skip them.

| Idea | Why not |
|---|---|
| Bot that joins meetings | The whole differentiator is "no bot" |
| Always-listening / wake word | Privacy nightmare |
| Public meeting library / social | Wrong product, wrong audience |
| Automatic action assignment to people | Too much risk; suggestions only |
| AI that "schedules follow-ups" autonomously | Same |
| Browser extension that records tabs | Already covered by system audio |
| Hardware (microphone) | Not our wheelhouse |
| Free tier + ads | Damages the privacy story |

---

## Strategic principles

These guide what's "in" vs "out" of every roadmap conversation.

1. **Local-first is non-negotiable.** Every feature must work offline.
2. **User owns the data and the AI.** Lock-in is a design failure.
3. **Performance is a feature.** Every release includes a perf budget review.
4. **Bengali-class i18n.** If we add a feature, it must work in non-English contexts.
5. **Boring tech where possible.** New deps and architectures need real justification.
6. **Honest pricing.** Free tier is durable; Pro is worth $9; Team is worth $19. No dark patterns.

---

## Hiring milestones

You're solo for v1. After:

- **+100 paid users:** part-time designer (UX polish, marketing site)
- **+500 paid users:** second engineer (probably mobile-focused)
- **+2000 paid users:** support / customer success person
- **+5000 paid users:** dedicated DevRel / docs / community

Each hire should be backed by retained MRR ≥ 3× their loaded cost.

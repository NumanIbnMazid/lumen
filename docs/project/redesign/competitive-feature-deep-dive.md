# Competitive feature deep dive — small features, UX details, edge cases

Owner directive (2026-07-05): analyze not just major features but ALL small features, edge
corners, and UI/UX of the 7 competitor apps, and plan accordingly. Researched via parallel web
agents (sites, help docs, changelogs, reviews — mid-2026 state), synthesized under the gstack
landscape-check method. Companion to `competitive-feature-matrix.md` (the strategic matrix);
this file is the granular inventory that feeds ticket-level requirements.

Items marked (unverified) come from secondary sources. The "Lumen adoption plan" section at the
end maps every worth-copying detail to a ticket.

---

# Cohort: Fireflies.ai + Otter.ai (bot/archive/enterprise)

## Fireflies.ai

### 1. Capture mechanics
- Bot ("Fred", joins as "Fireflies.ai Notetaker") joins Zoom, Google Meet, MS Teams, Webex, GoToMeeting, Dialpad, Lifesize + dialers (RingCentral, Aircall, Zoom Phone, OpenPhone).
- Auto-join dropdown, 4 modes (default = first): all meetings with web-conf link / only meetings I own / only meetings with teammates (internal) / only when fred@fireflies.ai is explicitly invited.
- Recording Rules layer overrides auto-join: auto-record rules (join if title contains keyword, or participant email/domain matches, e.g. "@client.com") and restriction rules (skip if title/participant matches, e.g. "1:1", "confidential"). Restriction rules win over everything; recording rules fire even in manual-only mode.
- Custom bot name (30 chars): paid add-on — $5/mo for up to 5 users sharing one name, $5/mo (or $60/yr) per unique name; free on Enterprise. Pro+ only.
- Desktop app (Mac/Win) does bot-free system-audio capture: Meet/Zoom/Teams plus WhatsApp, Discord, FaceTime, Aircall, ChatGPT Atlas, Perplexity Comet, phone calls (iPhone via FaceTime handoff on macOS; Android/iPhone via Phone Link on Windows), and in-person. Caveats: no speaker ID (Speaker 1/2), no saved audio/video file, can't switch to bot mid-call. Also a Google Meet SDK bot-free integration and Chrome extension.
- Mobile apps (iOS/Android) record in-person audio and upload files (MP3, MP4, M4A, WAV).
- Uploads: MP3, M4A, WAV, MP4, WEBM; audio ≤200MB; video ≤100MB free / ≤1.5GB paid; ≤150 min per file; processing cap 3,000 min/user/source/month.

### 2. Transcription & language UX
- 100+ languages incl. regional variants and 3 English accents (US/UK/AU); per-meeting language picker: default, auto-detect, multi-language, or custom.
- Multi-Language Mode (Business+): word-level code-switch detection across 60+ languages in a single meeting.
- Re-transcribe a finished meeting in a different language.
- Transcript editing in Notepad; speaker label edit with "this instance only" vs "apply everywhere"; bulk-rename Speaker N; reassign misattributed segments (web).
- Custom vocabulary/boost terms exist via settings (unverified exact limits).

### 3. Notes / summary UX
- Summary with customizable sections: Blockers, Ideas, Key Takeaways, Topics, Decisions, Questions, Customer Needs, Meeting Outcome, etc.; regenerate/expand summaries; 18+ pre-built templates (Team Meeting, BANT, Sales Call…). Templates free; *custom* sections consume AI credits.
- AI Apps (formerly AI Skills): library of 100+ prompt-template apps for summaries, follow-ups, CRM updates; in-editor prompt customization with preview against your real meetings.
- AskFred: natural-language Q&A over one or many meetings with threads, follow-up context, timestamped quotes; also live during meetings (Live Assist) and in Slack. "Talk to Fireflies" voice Q&A with Perplexity-powered web search in-meeting.
- Real-time notes during the call (Live Assist panel): live bullets, action items, questions, speaking-pace nudges.
- Auto-drafted personalized follow-up email after every call; action-item extraction into task list.
- AI credits meter: Free 20 / Pro 20 / Business 30 / Enterprise 50; top-ups $5/50, $20/200, $90/1,000; dynamic per-query consumption; purchased credits don't roll over; paid users auto-subscribed to $5 tier on exhaustion (can disable). Credits gate Daily Digest, Meeting Prep, magic/keyword soundbites, custom sections, Voice Agents, Sales Assist, Slack Assistant, Autofill CRM.

### 4. Small UX details & delights
- Smart Search: AI Filters (Questions, Tasks/Action Items, Dates & Times, Metrics, Key Topics), Sentiment filter (positive/negative/neutral phrases listed per bucket), Topic Trackers (custom keyword sets; per-topic counts of meetings and total mentions).
- Conversation Intelligence (Business+): per-speaker talk-time distribution, talk-to-listen ratio, WPM, filler-word counts, longest monologue, silence minutes, sentiment per meeting; team-level admin analytics.
- Soundbites: cut clips (≈30s+) from any meeting, shareable by link; Playlists to group soundbites; "magic" auto-soundbites (credit-consuming).
- Playback: variable speed + skip forward/back in Notepad player (exact speed list unverified).
- Comments/pins/reactions on transcript rows in Notepad (thumbs/bookmark) (partially unverified).
- Compliance email to participants 1h pre-meeting with editable body + decline link; in-meeting chat consent message toggle.

### 5. Sharing / collaboration
- Privacy levels per meeting: Teammates & Anyone with Link (default) / Teammates / Participants / Only Owner; invite by email; password-protected links (Business+); revoke access per user/group anytime; public access toggle for non-Fireflies users.
- User Groups for one-click bulk sharing; Channels group related meetings; Team/workspace with admin roles.
- Rules Engine (Enterprise): auto-route/share meetings and control visibility by rule.
- Duplicate-bot handling: if several teammates invite Fred to one meeting, one bot joins on behalf of the first inviter; their privacy/share settings govern the recap.

### 6. Integrations
- CRM: Salesforce, HubSpot, Redtail, Affinity, Wealthbox (+ Autofill CRM field-filling via credits). Dialers: Aircall, RingCentral, Zoom Phone, OpenPhone.
- Collaboration: Slack (incl. Slack Assistant), SharePoint, Confluence, Workplace. Storage: Google Drive, Dropbox, OneDrive, Box. PM: Linear, Airtable, Microsoft To Do, Any.do. Notes: Notion, Google Docs, OneNote. ATS: Greenhouse, Lever, BambooHR. Plus Zapier and "100+ apps."
- API: GraphQL; API access Business+; rate limits 50 req/day (Free/Pro) vs 60 req/min (Business/Ent). Webhooks (transcription-complete); team-wide webhooks Enterprise Super Admin only.

### 7. Packaging mechanics
- Free $0: unlimited transcription + AI summaries, 400 storage min/team (some sources say 800/seat — unverified), 20 AI credits, 720p video, no transcript download.
- Pro $10/seat/mo annual ($18 monthly): downloads, custom bot name add-on, Smart Search/Topics, unlimited storage.
- Business $19/$29: Conversation Intelligence, Team Analytics, Multi-Language Mode, API, 3h video.
- Enterprise $39 (annual only): SSO+SCIM, Rules Engine, HIPAA, audit logs, private storage, custom retention, 4h video, dedicated AM.

### 8. Privacy / security
- SOC 2 Type II, GDPR, HIPAA (BAAs signed with OpenAI + ASR vendors; 0-day vendor retention). AES-256 at rest, TLS in transit.
- Consent stack: opt-in prompts where platform supports; otherwise opt-out email with decline link + meeting-chat notice.
- Deletion: individual meetings purged immediately and irreversibly; account deletion purges all data within 30 days. Custom data-retention policies (Enterprise). Private Storage (Enterprise): bring your own GCS/S3 bucket.
- States it doesn't train on customer data by default (unverified exact wording).

### 9. Edge cases worth copying
- Restriction-rules-beat-everything precedence model; keyword/domain rules both directions.
- First-inviter-wins single-bot dedupe.
- Word-level mid-sentence language switching (Multi-Language Mode).
- Post-meeting admin controls: admins can reassign/remove recordings after the fact.
- Decline-link consent that cancels the bot before it joins.

## Otter.ai

### 1. Capture mechanics
- Otter Notetaker (ex-OtterPilot) bot joins Zoom, Google Meet, MS Teams from connected Google/Microsoft/iOS calendars; "Auto-join all meetings" toggle, or per-meeting manual toggle from the home calendar.
- Concurrent bots: Free 1, Pro 2, Business/Enterprise 3; supports overlapping, back-to-back, and overrunning meetings.
- Live in-app recording (web/mobile) for in-person; Otter for Desktop app (2026); Chrome extension; automated slide capture inserts screenshots of shared slides into notes; Zoom/Meet video replay on Enterprise.
- Imports: 3 lifetime (Free), 10/mo (Pro), unlimited (Business+).
- Microsoft Entra admin-consent link for org-wide calendar permissions.

### 2. Transcription & language UX
- Only 6 transcription languages: English, Spanish, French, German, Japanese, Chinese (Simplified); translation of finished transcripts to other languages via Otter Chat prompt.
- Speaker ID via learned voiceprints: tag Speaker # once → applies to whole conversation, green check = manual tag; after a few tags Otter auto-labels that voice in future meetings; workspace-shared speaker profiles auto-tag colleagues; real-time auto-tag from Zoom participant names; rename globally, untag/retag to repair.
- Transcript editing inline; custom vocabulary pools: Free ~5 terms (team pool 100), Business+ 800 names + 800 other terms.

### 3. Notes / summary UX
- Auto summary + Takeaways panel (decisions, action items, insights); live summary generated every ~30 min during long meetings (unverified); Meeting Summary email to owner + all calendar guests within 2h.
- Action items auto-extracted AND auto-assigned to participants; "My Action Items" cross-meeting view.
- "Autogenerate a follow-up email" one-click from any meeting.
- Otter AI Chat: ask questions in/after meetings, @mention teammates, works across all meetings and (2026) connected apps; query caps Free 20/user/mo (3 per conversation), Pro 50, Business+ 200.
- Meeting templates: standard AI templates (Free/Pro), advanced + Custom Meeting Type Templates (Business/Enterprise); custom AI workflows Business+.
- 2026 agent suite: voice-activated Meeting Agent (answers by voice in-meeting, schedules follow-ups, drafts emails), Sales Agent (live coaching), SDR Agent (autonomous demos); Conversational Knowledge Engine + MCP server connecting Google Drive, Jira, Salesforce, Notion into AI Chat.

### 4. Small UX details & delights
- Playback speeds 0.5x–3x (8 steps) + skip-silence toggle.
- Keyboard-shortcuts panel (Cmd-/); shortcuts for channels, messaging, notifications.
- One-tap Highlight button grabs the current transcript chunk live; add comments and photos inline during recording.
- Home "recent activity" feed of team conversations; notification granularity settings; slide capture inline with transcript.
- Search across all conversations with filters (speaker, date, folder) (exact operators unverified).

### 5. Sharing / collaboration
- Channels (public/private) — Slack-like spaces where shared meetings land; members notified by email+push; Otter Chat scoped to a channel; chat threads in channels.
- Share per-conversation by link or email; Workspaces with admin console, member management, shared speaker/vocab pools.
- Inline comments, highlights, @mentions; action-item assignment; guest viewers without paid seats (unverified details).

### 6. Integrations
- Native: Zoom, Google Meet, Teams, Google/Outlook calendars, Slack, Salesforce + HubSpot auto-logging (Pro+), SharePoint export, Snowflake export, Notion via Zapier, Zapier (Pro+), Dropbox sync.
- 2026: MCP server + live-data connectors (Google Drive, Jira, Salesforce, Notion).
- Otter API & webhooks: Enterprise only.
- Exports: TXT (Free); PDF/DOCX/SRT (Pro+); bulk export (Business+); audio download.

### 7. Packaging mechanics
- Basic Free: 300 min/mo, 30 min/conversation cap, 3 lifetime imports, 1 concurrent bot, history limited to 25 most recent conversations, 20 AI Chat queries.
- Pro $8.33/mo annual ($16.99 monthly; students 20% off): 1,200 min/mo (unverified), 90 min/conversation, 10 imports/mo, 2 concurrent bots, advanced exports, Salesforce/HubSpot, Zapier.
- Business $19.99/mo annual ($30 monthly): 6,000 min/mo (unverified), 4h/conversation, unlimited imports, 3 bots, admin usage analytics + activity logs, bulk export, SMS 2FA, custom workflows.
- Enterprise (custom, min 100 users for SSO): SSO/SCIM, domain capture, video replay, API/webhooks, HIPAA add-on, agent suite.

### 8. Privacy / security
- SOC 2 Type II; GDPR-aligned; HIPAA via Enterprise BAA; AES-256 + 2FA (authenticator all tiers, SMS Business+).
- Trains its own models on de-identified user data by default (no human review without explicit consent) — differentiator vs Fireflies; customer data NOT used to train third-party providers' models. Opt-out controls exist but buried (unverified scope).
- Customer-defined retention + secure deletion (Enterprise); consent responsibility pushed to user per ToS; Notetaker announces itself as a named participant and posts a live-transcript link in meeting chat (unverified exact message).

### 9. Edge cases worth copying
- Tiered concurrent-bot capacity (1/2/3) handling overlapping and overrunning meetings gracefully.
- Voiceprint learning that compounds: tag once, auto-labeled forever, shared across the workspace.
- Slide-capture screenshots stitched into the transcript timeline.
- Per-conversation duration caps (30/90/240 min) as an upsell lever rather than storage caps.
- Summary email to ALL calendar guests (not just the owner) within 2h — strong viral loop.

---

# Cohort: Fathom + tl;dv (clips/sales)

## Fathom (fathom.ai)

### 1. Capture mechanics
- Platforms: Zoom, Google Meet, MS Teams; plus Slack Huddles via bot-free desktop capture (Mac).
- Dual capture models, selectable per meeting: (a) classic bot joins the call (full video + audio), (b) bot-free desktop capture — audio + transcript, or transcript-only.
- Bot-free capture (Apr 2026): claims first-in-market full speaker diarization WITHOUT a bot, plus "mute acknowledgement" (knows when you're muted). Mac-first; Windows parity upcoming.
- Desktop 3.0: manual "Capture Now" button; capture mode selectable per meeting (Transcript Only / Audio Only / Audio + Video).
- Auto-capture rules (bot-free): All Meetings / External only / Internal only / No Meetings.
- Bot version auto-joins from calendar; ad-hoc meetings via pasted meeting link. Zoom App variant = live side panel (weaker: no custom highlights/action items/bookmarks).
- In-meeting highlight button + note (classic); in bot-free, highlights are post-call from transcript for now.
- iOS app upcoming; Chrome extension for Meet exists.

### 2. Transcription & language UX
- 38 transcription languages (list includes Hindi, Arabic, Thai, Vietnamese, Ukrainian…).
- Auto-translation of summary: call detected in ES/PT/DE/FR/IT/NL → summary auto-translates and becomes default view; manual summary-translation dropdown; translated version can go in the post-meeting email. Translation gated Premium/Team+.
- Real-time transcription; speaker ID + clickable timestamps standard; custom vocabulary Team+; transcript editing (unverified).

### 3. Notes/summary UX
- Instant summary ~30 seconds after call end (flagship claim, marketed vs Otter's 5+ min).
- 15–17 summary templates by meeting type (Premium/Team+): Enhanced, Sales, BANT, SANDLER, MEDDPICC, SPICED, Demo, Q&A, Customer Success, REACH, One-on-One…; fully custom templates = Business.
- AI action items (Premium+); one-click push to Asana.
- Ask Fathom: chat with citations linking to exact transcript moments. Free = limited; Premium = unlimited single-call; Business = unlimited account-wide. Role-based prompt packs (Sales, CS, Product, Ops); saved prompts; AI search alerts (Premium+), keyword alerts (Team+).
- Coaching metrics + AI scorecards (Business) — lighter than Gong by design.
- Live summary updating during the call + built-in scratchpad for personal notes; unified post-meeting workspace.
- No scheduled multi-meeting reports (covered via account-wide Ask + saved prompts) — tl;dv contrast.

### 4. Small UX details & delights
- 30-second post-call summary is the signature delight.
- Clips, playlists, cross-call search on the FREE plan; unlimited storage even free.
- Team folders; global team search (Team+); attendee/keyword search (Team+); "Customer view" — timeline of all calls with a given customer (Team+).
- Real-time Slack push of highlights.

### 5. Sharing/collaboration
- Auto-share after call: Summary & Recording / Summary Only / Nothing — sent to ALL calendar invitees even if absent.
- Link permissioning: anyone-with-link vs only-added-people; revocable per person.
- Team workspace (Team+): comments, @mentions, shared folders; unlimited lookback on Business (Team has a window).

### 6. Integrations
- CRM: Salesforce, HubSpot (summaries/highlights to Contacts/Accounts/Deals; bidirectional Team+; FIELD-level sync = Business; free plan caps CRM sync at 3 users). Deal View (Business): deal board with AI call insights.
- LLM: ChatGPT + Claude via MCP on EVERY plan (Apr 2026); public API + MCP server; CLI upcoming.
- Slack, Asana, Zapier, Relay.app, digital sales rooms (GetAccept, Distribute)…

### 7. Packaging mechanics
- Free forever: unlimited recordings/transcription/storage, instant summaries, clips/playlists/search, bot or bot-free, limited Ask Fathom, 3 CRM-sync users.
- Premium $20/mo ($16 annual): templates, action items, custom bot name, unlimited single-call Ask.
- Team $19/mo ($15 annual, 2+ seats): team library/search, comments/mentions/folders, keyword alerts, customer view, SSO, custom vocabulary.
- Business $34/mo ($25 annual): CRM field sync, Deal View, coaching + scorecards, custom summaries, unlimited account-wide Ask, unlimited lookback.
- Enterprise: Launch Assist, SSO+SCIM, custom retention, HIPAA BAA. Deals: startups 2 yrs free Team; nonprofits 10 seats; Gong switchers free Business.

### 8. Privacy/security
- SOC 2 Type II, GDPR, HIPAA (Enterprise BAA). AI subprocessors (Anthropic/OpenAI/Google) contractually barred from training; customer-level training opt-out.
- Consent UX: "Auto Request Recording Consent" email 24h before external meetings; any decline disables auto-record for that meeting. Works on Meet/Teams even when not host. Bot renameable.

### 9. Edge cases worth copying
- Per-meeting capture-mode dial (video-with-bot / audio / transcript-only) as a privacy comfort control.
- Mute acknowledgement in bot-free diarization.
- Auto-share catches absent invitees (catch-up loop).
- Paste-a-link bot for no-calendar meetings; "Capture Now" for anything the desktop hears.

## tl;dv (tldv.io)

### 1. Capture mechanics
- Bot mode (Zoom/Meet/Teams): visible named participant, custom name + avatar on paid. Desktop app toggle: "Audio-only (WITHOUT BOT)" vs "Video (with bot)".
- Bot-free mode: mic + system audio only — no video/screenshare/chat; platform-agnostic (Slack Huddles, phone calls, in-person).
- Auto-record rules: All / Internal only (same domain) / External only; per-user.
- Ad-hoc: paste invite link (+passcode) to summon the bot; Chrome extension too.
- Concurrent recordings on paid only; 3-hour hard cap per recording/upload; 5 uploads free, unlimited paid.
- Context: Google's Mar 2026 guest-admit flow default-DENIES notetaker bots — bot-free capture is the strategic answer (validates Lumen's model).

### 2. Transcription & language UX
- 30+ languages/dialects (some claims 40+, unverified); per-meeting transcript language change; transcripts AND summaries translatable; UI localized in 7 languages.
- In-call live note timestamps: typed note during call becomes a jump point.
- Speaker labels in bot mode; bot-free speaker ID undocumented (unverified).

### 3. Notes/summary UX
- Free decay design: first 10 meetings get FULL AI notes (lifetime), then only first 10 minutes per meeting; 10 lifetime AI prompts; 10 AI reports; 4 clips.
- Meeting Templates: prebuilt + fully custom (multi-section, drag-drop); Automation Criteria auto-applies a template per meeting type/tag.
- Ask tl;dv across one meeting or whole library; timestamped answers.
- Multi-Meeting Intelligence (2026): top topics of week, top objections, feature requests, sentiment trends across hundreds of meetings.
- Recurring AI Reports: define query + destination (Slack, Notion, Asana, Trello, email, Zapier) + cadence — meeting tool as scheduled insight feed.
- Sales Coaching (Business): playbook scoring (BANT/MEDDICC/custom), AI scorecards per rep, objection-handling vs "perfect rebuttal" blueprint, auto-surfaced coaching moments.
- Speaker analytics: talk-time, tone, pace, clarity, filler words; meeting-efficiency dashboards; public/private feedback pinned to moments.

### 4. Small UX details & delights
- Clip creation: highlight transcript text → "Create clip"; clips combine into Reels (compilations).
- Library: searchable + team folders Pro+; tags feed report filters; global transcript search Pro+.
- Video trimmer/clip editor (web); recordings embeddable in Notion, Slack, WordPress.
- Free-plan archival quirk: recordings archived after 3 days, deleted at 3 months.

### 5. Sharing/collaboration
- Share via link; org-wide same-domain sharing on Free; team folders/libraries Pro+; Reels for enablement; comments/feedback pinned to moments.

### 6. Integrations
- "5,000+ integrations" via Zapier; native: HubSpot, Salesforce, Zoho, calendars, Slack, Discord, OneDrive, Box, Google Docs, Dropbox, Miro, Salesloft, Greenhouse, Notion.
- CRM field-level mapping (Business): AI notes auto-fill specific CRM fields at call end. Free: 20 integration credits.

### 7. Packaging mechanics
- Free: unlimited recordings/transcription (fair-use), 10 lifetime full AI notes → 10-min partials, 3-month retention decay, no concurrent recordings, deprioritized under load.
- Pro $18/user/mo annual ($29 monthly): unlimited notes/prompts, permanent storage, searchable library, concurrent recordings.
- Business $59/user/mo annual ($98 monthly): coaching, scorecards, multi-meeting intelligence, recurring reports, CRM field mapping, consent emails.
- Enterprise: private AI hosting, no-training guarantee, EU residency, retention controls.

### 8. Privacy/security
- SOC 2 (Type 1; Type II unverified); GDPR + DPA; EU data residency (GCP/AWS/Hetzner); Anthropic partner; anonymized metadata; NOT HIPAA.
- Consent UX (strongest in category): consent-gated calendar-link swap — external invitees see a tl;dv consent screen; declined consent = bot barred. Bot-free mode shows NO automatic notification — user bears legal responsibility (documented explicitly).

### 9. Edge cases worth copying
- Consent-gated calendar link swap (hard consent wall).
- Recurring AI reports to Slack/Notion on a schedule.
- Automation Criteria: right note-template per meeting type without user action.
- Free-tier decay design as upgrade pressure; recording prioritization tiers under load.
- 3-hour hard cap; concurrent-recording gating.

### Cross-cutting deltas (Fathom vs tl;dv)
- Fathom free tier far more generous (unlimited) vs tl;dv decay design.
- tl;dv bot-free = audio-only manual, no speaker docs; Fathom bot-free claims full diarization + auto-capture rules.
- tl;dv wins: scheduled multi-meeting reports, coaching depth, EU residency. Fathom wins: 30s summary, MCP/ChatGPT/Claude on all plans, HIPAA, consent automation, price.

---

# Cohort: Jamie + Granola + Krisp (bot-free/desktop — Lumen's closest models)

## Jamie (meetjamie.ai)

### 1. Capture mechanics
- Bot-free: desktop app captures system audio + mic; works with ANY meeting app + offline/in-person; macOS 13.1+, Windows, iOS (in-person; iOS can't record phone calls).
- Recording manually started/stopped; "smart recording detection" pops a "Start Jamie" reminder when it detects an active call, with per-app filtering to exclude casual apps.
- 30-min warning on free tier before cap (not a silent cutoff). Meeting caps: 30 min Free / 2 h Plus / 3 h Pro/Team.
- Audio deleted automatically after processing — no retention, no playback (privacy pitch).

### 2. Transcription & language UX
- Claims 100+ languages with AUTO-DETECT (reviews measured ~15–20 reliable; treat as marketing).
- Diarization labels Speaker 1/2/3, then plays a SHORT SOUND CLIP PER SPEAKER so you name them in one click — standout repair UX.
- Speaker memory: named voiceprints auto-label all future meetings. Custom vocabulary teachable.

### 3. Notes/summary UX
- Executive summary + structured notes + transcript + action items with assignees.
- Templates: prebuilt + custom; RETROACTIVELY re-applicable to an already-generated meeting; shareable with workspace.
- Executive Assistant "Sidebar" — global overlay Ctrl+J/Cmd+J: ask about any past meeting, cross-meeting semantic search, draft follow-ups, general LLM chat.
- Tasks view with assignee/status/context links; tasks push through integrations.

### 4. Small UX details & delights
- Onboarding: 3 steps (verify email → install app → connect calendar).
- Auto-fetches meeting name from the calendar event; pulls participant emails for one-click share.
- Emails: "Summary ready", team-share notifications, AUTOMATIC recording-notice emails to attendees.

### 5-7. Sharing / integrations / packaging
- "Shared with me" tab; Team plan 2–10 seats with admin.
- Notion/Google Docs/OneNote (all plans); Salesforce/HubSpot/Asana/Linear (Pro+); MCP server (Pro+); no Slack/Zapier found.
- Credit-based per-MEETING (not minutes): Free 10 meetings/mo @30min; Plus €21 20/mo @2h; Pro €39 unlimited @3h; Team €33/seat.

### 8. Privacy/security
- GDPR, EU hosting, no training on customer data, audio deleted post-processing, attendee notice emails; ISO 27001 (Enterprise).

### 9. Edge cases worth copying
- Calendar-less + offline in-person by design; mid-meeting cap WARNING; speaker memory kills relabeling; retroactive template re-application.

## Granola (granola.ai)

### 1. Capture mechanics
- No bot; system audio + mic; macOS, Windows, iOS, Android beta; Zoom/Meet/Teams/Slack Huddles/FaceTime/WhatsApp/phone calls/in-person.
- NO audio stored — transcribes in real time then deletes; explicitly never audio/video playback.
- iPhone can't capture Zoom/Meet audio (OS restriction) — in-person/phone only.

### 2. Transcription & language UX
- ~10+ languages incl. multilingual/CODE-SWITCHED meetings; more by request form.
- No desktop diarization ("Me"/"Them" thread); AI infers who-said-what for notes; iPhone identifies up to 10 speakers.
- Transcripts not editable; selective RANGE deletion for "oops, left it running".

### 3. Notes/summary UX (the signature)
- Core loop: your sparse typed bullets + post-meeting "enhance" merges YOUR notes (black) with AI additions (gray) — visually distinct human vs AI.
- Re-enhance anytime; chat-based note editing (tone/length/precise edits); 29 prebuilt templates + custom sections; known gap: can't pin a default template.
- Recipes: expert prompts with INLINE CITATIONS back to transcript.
- Granola Chat: agentic, live in-meeting, across weeks of meetings, recognizes people/companies ("what did I promise this week?").
- Briefs: pre-meeting prep card (attendees + prior-discussion context); auto follow-up email drafts; file upload for extra context.

### 4. Small UX details & delights
- Meeting-detection notification via MIC-IN-USE: title varies ("Meeting detected"/"Huddle detected"/"Call detected"), body names the app, "Take Notes" button; calendar events matched within 15 min get the event name; DASHED border = ad-hoc vs SOLID = calendar.
- Cmd+J chat, Cmd+T voice chat; auto-title; instant search across notes/people/companies; People & Companies views; @mentions with attendee cards; trash with restore; dark mode; images in notes.
- View previous meetings' notes DURING a live meeting without stopping capture.

### 5-7. Sharing / integrations / packaging
- Share levels: Anyone-with-link (DEFAULT — publicly criticized) / company-only / private; Enterprise workspace policy applies retroactively; Team Folders → Spaces with granular access.
- Google + Microsoft calendars; Slack, Notion 1-click, Zapier 8k apps, Attio, HubSpot, Affinity; Granola MCP (Claude/ChatGPT/Cursor/Figma); API Business+.
- Free: ~25 meetings lifetime + ~14-day history (third-party reported); Business $14/user unlimited + MCP/API; Enterprise $35 SSO + org auto-deletion + enforced training opt-out; students 12 mo free.

### 8. Privacy/security
- Audio never stored (shrank SOC 2 scope); SOC 2 Type 2; third-party training barred; "Heads Up" feature notifies participants Granola is in use — the bot-free consent affordance.

### 9. Edge cases worth copying
- Mic-detection ad-hoc notes auto-associate with a calendar event within 15 min; browse old notes mid-call; multi-device sync + offline notes; selective transcript-range deletion.

## Krisp AI Note Taker (krisp.ai)

### 1. Capture mechanics
- VIRTUAL AUDIO DEVICE: Krisp Mic/Speaker sits between mic and any app — works with literally any voice app (softphones, dialers, Discord) with no plugin.
- Dual mode per meeting: botless (invisible, audio-level) or Krisp Bot joining Zoom/Meet/Teams for VIDEO recording.
- Per-meeting "Transcribe" vs "Transcribe and Record" — audio recording opt-in.
- Pause/resume via FLOATING WIDGET during calls; storage quotas 3/10/60GB/unlimited by tier; free = 1 active device.

### 2. Transcription & language UX
- 17 transcription languages (claims 95 for meetings); mixed-language supported; custom vocabulary up to 750 words EVEN ON FREE.
- AI Accent Conversion (unique): real-time speaker-side accent softening, 1–4 h/day by tier; AI Live Interpreter voice-to-voice across 80+ languages (call-center product).

### 3. Notes/summary UX
- Short/long summaries + minutes + action items with assignees; AI Chat over a meeting; summary language selectable.
- Reviewer-confirmed gaps: no custom templates, no tagging, no transcript comments.

### 4. Small UX details & delights
- Floating widget auto-appears on call start: Note Taker status, pause/resume, one-tap NOISE-CANCELLATION toggle (the wedge; notes are the upsell).
- Onboarding: set Krisp as mic/speaker once → background silent. My Meetings dashboard with playback, quick section playback, in-conversation search.

### 5-7. Sharing / integrations / packaging
- Share mainly by pushing to integrations; Advanced tier: manager view, deal grouping, trim & comment.
- Integration logos exceed reality: Zapier live; HubSpot Business+; Salesforce/ConnectWise Advanced; several "coming soon".
- DAILY-cap model (unusual): Free = unlimited transcription, 2 AI summaries/DAY, 60 min/DAY noise cancellation; Core $8; Advanced $15; Enterprise custom (on-device transcription, HIPAA, PCI-DSS).

### 8. Privacy/security
- NC runs on-device; note-taker transcription cloud (on-device = Enterprise); SOC 2 II, GDPR, HIPAA (Ent), PCI-DSS 4.0.
- Botless mode invisible — only RECOMMENDS verbal consent; deletion UX weak (email support to purge).

### 9. Edge cases worth copying
- Captures where calendar-bound tools can't (softphones/dialers/ad-hoc via widget); dual bot/botless per meeting; uploaded-file transcription backfills missed meetings; call-center-scale long-call tolerance.

---

# Lumen adoption plan — every worth-copying detail → ticket

Decisions per the autonomous protocol (CEO/design lens, owner delegated). "Adopt" = committed
requirement on the named ticket; "Adapt" = do the Lumen-shaped version; "Skip" = deliberate no.

## Capture & meeting detection → LUM-0034 (Live Meeting surface) + desktop
| Detail | Source | Call |
|---|---|---|
| Mic-in-use meeting-detection popup, app-named body, "Take Notes" button, dashed=ad-hoc vs solid=calendar border | Granola | **Adopt** — signature bot-free interaction |
| "Start?" smart-detection reminder with per-app exclusion filters | Jamie | **Adopt** (merge with above) |
| Calendar match within 15 min names the ad-hoc note | Granola | **Adopt** |
| Mid-meeting cap WARNING instead of silent cutoff | Jamie | **Adopt** (quota warnings via paid-path-status) |
| Per-meeting capture dial: transcript-only / audio / audio+video | Fathom/Krisp | **Adopt** — privacy comfort dial |
| Pause/resume floating widget with live status | Krisp | **Adopt** |
| Auto-capture rules: All / External-only / Internal-only / Off | Fathom/tl;dv/Fireflies | **Adopt** (needs calendar, LUM-0035) |
| Keyword/domain recording+restriction rules, restriction wins | Fireflies | **Adapt** later with LUM-0035 |
| Upload/import audio-video files to backfill missed meetings | all | **Adopt** — Meetings Library import (LUM-0034 + LUM-0033 storage) |
| Mute acknowledgement in diarization | Fathom | **Adapt** — desktop capture already sees device state |
| View previous meetings' notes during a live meeting | Granola | **Adopt** (Live Meeting surface) |

## Speakers → LUM-0017/0025 (already strong; add polish)
| Detail | Source | Call |
|---|---|---|
| Short SOUND CLIP per speaker for one-click naming | Jamie | **Adopt** — best repair UX in category |
| Voiceprint memory compounds; workspace-shared profiles | Jamie/Otter | **Adopt** (profiles exist; workspace-share = post-LUM-0033) |
| "This instance only" vs "apply everywhere" label edit | Fireflies | **Adopt** — matches engine's per-line vs whole-label model |
| Live auto-tag from platform participant names | Otter | **Adapt** where capture source exposes names |

## Language → LUM-0051 (enriched)
| Detail | Source | Call |
|---|---|---|
| Per-meeting language picker: default / auto-detect / multi-language / custom | Fireflies | **Adopt** — exactly the owner's auto+manual requirement |
| Word-level multi-language mode (code-switch across 60+ languages) | Fireflies | **Adopt** as the code-switch target UX |
| Re-transcribe a finished meeting in another language | Fireflies | **Adopt** (batch reprocess exists — add language param UX) |
| Summary auto-translation to the detected language | Fathom | **Adopt** |
| Custom vocabulary/boost terms (Krisp: 750 free) | all | **Adopt** — add to LUM-0051 scope |

## Notes/summaries → LUM-0034 surfaces + templates (partially built)
| Detail | Source | Call |
|---|---|---|
| Black/gray visual blend of YOUR notes + AI enhancement | Granola | **Adopt** — pairs with our correction-trained identity |
| Retroactive template re-application without re-running | Jamie | **Adopt** (summary_custom_template exists — add re-apply) |
| Template auto-selection per meeting type (Automation Criteria) | tl;dv | **Adopt** later (LUM-0035 calendar signal) |
| Inline citations from AI output to transcript moments | Granola/Fathom | **Adopt** for recap + chat answers |
| Auto follow-up email draft after every call | Fireflies/Otter/Fathom | **Adopt** (LUM-0034 meeting detail action) |
| Pre-meeting Brief card (attendees + prior context) | Granola | **Adopt** with LUM-0035 |
| Action items auto-assigned to participants; cross-meeting "My action items" | Otter | **Adopt** → LUM-0053 |
| ~30s instant summary target | Fathom | **Adapt** as perf target for recap pipeline |

## Chat/search → LUM-0045 (enriched)
| Detail | Source | Call |
|---|---|---|
| Global overlay assistant (Cmd+J) across meetings | Jamie/Granola | **Adopt** — desktop-native advantage |
| Chat recognizes people/companies; "what did I promise this week?" | Granola | **Adopt** |
| Timestamped, citation-backed answers | all | **Adopt** |
| Recurring AI reports to Slack/Notion/email on cadence | tl;dv | **Adopt** later wave (LUM-0045 phase 2) |
| Smart search AI filters (questions/tasks/dates/metrics) + topic trackers | Fireflies | **Adopt** (LUM-0045 + LUM-0052 data) |
| MCP server over meeting library (all plans) | Fathom/Granola/Jamie | **Adopt** — natural for our stack; new scope on LUM-0045 |

## Analytics → LUM-0052 (validated + enriched)
| Detail | Source | Call |
|---|---|---|
| Talk-time, talk-to-listen, WPM, filler words, longest monologue, silence | Fireflies/tl;dv | **Adopt** (correction-trained = more trustworthy) |
| Meeting-efficiency dashboards; team-level admin analytics | Fireflies | **Adapt** later (dashboard) |
| Coaching scorecards/playbooks | tl;dv/Fathom | **Skip for now** — persona pack, revisit with LUM-0046 |

## Sharing/collab → LUM-0053 + LUM-0033
| Detail | Source | Call |
|---|---|---|
| Per-meeting privacy levels + revocable links; password links | Fireflies | **Adopt** (share model on the Postgres plane) |
| DEFAULT share level = private (learn from Granola's public criticism) | Granola | **Adopt** — private by default, explicit opt-up |
| Summary email to all calendar guests (viral loop) | Otter | **Adapt** — opt-in, consent-aware version |
| Clips from highlighted transcript ranges → playlists/reels | tl;dv/Fathom/Fireflies | already LUM-0047 |

## Consent/privacy → LUM-0041 (enriched — category table stakes)
| Detail | Source | Call |
|---|---|---|
| "Heads Up" participant notification for bot-free capture | Granola | **Adopt** — the ethical answer to invisible capture |
| Pre-meeting consent email with decline link that cancels capture | Fireflies/Fathom | **Adopt** with LUM-0035 calendar |
| Audio-deleted-after-processing mode (transcript-only) | Jamie/Granola | **Adopt** as a capture-dial option |
| Org retention policies + real deletion UX | all | **Adopt** (avoid Krisp's email-support-to-delete) |
| Training opt-out, subprocessor no-training contracts, published DPA | all | **Adopt** — policy work on LUM-0041 |

## Packaging signals → LUM-0039 (pricing inputs, no ticket change)
- Per-conversation duration caps as upsell lever (Otter 30/90/240min) vs storage caps vs credit
  meters (Fireflies) vs per-meeting credits (Jamie) vs daily caps (Krisp) vs free-tier decay
  (tl;dv). Lumen already has minutes+credits; keep, and add duration-cap tiers as a lever.
- Fathom's generous free tier is the acquisition weapon in the category; tl;dv's decay design
  shows the dark-pattern ceiling — stay closer to Fathom.

## Explicit skips (deliberate)
- Meeting bots (category is fleeing them; Google now default-denies bots — our bot-free bet is validated). Revisit only as optional fallback (LUM-0035).
- Accent conversion / live voice translation (Krisp) — vendor-heavy, off-wedge.
- SDR/autonomous demo agents (Otter) — far off-wedge.
- Slide-capture screenshots (Otter) — needs video pipeline we deliberately don't have.

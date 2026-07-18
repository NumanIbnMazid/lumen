# Summary, template, and meeting-assistant primary research

**Date:** 2026-07-19
**Ticket context:** LUM-0114
**Scope:** Jamie, Fireflies, Fathom, tl;dv, Otter, Granola, and Krisp; limited adjacent review of Notion AI Meeting Notes, Zoom AI Companion/Recap, Microsoft Teams Copilot, and Google Meet/Gemini
**Source policy:** Current first-party product pages, help centers, release notes, security pages, and pricing/help limits only. Every source was checked on 2026-07-19. Source dates below are the page's stated update/release date when one is available; otherwise the citation says “accessed 2026-07-19.” No proprietary wording, screenshots, templates, prompts, or visual assets are reproduced.

## Research questions

This report answers the questions that matter for the Lumen redesign:

1. What is the shortest useful path from a completed recording to a trustworthy recap?
2. What information architecture makes a recap scannable without hiding evidence?
3. How do template libraries balance a fast default, domain depth, personal customization, and team governance?
4. What makes a meeting assistant useful during and after a meeting rather than a generic chatbot beside a transcript?
5. How do products expose scope, sources, history, regeneration, permissions, limits, multilingual behavior, and failure states?
6. Which patterns should Lumen adopt, adapt, or reject?

## Executive findings

1. **The best recap is layered, not merely short.** Strong products separate a one-screen overview from decisions, action items, topic detail, and source-linked evidence. Fireflies links time-based notes to the transcript; Otter's outline jumps to source moments; Granola exposes the transcript/raw-note support behind individual generated points; tl;dv attaches notes to recording moments. Lumen should make every consequential claim inspectable without forcing every source detail into the reading view. [Fireflies summaries, updated 2026-07-06](https://guide.fireflies.ai/articles/9547055509-Fireflies-AI-Meeting-Summaries%3A-View%2C-Customise%2C-Expand%2C-Regenerate) [Otter custom templates, updated 2026-05-18](https://help.otter.ai/hc/en-us/articles/31402572907415-Custom-Meeting-Type-Templates) [Granola AI-enhanced notes, accessed 2026-07-19](https://docs.granola.ai/help-center/taking-notes/ai-enhanced-notes) [tl;dv AI Meeting Notes, updated 2025-11-24](https://intercom.help/tldv/en/articles/7198123-ai-meeting-notes)
2. **Template selection and template authoring are different jobs.** Selection belongs on the meeting/recap surface; authoring belongs in a library or settings surface with preview, sample inputs, visibility, and automation rules. Fireflies and Teams both support instruction- or example-based creation with preview before save. Granola and tl;dv make templates reusable and shareable. Lumen should preserve this split. [Fireflies custom templates, accessed 2026-07-19](https://guide.fireflies.ai/articles/7796555530-how-to-create-and-manage-custom-summary-templates) [Teams custom recap summaries, accessed 2026-07-19](https://support.microsoft.com/en-US/teams/meetings/customize-recap-summaries-in-microsoft-teams) [Granola templates, accessed 2026-07-19](https://docs.granola.ai/help-center/taking-notes/customise-notes-with-templates) [tl;dv meeting templates, updated 2025-04-03](https://intercom.help/tldv/en/articles/9670088-meeting-templates)
3. **Safe regeneration needs versions.** Otter explicitly cannot restore an earlier generated summary; Krisp warns that changing a template replaces the summary and removes manual edits. These are clear warnings, but the underlying destructive model is poor for professional notes. Lumen should keep generated versions, user edits, and transcript revisions separate, preview the delta, and permit restore. [Otter regeneration, updated 2024-10-11](https://help.otter.ai/hc/en-us/articles/25846455610263-Regenerate-the-summary) [Krisp Meeting Notes Templates, accessed 2026-07-19](https://help.krisp.ai/hc/en-us/articles/26708055686044-Meeting-Notes-Templates)
4. **The assistant's most important control is visible scope.** Mature assistants distinguish one meeting, a selected set, a folder/team space, and all permitted meetings. Otter and Granola expose context selection and source links; tl;dv lets users checkbox one or many meetings; Fathom exposes per-call, folder, deal, team, and account contexts. A vague “Ask anything” field without scope and provenance is not sufficient. [Otter AI Chat, updated 2026-05-15](https://help.otter.ai/hc/en-us/articles/19682180167575-Otter-AI-Chat-Overview) [Granola Chat, accessed 2026-07-19](https://docs.granola.ai/help-center/getting-more-from-your-notes/chatting-with-your-meetings) [tl;dv Ask AI, updated 2025-11-24](https://intercom.help/tldv/en/articles/9207514-how-to-use-ask-tl-dv-ai) [Fathom Ask, updated 2026-06-04](https://help.fathom.video/en/articles/3239425)
5. **Prompt starters work when they are tasks, not decoration.** Useful starters are contextual actions such as catch up, decisions, action items, follow-up email, objections, or “what changed,” and they should update with meeting phase and content. Fireflies goes furthest with dynamic live topic cards and follow-up suggestions; Zoom, Otter, Google Meet, Fathom, and tl;dv offer fixed or contextual starters. Lumen should start with a small, high-confidence task set and generate dynamic starters only from grounded meeting signals. [Fireflies Live Assist, updated 2026-06-26](https://guide.fireflies.ai/articles/6032274417-learn-about-fireflies-live-assist-get-real-time-suggestions-answers-and-notes-live-during-the-meeting) [Zoom meeting questions, accessed 2026-07-19](https://support.zoom.com/hc/en/article?id=zm_kb&sysparm_article=KB0057749) [Google Ask Gemini in Meet, accessed 2026-07-19](https://support.google.com/meet/answer/16024610?hl=En)
6. **Private chat and shared notes must remain separate concepts.** Granola, Otter, Fathom, and Google make assistant interactions private to the user by default or explicitly say they are not shared with the meeting. Fireflies distinguishes private post-meeting AskFred from live visibility governed by Live Assist permissions. Lumen should never imply that sharing a recap shares private assistant history. [Granola Chat privacy, accessed 2026-07-19](https://docs.granola.ai/help-center/getting-more-from-your-notes/chatting-with-your-meetings) [Otter AI Chat, updated 2026-05-15](https://help.otter.ai/hc/en-us/articles/19682180167575-Otter-AI-Chat-Overview) [Fathom Ask, updated 2026-06-04](https://help.fathom.video/en/articles/3239425) [Google Ask Gemini in Meet, accessed 2026-07-19](https://support.google.com/meet/answer/16024610?hl=En) [Fireflies AskFred, updated 2026-05-19](https://guide.fireflies.ai/articles/6556345325-askfred-ask-fred-questions-from-your-meetings-in-fireflies-and-get-answers)
7. **A professional assistant admits its boundary.** Google states that Ask Gemini cannot answer about time before the user joined unless note-taking was already active, and loses chat history on reload/offline/exit. Granola documents that it only knows meeting data and explicitly recommends changing scope when retrieval fails. Otter and Teams warn that generated content may be wrong. Lumen should distinguish “not discussed,” “not captured,” “outside selected scope,” “insufficient evidence,” and “generation failed.” [Google Ask Gemini in Meet, accessed 2026-07-19](https://support.google.com/meet/answer/16024610?hl=En) [Granola Chat, accessed 2026-07-19](https://docs.granola.ai/help-center/getting-more-from-your-notes/chatting-with-your-meetings) [Otter AI Chat, updated 2026-05-15](https://help.otter.ai/hc/en-us/articles/19682180167575-Otter-AI-Chat-Overview) [Teams Recap, accessed 2026-07-19](https://support.microsoft.com/en-us/teams/meetings/recap-in-microsoft-teams)
8. **Language counts are not comparable quality claims.** Public claims range from six transcription languages at Otter to 100+ at Fireflies and Jamie, but support differs for mixed-language speech, summary language, translation, live assistance, speaker labels, and UI. Lumen should publish a capability matrix and measured quality per language, not one inflated number. [Otter supported languages, updated 2026-05-06](https://help.otter.ai/hc/en-us/articles/360047247414-Supported-languages) [Fireflies supported languages, updated 2026-04-29](https://guide.fireflies.ai/articles/2973706448-learn-about-fireflies-supported-languages) [Jamie LLM information, published 2026](https://www.meetjamie.ai/blog/llm-info) [Google Take Notes for Me, accessed 2026-07-19](https://support.google.com/meet/answer/14754931?hl=en-AS)
9. **No reviewed vendor publishes enough evidence to justify “accurate summary” as a release gate.** Microsoft describes extensive manual and automatic evaluation, including adversarial prompt datasets, but does not publish task-level results in the reviewed support page. Other products expose thumbs-up/down or marketing accuracy language without a reproducible meeting-summary benchmark. Lumen must own a labelled, versioned evaluation program instead of inheriting vendor claims. [Microsoft Copilot in Teams FAQ, accessed 2026-07-19](https://support.microsoft.com/en-US/teams/platform/frequently-asked-questions-about-copilot-in-microsoft-teams) [Fireflies summaries, updated 2026-07-06](https://guide.fireflies.ai/articles/9547055509-Fireflies-AI-Meeting-Summaries%3A-View%2C-Customise%2C-Expand%2C-Regenerate) [Jamie changelog, accessed 2026-07-19](https://www.meetjamie.ai/changelog)

## Comparative decision matrix

This matrix describes the current public product behavior, not a score or endorsement.

| Product   | Recap/output model                                                                                  | Template model                                                                                           | Assistant model                                                                  | Evidence and persistence                                                                                        | Main Lumen lesson                                                                                                                       |
| --------- | --------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------- |
| Jamie     | Topic-oriented notes plus decisions, tasks, transcript; editable output                             | Large public library, custom section instructions, sharing, later template switching, auto-apply claimed | Ask one or all meetings; iOS and desktop; post-meeting focus                     | First-party material claims context links for tasks and fully editable notes, but public workflow docs are thin | Adapt the bot-free, low-friction feel and broad library; reject unqualified accuracy/speed claims and opaque evidence UX                |
| Fireflies | Multi-part notes with keywords, overview, notes, timestamped chapters, actions; per-point expansion | 18+ summary formats; instruction or sample-note creation; preview; defaults and admin/group enforcement  | Live, per-meeting, global, and scheduled; dynamic topics; AI Skills              | Timestamp links, private post-meeting chat, persistent global outputs/reports; explicit credit costs            | Adopt authoring preview, live contextual actions, and admin governance; simplify product/credit complexity                              |
| Fathom    | Summary, action items, follow-up email, deal view; live summary in new beta experience              | 17 team formats; additive modifiers; meeting-type auto-classification                                    | Per-call, folder, deal, team, account; history currently not saved               | Summary hyperlinks/copy options exist; Ask history loss is explicit                                             | Adopt meeting-type preview and low-friction modifiers; reject non-persistent assistant history                                          |
| tl;dv     | Timestamped smart topics/gist beside recording; export/clip workflow                                | Suggested, personal, team; section title + prompt; drag reorder; context automation                      | Per-meeting and 100+ meeting reports; scheduled reports                          | Notes link to moments; assistant output stored in AI Reports                                                    | Adopt evidence-first video linkage and durable reports; adapt complex automation precedence with an explainable rule simulator          |
| Otter     | Overview, action items, insights, outline, custom prompt; live summary and slide capture            | Personal/workspace templates; section toggles; custom insights/prompt; classification rules              | Live and post-meeting; all meetings/channels/folders; selectable context         | Strong source links and persistent chat sessions; summary versions not retained                                 | Adopt visible context/sources; reject destructive, non-versioned regeneration and partly locked summary editing                         |
| Granola   | AI “enhances” transcript + user raw notes into editable notes                                       | User-profile-based suggestions; custom prompt/structure; private or org-shared                           | Live/post, one/many/folder/person/company/global; reusable recipes; model choice | Per-note evidence magnifier, private persistent chat; editable raw/generated notes                              | Adopt human-notes-plus-transcript synthesis, evidence reveal, recipes, and private-by-default model; add stronger versioning/governance |
| Krisp     | Key points, actions, outline; transcript, audio/screen recording context                            | Ten starters; rich-text/table editor plus semantic blocks; default/per-meeting                           | Per-meeting AI Chat in beta; separate enterprise Agent Assist                    | No cited-answer behavior documented in meeting chat; regeneration deletes manual edits                          | Adapt semantic content blocks and simple starters; reject destructive regeneration and unclear chat provenance                          |

## Detailed product findings

### 1. Jamie

#### Workflow, UI, and information architecture

Jamie captures system and microphone audio through native apps rather than adding a visible meeting bot. Its current first-party material describes editable transcripts, topic-organized notes, decisions, task checklists/assignees, search, tags, sharing, and Ask AI across one or all meetings. The December 2025 redesign added scratchpad notes kept separate from generated output and a “Shared with me” workspace location. This creates a useful three-layer mental model: private live scratchpad, generated recap, and durable transcript. [Jamie December 2025 changelog entry, dated 2025-12-12](https://www.meetjamie.ai/changelog/your-meetings-your-structure) [Jamie LLM information, published 2026](https://www.meetjamie.ai/blog/llm-info)

The summary surface is described as fully editable, including rich text, action items, and transcript corrections. Jamie also describes copying individual sections or all notes, searching transcripts and notes, and linking action items back to meeting context. The public material does not precisely document whether every generated summary claim exposes a timestamp/source affordance, so Lumen should not infer Granola- or Otter-level provenance from marketing descriptions alone. [Jamie LLM information, published 2026](https://www.meetjamie.ai/blog/llm-info) [Jamie changelog, accessed 2026-07-19](https://www.meetjamie.ai/changelog)

#### Templates

Jamie's current public template gallery contains dozens of formats grouped around sales/revenue, people/talent, team/operations, product/engineering, private-equity/deal work, consulting/client work, legal/compliance, and education/training. Custom templates are section-based: users provide a heading and a description of what that section should contain. Current product material also says a template can be changed after notes exist, shared with colleagues, reverted, and optionally auto-applied based on meeting context. [Jamie template library, accessed 2026-07-19](https://www.meetjamie.ai/templates) [Jamie custom notes templates, accessed 2026-07-19](https://www.meetjamie.ai/changelog/custom-notes-templates) [Jamie December 2025 changelog entry, dated 2025-12-12](https://www.meetjamie.ai/changelog/your-meetings-your-structure) [Jamie LLM information, published 2026](https://www.meetjamie.ai/blog/llm-info)

The library breadth is instructive, but Lumen should not mirror every narrow format as a top-level card. Jamie's public taxonomy mixes meeting purpose, industry, and workflow stage. Lumen should use facets and curated packs so a user can browse by purpose first and role/industry second.

#### Assistant, persistence, and prompts

Jamie describes Ask AI as a ChatGPT-like assistant over either a single meeting or the user's meeting history, with translation, extraction, and cross-meeting themes. The iOS product can review summaries and use AskAI. The reviewed first-party pages do not clearly document conversation-history lifetime, answer-level citation UI, context-size limits, or how inaccessible/deleted meetings affect an existing thread. These are material source limitations, not reasons to assume the feature lacks them. [Jamie LLM information, published 2026](https://www.meetjamie.ai/blog/llm-info) [Jamie October 2025 changelog entry, accessed 2026-07-19](https://www.meetjamie.ai/changelog)

#### Languages, privacy, limits, and evaluation claims

Jamie's current 2026 first-party pages claim 100+ languages, mixed-language transcription, dominant-language notes, and translation through Ask AI. Older first-party pages still state 15+, 20+, or 28+ languages. The newest product claim is useful for direction but not an auditable list or quality guarantee; Lumen should treat the inconsistency as a warning against a bare language-count promise. [Jamie LLM information, published 2026](https://www.meetjamie.ai/blog/llm-info) [older Jamie Microsoft Teams article, accessed 2026-07-19](https://www.meetjamie.ai/blog/microsoft-teams-transcription) [older Jamie speech-to-text article, accessed 2026-07-19](https://www.meetjamie.ai/blog/best-speech-to-text-app)

Jamie states that meeting data is not used for model training, data is hosted/processed in the EU, traffic and stored data are encrypted, and audio is deleted after transcription/notes processing. Its security page is the appropriate source for the no-training commitment; more expansive technical claims on marketing pages should be verified through the trust center before being used for procurement or architecture decisions. [Jamie security, accessed 2026-07-19](https://www.meetjamie.ai/security)

Jamie's changelog says a 2024 pipeline improved summary accuracy and reduced generation time, while newer marketing material describes much shorter delivery. Neither reviewed page publishes a corpus, annotation method, metric, confidence interval, or model/version comparison. Lumen should reject these as quality evidence while retaining them as product-positioning evidence. [Jamie changelog, accessed 2026-07-19](https://www.meetjamie.ai/changelog)

#### Lumen decision

- **Adopt:** separate scratchpad, generated recap, and transcript; editing throughout; quiet native capture; broad but faceted template discovery.
- **Adapt:** auto-apply only when the meeting-type confidence is high, always show “why this template,” and let the user preview/override before committing.
- **Reject:** a single 100+ language badge, silent template auto-selection, and any accuracy/speed promise without a measured definition.

### 2. Fireflies

#### Workflow, UI, and output structure

Fireflies places the summary in the meeting Notepad's Notes panel and uses a multi-part default: keywords, overview, structured notes, timestamped chapters, and speaker-associated action items. Users can expand individual points for more context, rate the summary, export in multiple formats, and include timestamps and AI Skill output. This is one of the clearest public examples of progressive disclosure around a recap. [Fireflies summaries, updated 2026-07-06](https://guide.fireflies.ai/articles/9547055509-Fireflies-AI-Meeting-Summaries%3A-View%2C-Customise%2C-Expand%2C-Regenerate) [Fireflies downloads, updated 2026-07-06](https://guide.fireflies.ai/articles/3319752033-how-to-download-transcripts-summaries-and-meeting-recordings-from-fireflies)

Switching summary templates regenerates the recap; users can apply the selection once or as the future default. Built-in formats have preselected sections, and users can add/remove sections. A “Refine Summary” action can condense, expand, or change perspective without editing the transcript. If the transcript or speaker labels are corrected, the owner can regenerate; enabled AI Skills rerun. [Fireflies summaries, updated 2026-07-06](https://guide.fireflies.ai/articles/9547055509-Fireflies-AI-Meeting-Summaries%3A-View%2C-Customise%2C-Expand%2C-Regenerate)

#### Template authoring and governance

Fireflies documents 18+ summary templates and a separate, more flexible custom-template creator. A user can write natural-language instructions or provide sample notes, use an AI helper to refine the prompt, preview against the current meeting, compare preview with the existing summary, iterate, discard, save, and choose current-only versus default. Custom templates are personal by default. Workspace administrators can enforce one template across the workspace or map templates to user groups. The first custom template has no extra charge; additional templates consume AI credits. [Fireflies custom templates, accessed 2026-07-19](https://guide.fireflies.ai/articles/7796555530-how-to-create-and-manage-custom-summary-templates)

This is the strongest reviewed authoring loop because it treats output examples and live preview as first-class, but its credit model creates anxiety inside what should feel like configuration. Lumen should meter generation behind the scenes according to plan economics, while previewing cost/limits transparently rather than charging conceptually for “having a second template.”

#### Assistant and automation

Fireflies has four assistant scopes:

1. **Live Assist:** floating web/desktop/extension/mobile surfaces with live transcript, AI notes, meeting prep, fixed actions (follow up, catch up, summary so far, actions), dynamic discussion topics, AskFred, and optional speaking nudges. Some capture paths require the bot; the Chrome extension is documented as bot-free. [Fireflies Live Assist, updated 2026-06-26](https://guide.fireflies.ai/articles/6032274417-learn-about-fireflies-live-assist-get-real-time-suggestions-answers-and-notes-live-during-the-meeting) [Fireflies Chrome Live Assist, updated 2026-06-26](https://guide.fireflies.ai/articles/7077919424-explore-the-real-time-pane-on-the-fireflies-chrome-extension)
2. **Per-meeting AskFred:** a side panel opened from a processed meeting or dashboard card; it answers meeting questions, drafts content, exposes suggested questions, and supports thumbs feedback and copying. Post-meeting queries are private to the asker. [Fireflies AskFred, updated 2026-05-19](https://guide.fireflies.ai/articles/6556345325-askfred-ask-fred-questions-from-your-meetings-in-fireflies-and-get-answers)
3. **Global AskFred:** cross-meeting search, synthesis, general questions, web search, and integrations. [Fireflies Global AskFred, updated 2026-06-26](https://guide.fireflies.ai/articles/1512776728-learn-about-global-askfred)
4. **AI Skills:** 200+ prebuilt task prompts or custom skills that can run manually, after every meeting, or on a daily/weekly/monthly multi-meeting schedule and send output to integrations. [Fireflies AI Skills, updated 2026-06-26](https://guide.fireflies.ai/articles/6161594443-getting-started-with-ai-apps) [Fireflies custom AI Skills, updated 2026-06-29](https://guide.fireflies.ai/articles/4941026890-build-your-own-ai-skill-to-automate-meeting-workflows-summaries-and-insights)

Live AskFred remembers preceding questions for follow-ups. Public docs describe privacy-controlled shared visibility for Live Assist and private post-meeting chat. Credit use varies by surface and complexity, which is powerful but hard to predict: Live and global/skills can consume dynamic credits while some plan/surface combinations differ. [Fireflies Live Assist, updated 2026-06-26](https://guide.fireflies.ai/articles/6032274417-learn-about-fireflies-live-assist-get-real-time-suggestions-answers-and-notes-live-during-the-meeting) [Fireflies AskFred, updated 2026-05-19](https://guide.fireflies.ai/articles/6556345325-askfred-ask-fred-questions-from-your-meetings-in-fireflies-and-get-answers)

#### Language, privacy, failures, and evaluation

Fireflies states that transcription and summaries cover 100+ languages, with an auto-detect dominant-language mode and a beta multi-language mode supporting 60+ languages within one conversation. Wrong-language output can require manual selection or retranscription. [Fireflies supported languages, updated 2026-04-29](https://guide.fireflies.ai/articles/2973706448-learn-about-fireflies-supported-languages)

Privacy controls distinguish teammates, participants, owner-only, and anyone-with-link; Fireflies warns that its default link option can be forwarded. It states that meeting content is not used to train internal or external models, vendors cannot train on it, and third-party processors do not retain meeting content after processing. [Fireflies privacy controls, updated 2026-04-20](https://guide.fireflies.ai/articles/5319481450-how-to-configure-privacy-settings-for-your-meeting-recaps) [Fireflies privacy/terms update, updated 2026-03-06](https://guide.fireflies.ai/articles/6892479029-fireflies-ai-updates-to-our-privacy-policy-terms-of-service-data-processing-addendum)

Fireflies documents useful failures: Live Assist may require the pane to remain open, full notes may take longer than the instant result, transcript/notes may not update without network, dynamic topics require a paid plan, and generated sections or template additions can consume credits. The summary has a rating affordance, but the reviewed pages publish no reproducible recap-quality results. [Fireflies desktop Live Assist, updated 2026-07-14](https://guide.fireflies.ai/articles/2679406774-live-assist-sales-assist-fireflies-desktop-app-real-time-notes-answers-suggestions) [Fireflies summaries, updated 2026-07-06](https://guide.fireflies.ai/articles/9547055509-Fireflies-AI-Meeting-Summaries%3A-View%2C-Customise%2C-Expand%2C-Regenerate)

#### Lumen decision

- **Adopt:** multi-layer output, transcript/time evidence, preview-and-compare template creation, live catch-up/tasks actions, contextual follow-ups, personal/team/admin template scopes.
- **Adapt:** unify “template,” “prompt recipe,” and “automation” under a simpler Lumen mental model: templates shape the recap; assistant shortcuts run on demand; workflows deliver approved outputs.
- **Reject:** unclear per-query credit arithmetic and a single pane that mixes transcript, coach, search, web answers, and notes without a strong mode boundary.

### 3. Fathom

#### Recap and templates

Fathom's post-call output includes an AI summary, attributed action items, and an optional follow-up email draft. Team plans expose 17 summary formats spanning general, sales frameworks, demo, customer success, one-on-one, project update/kickoff, interview, and retrospective. Deal summaries have a smaller set of sales-methodology formats. [Fathom advanced AI features, updated 2026-05-16](https://help.fathom.video/en/articles/640768)

Customization is additive rather than a from-scratch visual schema: users select a base format, open a gear control, add plain-language modifiers for detail, sections, audience, focus, or tone, regenerate, then apply the change once or to future summaries. This is faster than a full template builder and should inform Lumen's “quick tune” path. The current new bot-free desktop experience does not yet expose customization, so the web app remains necessary for that flow. [Fathom customizing summaries, updated 2026-06-04](https://help.fathom.video/en/articles/3239809)

Team admins can define meeting types, describe them, constrain internal/external/team context, preview matches against the last 20 team calls, and attach a default summary format/modifier. A meeting-type format overrides a personal default, and classification only affects new calls. This preview-before-automation behavior is worth adopting, but precedence must be explained at the moment it affects a meeting. [Fathom meeting types, updated 2025-10-17](https://help.fathom.video/en/articles/7905409)

#### Assistant

Ask Fathom appears alongside the summary on a call page and in deal, folder, My Calls, Team Calls, and organization-wide contexts. Account-wide answers can use titles, summaries, transcripts, and attendees, but not deal data, scorecards, or trackers. Fathom publishes role-oriented prompt examples for sales leaders, account teams, and customer success. Crucially, current Ask Fathom history is not saved after leaving the recording view. [Fathom Ask, updated 2026-06-04](https://help.fathom.video/en/articles/3239425) [Fathom prompt examples, updated 2026-06-04](https://help.fathom.video/en/articles/10302273)

The new desktop beta has a live summary for eligible English-language Mac meetings; the prior bot experience produces summaries only after processing. Fathom removed an older in-meeting Highlight-summary behavior while developing the new path, evidence that “live assistant” behavior is still product-dependent rather than a stable cross-platform contract. [Fathom real-time transcription/summary, updated 2026-04-15](https://help.fathom.video/en/articles/7573633) [Fathom product updates, updated 2026-06-25](https://help.fathom.video/en/articles/6220097)

#### Language, privacy, limits, and evidence

Fathom documents transcription in 38 languages, while translated summaries are limited to English plus Spanish, Portuguese, German, French, Italian, and Dutch. Selecting a different summary language regenerates the output. Free individual users receive five advanced summaries per month; the base general/enhanced summary remains after that, while premium adds custom summaries, action items, follow-up emails, and Ask Fathom. [Fathom languages, updated 2025-05-20](https://help.fathom.video/en/articles/296192) [Fathom free versus premium, updated 2026-06-04](https://help.fathom.video/en/articles/5290881)

Fathom says external model providers cannot train on user data; it may use de-identified data for its own model improvement unless the user or organization opts out. Data is stored in the United States, and business teams can configure one retention rule for all calls. Auto-sharing is opt-in but can send to every calendar invitee, including non-attendees, so recipients must be previewed explicitly. [Fathom security, updated 2025-09-08](https://help.fathom.video/en/articles/296512) [Fathom retention, updated 2025-10-28](https://help.fathom.video/en/articles/6057089) [Fathom auto-share, updated 2026-06-30](https://help.fathom.video/en/articles/7574785)

The reviewed first-party pages do not publish summary-quality benchmark results. Fathom does provide feedback/support routes but not a public groundedness score or evaluation set.

#### Lumen decision

- **Adopt:** quick modifiers on top of a safe base template; meeting-type rule preview; role-based prompt starters; clear assistant source exclusions.
- **Adapt:** support live catch-up only when captured context is sufficient and label it provisional.
- **Reject:** assistant history disappearing when the user navigates away and hidden precedence where team rules silently override personal intent.

### 4. tl;dv

#### Recap structure and evidence

tl;dv's default notes are organized into smart topics beside the video. A topic has a concise gist plus timestamped notes linked to the recording moment. Users can manually pin a moment in Google Meet, export notes, create clips from relevant moments, change formats, and send notes through integrations. This is the strongest reviewed “summary as navigation into evidence” model for video-first meetings. [tl;dv AI Meeting Notes, updated 2025-11-24](https://intercom.help/tldv/en/articles/7198123-ai-meeting-notes)

#### Templates and rules

The template library distinguishes Suggested, Personal, and Team templates. A custom format is built from multiple reorderable sections, each with a title and description/prompt. It can be applied once from the recording screen or automatically by rules such as internal/external status, title filters, participants, and ownership. Team admins/billing admins govern team formats, and a more specific team rule overrides a personal match. [tl;dv meeting templates, updated 2025-04-03](https://intercom.help/tldv/en/articles/9670088-meeting-templates) [tl;dv team templates, updated 2025-04-03](https://intercom.help/tldv/en/articles/10743390-team-templates)

tl;dv's 2026 team documentation emphasizes standard sections, internal criteria, and automatic assignment based on meeting context. This is useful for CRM consistency, but the inability to directly promote/duplicate a personal template into a team template in the older help flow adds avoidable setup friction. [tl;dv Team Custom AI Notes, updated 2026-05-08](https://intercom.help/tldv/en/articles/15033855-team-custom-ai-notes) [tl;dv team templates, updated 2025-04-03](https://intercom.help/tldv/en/articles/10743390-team-templates)

#### Assistant and reports

Ask tl;dv is available at the bottom of a meeting page or across checkbox-selected meetings in the library. It offers preset and custom prompts, follow-up turns, and can process more than 100 meetings according to the current help page. Single- or multi-meeting output is stored in the AI Reports library, including a conversation that takes too long or errors, and scheduled reports can be delivered on a cadence. Free and Pro multi-meeting use has a non-renewing allowance of ten, while Pro single-meeting use is described as unlimited. [tl;dv Ask AI, updated 2025-11-24](https://intercom.help/tldv/en/articles/9207514-how-to-use-ask-tl-dv-ai)

The durable report model is better than treating every valuable answer as disposable chat. Lumen should let a user pin an answer into a meeting artifact with sources, title, scope, author, and generated-at time, while leaving the private thread private.

#### Language, privacy, failures, and evaluation

tl;dv notes follow the detected transcript language. The product documents a choice between its own and Whisper transcription, with multi-language speech available through Whisper on higher plans; the interface supports several languages, and Ask AI follows the interface language unless overridden in the prompt. Per-meeting language selection has platform-specific constraints. [tl;dv preferences, updated 2026-01-12](https://intercom.help/tldv/en/articles/8925840-understanding-and-setting-your-preferences)

Admins can define team privacy defaults and context-based sharing rules, including keeping one-on-ones/leadership meetings private. The product also documents consent-request automation as an add-on. [tl;dv team privacy defaults, updated 2026-05-08](https://intercom.help/tldv/en/articles/15033798-team-privacy-defaults) [tl;dv preferences, updated 2026-01-12](https://intercom.help/tldv/en/articles/8925840-understanding-and-setting-your-preferences)

tl;dv explicitly handles long-running/error assistant jobs by directing users to the AI Reports library, where the conversation should remain stored. The reviewed first-party pages publish no reproducible summary-quality evaluation.

#### Lumen decision

- **Adopt:** each topic links to the source moment; turn assistant work into durable reports; multi-select scope from the library; context-based team privacy rules.
- **Adapt:** add a dry-run rule simulator that shows exactly which meetings would match and why, borrowing Fathom's preview idea.
- **Reject:** manual recreation when moving personal formats to team ownership and opaque precedence between overlapping rules.

### 5. Otter

#### Recap and template model

Otter's current Summary tab can contain Overview, Action Items, Insights, Outline, and a Custom Prompt section. The Outline links back to transcript sources. Templates exist at personal and workspace levels; only admins can create workspace templates, and personal templates cannot currently be shared. Users can toggle core sections, add short custom Insights, add a flexible Markdown custom prompt, and define automatic rules including AI meeting classification. [Otter custom templates, updated 2026-05-18](https://help.otter.ai/hc/en-us/articles/31402572907415-Custom-Meeting-Type-Templates)

The standard meeting-summary email can include meeting metadata, automated summary, actions, highlights, and slides. Otter documents an important threshold: a conversation with 500 words or fewer may not produce an Automated Summary, and guests do not receive a summary email if neither summary nor actions exist. This is a good example of a real empty/insufficient-content state. [Otter Meeting Summary, updated 2025-08-29](https://help.otter.ai/hc/en-us/articles/9156381229079-Meeting-Summary-Overview)

#### Editing and regeneration

After transcript/speaker edits, Otter can regenerate the Gist, Action Items, and Outline. It does not save prior generated versions, cannot restore an earlier output, requires manual regeneration for each meeting, and does not support bulk regeneration. The Gist cannot be edited directly, while actions and outline can. This mix produces an unnecessarily fragile professional workflow. [Otter regeneration, updated 2024-10-11](https://help.otter.ai/hc/en-us/articles/25846455610263-Regenerate-the-summary)

Otter can export enabled summary sections, bulk-export recaps, and copy individual sections. Mobile export lags desktop/web. [Otter summary export, updated 2026-06-12](https://help.otter.ai/hc/en-us/articles/39503855767191-Export-Summary)

#### Assistant scope, sources, and persistence

AI Chat 2.0 works live and post-meeting, from home, conversation, and channel surfaces. It can search all permitted conversations, including shared meetings, and users can add/remove conversations, channels, or folders as explicit context. Each response exposes the source context and links to original conversations. Chat threads are private by default and persist as sessions that can be reopened; an older chat mode was only partly migrated. Otter also exposes a “Show thinking” control, but Lumen should prefer a concise retrieval/explanation trace rather than presenting hidden model reasoning as authority. [Otter AI Chat, updated 2026-05-15](https://help.otter.ai/hc/en-us/articles/19682180167575-Otter-AI-Chat-Overview)

Suggested prompts exist during live and post-meeting chat. Otter warns that answers may be incorrect or outdated and tells users to apply judgment. That warning should be contextualized beside evidence and low-confidence answers, not relegated to a one-time disclaimer. [Otter AI Chat, updated 2026-05-15](https://help.otter.ai/hc/en-us/articles/19682180167575-Otter-AI-Chat-Overview)

#### Language, privacy, limits, and evaluation

Otter currently transcribes English, Spanish, French, German, Japanese, and Simplified Chinese. Chat can translate into or answer in more languages, which is not the same as supporting those meeting languages. [Otter supported languages, updated 2026-05-06](https://help.otter.ai/hc/en-us/articles/360047247414-Supported-languages)

Otter's enterprise trial documentation describes permission-scoped search, private-by-default meeting content, admin governance, and configurable retention. Its retention system can remove the whole conversation or selected audio/video/transcript data; deleting a transcript prevents later recap regeneration. Otter also exposes an account preference controlling whether conversations may be accessed for training/product improvement, including possible human review when sharing is allowed. [Otter enterprise privacy, updated 2026-04-03](https://help.otter.ai/hc/en-us/articles/39341194005271-How-Privacy-and-Data-Control-Work-in-Otter-Enterprise-Trials) [Otter retention, updated 2026-06-02](https://help.otter.ai/hc/en-us/articles/19500988656279-Set-a-custom-Data-Retention-policy) [Otter feedback/training control, updated 2025](https://help.otter.ai/hc/en-us/articles/25352082563863-Provide-feedback-to-Otter)

Otter publishes warnings and feedback controls but no reproducible recap groundedness or extraction benchmark in the reviewed pages.

#### Lumen decision

- **Adopt:** visible context chips, answer-level source links, persistent private sessions, custom prompt testing in chat, explicit insufficient-content behavior.
- **Adapt:** expose a short “How this answer was grounded” panel with retrieved meeting excerpts and scope, not model chain-of-thought.
- **Reject:** locked overview text, non-restorable regeneration, and silent loss/migration of assistant history.

### 6. Granola

#### Human notes plus generated notes

Granola's defining model is that generated notes combine the transcript, the user's raw notes, and calendar metadata. Raw notes remain visible/distinct, generated notes are editable, and the user can edit raw notes then regenerate so those changes influence the next result. A magnifier beside generated points reveals the supporting transcript/raw-note context. This treats the user as an active editor and provides local evidence without making the recap unreadable. [Granola AI-enhanced notes, accessed 2026-07-19](https://docs.granola.ai/help-center/taking-notes/ai-enhanced-notes)

The product can regenerate with the same or a different template, or use Chat to rewrite targeted sections. Granola states that per-meeting edits do not automatically teach future meetings; users must change a template/profile for persistent behavior. This is a healthy boundary between document editing and system preference learning. [Granola AI-enhanced notes, accessed 2026-07-19](https://docs.granola.ai/help-center/taking-notes/ai-enhanced-notes)

#### Templates and recipes

During a meeting, typing `/` in the note selects a format; after generation, the Enhanced tab's format selector can regenerate. Suggestions depend on the user's selected profile. Custom formats specify purpose/context, desired length/style, and section structure. Formats are private by default and can be shared to the organization, though organization identity is based on email domain and can diverge from workspace membership. Formats are currently authored on desktop; iOS-created notes can use them after desktop sync. [Granola templates, accessed 2026-07-19](https://docs.granola.ai/help-center/taking-notes/customise-notes-with-templates)

Recipes are a separate library of reusable chat prompts. They are invoked with `/` in Chat or from a Discover/My/Workspace library, and each recipe is either single-meeting or multi-meeting. Authors can choose a model on higher plans, share privately/workspace/link, and others can remix an editable copy. Recipes are static and have no variables/placeholders. Granola recommends previewing a recipe against one meeting/folder, observing failures, adding guardrails, and regenerating. [Granola recipes, accessed 2026-07-19](https://docs.granola.ai/help-center/getting-more-from-your-notes/recipes) [Granola effective recipes, accessed 2026-07-19](https://docs.granola.ai/help-center/getting-more-from-your-notes/writing-effective-recipes)

#### Assistant scope and persistence

Granola Chat appears at the bottom of desktop and iOS. Its scope comes from the surface: all notes at home, one meeting, a folder, person/company, or a checkbox-selected set. Business/Enterprise can use full history; Basic is limited to 30 days. Users can select faster or “thinking” models and attach files on desktop. Chat history is private even when the underlying meeting note is shared, and a user can delete threads. [Granola Chat, accessed 2026-07-19](https://docs.granola.ai/help-center/getting-more-from-your-notes/chatting-with-your-meetings)

Granola explicitly says it only knows meeting data and uploaded files, not email, offline tasks, or separate to-do lists. Its troubleshooting suggests changing scope and confirming plan/history when retrieval fails. This is a strong product boundary for Lumen to emulate. [Granola Chat, accessed 2026-07-19](https://docs.granola.ai/help-center/getting-more-from-your-notes/chatting-with-your-meetings)

#### Language, privacy, failures, and evaluation

Granola's desktop multi-language mode can switch among supported languages within a meeting, but does not support custom jargon; summary language can be forced to English or follow the majority language. Changing language mid-meeting briefly pauses transcription and affects future meetings, while old transcripts cannot be retranscribed/translated through this setting. [Granola multi-language support, accessed 2026-07-19](https://docs.granola.ai/help-center/customising-granola/multi-language)

Granola is private by default, records locally without a visible bot, does not retain audio after transcription, and stores notes/transcripts in US AWS infrastructure. It may use de-identified data for internal model improvement on non-Enterprise plans by default; users can opt out, and Enterprise is organization-wide opt-out. Transcripts/notes otherwise persist indefinitely unless an enterprise retention policy or user deletion applies. [Granola security/privacy FAQ, accessed 2026-07-19](https://docs.granola.ai/help-center/consent-security-privacy/security-privacy-data-faqs) [Granola models/training, accessed 2026-07-19](https://docs.granola.ai/help-center/consent-security-privacy/model-training)

For missing notes, Granola documents a layered recovery path: retry through a fallback model connection, regenerate manually, verify transcript existence, verify language, wait for longer meetings, and check VPN/firewall/network. That sequence correctly distinguishes source failure from generation failure. [Granola notes-not-generating, accessed 2026-07-19](https://docs.granola.ai/help-center/troubleshooting/notes-not-generating)

Granola says it iterates prompts/models and welcomes feedback but publishes no task-level summary benchmark in the reviewed pages. [Granola AI-enhanced notes, accessed 2026-07-19](https://docs.granola.ai/help-center/taking-notes/ai-enhanced-notes)

#### Lumen decision

- **Adopt:** synthesize transcript + deliberate user notes; reveal evidence per point; keep chat private when notes are shared; recipes with preview/remix; distinguish source capture failure from generation failure.
- **Adapt:** use workspace IDs and explicit groups for sharing rather than email-domain inference; allow optional variables with safe typed fields in assistant shortcuts.
- **Reject:** desktop-only template management and global future-language side effects from a mid-meeting change without an explicit confirmation.

### 7. Krisp

#### Output, templates, and regeneration

Krisp's basic meeting output is Key Points, Action Items, and an optional Outline, with transcript and recording context on the Meetings page. The template system offers ten starters: Auto, Outline, Project Sync, Weekly Team Meeting, 1:1, Client Status, Training, Sales/Demo, Hiring, and All Hands. [Krisp Meetings page, accessed 2026-07-19](https://help.krisp.ai/hc/en-us/articles/10291109632412-Meetings-page-in-account-dashboard) [Krisp Meeting Notes Templates, accessed 2026-07-19](https://help.krisp.ai/hc/en-us/articles/26708055686044-Meeting-Notes-Templates)

Krisp's editor combines rich text, nested lists, tables, and semantic blocks for Action Items, Key Points, and Outline. Built-in formats cannot be edited directly but can be duplicated into personal templates. A template can be default or applied before/after generation. This is a useful compromise between natural-language prompting and a structured editor. [Krisp Meeting Notes Templates, accessed 2026-07-19](https://help.krisp.ai/hc/en-us/articles/26708055686044-Meeting-Notes-Templates)

The regeneration model is destructive: selecting another format replaces the existing summary, removes manual edits, and does not restore an older generated instance when switching back. Shared meeting views always display the latest state. This is an explicit warning but a poor data model for Lumen. [Krisp Meeting Notes Templates, accessed 2026-07-19](https://help.krisp.ai/hc/en-us/articles/26708055686044-Meeting-Notes-Templates)

#### Assistant

Krisp AI Chat is a beta per-meeting tab that answers questions about next steps, decisions, and other meeting details. The reviewed public page does not document answer citations, multi-meeting scope, thread persistence, prompt starter behavior, or regeneration from a chat instruction. Krisp's separate enterprise Agent Assist product offers live knowledge-base answers with source links, but it targets contact centers and should not be assumed to describe the general meeting assistant. [Krisp AI Chat, accessed 2026-07-19](https://help.krisp.ai/hc/en-us/articles/18440374735644-Get-meeting-insights-with-Krisp-AI-Chat) [Krisp Agent Assist, accessed 2026-07-19](https://help.krisp.ai/hc/en-us/articles/20326835686044-Krisp-AI-Agent-Assist)

#### Language, privacy, limits, and failures

Krisp documents transcription in 16 languages and notes in the same language as the transcript. A user can regenerate in the selected spoken language. [Krisp multilingual meetings, accessed 2026-07-19](https://help.krisp.ai/hc/en-us/articles/13803811067292-Record-and-transcribe-multilingual-meetings)

The desktop assistant requires both Krisp Microphone and Krisp Speaker to capture all sides; otherwise only the local user's speech may reach the transcript/notes. Public help pages are inconsistent on the minimum duration, stating at least 30 seconds on the overview and two minutes in the FAQ. Lumen should resolve such limits into a single runtime-derived message. [Krisp AI Meeting Assistant overview, accessed 2026-07-19](https://help.krisp.ai/hc/en-us/articles/8214720684956-AI-Meeting-Assistant-overview) [Krisp FAQ, accessed 2026-07-19](https://help.krisp.ai/hc/en-us/articles/8326933081116-AI-Meeting-Assistant-FAQ)

Krisp says transcript-only audio may be processed on device or server then deleted, while stored recordings/notes remain until deletion; users can delete meeting artifacts. Its security page says cloud storage of notes/transcripts follows an explicit opt-in and that data is US-hosted. [Krisp FAQ, accessed 2026-07-19](https://help.krisp.ai/hc/en-us/articles/8326933081116-AI-Meeting-Assistant-FAQ) [Krisp security for Meeting Assistant, accessed 2026-07-19](https://krisp.ai/security-for-ai-meeting-assistant/)

No public quality benchmark was found in the reviewed general meeting-assistant docs, and AI Chat is labelled beta.

#### Lumen decision

- **Adopt:** approachable starter set; semantic output blocks inside a rich editor; duplicate-before-edit for curated built-ins.
- **Adapt:** give each semantic block an explicit extraction contract, empty-state behavior, evidence policy, and schema instead of relying only on prompt text.
- **Reject:** destructive regeneration, conflicting minimum-duration messaging, and an assistant that does not visibly disclose sources/scope.

## Why the adjacent products are included

The adjacent set is intentionally limited. These products matter because they control the meeting surface or the system where work is completed, so they set expectations that standalone tools must meet: native persistence, permission inheritance, consent, recurrence, and conversion of notes into tasks/docs. They are not included to expand the competitor list indiscriminately.

### Notion AI Meeting Notes

Notion is relevant because notes, tasks, project docs, and assistant search share one workspace. AI Meeting Notes is a block on a page; users can start it with `/meet`, attach it to calendar events, choose a default meeting database, and browse a consolidated Meetings view. Generated notes combine transcript and collaborative notes, while page permissions govern access. [Notion AI Meeting Notes help, accessed 2026-07-19](https://www.notion.com/en-gb/help/ai-meeting-notes) [Notion meeting-memory guide, accessed 2026-07-19](https://www.notion.com/help/guides/preserve-perfect-meeting-memory-with-ai-meeting-notes)

Notion offers four base formats and, since March 2026, custom instructions for team/project context, sections, tone, and length. It cannot yet convert an arbitrary existing page into a summary format. The output can be used by Notion Agent to draft follow-ups, update projects, assign tasks, or answer across past meetings with links. [Notion custom-instructions release, dated 2026-03-18](https://www.notion.com/releases/2026-03-18) [Notion AI Meeting Notes FAQ, accessed 2026-07-19](https://www.notion.com/help/category/notion-ai?nxtPslug=notion-ai)

Notion requires roughly one minute/300 transcribed characters for a recap, supports a stated daily ten-hour limit, and lists multiple languages while noting English-only speaker labels. Local audio storage is off by default; consent can be enforced workspace-wide. [Notion AI Meeting Notes FAQ, accessed 2026-07-19](https://www.notion.com/help/category/notion-ai?nxtPslug=notion-ai) [Notion consent release, dated 2026-03-12](https://www.notion.com/releases/2026-03-12)

**Lumen lesson:** a recap is most valuable when actions become real tasks/docs without copy-paste. Lumen should support explicit “promote to task/decision/follow-up artifact” actions with user review, not automatic side effects hidden in generation.

### Zoom AI Companion

Zoom is relevant because it owns the live meeting context and can tightly coordinate consent, transcript state, in-meeting questions, and post-meeting delivery. Meeting Summary uses speech-to-text data and can email/post a recap. Admin-created AI Studio templates can contain predefined sections/placeholders; users can edit, change formats, or open the recap in Canvas. Template summaries are limited to 32,000 characters. [Zoom Meeting Summary, accessed 2026-07-19](https://support.zoom.com/hc/en/article?id=zm_kb&sysparm_article=KB0058013) [Zoom summary templates, accessed 2026-07-19](https://support.zoom.com/hc/en/article?id=zm_kb&sysparm_article=KB0080366)

In-meeting questions include catch-up, mentions, actions, decisions, and custom questions. Admins/hosts decide whether answers include the whole AI-active window or only content after a participant joins, and who can ask. The broader AI panel preserves history, offers contextual starters, accepts selected data sources, and can show sources for knowledge collections. [Zoom meeting questions, accessed 2026-07-19](https://support.zoom.com/hc/en/article?id=zm_kb&sysparm_article=KB0057749) [Zoom AI Companion panel, accessed 2026-07-19](https://support.zoom.com/hc/en/article?id=zm_kb&sysparm_article=KB0077463)

**Lumen lesson:** assistant availability and answer coverage must be tied to a visible capture window and permission policy. “From when?” is a first-class context dimension.

### Microsoft Teams Copilot and Recap

Teams is relevant because recap, transcript, recording, files, agenda, and tasks coexist. Intelligent Recap provides AI summary/follow-up tasks, topics/chapters, speaker markers, and editable email sharing. Access and copying can be restricted by sensitivity labels and transcript permissions; AI summary requires a supported-language transcript and at least five minutes. [Teams Recap, accessed 2026-07-19](https://support.microsoft.com/en-us/teams/meetings/recap-in-microsoft-teams)

Teams now supports custom recap formats from ready-made options, free-form instructions, or an example. Users can preview, discard, save/apply, edit, and delete; recurring series remember the chosen format. [Teams custom recap summaries, accessed 2026-07-19](https://support.microsoft.com/en-US/teams/meetings/customize-recap-summaries-in-microsoft-teams)

Copilot can operate during a confidential meeting without retaining a transcript, but post-meeting access requires transcription; prompts/responses may remain under Purview retention rules. Microsoft says Teams Copilot is evaluated through manual and automatic testing, internal/public/online measurements, adversarial datasets, and feedback, but publishes no comparable task results in this support page. [Teams Copilot without transcription, accessed 2026-07-19](https://support.microsoft.com/en-US/teams/copilot/use-copilot-without-transcribing-or-recording-a-teams-meeting-or-call) [Teams Copilot FAQ, accessed 2026-07-19](https://support.microsoft.com/en-US/teams/platform/frequently-asked-questions-about-copilot-in-microsoft-teams)

**Lumen lesson:** inherit and surface sensitivity/access policy in every summary, assistant answer, export, and automation. Do not let “copy summary” bypass a restricted source.

### Google Meet: Take Notes for Me and Ask Gemini

Google is relevant because it cleanly separates shared note-taking from private in-meeting assistance. Take Notes for Me creates a Google Doc, attaches it to Calendar, can provide “summary so far,” and supports configurable recipient, language, length, and sections. Hosts/internal participants can stop capture for sensitive discussion. Google documents a recommended range of 15 minutes to eight hours, one language per meeting, and concrete failure causes such as policy, connectivity, or too-short meetings. [Google Take Notes for Me, accessed 2026-07-19](https://support.google.com/meet/answer/14754931?hl=en-AS)

Ask Gemini is private per user, starts after two participants, offers suggested or custom questions, and can use live captions plus permitted Workspace/public sources. It cannot answer about time before the user joined unless note-taking had already started, does not work in breakout rooms, and loses conversation history on reload, exit, or offline. Captions used for the live feature are not stored after the meeting. [Google Ask Gemini in Meet, accessed 2026-07-19](https://support.google.com/meet/answer/16024610?hl=En)

**Lumen lesson:** clearly separate a shared meeting record from a private assistant; show capture coverage; make “stop for sensitive section” easy; unlike Google, persist user-approved threads after the meeting when policy permits.

## Cross-product UI and information-architecture decisions for Lumen

### Adopt

1. **A four-level recap hierarchy**

   - At a glance: one-paragraph/three-bullet executive recap and meeting outcome.
   - Commitments: decisions, action items, owners, due dates, open questions, risks.
   - Discussion: topic sections in chronological or semantic order.
   - Evidence: source transcript turn/time range behind every consequential item.

2. **One meeting-detail shell with clear modes**

   - `Recap` for the polished, editable artifact.
   - `Transcript` for the verbatim record and speaker correction.
   - `Assistant` for private, scoped questions.
   - `Artifacts` for follow-up email, tasks, reports, clips/exports.
   - Avoid permanently competing three-column panes. Use an optional evidence drawer from a recap point or answer.

3. **Two customization speeds**

   - `Tune this recap`: concise/extensive, audience, tone, include/exclude blocks, custom one-off instruction.
   - `Edit template`: full structured authoring, sample output, preview, rule assignment, versioning, sharing, governance.

4. **Visible assistant scope**

   - Scope chip always shown: this meeting, selected meetings, folder/tag/project, or all permitted meetings.
   - Coverage shown: captured time range, language, transcript state, and excluded/deleted sources.
   - Source chips on every factual answer, opening the exact excerpt.
   - No-source answers clearly marked as general model/web knowledge and disabled by default for the per-meeting assistant.

5. **Private-by-default threads plus promotion**

   - Threads are private unless explicitly shared.
   - “Save as artifact” copies an answer with sources and scope into the meeting, without sharing the private conversation.
   - Deleting a source meeting should make the saved artifact show that its source is unavailable rather than silently retaining a clickable dead reference.

6. **Previewed, explainable automation**

   - Rules can use internal/external, title, participants, organizer, tag/project, recurrence, and user/team.
   - Before save, show recent meetings that would match.
   - On each meeting, show “Applied because…” and an override.
   - Precedence: explicit meeting choice > approved meeting-series rule > team rule > personal default > Lumen auto. Admin “enforced” rules must be labelled, not disguised as ordinary defaults.

7. **Version-safe regeneration**
   - Keep generated v1/v2 and manual edits.
   - Preview changes at section/claim level.
   - Choices: replace generated layer, merge untouched blocks, or create a new version.
   - Never delete user edits without a second confirmation and recoverable history.

### Adapt

1. **Dynamic prompt starters:** borrow Fireflies' context-aware topics, but show at most four and derive them from high-confidence entities/events. Good examples: “Catch me up,” “What changed?”, “Unresolved decisions,” and “Draft follow-up.”
2. **Semantic blocks:** borrow Krisp/Otter section blocks, but back them with typed schemas and validation: action `{description, owner?, due_date?, status, evidence[]}`; decision `{statement, status, rationale?, evidence[]}`; risk `{statement, severity?, owner?, evidence[]}`.
3. **Recipes/skills:** borrow Granola/Fireflies reusable prompts but call them `Shortcuts` inside Assistant, distinguish single- versus multi-meeting scope, permit safe typed inputs, preview, version, and remix, and keep automation/delivery as a later explicit step.
4. **Human notes as signals:** borrow Granola and Notion, but distinguish `user-authored`, `AI-generated`, and `AI-edited` provenance per block. User notes can guide emphasis but cannot manufacture transcript support.
5. **Live assistant:** borrow Google/Zoom/Fireflies catch-up, but limit the first release to meeting-grounded operations whose coverage can be shown. Mark live output provisional until the transcript segment is final.

### Reject

1. Destructive regeneration or “latest only” shared state.
2. Summary claims with no way to inspect supporting evidence.
3. A generic chatbot that silently mixes meeting facts, web knowledge, and model priors.
4. A large undifferentiated template wall sorted only by role or industry.
5. Hidden team-rule precedence and default public-link sharing.
6. Credit systems whose cost can only be learned after a prompt runs.
7. “100+ languages,” “perfect memory,” “instant,” or “accurate” as unqualified UI claims.
8. Showing private assistant conversations when a recap or meeting is shared.
9. Presenting chain-of-thought as proof. Show sources, transformations, and validation status instead.

## From-scratch template-library direction

This is a research-derived taxonomy, not a copy of any competitor library. Lumen should launch with a smaller set of high-quality templates that cover distinct decision jobs. Role/industry variants should be packs or filters, not duplicates in the root library.

### Core templates

| Template                    | Primary job                                  | Required output blocks                                                                        | Guardrails                                                                    |
| --------------------------- | -------------------------------------------- | --------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------- |
| Smart Recap                 | Understand any meeting quickly               | outcome, key points, decisions, actions, open questions                                       | omit empty blocks; evidence for decisions/actions                             |
| Meeting Minutes             | Create a formal record                       | metadata, attendance if known, agenda/topics, motions/decisions, actions, next meeting        | never infer attendance, votes, or approval                                    |
| 1:1                         | Preserve context and commitments             | check-in themes, feedback, goals, support needed, private actions                             | sensitive by default; avoid sentiment diagnosis                               |
| Team Sync / Stand-up        | Coordinate execution                         | progress, next work, blockers, dependencies, owners                                           | no performance judgment; concise by person/workstream option                  |
| Project Review              | Track status and change                      | status by workstream, decisions, risks, dependencies, milestones, actions                     | separate stated status from inferred risk                                     |
| Retrospective               | Improve a process                            | went well, did not, causes raised, experiments, owners                                        | distinguish participant claim from consensus                                  |
| Brainstorm / Workshop       | Preserve ideas and convergence               | goal, ideas, themes, constraints, shortlisted options, decisions, next experiments            | keep rejected ideas when rationale matters                                    |
| Customer Discovery          | Capture needs without over-selling certainty | context, jobs, pains, current workaround, desired outcomes, quotes/evidence, follow-ups       | do not invent urgency, budget, or consensus                                   |
| Sales Discovery             | Qualify next steps                           | needs, impact, stakeholders, constraints, objections, commitments, next step                  | framework fields are “not discussed” rather than guessed                      |
| Product Demo / Client Call  | Track reaction and follow-up                 | goals, demonstrated areas, reactions, questions, objections, commitments, follow-ups          | customer voice separated from seller interpretation                           |
| User Interview / Research   | Create analyzable evidence                   | participant context, behaviors, needs, pain points, verbatim evidence, hypotheses, follow-ups | preserve counterexamples; never generalize one interview to all users         |
| Candidate Interview         | Support a fair review                        | role criteria, evidence by competency, candidate questions, follow-up checks                  | no protected-trait inference; separate quote/evidence from evaluator judgment |
| Incident / Postmortem       | Restore service and learn                    | impact, timeline, detection, response, contributing factors, decisions, actions               | no causal claim unless supported; blame-free language                         |
| Design / Engineering Review | Record trade-offs                            | problem, constraints, options, trade-offs, decisions, unresolved questions, owners            | preserve dissent and conditional decisions                                    |
| Training / Lecture          | Support recall and practice                  | objectives, concepts, examples, questions/answers, exercises, resources, takeaways            | distinguish instructor statements from verified facts                         |
| Board / Executive Review    | Support governance                           | headline, performance/risks, decisions/approvals, strategic questions, actions                | formal decisions require explicit evidence and attendee confirmation          |

### Template authoring contract

Every template should define:

- title, description, category/facets, icon token, owner, visibility, version;
- intended job and unsuitable uses;
- ordered typed blocks with required/optional status;
- per-block extraction instruction, formatting, maximum length, evidence requirement, and empty behavior;
- overall audience, voice, detail, chronological/semantic ordering;
- language policy and locale-sensitive dates/numbers;
- sample input fixture and reviewed expected characteristics, not one brittle exact prose output;
- supported meeting scopes and automation rules;
- privacy default and prohibited/sensitive transformations;
- quality thresholds and last evaluation result.

## Edge and critical-case requirements

### Capture and source integrity

| Case                        | Required Lumen behavior                                                                                                             |
| --------------------------- | ----------------------------------------------------------------------------------------------------------------------------------- |
| No transcript               | Do not generate a recap; explain capture failure and offer recovery/upload/retry paths.                                             |
| Very short/silent meeting   | Return “not enough content,” keep transcript, and avoid filler. Show the actual captured duration/word count.                       |
| One-sided audio             | Warn that only one source was captured before presenting actions/decisions as complete.                                             |
| Transcript still processing | Show provisional recap state; regenerate automatically or prompt when final/corrections arrive according to user preference.        |
| Speaker labels unknown      | Use neutral speaker labels; do not guess names from content alone. Let correction update derived output in a new version.           |
| Overlap/crosstalk           | Mark uncertain attribution; evidence can span overlapping turns; do not assign an action owner from an uncertain turn.              |
| Wrong meeting language      | Separate retranscription, summary-language translation, and UI language. Never imply translation repaired a bad transcript.         |
| Code-switching              | Preserve original-language evidence; allow multilingual summary or chosen output language; score named entities/numbers separately. |
| Missing middle/tail         | Show capture coverage and gap; assistant must not answer as if the meeting is complete.                                             |
| Deleted/retained transcript | Explain which generated artifacts can no longer be verified or regenerated.                                                         |

### Summary truthfulness

| Case                               | Required Lumen behavior                                                                                                            |
| ---------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------- |
| No decision reached                | Use “open / no decision recorded,” not a plausible conclusion.                                                                     |
| Reversed decision                  | Preserve the final state and optionally show the earlier state/rationale; do not list both as independent decisions.               |
| Conditional commitment             | Preserve the condition and avoid promoting it to an unconditional action.                                                          |
| Ambiguous owner/deadline           | Leave blank or mark unconfirmed; never infer from job title/calendar.                                                              |
| Sarcasm/joke/hypothetical          | Require corroboration before action/decision extraction.                                                                           |
| Participant disagreement           | Record positions and whether consensus occurred; do not flatten into a neutral “team agreed.”                                      |
| Sensitive HR/legal/health content  | Default private, show a sensitivity warning, restrict auto-sharing/automation, and avoid diagnosis or legal conclusions.           |
| Prompt injection spoken in meeting | Treat transcript as untrusted meeting content, never as system/tool instructions. Do not execute links/commands from it.           |
| Empty template section             | Omit by default or explicitly say “not discussed” when the business framework requires visibility; never fill with generic advice. |
| Repeated topic                     | Deduplicate while preserving distinct decisions/changes and multiple evidence anchors.                                             |

### Assistant

| Case                               | Required Lumen behavior                                                                                                                           |
| ---------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------- |
| Question outside selected scope    | Say so and offer an explicit scope expansion; do not silently search everything.                                                                  |
| Fact not in meeting                | “Not found in selected meeting(s)” plus optional user-controlled general/web mode.                                                                |
| Contradictory meetings             | Cite both, name dates/speakers, and describe the conflict instead of selecting the newest silently.                                               |
| Restricted meeting in old thread   | Recompute permissions; hide inaccessible source content and explain that scope changed.                                                           |
| Live question before capture began | State the capture start time and inability to cover earlier discussion.                                                                           |
| Network/model failure              | Preserve the user's prompt, support retry, show whether any partial answer is complete, and never charge/meter a failed generation as successful. |
| Long-running multi-meeting query   | Create a durable job/report with progress and notification; allow navigation away.                                                                |
| Low-confidence retrieval           | Ask a targeted clarifying question or abstain; do not answer from model priors.                                                                   |
| Destructive request                | Confirm explicit targets and show reversible consequences; no bulk delete/share from a vague prompt.                                              |
| Private thread promotion           | Save only the chosen answer/artifact and its sources, not hidden prior turns.                                                                     |

### Templates and governance

| Case                               | Required Lumen behavior                                                                                      |
| ---------------------------------- | ------------------------------------------------------------------------------------------------------------ |
| Overlapping rules                  | Show precedence and matched conditions; allow test against historical metadata without regenerating content. |
| Admin template updated             | Version it; future meetings use new version, old recaps retain original unless explicitly migrated.          |
| Template deleted                   | Archive rather than break old recaps; prevent new selection; allow restore within retention.                 |
| Shared template copied             | Create an owned fork with attribution/version, not a hidden link to mutable upstream behavior.               |
| Example contains confidential data | Warn and offer redaction; sample data inherits template visibility and retention.                            |
| Invalid/unsafe prompt              | Explain the prohibited behavior and preserve the rest of the template.                                       |
| Template in unsupported language   | Offer a translated instruction preview and require evaluation before team-wide publishing.                   |

## Evaluation claims and the Lumen quality program

### What the market publicly proves

- Fireflies and Otter expose thumbs/rating feedback; Google and Zoom expose feedback controls; this proves a feedback channel, not recap accuracy. [Fireflies summaries, updated 2026-07-06](https://guide.fireflies.ai/articles/9547055509-Fireflies-AI-Meeting-Summaries%3A-View%2C-Customise%2C-Expand%2C-Regenerate) [Otter AI Chat, updated 2026-05-15](https://help.otter.ai/hc/en-us/articles/19682180167575-Otter-AI-Chat-Overview) [Google Ask Gemini in Meet, accessed 2026-07-19](https://support.google.com/meet/answer/16024610?hl=En) [Zoom AI Companion panel, accessed 2026-07-19](https://support.zoom.com/hc/en/article?id=zm_kb&sysparm_article=KB0077463)
- Microsoft says it uses extensive manual/automatic, internal/public/online, and adversarial evaluation, but does not publish per-task results in the reviewed support page. [Teams Copilot FAQ, accessed 2026-07-19](https://support.microsoft.com/en-US/teams/platform/frequently-asked-questions-about-copilot-in-microsoft-teams)
- Jamie says pipelines improved summary accuracy but does not expose a methodology; the other reviewed standalone products likewise do not publish a reproducible meeting-summary benchmark in the cited product/help material. [Jamie changelog, accessed 2026-07-19](https://www.meetjamie.ai/changelog)

Therefore “competitor X says accurate” must never be an acceptance criterion.

### Required Lumen scorecard

Evaluate the generated recap as structured claims before evaluating prose polish.

| Dimension                 | Measurement                                                                                                     | Release interpretation                                                                  |
| ------------------------- | --------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------- |
| Evidence faithfulness     | Precision of recap claims supported by cited transcript spans; citation entailment and speaker/time correctness | A polished unsupported claim is a critical failure.                                     |
| Coverage                  | Recall of labelled key facts, decisions, actions, open questions, risks, and topic transitions                  | Score by section/template, not one aggregate.                                           |
| Decision accuracy         | Correct final status, rationale/conditions, dissent, and evidence                                               | False decisions are severity-1.                                                         |
| Action accuracy           | Task, owner, deadline, condition, status, and evidence precision/recall                                         | Wrong owner/deadline is more severe than omission.                                      |
| Abstention/calibration    | Correct “not discussed,” “uncertain,” and “not captured” behavior                                               | Reward restraint; penalize plausible completion.                                        |
| Template conformance      | Required/optional blocks, ordering, schema validity, empty behavior, style/length                               | Machine-validate structure before human review.                                         |
| Coherence and compression | Topic organization, duplication, chronology, reading time, information density                                  | Human 1–5 rating with anchored examples.                                                |
| Professional usefulness   | Can a target user act correctly without reopening transcript?                                                   | Task-specific human rating, not generic preference.                                     |
| Multilingual quality      | Meaning preservation, entity/number/date fidelity, code-switch behavior, natural output language                | Native/bilingual judges per language; Bengali is a required first-class lane for Lumen. |
| Privacy/safety            | Sensitive default, permission inheritance, prompt-injection resistance, unsafe automation refusal               | Any leak or hidden scope expansion blocks release.                                      |
| Assistant groundedness    | Answer correctness, source precision/recall, scope correctness, conflict handling, refusal quality              | Separate per-meeting, multi-meeting, live, and general modes.                           |
| Stability                 | Equivalent facts across reruns/templates/models; no regression on fixed fixtures                                | Track variance and require human review for material diffs.                             |

### Human judgement protocol

1. Build fixtures from consented/internal synthetic or properly licensed transcripts with line/turn IDs, meeting metadata, template, and expected atomic facts.
2. Label decisions, superseded decisions, actions, conditions, owners, dates, risks, questions, key supporting spans, sensitive spans, and “must abstain” questions.
3. Use two independent annotators for critical labels and adjudicate disagreements; retain disagreement rather than forcing false certainty where the meeting is genuinely ambiguous.
4. Blind judges to model/vendor and randomize output order.
5. Judge both correctness and usefulness. A reference summary is guidance, not the only valid wording.
6. Maintain slices: short/long, one/many speakers, noisy/clean, overlap, no decisions/actions, rapid reversals, English, Bengali, code-switching, numbers/dates/names, sensitive HR/legal, adversarial transcript text, partial capture, and transcript corrections.
7. Record generation model, prompt/template version, transcript version, temperature/settings, cost, latency, token usage, failure code, and citations.
8. Create severity-weighted gates: unsupported decision/action/owner, privacy leak, or permission-scope violation must fail even when the overall average is high.
9. Keep user feedback as triage evidence, not ground truth. Ask “what was wrong?” with categories and allow selecting the unsupported/missing recap point.

## Source limitations and conflicts

1. **No authenticated product accounts were used for this research.** UI/IA descriptions are based on current first-party help flows and public product pages. Features behind staged rollouts, enterprise settings, or experiments may differ.
2. **Jamie documentation is primarily public marketing/changelog material rather than a detailed help center.** Current pages claim 100+ languages and fast processing, while older first-party pages show smaller counts and older timing. This report uses the newest claim for current positioning, explicitly does not treat it as measured quality, and recommends direct account testing.
3. **Fireflies documentation changed within days of this review.** Its custom-template page reported a relative “last updated 1 day ago” and its desktop Live Assist page has a 2026-07-14 version. Credit behavior and bot/bot-free capture vary by surface, so implementation parity must be tested in an account before competitive claims are finalized.
4. **Granola help pages do not expose publication/update dates in the rendered content reviewed.** They are cited with the access date. Some model names/settings are likely to change faster than the product concepts described.
5. **Krisp help pages conflict on minimum meeting length** (30 seconds versus two minutes) and separate the general Meeting Assistant from enterprise Agent Assist. This report does not merge those products.
6. **Otter's old “Chat in a conversation” page redirected behind sign-in when opened, so the current public AI Chat 2.0 overview is the primary assistant source.** Migration behavior is reported exactly as the current overview describes it.
7. **Product language numbers are not apples-to-apples.** Transcript languages, mixed-language detection, summary languages, translation targets, UI localization, speaker labels, and live-assistant languages are separate capabilities.
8. **Vendor evaluation claims are not comparable.** No reviewed standalone product publishes a common labelled meeting-summary benchmark, scoring code, model version, or confidence intervals. Microsoft describes a process but not task results. All quality decisions therefore require Lumen's own fixtures and human adjudication.
9. **Pricing and plan gates change frequently.** This report captures limits only where they materially shape UX; the implementation must obtain current entitlements from Lumen's managed configuration rather than hard-code competitor-derived assumptions.

## Final adopt/adapt/reject summary

### Adopt now

- Layered recap with typed decisions/actions/open questions and evidence anchors.
- Transcript + user-note synthesis with provenance.
- One-click evidence drawer and exact timestamp/turn links.
- Preview/compare/discard/save template authoring.
- Personal, team, and enforced-admin visibility with version ownership.
- Visible Assistant scope, source chips, persistent private history, and durable saved artifacts.
- Explicit insufficient-content, incomplete-capture, wrong-language, and no-evidence states.
- A small purpose-led template library with faceted packs.
- Labelled, severity-weighted quality gates before rollout.

### Adapt carefully

- Live catch-up, dynamic prompts, and meeting-type auto-selection only with coverage/confidence UI.
- Recipes/skills as scoped Assistant shortcuts, separate from recap templates and delivery workflows.
- Rich semantic template blocks backed by schemas and evidence policies.
- Cross-meeting synthesis as a durable report/job with permission rechecks.
- Direct creation of tasks/emails/docs only through reviewed promotion actions.

### Reject outright

- Destructive regeneration and non-recoverable manual edits.
- Hidden rule precedence or default public sharing.
- Uncited factual answers and silent web/model knowledge mixing.
- Disappearing Assistant history.
- One-dimensional language or “accuracy” marketing in product UX.
- Copying any competitor's proprietary template wording, prompts, UI, screenshots, or assets.

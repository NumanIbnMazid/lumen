# LUM-0114 baseline audit — recap, templates, and AI Assistant

**Date:** 2026-07-19
**Branch:** `feat/lum-0114-summary-template-assistant-redesign`
**Scope:** current code, prompt contracts, data flow, tests, and dev-browser live UI at
`/sessions/mock-1` (1440×1000).

## Executive finding

The current implementation has several strong low-level pieces: persisted per-session
chat, strict recap JSON parsing, editable Markdown, timestamp-citation parsing, a
searchable template selector, custom-template persistence, and timeout recovery. The
product built around those pieces is still an early test version.

The main issue is not visual polish. Lumen exposes configuration before value, treats
templates as editable prompt-shaped forms instead of outcome choices, and presents the
Assistant as a generic narrow chat drawer. Recap and Assistant evidence models are also
inconsistent: recaps can carry timestamp citations, while Assistant answers do not have
a source contract or clickable evidence.

## Baseline scorecard

These are heuristic expert-review scores for the current shipped UX and mock output,
not model-quality benchmark results. Model outputs will receive separate blind fixture
scores after the evaluation harness exists.

| Dimension                    | Score | Evidence                                                                                                                                                                                     |
| ---------------------------- | ----: | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Time to understand a meeting |  5/10 | The recap is readable, but controls lead the page and the mock document does not distinguish a one-line brief, decisions, actions, risks, and supporting detail strongly enough.             |
| Trust and traceability       |  4/10 | Recap infrastructure supports citations, but the mock hides them by default and the visible output has none. Assistant answers have no required citation contract.                           |
| Actionability                |  5/10 | Action items exist, but ownership, due dates, status, and “unknown” handling are plain strings with no consistent visual or generation contract.                                             |
| Template discovery           |  3/10 | Search matches names only. Every item is labelled “Default”; there is no role/job filter, recommendation, description, output preview, example, or best-for guidance.                        |
| Template authoring           |  4/10 | Powerful but prompt-shaped. Users edit “Session context,” internal section details, groups, ordering controls, and icons without previewing the result against a meeting.                    |
| Assistant usefulness         |  4/10 | It supports multi-turn per-session chat and helpful starters, but duplicates its scope message, offers generic prompts, hides source provenance, and has no response actions beyond reading. |
| Information hierarchy        |  5/10 | The existing visual system is coherent, but the recap toolbar is dense and the Assistant reduces the main document to fund a 340 px secondary rail.                                          |
| Accessibility baseline       |  6/10 | Native semantics, focus rules, and labelled controls exist in many places; several small icon/text controls and dense editor rows still miss the intended 44 px interaction target.          |
| Failure recovery             |  6/10 | Summary and chat show errors and chat has a 90 s fail-safe, but the Assistant error bubble has no one-click retry and loading does not communicate retrieval/generation progress.            |

## What should be preserved

- `SummaryMarkdownEditor` and the TipTap citation-badge extension provide a useful
  editable-document and jump-to-evidence foundation.
- `parseTimestampCitations` accepts useful single/range/multi-range forms and rejects
  invalid placeholders conservatively.
- Recap generation is off the UI thread and has duplicate-call protection.
- Recap parsing recovers from duplicate JSON keys and raw control characters instead
  of discarding an otherwise useful result.
- `useSessionChat` isolates meetings, persists history, bounds history, and recovers
  from missing provider events after 90 seconds.
- The Assistant prompt sanitizes forged transcript fence markers.
- Template contracts have TypeScript/Rust golden parity tests.
- Themes and surfaces are token-driven under `--lumen-*`.

## Critical product and architecture findings

### 1. Template truth is fragmented

There are at least four representations:

- `src/lib/summaryBuiltinTemplates.ts` has 11 legacy options.
- `src/lib/summaryTemplateCatalog.ts` has 9 current defaults.
- `apps/desktop/meeting-intelligence/recap_builtin_manifest.json` owns fixed section contracts.
- `prompts/recap_template_catalog_seed.json` owns names/icons/context for Rust seeding.
- Separate Markdown files map multiple persisted IDs into 11 prompt-library slugs.

This is easy to drift. For example, `client` and `client_meeting`, `product` and
`product_meeting`, `standup` and `daily_standup`, and `1on1` and `coaching` are different
IDs that collapse only when prompt guidance is selected. A redesigned library needs one
canonical catalog plus explicit legacy aliases.

### 2. The generation contract can duplicate actions

The JSON schema always returns top-level `action_items`, while the General Meeting
template also requires an `Action Items` section. Similar templates can therefore ask
the model to express the same commitments twice. Actions and key moments should be
system output primitives; templates should shape the contextual sections around them.

### 3. Exact fixed sections force empty or padded content

The current contract says to return every section, never skip one, and the empty-output
retry requires at least three non-empty sections. A short meeting with one decision and
no risks is therefore pushed toward filler. Templates need per-section empty-evidence
behavior: hide, explicitly say “None identified,” or require the section only when the
job demands a negative finding.

### 4. Long meetings can lose the middle

Recap truncation keeps the first and last halves of a 115,000-character budget. Assistant
truncation keeps 30% head and 70% tail. Both can silently omit a middle discussion where
the final decision, conflict, or requirement occurred. The redesign needs explicit
long-context selection/chunking with coverage tests for beginning, middle, end, and
cross-span decisions.

### 5. Recap prompt injection protection is weaker than Assistant protection

Assistant transcript fences are sanitized. The recap path appends the transcript after a
plain `Transcript:` label in the user turn and relies on prose telling the model to ignore
jailbreak text. Recap must use the same untrusted-data delimiter and sanitizer discipline.

### 6. Evidence is available but not a product primitive

Recap sections can contain inline citations, start/end anchors, and a short evidence
field. The primary mock output displays none of that by default. The Assistant does not
require timestamps at all. Evidence should be visible near claims, keyboard-operable,
clickable, and consistently rendered in recap and Assistant answers.

### 7. Template UX describes implementation, not outcomes

“Session context,” section prompt details, emoji icons, category groups, instructions,
and manual reordering are authoring internals. A professional flow should begin with:

- what kind of meeting this is;
- who will read the output;
- what job the recap must accomplish;
- which output blocks matter;
- a realistic preview and clear empty-evidence behavior.

Advanced wording can remain available behind progressive disclosure.

### 8. Assistant is chat-shaped rather than work-shaped

The current empty state repeats identity/scope copy and then shows four generic buttons.
Completed-meeting starters cover summary, actions, email, and decisions but not the
harder valuable jobs: identify unresolved contradictions, compare options, find where a
commitment changed, prepare a decision brief, extract risks, or verify whether something
was actually agreed. Responses also lack copy/use/save actions and evidence navigation.

### 9. The dev-browser Assistant cannot complete a request

`devBrowserMock.ts` returns an empty chat history but does not simulate
`send_chat_message` plus `chat-response`. Browser QA can enter “Thinking…” but cannot
exercise answer rendering, sources, response actions, retries, or follow-up state. The
redesign must make those states deterministically testable without a vendor key.

## Live UI observations

### Recap

- Language, template, length, timestamp visibility, copy, and regenerate appear in one
  dense horizontal control surface before the document.
- “Regenerate” is visually separated from the inputs it applies and does not summarize
  what will change.
- The document is calm but has weak affordance for “read the 20-second brief,” “scan
  decisions,” or “work the actions.”
- The visible mock has no timestamps despite timestamp support and no quality/status
  metadata beyond the document itself.

### Template selector and library

- The popover gives every built-in the same “Default” badge, spending horizontal space
  without helping the choice.
- Only seven of nine built-ins are visible in the opened viewport; there are no category
  headers or recommendations.
- The library modal uses three vertical columns and opens directly into an editable
  system template. “Apply template” competes with “Duplicate” and “Close.”
- Emoji are structural icons, which vary by platform and conflict with Lumen's otherwise
  controlled icon language.
- The custom editor is dense, uses small reorder/delete targets, and offers no generated
  example or meeting preview.

### Assistant

- A 340 px rail materially narrows the recap while leaving little room for readable
  answers.
- “Scoped to this session,” the welcome paragraph, and the blue scope callout repeat the
  same concept.
- Quick prompts are undifferentiated full-width rows; the product does not explain which
  are for understanding, verifying, or creating.
- There is no visible source/evidence treatment, response toolbar, retry action, stop
  control, or way to move an answer into notes/follow-up work.

## Baseline release blockers for LUM-0114

1. One canonical, versioned template catalog with legacy aliases and cross-language
   contract parity.
2. A labelled evaluation corpus and scorer that makes factuality, evidence coverage,
   decision/action coverage, forbidden claims, and structure measurable.
3. Non-duplicative output primitives and honest empty-evidence rules.
4. Long-meeting coverage that does not silently erase the middle.
5. Recap and Assistant prompt-injection defenses aligned.
6. Evidence-linked Assistant answers and a response/action UI.
7. Outcome-first template discovery and guided authoring with previews.
8. Deterministic browser simulation for summary and Assistant success/error states.

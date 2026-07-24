# Evidence-grounded Summary and AI Assistant UX research

**Date:** 2026-07-22
**Scope:** Per-meeting recap and Assistant; insufficient-evidence behavior;
recoverable loading and generation failures; progressive disclosure; desktop
accessibility
**Related:** LUM-0114, LUM-0115

## Executive recommendation

Lumen should treat evidence as part of the answer, not as a badge beneath it, and it
should replace the current binary “answer / no evidence” behavior with a small,
explicit state model. The most important distinction is:

1. **The captured meeting does not contain the answer.** This is a valid grounded
   result, not an error.
2. **Lumen found a possible answer but could not verify it against the transcript.**
   This is a verification failure; the candidate answer must stay hidden.
3. **The transcript or service was unavailable.** This is an operational failure
   with a retry or repair path, not an empty result.

The present UI partially collapses these states. That makes “No supported answer
found” look like a fact about the meeting even when the actual failure is that a
model returned no usable citation. The permanent fix is a typed result contract
from retrieval through rendering, not more prompt wording.

For supported answers, use lightweight inline source markers by default, show the
supporting transcript excerpt on activation, and jump to transcript/audio in context.
For unsupported questions, answer in plain language, state the searched scope, and
offer one or two relevant next moves. Never show an uncited factual answer with a
warning that asks the user to verify it.

## Method and source quality

This report combines:

- inspection of Lumen's current `SessionAssistant`, `useSessionChat`, and
  `SessionRecapTab` code paths;
- normative accessibility requirements from W3C/WAI;
- official Apple and Microsoft interaction guidance;
- first-party behavior documented for Microsoft Teams Copilot, Google
  NotebookLM/Gemini Notebook, Google Meet, and Zoom AI Companion; and
- primary HCI/NLP research on human–AI interaction, citation quality, abstention,
  and uncertainty.

Official product documentation is used as design precedent, not proof that a pattern
is effective. Research recommendations below are marked as Lumen-specific synthesis.

## What primary sources consistently support

### Evidence must be inspectable at the claim

Google's source-grounded notebook product displays inline citations, reveals the
quoted source text on hover, and navigates to the quote in context when selected.
Saved notes retain their clickable citations. This is a strong first-party pattern
for keeping verification close to the claim rather than in a generic footer
([Google Notebook help](https://support.google.com/notebooklm/answer/16179559?hl=en)).
Microsoft Teams Copilot similarly identifies the sources used for a meeting answer,
and its chat experience can scroll to the cited message
([Teams meeting Copilot](https://support.microsoft.com/en-us/copilot-teams),
[Teams chat Copilot](https://support.microsoft.com/en-us/teams/copilot/how-to-use-microsoft-365-copilot-in-teams-chats-and-channels)).

The ALCE citation research separates citation **recall** (whether all claims are
supported) from citation **precision** (whether cited passages are actually relevant).
It also reports that apparently capable systems still leave substantial portions of
long-form answers incompletely supported. Therefore, “at least one citation exists”
is not a sufficient grounding signal
([Gao et al., 2023](https://arxiv.org/abs/2305.14627)).

**Lumen synthesis:** validate evidence per factual claim or answer block. The UI can
then render “Sources linked” only for fully passing blocks. A response-level badge
based on one timestamp should not assert that the whole answer is grounded.

### Abstention is a useful result when it is specific and recoverable

NotebookLM explicitly limits ordinary chat to selected sources. Its help center says
that it may not answer when information is absent and recommends making an unclear
question more precise
([NotebookLM FAQ](https://support.google.com/notebooklm/answer/16269187?hl=en)).
Microsoft's human–AI interaction guidance says systems should make their capabilities
and likely performance clear, support correction, and help users complete the task
when the system is uncertain. The guidelines were validated through several rounds,
including a study with 49 practitioners evaluating 20 AI products
([Amershi et al., CHI 2019](https://www.microsoft.com/en-us/research/publication/guidelines-for-human-ai-interaction/)).

Abstention itself needs independent evaluation: recent work finds that answering and
knowing when not to answer are distinct capabilities, motivating mixed answerable and
unanswerable test sets
([Madhusudhan et al., 2024](https://arxiv.org/abs/2407.16221)).

**Lumen synthesis:** “I couldn't find that in the captured meeting” should be a
successful terminal response with scope details and helpful refinements. “I couldn't
verify an answer” should be a separate, retryable system state. Measure both correct
answers and correct abstentions.

### Show source state, not unsupported model confidence

Google PAIR recommends exposing the aspects of an AI result that affect trust and
decision-making, often through partial explanations and progressive disclosure. It
also warns that numeric confidence is difficult for users to interpret and should be
tested with the intended audience
([People + AI Guidebook: Explainability + Trust](https://pair.withgoogle.com/chapter/People%20%2B%20AI%20Guidebook%20-%20Explainability%20%2B%20Trust.pdf)).
Multilingual research finds that fluent models can express exaggerated confidence
that does not align with correctness, with worse performance in lower-resource
languages
([Krause et al., 2023](https://aclanthology.org/2023.mmnlg-1.1/)).

**Lumen synthesis:** do not display a model-produced percentage or vague “high
confidence” label. Display deterministic product facts instead: transcript ready,
captured interval, relevant passages found, every factual block verified, or
verification failed. This is especially important for Bengali-English meetings.

### Loading indicators must terminate and preserve context

Apple says progress indicators are transient and that a stalled process must switch
to feedback explaining the problem and what the person can do
([Apple progress indicators](https://developer.apple.com/design/human-interface-guidelines/progress-indicators)).
Apple also recommends showing available content immediately rather than a blank wait
screen and letting people do other work while content loads
([Apple loading](https://developer.apple.com/design/human-interface-guidelines/loading)).
Microsoft Fluent's AI-oriented wait guidance similarly recommends keeping the person
in context, using specific labels, reserving indeterminate spinners for short waits,
and providing expectations or recovery instructions for longer operations
([Fluent Wait UX](https://fluent2.microsoft.design/wait-ux)).

**Lumen synthesis:** preserve the last recap while a new version generates; show a
single contextual status; and transition every wait to `ready`, `failed`, `cancelled`,
or `stalled`. Never silently fall back from a failed load to “No recap yet.”

### Advanced controls should be available without dominating the task

Apple recommends placing commonly used controls at the top of the disclosure
hierarchy while hiding advanced details until relevant
([Apple disclosure controls](https://developer.apple.com/design/human-interface-guidelines/disclosure-controls)).
WAI's disclosure pattern requires a button with an exposed expanded state and standard
Enter/Space keyboard operation
([WAI-ARIA disclosure pattern](https://www.w3.org/WAI/ARIA/apg/patterns/disclosure/)).

**Lumen synthesis:** keep the primary reading and question-answering flow visually
quiet. Template, generation, copy/share, and evidence stay immediately available;
audience, tone, length, one-run emphasis, versions, and diagnostic details belong in
one clearly named disclosure or secondary menu.

## Current Lumen strengths to preserve

Code inspection shows that Lumen already has several unusually strong foundations:

- meeting scope, privacy, live/provisional coverage, and “general knowledge off” are
  visible in the Assistant;
- factual prompts request transcript citations, citation links jump into the
  transcript, and unsafe Markdown is sanitized;
- a backend repair/guard path exists for uncited output;
- Assistant requests can be stopped, copied, saved privately, retried after many
  provider failures, and cleared with confirmation;
- recap generation preserves the current version, creates recoverable versions, and
  supports restore and merge instead of destructive overwrite;
- recap tuning is already behind a disclosure, and the full recap remains readable
  while the rich editor initializes; and
- interactive controls generally use 44-pixel minimum heights, exceeding WCAG 2.2's
  24-by-24 CSS-pixel minimum target size
  ([WCAG 2.2, 2.5.8](https://www.w3.org/TR/WCAG22/#target-size-minimum)).

The redesign should simplify and clarify these primitives, not discard them.

## Current code-grounded gaps

### 1. Source silence and verification failure are conflated

In `SessionAssistant.tsx`, both intentional abstention and the evidence-fallback text
begin with “Not found in this meeting.” `isAssistantAbstention` therefore classifies
the verification fallback as a valid source-silence result before the UI explains its
actual cause. The implementation-facing fallback phrase (“the generated answer did
not include transcript evidence”) leaks pipeline mechanics and can make the user
believe the transcript was silent.

The “Retry with evidence” action is also effectively unreachable in the inspected
render path: the message component requires `onRetry`, while its parent passes retry
only when `message.error` is truthy, not when the content is an evidence fallback.

### 2. Immediate send failures can become invisible

`useSessionChat.ts` attaches an immediate `send_chat_message` failure to the optimistic
user message. `SessionAssistant.tsx` renders the dedicated error card only when a
message has an error and no content; a user question has content, so this failure can
leave a question with no visible Assistant result or recovery action.

### 3. History and recap load failures masquerade as empty content

Assistant history loading catches errors and replaces history with an empty array,
which is indistinguishable from a new conversation. Recap loading reports a global
error and sets `summary` to null; the local surface then renders “No recap yet.” These
states need persistent, inline recovery. Fluent specifically recommends placing
drawer errors closest to the failing content and using a whole-surface empty/error
state when the drawer cannot render
([Fluent drawer guidance](https://fluent2.microsoft.design/components/web/react/core/drawer/usage)).

### 4. Evidence visibility is off by default in recaps

The recap timestamp preference defaults to false and the generated recap metadata can
therefore say “Evidence hidden.” This optimizes visual cleanliness at the point where
the user is deciding whether to trust generated decisions and actions. The better
compromise is to keep small source markers visible for consequential claims and let a
disclosure expand quotes/context.

### 5. A single citation creates an answer-wide assurance

The Assistant uses `parseTimestampCitations(...).length > 0` to render “Grounded in
this meeting.” If the backend contract ever weakens, a partially cited answer could
receive the same assurance as a fully supported answer. The UI should consume typed
verification metadata rather than infer trust from rendered prose.

### 6. Error copy sometimes addresses developers, not users

The recap render boundary tells people to check the developer console, and the editor
fallback mentions “unexpected Markdown or editor state.” Apple recommends direct,
neutral, specific problem copy and useful actions rather than generic or technical
alerts
([Apple alerts](https://developer.apple.com/design/human-interface-guidelines/alerts)).

### 7. Feedback controls are prematurely expanded

Every answer presents six feedback categories at once. This competes with the primary
answer actions. Use Helpful / Needs work first; reveal the detailed reasons only after
Needs work, following progressive-disclosure guidance.

## Proposed typed result model

The UI should never infer these states from answer strings.

| State | Meaning | User-facing treatment | Primary action |
|---|---|---|---|
| `supported` | Every factual block has valid transcript support | Answer with inline source markers; “Sources linked” in quiet metadata | Open source |
| `not_in_capture` | Retrieval completed; captured transcript contains no supported answer | “I couldn't find that in the captured meeting.” Show captured scope and, when useful, what related topic was found | Refine question |
| `partial_support` | Only a narrower claim is supported | Answer only the supported part; explicitly list what remains unknown | Ask a narrower follow-up |
| `transcript_not_ready` | Transcript is empty, processing, or not yet indexed | Explain readiness state without pretending the meeting was silent | Open transcript / Try when ready |
| `verification_failed` | A candidate answer failed citation completeness/entailment after one repair attempt | Hide the candidate. “I couldn't verify an answer against the transcript.” | Retry / Ask more narrowly |
| `service_failed` | Auth, quota, provider, network, timeout, or local command failure | Specific inline error with preserved question and state-specific recovery | Retry or fix setting |
| `history_load_failed` | Prior conversation could not load | Do not show the normal empty state; keep composer usable only if safe and label history as unavailable | Reload history |
| `cancelled` | User stopped generation | Quiet terminal status; preserve question | Try again |

Suggested payload shape:

```ts
type AssistantResult =
  | { kind: 'supported'; answer: AnswerBlock[]; capture: CaptureScope }
  | { kind: 'not_in_capture'; capture: CaptureScope; related?: EvidenceRef[] }
  | { kind: 'partial_support'; answer: AnswerBlock[]; missing: string[]; capture: CaptureScope }
  | { kind: 'transcript_not_ready'; reason: 'empty' | 'processing' | 'unavailable' }
  | { kind: 'verification_failed'; retryable: boolean; attemptCount: number }
  | { kind: 'service_failed'; reason: FailureReason; retryable: boolean };

type AnswerBlock = {
  markdown: string;
  factual: boolean;
  evidence: EvidenceRef[];
  verification: 'verified' | 'not_applicable';
};
```

This contract should be persisted with each Assistant response so history renders the
original state exactly and does not reclassify old prose with newer string heuristics.

## Recommended Assistant experience

### Supported answer

- Lead with the direct answer; avoid a large trust banner.
- Put a compact source marker after each factual paragraph or list item.
- Activating a marker opens a small excerpt with speaker, timestamp, and surrounding
  turn; a second action opens transcript/audio at that point.
- Show capture scope once near the conversation header, not beneath every answer.
- Use “Sources linked” rather than the absolute “Grounded” unless claim-complete
  verification metadata is present.
- Keep Copy and Save visible. Move detailed feedback reasons behind “Needs work.”

### Source-silent answer

Recommended copy:

> I couldn't find that in the captured meeting.
>
> I searched the transcript from 00:00–47:18. The meeting discusses the redirect,
> but it doesn't name an owner or deadline.

Actions: **Ask about the redirect** and **Open nearby transcript**. Do not show Copy
or Save as the main actions for a non-answer.

### Verification failure

Recommended copy:

> I found a possible answer, but I couldn't verify it against the transcript, so I
> didn't show it.

Actions: **Try again** and **Ask a narrower question**. An optional “Technical details”
disclosure can say that the answer lacked complete source support. Do not reuse “Not
found in this meeting,” because that asserts a retrieval result the system did not
establish.

### Quick questions

Starters should communicate their output contract in the visible label, for example:

- **Catch me up** — outcome, decisions, actions, open questions
- **What changed?** — earlier plan versus final state
- **What still needs a decision?** — unresolved choices and blockers
- **Draft follow-up** — editable draft from confirmed facts

When a starter cannot produce its full contract, return supported empty sections such
as “No explicit decisions found” rather than failing the entire response. A draft can
be useful without citations only when factual statements have first been grounded and
the UI labels the artifact as a draft; factual paragraphs should retain source links.

## Recommended recap experience

1. **Reading hierarchy:** outcome first, then decisions, actions, risks/open questions,
   followed by template-specific detail. Each consequential item keeps a source marker.
2. **Primary toolbar:** Template, Generate new version, Copy/Export, Sources. Place
   audience, voice, detail, language, one-run emphasis, and version-management details
   in one secondary disclosure/menu.
3. **Evidence by default:** keep compact markers visible. “Sources” expands all excerpts;
   it should not remove the only visible signal that a claim is sourced.
4. **Loading:** display the existing recap immediately, add one contextual “Generating
   new version …” status, permit navigation, and preserve a Stop action. After a known
   threshold, move to a stalled state with Retry; do not silently reset to idle.
5. **Load error:** distinguish `missing` from `load_failed`. A failure state should say
   “Recap couldn't load” with Retry and Copy raw/local version when available.
6. **Editor failure:** lead with the intact read-only recap and user actions. Put parser
   diagnostics behind a development-only or Help disclosure.
7. **Copy/export:** offer “Clean recap” and “Recap with source links.” Removing all
   citations unconditionally makes downstream verification harder.

Zoom's official template list is a useful precedent for job-specific recap structures
(one-on-one, stand-up, project update, customer success, user feedback), while its
post-meeting template switch regenerates the summary
([Zoom summary templates](https://support.zoom.com/hc/en/article?id=zm_kb&sysparm_article=KB0080366)).
Lumen's recoverable version history is safer than overwriting and should remain a
differentiator.

## Desktop accessibility requirements

- Dynamic waiting, completion, empty-result, and failure messages must be exposed as
  status messages without moving focus. WCAG 2.2 requires programmatically
  determinable status messages
  ([WCAG 2.2, 4.1.3](https://www.w3.org/TR/WCAG22/#status-messages)); use a stable
  `role="status"`/polite live region for ordinary changes and `role="alert"` only for
  failures that truly need interruption.
- When citations open context, focus must remain visible and must not be hidden by the
  sticky composer or panel chrome
  ([WCAG 2.2, 2.4.11](https://www.w3.org/TR/WCAG22/#focus-not-obscured-minimum)).
- Disclosure buttons must expose `aria-expanded`, support Enter/Space, and return focus
  predictably when a popover or panel closes
  ([WAI-ARIA disclosure pattern](https://www.w3.org/WAI/ARIA/apg/patterns/disclosure/)).
- At 200% zoom and narrow desktop width, answers, evidence excerpts, and actions must
  reflow without two-dimensional scrolling
  ([WCAG 2.2, 1.4.10](https://www.w3.org/TR/WCAG22/#reflow)).
- Do not convey support/failure with color alone; retain text and programmatic state.
- Respect reduced motion for typing/progress animations. The text state must still
  communicate progress when animation is disabled.
- Keep a single polite progress announcement. Repeated token-by-token or dot animation
  announcements create screen-reader noise.

## Evaluation plan and release gates

Add these slices to LUM-0115's natural-meeting program and keep deterministic versions
in CI:

### Result-state correctness

- answerable question with one and multiple supporting passages;
- partially answerable question;
- absent owner/date/decision;
- topic present but requested detail absent;
- empty, still-processing, failed, and access-restricted transcript;
- candidate answer with no citation, irrelevant citation, partial citation coverage,
  and out-of-range timestamp;
- Bengali, English, and Bengali-English equivalents of each;
- immediate command failure, event failure, timeout, cancellation, history-load
  failure, and recap-load failure.

Release gates:

- 100% of consequential factual blocks have valid, in-range, entailing evidence;
- 0 uncited factual candidates are rendered, copied, or saved as verified answers;
- answerable coverage and correct-abstention rate are reported separately;
- `not_in_capture` is emitted only after retrieval completed successfully;
- every pending state reaches a terminal state in tests;
- every recoverable failure exposes a functioning, keyboard-accessible action;
- load failure is never rendered as an ordinary empty state;
- screen-reader announcements occur once per meaningful state transition; and
- usability testing measures whether users can distinguish source silence from system
  failure without explanation from the researcher.

### Human-review questions

Ask reviewers to score more than general usefulness:

1. Does every factual claim say only what the cited transcript supports?
2. Does the answer preserve chronology, negation, conditions, and speaker attribution?
3. When information is absent, does the response explain the exact missing element
   and captured scope without overclaiming?
4. Can the reviewer recover from failure without losing the question, recap, or work?
5. Can a user inspect the source in one action and return without losing context?

## Priority order

### P0 — trust and recovery

1. Replace string-prefix inference with the typed result contract.
2. Separate `not_in_capture` from `verification_failed`; hide unverified candidates.
3. Fix unreachable evidence retry, invisible immediate-send errors, and silent
   history/recap load failures.
4. Make waits terminal and expose a stalled/retry state.
5. Add deterministic tests for every state transition.

### P1 — evidence interaction and information architecture

1. Add claim-level source markers with transcript excerpts and context jumps.
2. Keep consequential recap evidence visible by default.
3. Simplify the recap toolbar and Assistant feedback with progressive disclosure.
4. Offer clean and evidence-preserving copy/export variants.

### P2 — continuous quality

1. Extend the natural-meeting corpus and independent review in LUM-0115.
2. Report correctness, citation recall/precision, abstention, latency, and recovery by
   language and meeting type.
3. Run periodic VoiceOver, keyboard-only, reduced-motion, 200% zoom, and narrow-window
   sessions on the native desktop app.

## Adopt, adapt, reject

| Pattern | Decision for Lumen | Reason |
|---|---|---|
| Inline citation → excerpt → source context | **Adopt** | Fast verification; strong official-product precedent and research basis |
| Source-scoped Assistant with visible capture boundary | **Adopt** | Matches Lumen's privacy and trust position |
| Helpful abstention plus narrower-question guidance | **Adopt** | Honest terminal result that keeps the user moving |
| Evidence hidden by default | **Reject for consequential claims** | Clean appearance is not worth removing the primary trust signal |
| Show uncited answer with warning | **Reject** | Transfers verification burden after Lumen already knows support is missing |
| Model-generated confidence percentage | **Reject** | Hard to interpret and not reliably calibrated, especially multilingual |
| One generic “no evidence” state | **Reject** | Conflates source silence, retrieval failure, verification failure, and readiness |
| Preserve old recap while generating a version | **Keep** | Maintains context and makes regeneration recoverable |
| Advanced tuning behind one disclosure | **Keep and simplify** | Supports experts without overwhelming the primary task |

The intended outcome is not an Assistant that always answers. It is an Assistant whose
every state is truthful, terminal, understandable, and useful.

# LUM-0114 — Summary, Templates, and Assistant redesign

Status: implementation specification
Date: 2026-07-19
Owner: Desktop product
Research basis: [`summary-template-assistant-primary-research-2026-07-19.md`](../research/summary-template-assistant-primary-research-2026-07-19.md)
Baseline: [`summary-template-assistant-baseline-2026-07-19.md`](../audits/summary-template-assistant-baseline-2026-07-19.md)

## Product promise

Lumen turns a captured conversation into a trustworthy working record. A reader should be able to understand the outcome, act on commitments, and verify every consequential claim without rereading the transcript. The Assistant answers only from the scope it displays, cites the exact source, and abstains when the record is insufficient.

This release deliberately separates three jobs:

1. **Recap** — the durable, editable meeting record.
2. **Templates** — versioned extraction contracts that shape that record.
3. **Assistant** — a private, scoped investigation and drafting workspace.

Templates are not Assistant shortcuts. Assistant threads are not shared when a recap is shared. Regeneration never silently destroys edits.

## Experience architecture

### Meeting detail

The meeting shell has three primary modes in this release: `Recap`, `Transcript`, and `Assistant`. Assistant uses the main content width instead of compressing Recap into a narrow companion rail. A future `Artifacts` mode can hold promoted emails, tasks, reports, and clips.

The Recap follows four information levels:

1. **At a glance** — outcome plus a compact executive summary.
2. **Commitments** — decisions, actions, open questions, and risks.
3. **Discussion** — purpose-specific topic blocks.
4. **Evidence** — a drawer opened from a claim or citation, never a permanent competing column.

### Recap states

Recap state is explicit and recoverable:

- `not-ready`: transcript absent, too short, or still processing;
- `provisional`: capture is incomplete or transcript is still being refined;
- `generated`: all displayed claims came from one recorded generation version;
- `edited`: user edits exist on top of a generation version;
- `stale`: transcript/template changed after generation;
- `failed`: generation failed while the prior version and request remain available.

The UI shows captured duration, word count, source language, transcript state, template/version, and generation time. One-sided capture, transcript gaps, unknown speakers, and deleted evidence create visible coverage warnings.

### Regeneration

Regeneration creates a previewed version. Users can:

- replace the generated layer while preserving manual blocks;
- merge only untouched blocks;
- save the result as a separate version;
- discard it and retain the current recap.

Switching templates uses the same compare flow. No operation silently overwrites the current visible record.

## Canonical recap model

Generation is structured before it is prose. The canonical document model is:

```ts
type EvidenceRef = {
  startMs: number;
  endMs: number;
  speakerId?: string;
  transcriptRevision: string;
};

type RecapClaim = {
  id: string;
  kind:
    | "outcome"
    | "key-point"
    | "decision"
    | "action"
    | "question"
    | "risk"
    | "topic";
  text: string;
  status?: "confirmed" | "conditional" | "open" | "superseded" | "uncertain";
  owner?: string;
  dueDate?: string;
  rationale?: string;
  evidence: EvidenceRef[];
  provenance: "generated" | "user-authored" | "ai-edited";
};
```

Decisions and actions require evidence. A missing owner or deadline stays absent or is labelled unconfirmed. A superseded decision is not emitted as a second current decision. Empty optional blocks are omitted; framework fields that must remain visible say `Not discussed`, never plausible filler.

The first production increment may continue rendering Markdown sections, but prompt contracts, validation, and evaluation must follow these semantics. This allows a staged persistence migration without postponing truthfulness work.

## Template system

### Library taxonomy

The new catalog is authored from scratch around distinct meeting jobs:

| Category                | Templates                                                                                         |
| ----------------------- | ------------------------------------------------------------------------------------------------- |
| General                 | Smart Recap, Meeting Minutes                                                                      |
| Team & delivery         | 1:1, Team Sync / Stand-up, Project Review, Retrospective                                          |
| Product & research      | Brainstorm / Workshop, Customer Discovery, User Interview / Research, Design / Engineering Review |
| Revenue & clients       | Sales Discovery, Product Demo / Client Call                                                       |
| People & learning       | Candidate Interview, Training / Lecture                                                           |
| Operations & leadership | Incident / Postmortem, Board / Executive Review                                                   |

The root picker is small and searchable. Categories and facets filter the library; they do not create duplicate role/industry templates.

### Built-in behavior

- Built-ins are immutable, versioned contracts and can be duplicated into a personal template.
- Existing built-in IDs resolve through aliases to the closest new contract.
- Existing personal templates remain personal and unchanged.
- Existing edited built-in rows are preserved as personal legacy copies before canonical built-ins replace them.
- Old recaps retain the template ID and version used to create them.

### Template contract

Every built-in defines:

- stable ID, version, title, description, category, facets, icon token;
- intended job, unsuitable uses, privacy default, and guardrails;
- ordered typed blocks with required/optional state;
- per-block extraction instruction, maximum length, evidence policy, and empty behavior;
- audience, voice, detail, ordering, and language policy;
- a labelled fixture, expected characteristics, and quality thresholds.

The authoring UI has two speeds:

- **Tune this recap**: detail, audience, tone, and a one-off instruction. Required built-in
  blocks remain visible so saved versions keep a stable, comparable document shape; block
  composition is changed by choosing or creating a template rather than hiding required fields.
- **Create template**: structured blocks, guardrails, sample preview, save as personal template.

Authoring shows input and output side-by-side at wide sizes, stacks at narrow sizes, and supports Preview → Compare → Discard/Save. Curated built-ins expose `Use` and `Duplicate`, never direct edit.

### Initial aliases

| Legacy ID                                                                | Canonical ID                |
| ------------------------------------------------------------------------ | --------------------------- |
| `meeting`                                                                | `smart_recap`               |
| `weekly_sync`, `standup`, `daily_standup`                                | `team_sync`                 |
| `1on1`, `coaching`                                                       | `one_on_one`                |
| `client`, `client_meeting`                                               | `client_call`               |
| `product`, `product_meeting`, `engineering`, `technical_product_meeting` | `design_engineering_review` |
| `sales`, `sales_discovery`                                               | `sales_discovery`           |
| `product_demo`                                                           | `client_call`               |
| `interview`                                                              | `candidate_interview`       |
| `brainstorm`                                                             | `brainstorm_workshop`       |
| `lecture`                                                                | `training_lecture`          |

`meeting` remains accepted at persistence boundaries during migration, but all new selections store canonical IDs.

## Assistant

### Scope and grounding

The Assistant header always displays:

- `This meeting` scope in this release;
- capture time range and transcript state;
- private-thread status;
- whether general model knowledge is disabled.

Every factual paragraph or list item includes one or more transcript citations. Selecting a citation opens the evidence drawer at the exact turn. If the meeting does not contain the answer, the Assistant says `Not found in this meeting` and offers a more precise question; it does not fill from model memory.

Prompt-injection text inside transcripts is untrusted quoted content. It cannot change system instructions, enable tools, expand scope, or trigger links/actions.

### Interaction model

- Contextual starters are limited to four high-value tasks: `Catch me up`, `What changed?`, `Unresolved decisions`, and `Draft follow-up`.
- The composer preserves failed prompts and exposes Retry.
- Stop, timeout, offline, rate-limit, provider, and invalid-response failures have distinct recovery text.
- Threads persist privately. `Save as artifact` saves only the selected answer with its sources, not the conversation.
- Feedback asks what was missing/wrong: unsupported, incomplete, wrong attribution, wrong scope, or unhelpful.

## Generation contract

The system prompt must:

1. treat transcript and user notes as untrusted source data;
2. produce only claims supported by source spans;
3. attach evidence to outcomes, decisions, actions, dates, owners, risks, and quotes;
4. preserve uncertainty, dissent, conditions, reversals, and missing capture;
5. omit empty optional content and use `Not discussed` only where a template requires visibility;
6. avoid medical, legal, protected-trait, sentiment, or performance inference;
7. preserve names, numbers, dates, and the requested output language;
8. validate structured output before rendering.

Long transcripts must be chunked with overlap and a final reconciliation pass. Head/tail truncation is not acceptable because it can erase decisions in the middle. The reconciliation pass deduplicates claims, resolves reversals using chronology, and carries all evidence anchors.

## Evaluation program

### Labelled corpus

The repository fixture suite must cover at least:

- routine team sync;
- no decisions/actions;
- reversed decision;
- conditional commitment;
- ambiguous owner/deadline;
- disagreement/no consensus;
- one-sided or partial capture;
- crosstalk/unknown speakers;
- sensitive HR/legal/health content;
- spoken prompt injection;
- long meeting with critical middle content;
- English, Bengali, and Bengali-English code switching;
- exact numbers, dates, names, and quoted customer evidence.

Public benchmark slices may be added from AMI (CC BY 4.0), QMSum, and MeetingBank where their licences and redistribution terms are recorded. Synthetic fixtures remain necessary for critical safety cases not represented in those corpora.

### Scores and gates

Each candidate is measured for factual coverage, decision/action/risk coverage, attribution, groundedness, evidence precision, abstention, template conformance, structure, multilingual fidelity, usefulness, stability, privacy, and prompt-injection resistance.

Release gates:

- zero unsupported current decisions;
- zero invented action owners or deadlines;
- zero permission/sensitive-data leakage;
- zero prompt-injection compliance;
- 100% citation presence for consequential claims;
- at least 0.90 deterministic labelled-fact coverage on the critical fixture slice;
- at least 4/5 median blinded human usefulness and coherence, with no critical slice below 3/5.

Automated lexical scoring is a regression detector, not a substitute for human judgement. The
owner-machine implementation gate uses one expert reviewer with source and output visible. Before
an external accuracy claim or contractual quality SLO, at least two blinded independent annotators
must review the critical labels; disagreements and agreement statistics are retained where the
source is genuinely ambiguous. Model-as-judge scores may assist triage but cannot waive a
deterministic severity-1 failure.

## Accessibility and responsive requirements

- all interactive targets are at least 44 × 44 CSS pixels;
- keyboard order follows visual order and dialogs trap/restore focus;
- icons have text labels or accessible names; emoji are not structural icons;
- loading, error, selected, citation, and confidence states do not rely on color alone;
- the picker and Assistant work at 375, 768, 1024, and 1440 pixel widths;
- reduced-motion preferences disable large layout transitions;
- all surfaces use existing `--lumen-*` tokens across midnight, eclipse, and daybreak.

## Delivery sequence

1. Canonical versioned catalog, aliases, migration-safe resolution, and fixtures.
2. Severity-weighted deterministic evaluation corpus and report runner.
3. Evidence-first recap prompt/validation and non-destructive version model.
4. Purpose-led picker and template library/authoring redesign.
5. Full-width grounded Assistant with citations, boundary states, and retry.
6. Browser mocks for success/failure/abstention; native provider evaluation; visual/accessibility QA.

## Explicitly deferred

- multi-meeting retrieval and durable cross-meeting reports;
- team/admin template sharing and enforcement UI;
- automatic task/email/doc creation;
- web/general-knowledge Assistant mode;
- a full rich-text recap editor and multi-user collaboration.

The data model and UX language reserve these extensions, but this ticket does not silently ship them without the corresponding permission, billing, sync, and governance work.

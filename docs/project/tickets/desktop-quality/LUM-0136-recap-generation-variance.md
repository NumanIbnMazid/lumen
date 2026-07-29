# LUM-0136 — Regenerating a recap silently changes which sections exist

**Status:** Todo  
**Track:** desktop-quality  
**Priority:** P2  
**Owner:** Unassigned  
**Created:** 2026-07-26  
**Updated:** 2026-07-26  
**Issue:** #177
**Related:** LUM-0115, LUM-0125, LUM-0132,
`docs/project/audits/core-feature-all-vendor-hardening-run-2026-07-26.md`

## Problem

Four recaps were generated from the **same frozen transcript**, in the same
session, with the same template, model, and settings. They differed materially:

| Version | Title | At a glance | Discussion | Key timestamps |
| --- | --- | ---: | ---: | ---: |
| 1 | Play ideation: man and two women, plot secrecy discussed | 356 | **0** | 3 |
| 2 | Play concept discussion: man and two women | 380 | 322 | **0** |
| 3 | Play idea and social commentary discussion | 281 | 385 | 3 |
| 4 | Play concept discussion: man and two women; secrecy in plot | 361 | 260 | 5 |

Every title is different. Version 1 produced **no Discussion section at all**
while the other three populated it with 260–385 characters. Version 2 produced
**zero key timestamps** while the others produced three to five.

Meeting content did not change; only the sampling did. A user who regenerates
because the first recap looked thin gets a different document, and a user who
regenerates a good recap can silently lose a whole section. Because a saved
version replaces what they were reading, this reads as the product losing
information.

Generation latency was 34 s, 42 s, and roughly 50 s — each regeneration is a
real cost, so the variance is not free to paper over by regenerating more.

## Goals

- Make the presence of a section depend on the transcript, not on sampling luck.
- Make regeneration a visibly reversible choice rather than a silent replacement.

## Non-goals

- Removing all wording variation between generations.
- Forcing content into sections the transcript cannot support (LUM-0132 already
  guards the opposite failure).
- Changing the recap model or template contract.

## User stories

- As a user regenerating a recap, I want to keep the better version, so I never
  lose a section I had already read.
- As a user, I want a section to be missing only because the meeting had nothing
  for it, not because of a re-roll.

## Scope

### In scope

- Measure section-presence stability across N generations on frozen transcripts
  and report it as a rate, not an impression.
- Evaluate whether temperature, prompt phrasing, or a section-presence
  post-check reduces the variance without pushing the model toward fabrication.
- Confirm the existing version comparison and "Keep new version" flow makes a
  lost section recoverable, and surface it when a regeneration drops a section
  the previous version had.

### Out of scope

- Cross-model comparison, which LUM-0115 owns.

## Implementation plan

- Investigation first. Candidate levers are the sampling temperature used for
  recap, the section hint wording in the manifest contract, and a diff-aware
  regeneration prompt in `SessionRecapTab`.

## Data model / migrations

None expected.

## Acceptance criteria

- [ ] Section-presence stability across repeated generations on a frozen
      transcript is measured and recorded per model.
- [ ] A regeneration that drops a section the previous version had is visible to
      the user before they keep it.
- [ ] Clean controls do not regress into fabricated sections (LUM-0132 rule
      still holds).

## Verification

- [ ] At least five generations per fixture, on at least two fixtures, with
      latency and cost recorded.
- [ ] Existing recap validation and empty-content suites stay green.

## Risks / edge cases

- Pushing for section stability can push the model into inventing content for
  sections the transcript does not support — the exact failure LUM-0132 and
  LUM-0129 guard. Any change must be evaluated against both.
- Lower temperature may reduce variance at the cost of quality; measure both.

## Notes / updates

- 2026-07-26 — Measured during the core-quality run on the registered
  three-reader fixture, Soniox route, terminal WER 0.038, model `gpt-5-nano` via
  the managed gateway. The `Decisions`, `Actions`, and `Risks & open questions`
  sections were correctly empty in all four versions, so the instability is
  specifically in the sections the transcript *can* support.
- 2026-07-26 — This is the concrete, quantified form of the concern the audit
  already recorded ("do not judge a stochastic model on one run"). It is filed
  separately from LUM-0115 because it is a specific user-visible behaviour with
  its own acceptance criteria.

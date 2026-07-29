# LUM-0171 — Recap action items are addressed to diarization tokens instead of people

**Status:** In Progress
**Track:** desktop-quality
**Priority:** P1
**Owner:** Unassigned
**Created:** 2026-07-29
**Updated:** 2026-07-29
**Issue:** #228
**Landed:**
**Related:** `docs/project/handoffs/session7/W26-recap-fabrication.md`,
`docs/project/handoffs/session7/W31-REFUTE-recap.md`,
`docs/project/handoffs/session8/W35-recap-integrity.md`, LUM-0161, LUM-0172, LUM-0173

## Problem

Recap action items are addressed to opaque diarization tokens — `S1`, `S3`, `S4` — as if they
were people. A shipped item reads like `S1 to ping S4/<name> to add the plan input. [MM:SS]`.
The token is a clustering artifact, not a person; the reader cannot act on it, and cannot tell
that the owner is unknown rather than named.

**Measured on the owner's complete local corpus** (179 summaries, 892 sections, 410 action
items, all on transcript-bearing meetings; independently re-derived this round from a
scratchpad copy that includes the WAL — W26/W31 worked from a copy without it and saw
181/899/426):

| measure | value |
|---|---|
| action items containing a bare `S<n>` token anywhere in the text | **57/410 = 13.9 % [10.9, 17.6]** |
| summaries carrying at least one such item | **19/179 = 10.6 %** |
| items containing **any** `[A-Z]<n>`-shaped token | 60/410 = 14.6 % [11.5, 18.4] |
| items whose **owner slot itself** is the token | 43/60 |

This reproduces W31's corrected headline (57/410 = 13.9 % [10.9, 17.6]) to the digit with an
independent implementation.

### Why this must be a shape guard, not a speaker-label cross-check

The intuitive fix — "reject the token if it is not a real speaker in this meeting" — silently
passes a third of the population. Of the **64 distinct (item, token) pairs**, **21 (32.8 %
[22.6, 45.0]) correspond to no `speaker.label` row in that meeting at all.** W31 established
this with counterexamples: meetings whose entire label space is `L1…L19`, with no `S`-shaped
label anywhere, nonetheless ship items owned by `S5`; another with `L1…L13` plus a single `S5`
ships items owned by `S1`, `S2`, `S3`.

Model invention is therefore **proven present**, not hypothetical. "Is this a real speaker?" is
the wrong question, because a third of the time the answer is *no* and the item is still wrong.
The right question is "is this a diarization token instead of a human name?", which is decidable
from the output alone.

### Why bare-token matching is insufficient

A guard that splits on whitespace and compares whole tokens against `^S\d+$` **misses 17 of the
57 affected items (29.8 %)** — every one where the token only ever appears in colon or slash
form. Occurrence census across the 57 items: **44 bare, 13 colon (`S1:`), 9 slash (`S4/…`,
`…/S1`)**. The guard must use non-alphanumeric boundaries, not whitespace tokenisation.

### The label space is wider than `S<n>`

145 distinct `speaker.label` values exist in the corpus, in four families: **`A` (66 labels),
`S` (50), `L` (19), `M` (2)**, plus 7 bare-digit labels. A guard hard-coded to `S` would be
correct for today's dominant vendor and wrong for the others. Tokens observed in shipped action
items include `A1`, `A3`, `A4` alongside the `S` family.

### The existing guard is inert on this surface

`validate_recap_identity_certainty` (`apps/desktop/src-tauri/src/assemblyai_gateway_recap.rs:998-1015`)
matches only the substrings `unidentified speaker` / `unknown speaker`, and only in `title` and
`session_list_title`. **0 of 410 action items contain either string**, so the guard never fires
here. `json_contract.md` forbids promoting these labels in prose, but nothing verifies it.

## Goals

- No recap ships an action item that addresses a diarization token as if it were a person.
- When the model does it anyway, the user sees that the owner is unknown — loudly, not silently.
- The guard is decided by output shape, so it holds when the token corresponds to no speaker.

## Non-goals

- Resolving *who* the token actually is. That is attribution work (LUM-0161), not output integrity.
- Deciding whether a given token was leaked from the prompt or invented by the model. Undecidable
  offline for the 43 pairs where an `S`-shaped label does exist; decided (invention) for the 21
  where none does.
- Changing diarization labels themselves, or the transcript surface.

## User stories

- As a meeting owner, I want every action item to name a person or say plainly that the owner is
  unknown, so that I never chase a commitment attributed to a label that is not a human.

## Scope

### In scope

- A shape guard on recap output that detects `[A-Z]\d{1,3}` diarization tokens in `action_items[]`
  under bare, colon and slash forms.
- One bounded repair attempt through the existing repair loop.
- If the repair still returns tokens: degrade the item to an unassigned action and surface a
  visible degradation notice, rather than discarding the whole recap.

### Out of scope

- Applying the same guard to section `content` prose. Measured separately; not this ticket.
- Any change to `speaker` rows or clustering.

## Implementation plan

- `apps/desktop/src-tauri/src/assemblyai_gateway_recap.rs` — add
  `RecapValidationClass::ActionSpeakerToken` with its repair instruction; add the shape guard and
  the degrade transformation; run it beside `validate_recap_identity_certainty` (before the
  builtin-contract branch) so the custom-template path is covered too (LUM-0167).
- `apps/desktop/src-tauri/src/assemblyai_gateway_recap.rs` — carry a degradation notice out on
  `GatewayRecapOut`.
- `apps/desktop/src-tauri/src/post_meeting.rs:425` — write that notice into
  `summary.fallback_notice` instead of the hard-coded `None`.

## Data model / migrations

None. `summary.fallback_notice` already exists in the local schema, the Turso bootstrap schema,
both sync directions, and is already rendered by the UI
(`apps/desktop/src/components/SessionRecapTab.tsx:1572-1583`) as a warning banner. It is
currently written exactly once, as `None`.

## Decision — what the guard does when it fires

**Repair once, then degrade. Never hard-fail the recap on this class alone.**

Rejected alternatives and why:

- **Hard reject** (the behaviour every other validation class gets). Worst case is unbounded:
  10.6 % of recaps carry at least one affected item, so if the bounded repair does not fix them
  the user loses the entire recap. **The repair success rate is not measurable offline** — it
  needs a live gateway round-trip — so a design whose worst case depends on that unknown is the
  wrong bet. Every other hard-failing class is structural (schema, template shape); this one is
  localised to individual items.
- **Silent strip.** Removes the false attribution but also removes the evidence that anything
  was wrong. Fails the "loud over silent" bar.

Degrade transformation: replace each diarization-shaped token with the literal `Unassigned`,
leaving the rest of the item byte-identical. It never invents an owner — notably it does **not**
promote the parenthetical in the `TOKEN (Name):` shape (5 of 60 items) to a real owner, because
that parenthetical is model-emitted and unverified. Any real name already in the item survives.

## Acceptance criteria

- [ ] A recap whose `action_items[]` contain `S1`, `S1:`, `S4/…` or `…/S1` is detected, in all
      three forms.
- [ ] Detection is by output shape and fires when the token matches no speaker row in the meeting.
- [ ] Detection covers `A`, `L`, `M` and `S` families, not `S` alone.
- [ ] The first detection triggers exactly one bounded repair attempt.
- [ ] If the repair still returns tokens, the recap still persists, with tokens replaced and
      `summary.fallback_notice` set.
- [ ] The notice renders in the recap tab.
- [ ] A recap with no diarization tokens is byte-identical to today's output and sets no notice.
- [ ] Legitimate `[A-Z]<n>` strings that are not owners are not mangled where distinguishable;
      any residual false-positive rate is measured and stated, not assumed to be zero.

## Verification

- [ ] `cargo test` — read the `test result:` line, not the exit code.
- [ ] Replay the 57 real affected action items through the guard offline and confirm the
      detected count and the degraded rendering.
- [ ] Confirm the 21 pairs that match no speaker row are detected (the case a label cross-check
      would miss).
- [ ] Native replay of at least one real meeting through the real recap path.

## Risks / edge cases

- **False positives.** `S3`, `A1`, `L2` are also real strings in technical prose (object storage,
  cache levels, paper sizes). Measured on this corpus, but the corpus is one owner's meetings;
  the rate on other domains is unknown. Mitigation: the guard degrades rather than deletes, so a
  false positive costs one mangled owner slot, not a lost recap.
- **Vendor label drift.** A future vendor emitting `SPEAKER_00` or `Speaker 1` would not match
  `[A-Z]\d{1,3}`. Stated as a known gap rather than pre-solved.
- **Repair loop interaction.** Only one repair attempt exists and other classes share it; a
  recap failing two classes gets one attempt total. Unchanged by this ticket.

## Notes / updates

- 2026-07-29 — Filed from W35. Headline reproduced independently: 57/410 = 13.9 % [10.9, 17.6];
  21/64 = 32.8 % of (item, token) pairs match no speaker row. Corrects W21 F11 in passing:
  `fallback_notice` **is** rendered by the UI at `SessionRecapTab.tsx:1572-1583`; it is written,
  not read, that is dead.

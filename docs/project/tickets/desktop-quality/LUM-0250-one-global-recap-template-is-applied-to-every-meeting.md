# LUM-0250 — One global recap template is applied to every meeting

**Status:** Todo
**Track:** desktop-quality
**Priority:** P2
**Type:** feature
**Owner:** Numan Ibn Mazid
**Created:** 2026-08-27
**Updated:** 2026-08-27
**Issue:** #315
**Related:** LUM-0249

## What happens

Asked for as *"Smart Recap Template — automatically generate template and summary based on the
meeting content"*.

The templates are already here. `ipc/recap_prompt.rs` ships ten built-in guidance documents —
meeting, interview, lecture, standup, brainstorm, 1on1, client, product, sales, engineering — and
`useSettings.tsx` supports user-authored ones as `custom:<id>`.

What is missing is the *choosing*. `summaryTemplate` is a **single global setting**, picked once in
Settings and applied to every meeting afterwards. A standup, a customer call and a lecture all get
whichever one template the user last selected. The templates exist to differ, and the product never
lets them.

## What "fixed" means

1. Each meeting's recap uses a template chosen from **that meeting's own content**, not from a
   global preference.
2. The user can see which template was chosen and why, and can change it and regenerate. An
   automatic choice the user cannot override is worse than a manual one.
3. The existing global setting still works as the explicit choice for anyone who wants one template
   always — automatic selection is a default, not a removal.
4. Custom templates are selectable by the classifier too, or it is stated plainly that they are not
   and why.

## The part that needs real care

**A classifier that is wrong is worse than no classifier**, because a lecture rendered as a standup
reads as a broken summary rather than a wrong setting. Before this ships, the selection needs to be
measured on real transcripts, not asserted:

- What is the accuracy on the meetings actually in this database, per class?
- What does it do with a meeting that is genuinely two things, or twenty seconds long, or silent?
- What does it fall back to when it is unsure, and is "unsure" even representable? A confidence
  floor that drops to the generic `meeting` template is likely better than a confident wrong pick.

Decide the mechanism on evidence, not preference: a cheap keyword/structure heuristic over the
transcript may beat an LLM call on latency, cost and predictability, or may not. Measure both before
choosing. Note that `session_chat_ai.rs` and the recap path already have model plumbing to reuse.

## Evidence required

A held-out set of real meetings with the correct template labelled by hand, and a reported
per-class accuracy — plus the behaviour on the degenerate cases above. A number, not a claim.

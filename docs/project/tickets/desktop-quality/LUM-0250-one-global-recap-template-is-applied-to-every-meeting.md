# LUM-0250 — One global recap template is applied to every meeting

**Status:** In Review
**Track:** desktop-quality
**Priority:** P2
**Type:** feature
**Owner:** Numan Ibn Mazid
**Created:** 2026-08-27
**Updated:** 2026-08-27
**Landed:** commit d580d8ea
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

## What shipped, and what is still unproven

`recap_template_selection.rs` scores the transcript against distinctive phrases per template and
returns a `TemplateChoice` carrying the slug, a reason, and `from_content` — so a guess is never
presented as a finding. It is resolved in `post_meeting.rs` at the single point every recap path
reaches, which is also the first point the transcript exists.

Three refusals are deliberate, and each has a test:

- **Under 120 words → generic recap.** A twenty-second recording is not a lecture whatever words are
  in it.
- **No clear winner → generic recap.** A meeting that is genuinely half standup and half sales call
  scores both, fails the 1.5x margin, and gets the generic template. That is the right answer, not
  a failure to classify.
- **Repetition is not evidence.** Scoring counts *distinct* phrases, not occurrences. The first
  implementation counted occurrences and the test caught it: forty repeats of the single weak word
  "idea" classified a meeting as a brainstorm workshop. Saying one thing loudly is one piece of
  evidence, not forty.

A fourth test asserts the reason string never contains transcript content, since it is logged.

**Opt-in, not default.** Selection runs only when `summaryTemplate` is `auto`, offered in Settings
as "Choose automatically per meeting". Nobody's existing summaries change until they ask.

### The gap that keeps this out of "Done"

**Per-class accuracy on real meetings has not been measured.** There is no labelled corpus here, and
the ticket asks for a number rather than a claim. The tests above prove the refusals behave and that
clear-cut cases land, which is what makes it safe to *offer* — not enough to make it the default.

To close it: hand-label the template for a set of real meetings, run the selector over their
transcripts, and report per-class accuracy plus the false-positive rate on the generic class. Only
then is making `auto` the default defensible.

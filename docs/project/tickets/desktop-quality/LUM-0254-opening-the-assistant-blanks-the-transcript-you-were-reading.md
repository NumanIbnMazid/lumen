# LUM-0254 — Opening the assistant blanks the transcript you were reading

**Status:** In Review
**Track:** desktop-quality
**Priority:** P1
**Type:** bug
**Owner:** Numan Ibn Mazid
**Created:** 2026-08-28
**Updated:** 2026-08-28
**Landed:** commit b5907dfa
**Issue:** #321
**Related:** LUM-0092, LUM-0114

## What happens

Reported as *"ai assistant blocks the whole page content, need something unique design like modal or
something else"*.

Pressing the assistant toggle did not open a panel beside the transcript — it evicted it. The
assistant wrapper carried `flex-1` **inside** the content column, and five separate conditions
(`activeTab === 'transcript' && !showAssistant && !assistantAnimOut`, and the same for notes, audio,
video, plus a `hidden` class and `aria-hidden` on the recap) unmounted or hid every tab body while
it was open. So you could not ask a question about the thing you were looking at.

Two leftovers show this used to be a rail: the layout row still said `gap-0`, and there was still an
`{/* end main tab content */}` comment for a column that no longer had a sibling.

## Why not a modal

The request named a modal. A modal does not solve the stated problem: a centred dialog hides the
transcript **exactly as thoroughly** as the takeover does, and the complaint is precisely that the
content disappears. The only presentation that lets you read and ask at the same time is one that
occupies part of the width rather than all of it.

So: a 380px side rail, with the content column keeping the rest. Below 640px there is no room for
two columns, so it stays the full-bleed overlay it already was there — that behaviour was already
in the class list and is preserved unchanged.

## The second bug this fixes

`SessionAssistant` sized itself for a full page: `max-w-6xl`, and `sm:`/`lg:` padding and grid
breakpoints. Those fire off **viewport** width, so in a 380px rail on a wide monitor they would lay
a narrow column out as if it were the page — two-column cards inside 380px, and 40px of padding on
each side of it. Those three are now container queries (`@container`, `@md:`, `@2xl:`, `@lg:`), so
they respond to the rail rather than the window. Tailwind v4 has container queries built in; no
dependency was added.

## Evidence

- Typecheck and lint clean; full TypeScript suite 1786 passed, with only the 16 pre-existing
  speaker capture-replay failures that skip in a clean checkout.
- Structure verified in the file: the content column keeps `flex-1`, the rail is `shrink-0` at a
  fixed width, the row has a real `gap-4` again, and no tab body references `showAssistant`.

## Test debt, stated rather than hidden

There is still **no `SessionDetail` page test in this repository**, and this change did not add one.
The page pulls in playback, recap, transcript, notes and video tabs plus routing, so a render test
is real work rather than a quick assertion, and doing it badly would be worse than not doing it.

What that test should cover when it is written: a tab body stays mounted with the assistant open;
clicking a tab while the assistant is open shows that tab; Escape closes the rail and returns focus
to the toolbar toggle. Until then the guard against this regressing is the structure above and this
ticket.

Two related things this ticket deliberately did **not** touch:

- The composer draft is still lost when the rail closes (`SessionAssistant.tsx`), as it was before.
- There are roughly ten hand-rolled focus-trap/Escape/portal blocks across the app that should be
  one shared overlay primitive. Extracting it is its own piece of work, and bundling it here would
  have hidden a layout fix inside a refactor.

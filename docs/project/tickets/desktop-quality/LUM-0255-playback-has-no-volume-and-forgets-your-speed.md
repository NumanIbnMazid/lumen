# LUM-0255 — Playback has no volume, and forgets your speed

**Status:** Done
**Track:** desktop-quality
**Priority:** P2
**Type:** bug
**Owner:** Numan Ibn Mazid
**Created:** 2026-08-28
**Updated:** 2026-12-28
**Landed:** commit 5a433ab7
**Issue:** #322
**Related:** LUM-0254

## What happens

Asked for as *"Redesign audio player. Also introduce volume control."*

There was no volume control and no mute. Searching the whole app for `.volume`, `.muted`,
`setVolume`, `GainNode` and `AudioContext` returned four hits, every one of them about muting the
**microphone during capture** — nothing anywhere touched playback output. The only way to change how
loud a recording played was the operating system.

And the speed picker forgot itself. `playbackRate` was `useState(1)`, so every time the playback tab
unmounted — which is every time you look at the transcript and come back — the speed you chose
reset to 1x.

## The mechanism

Both are the same mistake in different clothes: volume, mute and speed describe **how this person
listens**, not which recording is playing, so holding them in component state ties them to the
lifetime of the wrong thing.

`playbackPreferences.ts` holds all three, remembered per viewer. The player is a plain headless
`<audio>` element, so applying them is two properties.

## Decisions worth knowing

- **An empty stored value is unset, not silence.** `Number('')` is `0`, so the first version started
  the player muted with nothing to explain why. A test caught it. A deliberate `0` is still kept —
  those are different states.
- **Mute is held separately from volume** rather than folded into a gain of zero, so unmuting gives
  back the level you chose instead of leaving you to hunt for it.
- **Dragging the slider above zero lifts mute.** Moving a level you cannot hear is a control that
  appears broken.
- **Only a speed the picker offers is honoured**, on the way in and out, so a corrupt value cannot
  put playback at a rate no control can undo.
- **The icon distinguishes muted from turned-all-the-way-down.** They sound identical and mean
  different things.

## Evidence

- Twelve tests on the preferences, covering the round trips, every unusable stored value, clamping,
  the deliberate zero, and a webview where storage throws.
- Full TypeScript suite 1798 passed, with only the 16 pre-existing speaker capture-replay failures
  that skip in a clean checkout. Typecheck and lint clean.

## What "redesign" did NOT cover

The request said redesign, and this is a capability fix rather than a visual one. The player is
still ~950 lines inline in `SessionDetail.tsx` with no component of its own, which is the thing that
makes it hard to change. Extracting it is worth doing and is deliberately not bundled here — a
layout refactor hidden inside a volume fix would make both harder to review and to revert.

## Closed, 2026-12-28

The owner asked for finished issues to be reviewed and closed. The 12 playback preference tests pass in hosted CI. Moving the player into its own component was out of scope. PR Checks run 52356613213 passed on the PR #596 tree, which is identical to commit ff01fb5d on `main`.

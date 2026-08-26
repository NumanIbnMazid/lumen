# LUM-0213 — Edit saved and live transcripts inline

**Status:** Ready
**Issue:** #275
**Track:** desktop-quality
**Priority:** P1
**Type:** feature
**Owner:** Unassigned
**Created:** 2026-08-11
**Updated:** 2026-08-11
**Related:** LUM-0191 (stable row identity), LUM-0208 (speaker correction scope), LUM-0217
(downstream transcript truth)

## Problem

Users cannot correct transcript wording where they are reading it. This is especially limiting
during a live meeting, when a name or phrase is visibly wrong and later provider revisions can keep
replacing the text. Saved transcripts need the same inline correction flow.

An edit cannot overwrite raw provider data. Lumen still needs the original evidence for attribution,
reconnect reconciliation, quality scoring, and recovery.

## Goals

- Let users edit transcript text inline in live and saved views.
- Keep user text as a durable layer over immutable provider/turn evidence.
- Preserve edits across provider revisions, healing, reconnects, snapshots, exports, and recaps.

## Non-goals

- Collaborative multi-user editing or comments.
- Editing audio, word timestamps, provider payloads, or acoustic evidence.
- Replacing speaker correction.

## Scope

### In scope

- A shared edit model keyed by meeting and immutable turn/line key.
- Edit, save, cancel, undo, keyboard, screen-reader, error, and offline persistence flows.
- A conflict policy for partials, finals, reconnects, snapshots, and speaker/name corrections.
- Saved transcript, Home/live, Overlay, and Pulse parity where editing is appropriate.
- Search, export, recap, and reload integration through LUM-0217.

### Out of scope

- Rich-text formatting and collaborative server-side merge UI.

## Implementation plan

1. Add a persisted user-edit record separate from raw segment text, with an OCC-style revision and
   immutable turn key.
2. Project effective display text without changing timing, owner, or provider evidence.
3. Add an accessible inline editor to semantic paragraph line controls.
4. Keep user text authoritative while retaining conflicting raw revisions non-destructively.
5. Wire reload/reconnect/downstream readers and all-vendor normalized replays.

## Acceptance criteria

- [ ] Pointer and keyboard users can enter edit mode, save, cancel, and undo live or saved text.
- [ ] Saving never changes immutable key, timing, canonical owner, or raw provider text.
- [ ] A provider partial/final, heal, snapshot, or reconnect cannot silently overwrite an edit.
- [ ] A genuine conflict is retained without duplicating or moving the edited row.
- [ ] Reload, search, export, and recap use the same effective text.
- [ ] Meeting switches and reused line keys cannot leak edits.
- [ ] Controls are named, ordered, focus-safe, at least 24×24 CSS px, and usable at 400% zoom in
  daybreak and a dark theme.
- [ ] Speechmatics, Soniox, and ElevenLabs normalized schedules pass.

## Verification

- [ ] Model/database tests for persistence, conflict, undo, and meeting isolation.
- [ ] React tests for live/saved editing, focus, keyboard, names, and provider races.
- [ ] Cross-vendor partial/final/reconnect permutations.
- [ ] Desktop/Rust type, format, privacy, and downstream LUM-0217 contracts.
- [ ] Browser and disposable-root native accessibility replay.

## Risks / edge cases

- Editing a growing partial needs a clear boundary; new provider words must not enter user text
  invisibly.
- Undo targets the user layer, not stale speaker/timing state.

## Owner review / decision

Before implementation, confirm whether live editing freezes the displayed line or shows a conflict
when provider text continues. Recommendation: keep user text visible and retain newer raw evidence
for a non-destructive review state.

## Notes / updates

- 2026-08-11 — Skills selected: `ai-regression-testing` for provider/edit ordering and
  `accessibility` for inline semantics, focus, keyboard order, sizing, and zoom.
- 2026-08-11 — Added at the owner's request for both saved and live inline editing.

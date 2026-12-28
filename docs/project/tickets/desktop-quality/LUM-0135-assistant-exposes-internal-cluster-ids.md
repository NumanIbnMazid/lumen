# LUM-0135 — Assistant shows users internal speaker cluster ids

**Status:** In Progress (demoted from In Review by the 2026-08-19 tracker audit: no commit implementing it is reachable from the integration branch, which this repository's status guard requires before In Review)
**Track:** desktop-quality
**Priority:** P2
**Owner:** Unassigned
**Created:** 2026-07-26
**Updated:** 2026-08-19
**Issue:** #176
**Related:** LUM-0115, LUM-0128, LUM-0129,
`docs/project/audits/core-feature-all-vendor-hardening-run-2026-07-26.md`

## Problem

Asked "Who are the speakers in this meeting? List them by name.", the Assistant
answered:

> The speakers' identities were not captured in this meeting [00:00-00:44]. They
> are referred to as Unidentified speaker (A1), Unidentified speaker (A2), and
> Unidentified speaker (A3) [00:00-00:44].

`A1`, `A2`, `A3` are internal acoustic cluster ids. They appear nowhere else in
the product: the transcript rail, the session header, and the recap all number
the same three people **Speaker 1 / 2 / 3**. A user is shown a token they cannot
map to anything they can see, and an implementation detail leaks into a
user-facing answer.

The abstention itself is correct — the Assistant properly refused to name
anyone. Only the identifier is wrong.

This is adjacent to but distinct from LUM-0128, which removed *provisional*
cluster labels. Durable-but-unnamed speakers still carried their raw label,
because `assistant_speaker_label` formatted `Unidentified speaker ({label})`
straight from `speaker.label`. The recap path solved the same problem correctly
in `post_meeting.rs::recap_safe_speaker_labels`, which assigns a stable ordinal
and comments that a recap should never see the implementation label — the
Assistant path was simply never brought in line.

## Goals

- Never show an internal cluster id in an Assistant answer.
- Number durable anonymous speakers consistently with the rest of the product.
- Keep distinct durable speakers distinguishable, and keep provisional
  fragments unnumbered.

## Non-goals

- Naming unidentified speakers.
- Changing abstention or citation behaviour.

## User stories

- As a user asking who said something, I want the answer to use the same speaker
  names I can see in the transcript, so I can follow it.

## Scope

### In scope

- Replace the per-speaker label helper with an ordinal-assigning map over the
  whole speaker set, mirroring the recap path.
- Apply it to both the live snapshot and the ended-session transcript context.

### Out of scope

- Frontend speaker chrome, which already numbers correctly.

## Implementation plan

- `apps/desktop/src-tauri/src/session_chat_ai.rs` — replace
  `assistant_speaker_label(&SpeakerRow)` with
  `assistant_speaker_labels(&[SpeakerRow]) -> HashMap<&str, String>`; read the
  meeting's speakers once in `build_transcript_context` instead of a per-segment
  `get_speaker` cache, because ordinals are only stable when every durable
  speaker is numbered together.

## Data model / migrations

None.

## Acceptance criteria

- [x] A durable-but-unnamed speaker renders as `Unidentified speaker N`, never
      with its cluster id.
- [x] Ordinals are assigned across durable anonymous speakers only, in row
      order, matching `recap_safe_speaker_labels`.
- [x] Provisional speakers stay unnumbered `Unidentified speaker`.
- [x] Named speakers (manual or voice-library) keep their name.
- [x] No internal cluster id appears in any rendered label.

## Verification

- [x] `session_chat_ai` focused suite passes.
- [x] Full desktop Rust suite passes.
- [x] A rebuilt native Assistant probe answers the same question without a
      cluster id.

## Risks / edge cases

- Ordinals shift if the speaker row order changes between calls; both the live
  and ended paths now derive them from one ordered read, and the recap path uses
  the same rule, so the two surfaces agree.
- A meeting with many durable anonymous speakers produces high ordinals; that is
  still preferable to an unmappable cluster id.

## Notes / updates

- 2026-07-26 — Found by a native Assistant probe during the core-quality run.
  The same probe confirmed the surrounding behaviour is sound: a supported
  question answered with citations in 6 s, an absent topic returned exactly
  `Not found in this meeting.`, and an owner/deadline question correctly
  reported that no date was stated rather than inventing one.
- 2026-07-26 — Fixed and verified natively. With the rebuilt bundle the same
  question answers: *"The speakers in this meeting were not identified by name.
  The transcript only lists them as 'Unidentified speaker 1', 'Unidentified
  speaker 2', and 'Unidentified speaker 3' [00:00-00:44]."* — correct ordinals,
  no cluster ids, abstention preserved. Focused `session_chat_ai` suite 17/17;
  full Rust 793 passed / 10 ignored / zero failed.
- 2026-07-26 — **Testing lesson worth keeping.** The first two post-fix probes
  still returned `A1/A2/A3` even though the rebuilt binary provably no longer
  contains the old format string. The Assistant keeps up to 20 prior turns as
  multi-turn context, so the model was echoing its own pre-fix answers. Verifying
  a context-layer change requires clearing the chat thread first; otherwise a
  correct fix looks broken. This is expected behaviour, not a defect.
- 2026-07-26 — Restart persistence was incidentally confirmed in the same run:
  after quitting and relaunching against the same isolated root, Home listed the
  session with the correct title, `3 voices`, and `1:12` duration, and the
  Assistant thread history reloaded intact.

## Status audit — 2026-08-19

- Status corrected from `In Review` to `In Progress`. `main` sits at `1b01946` and has not moved
  since 2026-07-25; no commit implementing this ticket is reachable from it, so there is nothing
  for a reviewer to review and `scripts/check-ticket-status.mjs` would refuse the claim. The work
  itself was not re-scoped — only the status was made checkable.

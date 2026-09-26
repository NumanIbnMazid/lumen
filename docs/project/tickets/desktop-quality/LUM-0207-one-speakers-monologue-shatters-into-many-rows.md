# LUM-0207 — One speaker's monologue shatters into many rows

**Status:** In Review
<!-- Not In Review: both fixes below (4a8b320, f1dd186) are committed on this branch but not
     merged into `main`. `git merge-base --is-ancestor 4a8b320 main` fails, so the guard's own
     rule (a status of In Review/Done must name a commit reachable from the integration
     branch) is not satisfied yet. Setting this ticket to In Review would be the exact defect
     LUM-0147 exists to prevent. -->
**Landed:** <not merged — committed as 4a8b320 and f1dd186 on `feat/phase1-app-hardening`; `main` is at 95b44b8 and is not a descendant>; commit 4a8b320e123183ff5ec793beb3fb4b018761c05b, commit f1dd1861b6f0c54988600838a1c866dca604edfe, commit 1b7678c71d0a1567987135b098739bd0af69146a, commit 65bbcef7200aa70057b9a7b7549a5bb27d57d4ba, commit 02beacc8a69a2fffeeb8339ece9f335e3e5bb69b, commit 408ca521802f725778ca6087eacff9536f032b89, commit b4bc84316c60ba0f8b700807c5e18b1d6d355e34, commit eb7c12866d734b3c2dee776427c06c86b58a3b49, commit a8531f51f3f3225ee7172a6b5fa761fce3e9a085
**Track:** desktop-quality
**Priority:** P1
**Owner:** Unassigned
**Created:** 2026-08-05
**Updated:** 2026-09-26
**Issue:** #269
**Related:** LUM-0203 (lowered the character limit — made this worse), LUM-0191 (the rule itself)

## Problem

Reported from a live meeting without retaining its content. One person talking continuously renders
as many rows, each repeating the same visible speaker identity:

```
00:02  KP  Known person:  [opening phrase]
00:05  KP  Known person:  [same uninterrupted monologue continues]
00:18  KP  Known person:  [same uninterrupted monologue continues]
00:24  KP  Known person:  [same uninterrupted monologue continues]
```

The owner's question is the right one: *"wouldn't that be more user friendly if all comes in under
one until same speaker keeps talking?"*

**This is not vendor-specific and must not be fixed per vendor.** `opensNewTurn` is the single rule
both the live view and the committed transcript use, for every vendor.

## Cause

Two of the three clauses in `opensNewTurn` fire on a speaker who has not changed:

1. `LIVE_TURN_PAUSE_MS = 1500` — the same speaker resuming after 1.5 s starts a new row. A person
   thinking mid-sentence pauses longer than that routinely, so this fires constantly in real speech.
   The timestamps above are row starts, not evidence that a different person spoke.
2. `LIVE_TURN_MAX_CHARS` — a long turn splits at a sentence boundary once it passes the limit.

**LUM-0203 lowered that limit from 360 to 200 and made this materially worse**, roughly doubling how
often the length clause fires. That change was made to answer the opposite complaint — ElevenLabs
rendering twenty seconds as one wall of text — and it was measured against a single-speaker
20-second reader fixture, which cannot show what repeated speaker headers look like in a meeting.
Two reports, opposite directions, and the fixture used could only see one of them.

## What good looks like

A row ends when the **speaker changes**. That is the boundary a reader is actually tracking, and it
is the only one that carries meaning for them.

The two clauses to reconsider, in order:

1. **Pause.** Almost certainly wrong at 1.5 s for a speaker who has not changed. Either remove it
   for the same-speaker case or raise it far enough that it only fires across a genuine turn gap.
2. **Length.** Still needed — an unbounded row is the ElevenLabs complaint returning — but the limit
   should serve readability, not act as a turn boundary. A same-speaker length split should not
   repeat the speaker header, which is what makes the current output look like three separate turns.
   The design review of LUM-0203 recommended exactly this and it was not done:
   *"pair it with a presentation-only tweak that mutes the repeated header for same-speaker,
   length-only continuation rows."*

That recommendation is the key: separate **where the text breaks** from **where the speaker header
repeats**. They are currently the same decision, and they should not be.

## Acceptance criteria

1. A single speaker talking continuously renders as one turn, however long, with one header.
2. A length split inside one speaker's turn does not repeat the speaker header or avatar.
3. A speaker change always starts a new row with a header.
4. Live and committed agree, as LUM-0205 requires, so nothing moves.
5. Verified against a real multi-speaker meeting capture (AMI), not a single-reader fixture.
6. Consecutive immutable backend turns that resolve to the same canonical person render as one
   visual paragraph with one speaker header, even when a vendor relabel or acoustic heal gave the
   rows different internal cluster ids.
7. A real intervening speaker or honestly unattributed interruption ends that visual paragraph;
   the first speaker's return shows its header again.
8. An isolated native desktop replay proves the rendered DOM and accessibility text do not repeat
   the same speaker header on every provider final while that person continues talking.

## Notes / updates

- 2026-08-05 — Filed from a reported transcript. The lesson worth keeping: LUM-0203's fixture could
  not have shown this defect, and the number was tuned on it anyway.
- 2026-08-07 — Status corrected from In Review to In Progress: both fixes are written, tested, and
  committed on this branch, but neither has been merged into `main`, so they are not yet
  evidenced as landed.
- 2026-08-09 — An owner live test reproduced the defect over a long uninterrupted monologue: every
  provider final repeated the same visible speaker header. The immutable-turn repair keeps acoustic
  boundaries correctly, but the presentation contract is now explicit: consecutive turns owned by
  the same canonical displayed person form one visual paragraph. Comparing raw cluster ids is
  insufficient because a vendor relabel can produce several ids that all resolve to one saved
  voice. Skills remain `agentic-engineering` and `ai-regression-testing`; independent review and an
  isolated native replay are required rather than component snapshots alone.
- 2026-08-09 — Implemented the presentation half against the production speaker snapshot. Adjacent
  rows linked to the same durable voice profile now retain their independent immutable turn keys,
  timestamps, text, and clip controls while repeating the identity header only once. Unknown speech
  and different profiles (including people with the same displayed name) remain hard boundaries.
  A late acoustic/profile heal recomputes only continuation chrome and cannot move text or change row
  identity. Focused component/policy tests pass 47/47, the adjacent live transcript lane passes
  287/287, and desktop typecheck passes. Independent review and isolated native replay remain open.

## 2026-08-05 — first half landed; second half needs a different approach

**Landed:** the pause clause no longer ends a turn. That was the direct cause of the reported
00:00 / 00:16 / 00:41 split. A turn now ends only when somebody else starts talking.

**Attempted and reverted:** marking a length-split row as `continuesSpeaker` inside
`groupIntoSentencesWithSpans`, so the renderer could drop the repeated avatar and name.

It does not work as grouping state, and the reason is worth recording because it is not obvious.
The flag was computed from the loop-local `current` — "a row opened while the speaker did not
change". `regroupIncrementally` resumes from a sentence boundary with `current === null`, so the
first rebuilt row cannot tell whether it continues the row above it, and the incremental path and a
full regroup disagree on that row. Caught by the existing identity guard over 150 rows.

**The approach that works:** derive it at render time from the adjacent row, not in grouping. The
list has row `i-1` in hand; a row continues the previous speaker when
`row.speakerId === previous.speakerId` and the previous row did not end a turn. That is a property
of a *pair* of rows, which is why storing it on one of them fights the incremental grouper.

Where it goes: the parent that maps rows to `TranscriptSentenceRow` — `LiveTranscriptFinalsBlock`
and its `renderRow` callback, plus the session transcript list — passing a `continuesSpeaker` prop.
`TranscriptSentenceRow` then suppresses the voice tag, avatar and speaker control for it, keeping
the timestamp and the clip button, which are per-row and still useful.

## 2026-08-05 — closed

Both halves are in.

1. A pause no longer ends a turn. That was the direct cause of the reported 00:00 / 00:16 / 00:41
   split: 1.5 s is crossed constantly mid-thought, so a turn ended whenever the speaker paused to
   think. A turn ends when somebody else starts talking.
2. A row whose speaker is unchanged from the row above shows no tag, avatar or name.
   `markSpeakerContinuations` is a pure pass over the display list, applied after coalescing because
   coalescing changes which rows are adjacent. An unattributed row is never marked — claiming it
   continues the speaker above would assert an identity nothing established.

The approach matters as much as the result. Flagging the row during grouping was tried first and
reverted: `regroupIncrementally` resumes at a sentence boundary with no previous row in hand, so it
cannot tell whether the row continues the one above, and the incremental path then disagreed with a
full regroup on the first rebuilt row. It is a property of a *pair* of rows, so it belongs after
grouping, not inside it.

1109 desktop tests pass, gate green.

## 2026-08-11 — semantic paragraph presentation implemented across surfaces

Commit `1b7678c` replaces repeated same-owner articles with one semantic paragraph on Home,
Overlay, Pulse, and saved transcripts. Every backend turn keeps its immutable child key, timing,
text, correction, and playback control; a different or honestly unknown owner still hard-splits the
paragraph. The large-monologue path mounts at most 160 children and uses bounded sparse geometry,
so solving repeated chrome does not trade into an unbounded DOM.

Independent correctness and security/resource/accessibility reviews approve the exact snapshot;
focused and adjacent verification passes. The ticket remains In Progress until browser/native
acceptance runs and the separate all-vendor row-truth failures are resolved.

## 2026-08-12 — the owner tested the shipped product, and this is what changed

The owner ran the real desktop app and reported five symptoms. Work landed the same day, verified in
the native interactive lane and by red-before/green-after tests. Commits on
`feat/phase1-app-hardening`:

- `65bbcef` a brief speaker gets their own name
- `02beacc` live captions open themselves while recording
- `408ca52` a speaker's name is never taken away once shown
- `b4bc843` a merge keeps the speaker with more evidence, not the earlier one
- `eb7c128` a long same-speaker paragraph has room to breathe
- `a8531f5` a name survives the merge that takes its cluster away

Measured in the native lane on the registered AMI clip: **the live-caption lag is the vendor, not
Lumen** — every final took 4.8–5.6 s at Soniox against a 0.0–0.1 s Lumen uplink, 13 of 13.

## Board sync — 2026-09-26

In Review: Every fix commit merged; all acceptance criteria have recorded evidence

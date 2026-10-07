# LUM-0305 — A short reply like "Yes." is given to the person who said it

**Status:** Deferred
**Issue:** #457
**Created:** 2026-09-30
**Updated:** 2026-10-07
**Landed:**
**Owner:** Numan Ibn Mazid
**Track:** desktop-quality
**Priority:** P1
**Type:** bug
**Related:** LUM-0299, LUM-0287

## Problem

Short replies stay "Unknown speaker", during the meeting and in the saved transcript. People say
"Yes.", "Go ahead.", "Thank you." all through a real meeting, and each one becomes its own
paragraph headed "Unknown speaker". This is likely a large part of the owner's 2026-09-29 report of
"a lot of unknown speakers".

Measured on 2026-09-30:

- **Native run** (real app, the synthetic five-voice meeting as the microphone, managed Soniox,
  nobody enrolled). Every line that got a name got the right one: 27 of 27. The 5 lines left
  unnamed were all short replies: "Yes.", "One moment.", "Go ahead.", "Correct." and "Thank you.",
  said by four different people. The speech service gave them timings of 60–180 ms, far shorter
  than the words themselves.
- **Offline evaluator** (135 legs). 4.7–5.9% of lines are never named on the real AMI meeting with
  ElevenLabs and Soniox, and 5.0% on the held-out fixture. In three dumped legs, 8 of the 9
  never-named lines end as `row_no_voiced_audio`: rows of 61–599 ms.

Why: the live row attributor measures a row's voice only inside the row's own time span. It needs
4,400 voiced samples (about 0.28 s) before it can embed a row at all
(`row_attribution::MIN_VOICED_SAMPLES`). A reply stamped as 60 ms never gets there. The only other
way to name it is the neighbour fill (`NEIGHBOUR_FILL_GAP_MS`), which needs the rows on both sides
to agree. A reply between two different people never qualifies.

## Goals

- A short reply is named for the person who said it when the audio around it says who that is.
- A reply that cannot be told apart stays unnamed. Never a wrong name: the owner has said twice
  that a wrong name is worse than no name.

## Scope

### In scope

- Measuring a too-short row over the speech around it (the gap to its neighbours, never into
  them), in the live attributor and in the saved meeting's re-derivation, which share
  `row_attribution`.
- Letting such a row be *recognised* as a speaker who already exists (stage 2's bars), never
  *founding* a new speaker from it.
- An evaluator measurement (off/on) and unit tests that pin the reach and its bounds.

### Out of scope

- Changing the vendors' timings.
- Hiding or restyling unnamed lines in the UI (a separate decision).
- Founding a new person from short replies alone (LUM-0299's rules stand).

## Plan

1. Measure where never-named rows come from across the offline legs (reason, length, gap to the
   neighbours).
2. Give a row with too little voiced audio a wider measuring window: the silence and speech around
   it, up to its neighbours minus a guard. Embed that only when it reaches `MIN_VOICED_SAMPLES`.
   Mark it as reach-measured, so it can only join an established speaker.
3. Sweep the reach and the guard on the 135 legs and the in-domain legs, off/on. Choose the
   setting with the most named replies and no increase in wrong-name time.
4. Unit tests: a reply between two different people joins the right one; the window never covers
   a neighbour's row; a reply that still has too little voice stays unnamed; a reach-measured row
   never founds a speaker.
5. Native replay on the synthetic five-voice meeting.

## Acceptance criteria

1. On the offline legs, never-named rows fall by at least half, and wrong-name time does not rise
   on any family of legs (AMI on three vendors, held-out clean and degraded, LibriSpeech shapes).
2. In a native replay of the synthetic five-voice meeting, the short replies get their true
   speaker or stay unnamed. None gets someone else's name.
3. Unit tests fail when the reach is removed, when the guard is removed, or when a reach-measured
   row is allowed to found a speaker.

## Verification

Evaluator off/on tables (in this ticket); `cargo test --bins -- speaker_engine
speaker_rederivation`; `cargo clippy -- -D warnings`; `pnpm ci:parity --commit <sha>`; native
replay; independent review.

## Notes

2026-09-30 — Opened from the native live check of every open PR (run journal
`.plumbline/runs/20260908-speaker-provider-continuity/journal.md`, "native live recording with every
open PR"). Capabilities: no skill in this session's catalog fits Rust speaker-engine work, so none
was loaded. Measurement uses the committed evaluator (`speaker_engine::live_rows::eval`). An
independent reviewer agent (general-purpose, Opus, no sub-agents) will review the change.

2026-09-30 — First approach measured and not shipped. A row too short or too quiet to embed was
measured over the silence around it (reach 500 ms each side, guard 150 ms from other rows) and could
only be recognised as a speaker the meeting already had. Offline, 146 legs (the 135 library legs
plus 11 with no library), off → on, on the stack of every open fix:

| Family | Never-named rows | Wrong-name time (mean) |
|---|---|---|
| AMI ElevenLabs (10 legs) | 29 → 9 | 17.08% → 17.57% |
| AMI Soniox (10 legs) | 40 → 20 | 19.58% → 20.27% |
| AMI Speechmatics, held-out, LibriSpeech shapes (126 legs) | 64 → 64 | unchanged |

Row by row on the real AMI meeting (Soniox and ElevenLabs, no library): one reply newly named
correctly, four newly named wrongly, and one reply the neighbour fill had named correctly turned
wrong. The wrong names won at high scores (z 4.7–6.6; the correct one scored 5.6): in a real
meeting a "yeah" overlaps or abuts somebody else's speech, and that louder voice dominates the
widened window. A stricter bar cannot separate them, so this fails the owner's rule that a wrong
name is worse than no name. The code stays on a local branch
(`experiment/lum-0305-reach-around`, not pushed).

Next options, each to be measured before choosing:

- **Precise re-timing.** Find the reply's own voiced burst with a voice-activity check, and refuse
  any window that holds a second voice or abuts one.
- **The vendor's own label.** Use the vendor's speaker label on the reply as corroboration.
- **Presentation (an owner decision).** Show a short unnamed reply compactly, instead of as its own
  "Unknown speaker" paragraph. This changes how uncertainty looks.

2026-10-07: Second approach measured and not shipped: the local turn model's reading of the reply's
own moment. In a live test of the real app on a whole public meeting (AMI ES2004a, current main), 6.3%
of speech sat in 299 unnamed lines shorter than 0.5 s, the class this ticket covers (another 7.3% was
lines under small groups the speaker floor holds back on purpose, LUM-0318).

- **The idea:** the turn model already listens to every 10 s stretch (LUM-0303, LUM-0320). When it
  hears a reply's own moment as one speaker, with no second voice, and that speaker also holds named
  lines in the same stretch, the reply could take their name. It never founds a speaker, and any
  disagreement leaves the reply unnamed. Lab branch `spike/lum-0305-turn-replies`, not pushed.
- **Measured** on the app's own recordings of three whole public meetings (ES2004a twice, ES2002a,
  TS3004a), share of speech under a wrong speaker at Stop, today to variant:

| Variant | ES2004a | ES2004a (2nd capture) | ES2002a | TS3004a |
|---|---|---|---|---|
| Any reading | 15.72% to 16.60% | 14.29% to 15.28% | 13.61% to 14.15% | 9.35% to 10.08% |
| At least two readings | 15.72% to 16.12% | 14.29% to 14.72% | 13.61% to 13.91% | 9.35% to 9.44% |
| One voice 1 s on each side | 15.72% to 16.22% | 14.29% to 14.73% | 13.61% to 13.88% | 9.35% to 9.56% |
| Differs from both neighbours, one voice 0.5 s each side | 15.72% to 15.72% | 14.29% to 14.30% | 13.61% to 13.65% | 9.35% to 9.35% |

  The first variant cut unlabelled speech by a third or more (ES2004a 6.01% to 3.60%), but every
  variant that names enough to matter adds wrong names on every meeting, and the strictest one names
  almost nothing (under 0.1 points).
- **Why:** of 140 replies the first variant newly named on ES2004a, 66 were right, 57 fell where the
  named person and someone else spoke at once (the scorer counts the other person's share as wrong),
  and 14 went to someone who was not speaking, most within a second of that person's own turn. A
  short "yeah" from one person inside another's long turn sounds, to the turn model, like the long
  talker, so the reply would take the talker's name.
- **Next:** the remaining option is the speech service's own speaker label on the reply as
  corroboration (LUM-0232's path). The compact display of an unnamed short reply already ships
  (LUM-0307). Whether to keep this ticket open until then is the owner's call.

2026-10-07: Third option measured: the speech service's own speaker label. Deferred.

- **What the app has today:** it asks Soniox for speaker labels in every session. The labels reach
  the live transcript's turn tracking (a new label starts a new turn) but not the speaker engine,
  which is LUM-0232's ground. ElevenLabs sends no labels.
- **Measured at no cost** on every recorded capture of the public AMI ES2004a stretch from 12:00 to
  14:00 (four people: two talk about 54 s each, one 25 s, one 7 s). Each label was matched to the
  person it covers most on lines of a second or more, and every line under half a second was then
  scored by that match:
  - Soniox (own key, managed, faster endpointing; 11 captures): always 2 labels for the 4 people,
    each mixing several of them. Short lines were mostly wrong, for example 21 wrong and 2 right
    (8 more right among people speaking at once) on a managed run.
  - Speechmatics: 3 labels; short lines 112 wrong, 42 right, 26 right among people speaking at once.
- **Limit:** these sessions are two minutes long. A service's labels might separate people better
  over a whole meeting; that would need paid whole-meeting runs that record the labels, which were
  not made.
- **Deferred** (decided under the owner's unattended delegation, reversible). All three options this
  ticket named are now measured, and none names short replies without adding wrong names, which
  the owner ranks worse than no name. What already helps: an unnamed short reply is shown compactly
  with a "?" mark (LUM-0307). Reconsider when a new source can tell who said a short reply, for
  example a speech service whose labels separate the people over a whole meeting, or a change in
  how replies are stamped.

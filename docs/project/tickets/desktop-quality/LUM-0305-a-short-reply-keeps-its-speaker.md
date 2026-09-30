# LUM-0305 — A short reply like "Yes." is given to the person who said it

**Status:** In Progress
**Issue:** #457
**Created:** 2026-09-30
**Updated:** 2026-09-30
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

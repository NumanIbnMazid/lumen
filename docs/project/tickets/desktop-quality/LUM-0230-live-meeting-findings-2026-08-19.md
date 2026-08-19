# LUM-0230 — The eight live-meeting findings, and where each one lives

**Status:** In Progress
**Issue:** #292
**Track:** desktop-quality
**Priority:** P1
**Type:** bug
**Owner:** Unassigned
**Created:** 2026-08-19
**Updated:** 2026-08-19
**Related:** LUM-0192, LUM-0214, LUM-0215, LUM-0223, LUM-0225, LUM-0227, LUM-0228, LUM-0229

## Why this exists

The owner tested a live meeting and reported eight findings in one message. They do not map one
to one onto tickets: two share a root cause, two were closed by measurement rather than fixed,
one is not fixable here at all, and three were already owned by existing tickets. Without an
index, the next person has to re-derive that mapping from a long session transcript.

This ticket is that index. It holds no scope of its own. Every finding's real home is linked, and
this file should be updated or closed as those move — not worked on directly.

## The eight findings

### 1. Sentences break across two or more lines — **partly fixed, rest localised**

Two separate causes, and they were confused for each other for most of this work.

- A word split mid-word across a row boundary: **fixed**. The ledger no longer mints a boundary
  inside a word (LUM-0227).
- The speaker's name reprinted mid-thought: **not fixed**. Caused by an unattributed row
  interrupting a same-speaker run, which ends the paragraph. Fixing it means attributing that
  row, not suppressing the header — suppressing prints somebody's name over words that are not
  provably theirs. See LUM-0192.

### 2. Slow connection lags — **closed, cause is not where it was thought to be**

Not an unbounded queue and not the 4 s uplink ring. Soniox holds ≈4.1 s of provisional context
before a stable final, and the ring is capped at 4 s *precisely so it is not the dominant term*.
A reader dropping it to 1 s would shed audio on every jitter and still wait ≈4.1 s. The change
was implemented, the suite refused it, and it is reverted. Anything that moves this has to act on
when a **provisional** caption is shown. LUM-0214.

One real defect fell out: the stated default said 2.0 s while the transport ran at 4.0 s. Fixed.

### 3. One speaker's words in another's row — **localised to membership, not fixed**

The interjections are *absorbed into* a neighbouring speaker's row, not given a row that is then
mislabelled. So this is the turn ledger's reuse decision, not any naming or repair step. A
proposed fix to the naming repair was traced and withdrawn for exactly that reason. LUM-0223.

### 4. Words broken with spaces, and one misheard word — **half fixed, half not fixable**

- The stray `,` and `;` on copy: **fixed** (LUM-0227).
- `lik e` — the rejoin machinery is built, tested and switched **off**, because no adapter can yet
  say whether a fragment continues a word. A shape probe now emits the one measurement that would
  let Soniox answer; it needs one live session. LUM-0227.
- "sponsor" heard as "support" is vendor mis-recognition. Nothing in this repository can fix it,
  and it should not be left on a board implying otherwise.

### 5. Change the speaker for a whole section — **fixed**

The block header is now a control; one action moves every line under it. LUM-0228. A defect
introduced by that fix — a spared bystander losing their voiceprint to the correction target —
was found in review and fixed in the same ticket.

### 6. A short word printed twice — **closed, fix reverted**

Three hypotheses tested and refuted. Zero-width finals are a per-final timing gap, and
`normalize_provider_ms` moves an untimed `(0, 0)` off zero, so "a real instant" cannot be
distinguished from "no timing". A fix was shipped and reverted when a test showed it dropped
genuinely distinct speech. Recognising a true retransmission needs vendor message identity, which
no adapter carries. LUM-0229.

### 7. Faster live transcription and speaker detection — **partly fixed**

The speaker-detection half is addressed: rows the adjacency repair can name now resolve **during**
the meeting rather than at stop, where they previously sat unattributed for up to 117 of 120
seconds (LUM-0192). The transcription half is finding 2 above, and the answer there is that
Lumen's own buffer is not the dominant term.

### 8. "Unknown speaker" rows, and a wrong "Speaker N" — **long tail fixed, trade exposed**

The long tail is fixed: see finding 7. What the measurement then exposed matters more — the engine
reaches zero unknown rows partly by folding short turns into whoever is speaking around them,
which is finding 3. Trading one reported defect for the other is not progress, and the end-state
metric scores it as an improvement because it counts unknowns and not wrong names. LUM-0192.

## What the next person should know before starting

- **The measurement loop is free and fast.** `scripts/build-meeting-evidence-capture.sh` replays
  captured finals through today's Rust engine with no vendor key and no network;
  `LUMEN_CAPTURE_DIR` points the scorers at the result. The committed captures score an engine
  from weeks ago, so the suite could not see improvements *or* regressions until this existed.
- **Do not spend vendor money on new captures.** The free lane predates the question asking
  whether to build one.
- **The scorer names the failure mode.** "got a row of its own, and that row carries no speaker
  id" versus "absorbed into a row whose majority is D" are different defects with different fixes.
  Read which one it printed before choosing where to work.
- **Two metrics disagree on purpose.** End-of-meeting counts and frame-by-frame dwell measure
  different things, and a row that ends up correct after two minutes of `Unknown speaker` passes
  the first and fails the reader.

## Out of scope

Everything. This file is an index. Work belongs in the linked tickets.

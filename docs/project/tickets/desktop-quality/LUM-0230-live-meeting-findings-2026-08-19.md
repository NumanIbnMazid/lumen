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


## Final measured state — 2026-08-19

Re-verified at the end of the session, with numbers rather than recollection.

| # | finding | state | evidence |
| --- | --- | --- | --- |
| 1 | sentences break across lines | **part fixed** | mid-word row boundary fixed; the reprinted name is downstream of 3 |
| 2 | slow-connection lag | **closed** | the vendor holds ≈4.1 s of context; our 4 s ring is capped so as not to exceed it |
| 3 | words in another speaker's row | **traced, not fixed** | the segmenter hands the floor back ~1.8 s early; seven routes eliminated |
| 4 | broken words / misheard word | **part fixed** | clipboard fixed; rejoin built and switched off pending one vendor fact |
| 5 | change speaker for a whole section | **fixed** | 62 tests across four surfaces, re-run at session end |
| 6 | short word printed twice | **closed** | fix shipped then reverted — it dropped genuinely distinct speech |
| 7 | faster transcription and speaker detection | **part fixed** | speaker half measured: 13,471 → 467 unknown row-frames |
| 8 | "Unknown speaker" / wrong Speaker N | **largely fixed** | worst row 116.6 s → 13.7 s; the remainder is the 3-vs-8 trade below |

### The one thing to read before touching this again

**Findings 3 and 8 are two ends of one trade, not two bugs.** On the labelled slice, ElevenLabs
leaves the interjection at 96.27–98.96 s unattributed *because* naming it from its neighbours
would put one speaker's words under another's name. That is why ElevenLabs reports
`mislabelledRows=0` while still carrying `Unknown speaker` rows.

Removing the remaining unknown rows reintroduces the wrong-name defect. The owner has already
chosen which way to err — keep it visibly unattributed — and the engine executes that choice.

### What is genuinely still open

- **4's second half.** Needs one live Soniox session's `token whitespace shape` log line. Every
  other route to that fact was checked and closed.
- **3's residue.** Diarization accuracy during overlapping speech. Not a rule in this repository.
- **2 and 7's transcription half.** Bounded by the vendor's own provisional-context window.

### Tracker

198 Project items at zero drift, verified field by field. Four tickets that had no Project item at
all — including LUM-0223 at P0, which owns finding 3 — were found and added. A LUM-0211 id
collision and a blocker pointing at a closed PR were both corrected.

### 2026-08-21 — finding 1's reprinted-header half: bounded groundwork, not yet a reader-visible fix

Both halves measured against the fresh acceptance captures and written up in full in LUM-0192
("the reprinted-header rule, bounded to the backend's own envelope, after independent review"),
because that is where this exact mechanism has been tracked all along. Independent review found
two high-severity problems with the first pass at this and both are fixed in the same LUM-0192
entry; read it before this pointer, not instead of it.

- The header reprint itself — the same speaker's name printed again after an honestly-unattributed
  interjection — is a real display-layer defect, distinct from finding 3/8's naming trade. The rule
  that addresses it (`markSpeakerContinuations`, `apps/desktop/src/lib/transcript.ts`) is now
  bounded to the identical envelope the backend already applies to this inference
  (`FINALIZE_ADJACENCY_GAP_MS` / `FINALIZE_MAX_UNATTRIBUTED_RUN_MS`), after review traced the
  unbounded version bridging the flagship 96.27–98.96 s contradicted interjection. **It is not yet
  a reader-visible fix.** No production surface renders the flag it computes today —
  `projectTranscriptParagraphs`, which is what a reader actually sees, decides the header count
  from `canonicalSpeakerOwnerKey` alone. This lands as tested, bounded groundwork; the
  paragraph-lane change that would make a reader see it is the named follow-up.
- A second, related assertion — `folds every unattributed fragment into the turn it belongs to`
  — was read and confirmed to be asking for the *naming* half of finding 3/8's trade (the assertion
  tests `speakerId === null` literally, so no membership-only signal can satisfy it), not a
  membership fix, on capture rows checked directly. It is left red, on purpose, with the reasoning
  written down rather than the test loosened.

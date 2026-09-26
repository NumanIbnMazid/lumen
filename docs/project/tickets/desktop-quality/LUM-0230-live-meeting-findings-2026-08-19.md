# LUM-0230 — The eight live-meeting findings, and where each one lives

**Status:** Todo
**Issue:** #292
**Track:** desktop-quality
**Priority:** P1
**Type:** bug
**Owner:** Unassigned
**Created:** 2026-08-19
**Updated:** 2026-09-26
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

### 2026-08-22 — the two scorer-semantics questions this file's own findings raised are now decided

Full write-up and before/after numbers:
`.plumbline/runs/20260819-vendor-diarization-and-transcript-readability/findings/scorer-semantics.md`.
This entry is self-contained because the matching LUM-0192 companion note (where both prior
sections above point) could not be added in the same change — another unit's edits to that
ticket file were uncommitted in the same shared tree at the time this landed; that note is
left for whoever lands next on LUM-0192, or a follow-up.

**Decision 1 — the mislabel tie-break floor** (`mislabel-trace.md`'s finding: 4 of 5
"mislabelled" rows on Speechmatics/ElevenLabs were a vendor final straddling two people's
words, credited by a 1:1 midpoint tie the scorer's `majority()` breaks alphabetically, not an
engine defect). `meetingRowTruth.test.ts`'s
`never prints one person's name on another person's row` now floors a row's disagreement with
its engine label at `MIN_MINORITY_WORDS` (2), the same floor this file already applies to a
row's minorities — a tie or one-word margin is reported on an always-printed "vendor-mixed
rows" line instead of asserted on. Red-proofed against the archived
`speechmatics-meeting-e0efb17e9c734f1b8000a5876d598996-*.json` capture (the exact morning
capture the trace analysed, still in `.qa-fixtures/live-sequence/`): the one real engine
mislabel (35.4-37.5s, margin 6) still trips; the three tie rows (margin 1 each) do not. On the
current (later) capture the real defect is already gone — a separate engine fix landed on this
branch in the meantime — so speechmatics/elevenlabs both go from 3/1 old-rule mislabels to 0,
all reclassified as vendor-mixed.

**Decision 2 — header counting** (this ticket's own `display-grouping`/
`reviewer-display-grouping` findings: `monologueSpans` counted every honestly-unattributed
interruption row toward `headers`, so one named speaker plus N interjections scored `1 + N`
and could never go green by any honest display rule; separately, review finding 6 found a
literal `span.headers === 0` the old `> 1` check could never see). Both fixed: `headers` now
counts only a **named** re-assertion of the span's own speaker; an unattributed row increments
a separate, always-printed `unattributedInterruptions` count instead. A second assertion fails
loudly on `namedRows > 0 && headers === 0` (a real, identifiable speaker whose name is never
printed anywhere in the span), with its own message. Measured: all 7 of ElevenLabs's prior
`> 1` violations were solely inflated by exactly one unattributed row each and are now
correctly 0; the new zero-headers check newly catches 2 speechmatics / 4 soniox / 1
elevenlabs spans that were invisible before. Traced each: the 2 speechmatics and 1 elevenlabs
cases are arguably downstream of, respectively, Decision 1's tie boundary and the already-
reviewed unattributed-interjection bridge working as designed; the 4 soniox cases are the
exact shape review finding 6 named (same truth speaker, same raw cluster, a real pause over
the 500ms turn gap, no time bound on that specific continuation rule). Implemented literally
as specified rather than narrowed — see the findings file for the full trace and the open
question of whether the tie-adjacent and cross-speaker-bridge sub-cases should get their own
floor.

**Decision 3** — the folds assertion in `meetingCaptionQuality.test.ts` is untouched, as
instructed; still red, on purpose, for the reason already on record.

### 2026-08-22 (follow-up) — the three zero-headers sub-cases resolved: chain-level check plus a real display fix

Two changes closed the open question above. **Scorer-side:** the zero-headers check now walks
the full continuation chain backward (`chainHasHeader`, `meetingRowTruth.test.ts`), not just the
current span — a span bridging in from a *previous* span that was already headed is not
"nobody's name is ever printed," the reader saw it at the top of the same joined paragraph.
**Production-side:** `continuesCanonicalSpeaker`'s direct-adjacency path in `transcript.ts` had
no time bound at all; a new `MAX_DIRECT_CONTINUATION_GAP_MS` (8s, researched against this
codebase's own `MIN_SUSTAINED_LOCAL_SPEECH_MS`/`DEFAULT_LOCAL_CONTEXT_ADVANCE_MS` constants, not
the too-narrow `FINALIZE_ADJACENCY_GAP_MS`) now reopens the header after a genuinely long real
pause. Red-proofed with a synthetic 10s-vs-2s pair (`speakerContinuation.test.ts`), independent
of whether it moves today's captures.

Result on today's captures: zero-header failures on `prints one speaker header per continuous
same-speaker turn` went from 2 speechmatics / 4 soniox / 1 elevenlabs to **0 on all three
vendors** — the chain-walk alone accounts for all seven (every real gap involved turned out
short enough that the pause bound doesn't change its own continuation status; the bound is
independently justified and red-proofed, not measured against today's numbers). Full write-up:
`.plumbline/runs/20260819-vendor-diarization-and-transcript-readability/findings/scorer-semantics.md`.

## 2026-08-22 — decided: what the reader sees when two people talk at once

The owner delegated this decision ("take the decision by yourself doing proper research"). It was
researched against shipping products and captioning standards before being taken; the full
citation trail is in the run's `findings/decision-overlap-rendering.md`.

**The rule.** Each speaker's words go on their own row, ordered by when that speaker started. A row
never carries two people's words. An interjection is its own short row under the interjector's
name; the interrupted speaker resumes on the next row under their own name, and that reprinted
name is *correct* after a real interjection — it is a defect only around a same-voice attribution
hole, which the bounded continuation rule in `transcript.ts` already covers. When the evidence
cannot name the interjector, the row stays **Unknown speaker**. No merged row, no `[crosstalk]`
marker, no synthesised text: every row's words come from a vendor final, and a final that mixes
two speakers keeps its majority owner because it is indivisible.

**Why this and not "inline but visibly marked".** That option puts one person's words inside
another person's paragraph — the absorption the owner reported, with a badge on it.

**What the evidence said.** No surveyed product renders simultaneous speech: Otter and Descript
document merging as a limitation, Zoom and Teams attribute by participant stream and take turns.
Every standard that addresses it agrees on one labelled unit per speaker in time order — DCMP
("caption each speaker at different timecodes"), W3C MAUR CC-6/CC-21, Rev ("transcribe them
separately"), GoTranscript ("[UNKNOWN SPEAKER]" over a guess), 47 CFR 79.1(j). The diarization
references (AMI, DIHARD III, pyannote 3.1) score overlapped speech per speaker with no collar,
which is what `time_weighted_der` already does here.

**The engine consequence**, tracked separately: overlap frames may be credited to the interjector
as a *secondary* owner, never changing any frame's primary owner, and a credit may only inherit or
match an existing voice — never originate one and never teach a centroid. That asymmetry is what
the three earlier crediting attempts (46% / 58% / 55% attribution precision) lacked: they let a
narrow credit re-own a whole wide final. A precision gate governs the naming half: if newly named
finals are not right at least 18 times in 20 against AMI truth, the naming stays off while the
engine-side credit still ships.

## Board sync — 2026-09-26

Todo: Nobody is working on this now, so it moves out of In Progress. An index plus one settled decision, not an independently fixable bug; its role is now served by LUM-0287 and LUM-0291; 5+ weeks stale

# LUM-0223 — One relabel rule, not two, and turn boundaries that hold on every vendor

**Status:** In Progress
**Issue:** #285
**Track:** desktop-quality
**Priority:** P0
**Type:** bug
**Owner:** Unassigned
**Created:** 2026-08-13
**Updated:** 2026-08-20
**Related:** LUM-0191 (live captions must not reflow), LUM-0192 (short turns never get a
speaker), LUM-0202 (attribution arriving late moves words to another line), LUM-0205 (live
words appear under unknown speaker then move), LUM-0206 (a new speaker's opening words stay
unknown), LUM-0207 (one speaker's monologue shatters into many rows), LUM-0208 (correcting one
speaker row relabels its neighbours), LUM-0221 (ElevenLabs rows with no speaker render as
somebody), LUM-0222 (tests alternate pass and fail on an identical tree)

## Problem

The owner reported the same two transcript defects four times over two days. Three rounds of
fixes were landed and the report did not change. This ticket exists because the reason it did
not change is structural, not a matter of tuning.

### What the owner sees

A 93-second meeting rendered as one speaker's block. Inside it, at 01:09:

> a short interjection inside the host's turn

That line belongs to a second participant. The app showed it under the right name and then
moved it under the meeting host's name while the owner was reading it.

Measured on the reported capture, on a binary linked one minute before it that
contained every fix in the tree at that moment:

| speaker | rows owned |
| --- | --- |
| the meeting host | 28 |
| the interrupting speaker | **0** |

The interjection row carries the host's speaker id and
`speaker_update_reason = local_first_relabel`. That reason string is only reachable when a name
already visible to a reader is replaced, so the owner's account — right first, wrong after — is
exactly what the stored data says happened.

Application log for the same run:

```
acoustic-first cluster 'A1' created
first cluster recognised against an enrolled profile
acoustic-first cluster 'A2' created
second cluster recognised against an enrolled profile
```

That cluster was created roughly 72 s into the capture — inside that row's
own span. The engine hears the second speaker, embeds them, recognises them against an
enrolled voice profile, names them, and then gives away the only row they ever owned.

### Why three rounds of fixes did not change it

**The relabel rule is implemented twice and only one copy was guarded.**

1. `live_transcript_buffer.rs` `attribute_segments_to_local_speakers_in_range` — carries the
   guards added this week: a veto when the visible name is still observed inside the row, and a
   coverage comparison against the incumbent.
2. `live_transcript_buffer.rs`, the bounded boundary planner — its own max-overlap winner
   selection, its own hysteresis, its own `LOCAL_FIRST_RELABEL` write. **No guards at all.**

Path 2 is production code: the embedding worker's main loop calls
`commit_soniox_boundary_plan` for every `WorkerInput::BoundaryPlan`
(`speaker_engine/embedding_worker.rs:971-1020`). Every protection added this week sits on the
other path.

Path 2 is a zero-allocation, fixed-operation implementation with contracts asserted by
`sealed_boundary_commit_is_zero_allocation_and_fixed_operation_bounded`, so the guards cannot
simply be copied across. That constraint is why the duplication existed in the first place, and
it is the real work of this ticket.

### The second defect, and what it cost

The owner also reported one sentence rendered as two rows. That was a same-day regression:
a commit the same afternoon replaced the ledger's mixed acoustic arm predicate with
`!active.has_committed_final && …`, which is false at the ordinary opening of every turn,
because the acoustic window has not run when a turn's first words commit. It landed on a
mechanism argument with no measurement — **no test in this repository counts rows per continuous
same-speaker turn** — and shipped into the build the owner recorded on 43 minutes later.

That defect is now fixed and the owner has confirmed it on their own recording:

```
before   00:03  "one sentence spoken without a pause"
         00:06  "the second half of the same sentence"
after    00:00  "one sentence spoken without a pause"
```

### Vendor reach

The turn-ledger arm for "the acoustic owner disappears" still requires a provider token on both
sides. ElevenLabs never sends one (`transcription/elevenlabs.rs:1442`), so that arm is dead
there and a row splits unconditionally whenever attribution lapses mid-turn. The row fix
therefore does not reach that vendor at all.

## Scope

- One relabel rule with one implementation, called by both writers, inside the bounded planner's
  allocation and operation contract.
- Turn-boundary behaviour correct on all three vendors: speechmatics, soniox, elevenlabs.
- The missing instrument: rows per continuous same-speaker turn, as a gate.
- A cross-path equivalence gate, so the two writers cannot drift apart again.
- The frontend bulk speaker-reassignment control, with the confirmation and announcement it
  currently lacks.
- Two cwd-relative assertions in `TranscriptParagraph.test.tsx` that report phantom failures.

### Out of scope

- Re-deriving speaker identity for meetings already recorded. Tracked separately; see
  "Known gap" below.
- Merging to `main`. Hosted CI cannot run (billing), so any merge is owner-authorized under
  `.rules/blocked-verification.mdc`.

## Acceptance criteria

1. On a fresh recording of the reported audio, the interrupting speaker owns the row at
   the interjection, and no named speaker ends the meeting owning zero rows.
2. One person speaking continuously renders as one row on speechmatics, soniox and elevenlabs.
   A genuine speaker change opens a new row on all three.
3. Both relabel writers reach the same decision on the same evidence, asserted by a test.
4. A gate counts rows per continuous same-speaker turn and fails if a monologue fragments.
5. Every new behaviour has a test that was demonstrated to fail before the change.
6. Full local gates pass, with pre-existing failures named as pre-existing.

## Verification plan

Hosted CI is billing-blocked — runs complete as failed in seconds and the API returns 404 for
their logs. Under `.rules/blocked-verification.mdc` the evidence obligation moves to recorded
local runs:

- `cargo test --bin lumen live_transcript_buffer`, `cargo test`, `cargo fmt --check`,
  `cargo clippy --all-targets`
- `pnpm exec vitest run` from both the repository root and `apps/desktop`
- `pnpm verify`, then `pnpm ci:parity --commit <sha>`
- Independent review by an agent that did not write the change, plus a privacy review

## Known gap, not fixed here

**A saved meeting is frozen.** Where rows break and who owns them are written into
`transcript_segment` at capture time, and nothing re-derives them: no migration, no backfill, no
regrouping on load, and `ipc/transcription.rs:1063-1070` skips the live buffer entirely for a
meeting that is not recording. Every engine improvement is therefore invisible for every meeting
already recorded, and the interface gives no hint of it — which is why three rounds of fixes
were reported as "still same issue" while being, in one case, already fixed.

That needs either a "re-run speaker identification on this meeting" action or an interface that
says plainly a saved transcript is a historical record. It is an owner decision and a separate
ticket.

## Notes on process

Three of this week's own fixes were caught by independent review before landing, two of them
regressions introduced by the fix itself — including one where the row-merging change could put
two speakers in a single row, and one where the new bulk-rename control reached
`speaker_rename` with no collision confirmation, silently merging two voice identities across
the whole library. Two separate fixture reconstructions for the reported row were also built and
both were proved to be guesses. Nothing in this ticket should be treated as verified unless a
command was run in the tree and its output recorded.

## Committed on the branch, 2026-08-13 (not merged)

Five commits on `feat/phase1-app-hardening`. Status stays In Progress until they
reach the integration branch — `check-ticket-status.mjs` is right that a branch
commit is not a landing. Local gates, all run in this tree:
1 286 Rust tests pass, `cargo fmt --check` clean, `cargo clippy --all-targets`
zero errors, desktop typecheck clean, Biome clean on every touched file, and
`node scripts/check-repository-privacy.mjs` reports exactly the six findings that
pre-exist on this branch and none added.

Desktop vitest is 18 failures against a pre-existing baseline of 17. The extra
one is the new gate below, deliberately red.

### What changed

- **One relabel rule.** `RowRelabelEvidence` is shared by both writers and is
  allocation-free, so the bounded planner's sealed zero-allocation contract still
  measures zero. The planner's private hysteresis and its four ad-hoc arrays are
  gone.
- **Ledger arms rewritten around one question** — who did the engine actually
  hear — so all three vendors behave the same instead of depending on whether a
  vendor sends a diarization token.
- **Two guards against folding two speakers into one row.** The lag window is
  measured from the incoming final back to the membership start, never from the
  membership's extent, because a live partial pushes that extent to the wall
  clock and made an earlier bound unreachable in production. A different voice
  heard in the run-up splits regardless. Both were found by review after the
  first shape passed its own tests.

### Open, and deliberately so

1. **The soniox turn-continuity gate is red.** One span: a one-word vendor final
   whose truth is one word from each of two speakers, a backchannel over another
   speaker's drawn-out final word. The backend declined to name it because it is
   genuinely overlapped, and the caption is correct. The span rule credits a dead
   heat alphabetically and merges across it. Two candidate fixes, neither taken
   here: (a) attribute the overlapped backchannel to its real speaker in the
   backend — the acoustic evidence exists and the final's bounds match to within
   50 ms — which needs a re-run of the paid capture; (b) end a span at a tied
   row, which was tried and reverted because it moved another vendor's span
   distribution without fixing this one. Landing a half-understood change to a
   brand-new gate is how this defect class already collected four unmeasured
   fixes.
2. **Merged-run residual risk.** When the segmenter folds a short alternation
   into one labelled run there is no boundary in the evidence, and the lag arm
   folds the outgoing speaker in. Every test at that layer is blind to it by
   construction. Closing it needs better segmentation (LUM-0192), not a better
   ledger rule. Recorded in the code beside the arm.
3. **The reported row is still not reproduced end to end.** The headless replay
   fires zero relabels because `der_eval` never constructs a vendor epoch, so the
   boundary-planner path is unreachable from the harness — which is why every
   earlier replay looked correct while the live app was wrong. The tests reach
   that writer by calling its decision function directly. Repairing the harness
   is its own piece of work.
4. **`LUMEN_DEBUG_SPEAKER_TIMELINE` prints nothing under `cargo test`.** It emits
   through `log::info!` and the test binary installs no log sink, so the
   documented way to observe the acoustic timeline is silent in the harness meant
   to use it.
5. **15 of the 17 pre-existing desktop failures are real product defects**, not
   stale fixtures — established by re-driving each capture's finals through
   today's engine and getting identical failures. They measure this same defect
   class. Separately: `build-meeting-evidence-capture.sh` regenerates with no
   vendor spend but does not write the evidence manifest the tests attest, so
   running it appears to change nothing unless the manifests are moved aside
   first.

## 2026-08-15 — CORRECTION: the interjection defect has never been tested against the fix

This ticket, and several reports made from it, said the interjection defect
"still reproduces on a binary containing every fix". That statement was true when
it was made and is no longer true, and the distinction was missed for two days.

### The ordering, from the recording database and the git log

Stated as an order rather than a schedule, because the times a reader's meetings
were recorded are not this repository's to publish:

1. the capture the defect was reported from;
2. two later captures, one of 1 169 rows carrying 7 `local_first_relabel` rows,
   one of 438 rows carrying 1;
3. **the two-writer relabel unification was committed**;
4. one further capture, which produced **zero** transcript rows.

**Every capture that demonstrates the defect predates the fix.** The only one made
afterwards captured nothing, so it can show nothing. No transcript in that
database had been produced by a build carrying the unified rule, though the
development binary contains it.

### Why this matters more than the individual claim

This is the same error the ticket already documents, at a different scale.
LUM-0224 records three rounds of debugging lost to re-reading a *saved meeting*
recorded before a fix. This is the fourth: a *live* recording made before a fix,
read afterwards as evidence about it.

The correct status of the interjection defect is **unknown**, not "still
reproduces". It has one measured reproduction, on a build that lacked the change
now believed to address it.

### What would settle it, and it is small

One recording of ordinary conversation with an interruption in it, on the current
build. Then two queries:

- does any named speaker end the meeting owning zero rows?
- how many rows carry `speaker_update_reason = 'local_first_relabel'`?

The pre-fix comparison points already exist in the database: 7 relabels in
1 169 rows, and 1 in 438. The unified rule adds guards to the writer that had
none, so the expected direction is fewer relabels and no named speaker at zero
rows. If those numbers do not move, the defect is confirmed still live and the
segmentation finding in LUM-0192 becomes the whole story.

### What does NOT change

The LUM-0192 finding stands on its own evidence and is unaffected: the
segmentation model emits no speaker change on the synthetic short-turn fixture,
and that fixture measures silence rather than speaker separation. That is a fact
about the model and the fixture, established by a frame-level dump with two
controls, not by any recording.

## 2026-08-15 — SETTLED: the unification removes the relabel, measured on real audio

The correction above said the defect's status was unknown because no transcript
had been produced by a build carrying the fix. That is now answered without
needing a new recording, by removing the blindness that made the question hard.

### The replay could never reach the writer that does the damage

`observe_soniox_boundary` had exactly two callers repo-wide, both live socket
code, and the offline replay referenced neither. So `boundary_rx` stayed empty,
no plan was ever committed, and every replay ever run had exercised only the
guarded copy of the relabel rule. That is why offline runs looked correct while
the live app was wrong — a fact that invalidated two days of replay evidence.

The replay now opens a vendor epoch and submits boundary jobs the way the adapter
does, behind `LUMEN_LIVE_REPLAY_VENDOR_BOUNDARIES=1`, with counters reporting
jobs submitted, plans committed, and relabels **per writer** — necessary because
both writers stamp the same reason string, so a finished transcript cannot say
which one moved a row.

### The before/after, same audio, same harness, both revisions

The capture used is the one the fix was written from: a single row carrying
`local_first_relabel`, two speakers both recognised against the voice library,
and one of them owning zero rows. Its row length matches the geometry quoted in
the fix commit exactly.

Binary provenance was checked by symbol rather than trust — `nm -C` counts
`RowRelabelEvidence` 0 in the parent binary and 6 in the HEAD binary.

| measure | parent | HEAD |
| --- | --- | --- |
| change positions offered / admitted | 13 / 12 | 13 / 12 |
| boundary jobs queued / consumed | 12 / 12 | 12 / 12 |
| plans completed / committed | 12 / 12 | 12 / 12 |
| **rows swapped by the boundary commit** | **1** | **0** |
| relabels by the rolling local window | 0 | 0 |
| relabels by the bounded boundary planner | **1** | **0** |

**The distinction that matters.** A relabel can be absent because the guard
refused it or because nothing proposed it, and those look identical in a row
count. Here the boundary lane is *identical* on both sides — same positions
offered, same admitted, same jobs, same plans committed — and only the swap
differs. The plan was proposed at HEAD and the rule declined it. That is the fix
working, not the harness going quiet.

### What this does not say

- It does not reproduce a named speaker being emptied and then not emptied; it
  shows the single relabel that emptied that speaker being refused.
- Fast replay mode still commits nothing: the buffer mutates continuously and
  every plan is stale by the time the planner returns (17 attempts, 15 stale
  retries, 0 commits). Real-time pacing is required, and a run reporting
  "plans committed: 0" must not be read as the writer being unreachable.
- No vendor label survives on disk, so the replay substitutes the capturing run's
  own `turn_key` for the diarization token. That reproduces turn *shape*, not
  ground truth. Attribution is never fed back — the engine re-decides who spoke
  from audio alone.
- Roughly a third of offered change positions are refused by the production
  admission gate, so the replay exercises the writer at lower density than a live
  vendor stream.
- Headless native core only. Not the desktop interface.

### Status

The reported defect's mechanism is fixed and the fix is exercised on the audio it
was reported from. Confirming it end to end still wants one ordinary recording on
the current build, checked for two things: whether any named speaker ends owning
zero rows, and how many rows carry `local_first_relabel`.

## 2026-08-15 — the three remaining interjection failures are not one defect

An attempt to split the turn using the acoustic evidence the ledger already
receives was stopped by its own go/no-go phase, before any code was written. Two
findings came out of that, and both redirect the work.

### The rule already exists

The candidate — "open a new turn when the incoming final's evidence names a
speaker other than the open turn's owner" — is already implemented.
`reserve`'s `acoustic_compatible` opens with
`(Some(incoming), Some(current)) => incoming == current`, so a different unique
owner already fails reuse and already allocates a new membership, and the
`Ambiguous | SweepContradiction` arm already closes the active turn first.
Writing it again would have been a no-op. That it was recorded as an
unimplemented candidate is a documentation failure, now corrected.

### And the evidence it needs is absent anyway

Per-final verdicts across the three captures, read from the same value the ledger
receives (the manifest field is that value, stringified through
`candidate_result()`):

- the absorbed interjection on the first vendor arrives with **no acoustic
  candidate at all** — `None`, recorded as `unavailable` — and all ten
  overlapping partials read `ambiguous`. There is no other speaker named, so
  there is nothing to compare against;
- every one of the eight overlapping finals on the second vendor reads
  `unavailable` too.

So the premise "Unique(X) where X is not the open turn's owner" is never
satisfied at these moments.

### The decomposition that matters

The three failing assertions are **not the same defect**, and treating them as
one is why they have resisted six attempts:

| failure | what actually happened |
| --- | --- |
| first vendor, later interjection | genuinely absorbed — one turn key, middle final unattributed, folded into the neighbour's row |
| second vendor, earlier interjection | **the ledger already split it.** Three distinct turn keys; the interjection has its own membership under `provider_boundary`. It fails because its rendered row carries the **same speaker id as the row after it** |
| two vendors, later interjection | **already get their own row.** They fail the *unnamed* assertion — the row exists and carries no speaker id |

Only the first is a boundary defect. The second is a labelling defect on a row
that already exists. The third is the open question of what a row nobody can name
should say, which is an owner decision recorded elsewhere and not a bug to fix.

### What this redirects

Stop attempting boundary rules for these failures. Two of the three are
downstream of a boundary that is already correct. The tractable one is the
second: a row with its own turn key that is nevertheless labelled the same as its
neighbour — that is the naming path, where a measured improvement already landed
this week (mislabelled rows 6/1/2 to 2/1/1), not the ledger.

## 2026-08-15 — unresolved-speech evidence: the route is closed, and the real cause is named

The last remaining hypothesis was that `LocalRangeEvidence::None` conflates two states —
nobody spoke, and somebody spoke and we could not name them — and that the second is what the
ledger sees at an absorbed interjection. `unresolved_local_speech_at` records exactly that second
state and had no production consumer. It was wired to the ledger and measured.

### It fires on nothing, and it is dangerous where it does

**Zero unresolved spans exist on any of the three vendor captures.** Counted directly with the
timeline debug switch over the full scored window: `unresolved=0 named=48` on all three. The
store is empty for the entire meeting, so the state the rule reads never occurs on this audio and
every metric moved by exactly nothing — both interjection assertions, row recall, named and
unnamed row counts, mislabelled rows, and the header-gate failure lists, all identical span for
span.

Independent review then found it is not merely inert, it is wrong. The producer writes an
unresolved span whenever a **padded** turn fails recognition *and* the cannot-link check — which
includes the turn owner's own short window being too weak to match their own cluster. That is
ordinary attribution lag inside one person's speech, not evidence of a second speaker, so the
rule splits a monologue on exactly the input the reader already reported once. The geometric
guard meant to prevent that is vacuous precisely when the rule fires.

It also contradicts a contract established in this same file three weeks earlier, with the same
fixture geometry: `finalize_still_inherits_a_run_only_unresolved_evidence_covers` asserts the
opposite behaviour. Neither the implementation nor the measurement noticed. Reverted.

### The real cause, which neither hypothesis named

Measuring it produced the answer the six earlier routes were missing. At the absorbed
interjection the timeline **does** name the speech — twice, with two different clusters: a named
run, a gap of roughly half a second, then a second named run under a different cluster.

So the ledger's `None` there is not absent evidence and not unnamed speech. It is
`local_range_evidence`'s **coverage rule** declining to name a span that no single cluster covers
half of. The engine heard two people and said so; the coverage rule collapsed that into "no
opinion" before the boundary decision ever saw it.

That is a third state, and it is the one that matters. It is already visible to the ledger
through `sole_voice_heard_in`, which is already consulted — which is why adding another reader of
the same store changed nothing.

### What the next attempt should do, and what it must not

The tractable question is now specific: **when two different clusters are each named inside one
final's span, should the ledger treat that as a boundary rather than as no opinion?** That is a
change to how coverage is interpreted, not another reader of another store.

It must not be attempted without the two guards built this week — over-split and rows-per-turn —
and it must be measured against the monologue case first, because every splitting rule tried here
has failed there. Seven routes are now closed by measurement; the value of each was narrowing the
question, and it is now narrow.

### Correction, same day: the "next question" above is already implemented

Checked before spending anything on it, and it does not survive reading the code.

`local_range_evidence` already returns `Ambiguous` the moment more than one
cluster is named inside a span — `if candidates.len() > 1 { return Ambiguous }`,
before any coverage test. And `reserve` already calls `close_active` on
`Ambiguous`, which is exactly "treat it as a boundary rather than no opinion".
Both halves of the proposed change are in the code today.

The coverage rule that returns `None` is reached only when there is exactly ONE
candidate whose coverage falls under half. Two named clusters never reach it.

So the finding recorded above conflated two vendors' cases. The vendor whose
interjection carries two named clusters is the one that **already splits** — three
distinct turn keys, boundary reason recorded, which is precisely what the earlier
per-final measurement showed. The vendor whose interjection is genuinely absorbed
carries `None`, meaning at most one cluster overlapped its span with under-half
coverage. That is a fact about what the engine heard on that audio, not a missing
rule.

**Eight routes are now closed.** Seven by measurement, this one by reading the
code before writing any. What remains for the absorbed case is not a boundary
rule: it is that on that vendor's audio the engine produced no second named
cluster over the interjection's span at all. Any further work belongs upstream of
the ledger, and LUM-0192 already records that the fixture family used to measure
short turns cannot express the question.

## 2026-08-15 — the remaining failures are a decision, not a defect

Established from the code and from a single test run, at no cost, after eight
routes had been closed by measurement.

### The policy is deliberate and written down

`push_final_segment_with_turn_evidence` names a row from `local_speaker_at`'s
max-overlap winner even when `local_range_evidence` called the same interval
ambiguous. The comment beside it states the split intentionally:

> Membership remains stricter: an ambiguous interval gets a new unresolved key
> even when legacy display ownership can still choose a provisional winner.

So an interjection the engine cannot resolve gets its **own row** — strict
membership — and is **displayed with the neighbour's name** — lenient ownership.
That is not a bug. It is the answer this codebase currently gives to "what should
a reader see when Lumen cannot tell?"

### The two remaining assertions demand opposite answers

One test run, one reference interjection, all three vendors:

| vendor | outcome | assertion it fails |
| --- | --- | --- |
| first | own row, **no name** | the *unnamed* assertion |
| second, later interjection | own row, **no name** | the *unnamed* assertion |
| second, earlier interjection | absorbed, **named as the neighbour** | the *missed* assertion |
| third | absorbed, **named as the neighbour** | the *missed* assertion |

Both policies are already running, side by side, in the same suite. Naming an
uncertain row fails one assertion; leaving it unnamed fails the other. **No single
policy satisfies both**, because the tests encode two mutually exclusive
requirements about the same situation.

### What that means

These are not unfixed defects. They are the parked owner question — *when Lumen
genuinely cannot tell who spoke, what should the reader see?* — showing up as red
tests, and the suite has already priced both answers.

The engineering work is done and the decision is not an engineering one:

- **Name it after the most likely speaker.** Every row reads as somebody. A reader
  is sometimes told the wrong person said something, with no signal that it was a
  guess. The *missed* assertions pass; the *unnamed* ones fail.
- **Leave it unnamed.** No row ever claims the wrong person. Some rows read
  "Unknown speaker" and stay that way. The *unnamed* assertions pass; the *missed*
  ones fail.

The contract written into `transcriptTurns.ts` this week leans to the second —
"a row asserts the identity of the speech in it", and a wrong name is worse than
no name — but that was written about a different case and is not a decision made
for this one.

Whichever is chosen, the test that encodes the other must be changed to match, or
the suite keeps demanding a contradiction and this defect class keeps reading as
open forever. That, and not another rule, is what closes it.

## 2026-08-15 — "leave it unnamed" was built and measured, and it is rejected

The second option in the section above is no longer hypothetical. It was built,
run end to end on all three captures, and reverted. Nothing from it remains in
the tree. What follows is the measurement, so nobody builds it a second time.

### The change

One branch, one condition. In `push_final_segment_with_turn_evidence`, the
local-first display-owner arm withheld the name when — and only when — the
row's `local_range_evidence` was `Ambiguous`. `None`, `SweepContradiction` and
every `Unique` case kept today's behaviour byte for byte. Membership, the turn
ledger and both relabel writers were untouched: a withheld row still reserved
its own turn key exactly as it does now.

A unit test proved the defect first, at the commit path:

```
assertion `left == right` failed: a span two voices overlap must not print one
of them as fact
  left: Some("speaker-b")
 right: None
```

`speaker-b` there is the neighbour, on a span the two clusters split evenly.
That is the reported defect reproduced in a unit test in four lines of fixture,
and the change made it pass.

### It moves no gate at all

Both revisions were replayed through `scripts/build-meeting-evidence-capture.sh`
from the same already-paid captures — the free lane, no vendor key, no network —
into separate output directories, and the desktop scorers were run against each.

| measurement | before | after |
| --- | --- | --- |
| desktop suite | 18 failed / 1603 passed | 18 failed / 1603 passed |
| the failing test names | — | **identical set** |
| interjection row recall, first vendor | 2/2, 1 unnamed | 2/2, 1 unnamed |
| interjection row recall, second vendor | 1/2, 1 unnamed | 1/2, 1 unnamed |
| interjection row recall, third vendor | 0/1, 0 unnamed | 0/1, 0 unnamed |
| named / mislabelled / unnamed rows, all three | 14/2/1, 34/1/5, 19/1/0 | 14/2/1, 34/1/5, 19/1/0 |

Not one number moves. The reason is the frontend, not the engine:
`resolveTurnIdentities` reads the two-sided evidence and gives a hole a name
anyway — the same pre-pass whose own comment records that it took the screen
from 4 / 1 / 2 rows with no speaker down to zero. Withholding the name in Rust
is therefore undone one layer up, and the reader still sees the neighbour's
name on the interjection. **The engine is not where this defect is decided.**

### And it is expensive where nothing was watching

The name is withheld in the stored row, which is what the export writes and what
LUM-0154 — the P0 — is about. Measured as the share of transcript time carrying
no speaker id:

| vendor | before | after |
| --- | --- | --- |
| speechmatics | 3.6 % | 3.6 % |
| soniox | 2.1 % | 5.4 % |
| elevenlabs | 4.2 % | **38.1 %** |

Deterministic: the third vendor's run was repeated and returned 9 unnamed finals
of 32 both times.

### Why the rarity argument was wrong

The case for this change was that `Ambiguous` is rare — three finals in 395 on
the evidence manifests. That number is real and it does not generalise, because
**how often a final is ambiguous is a property of how long the vendor's finals
are, not of how often two people talk over each other.** A vendor that commits
in 9–15 second finals puts two clusters inside almost every final it sends, so
the same rule that touches three rows on one vendor swallows a third of the
transcript on another. Any future rule keyed on "more than one cluster overlaps
this span" inherits that, and must be measured on the vendor with the longest
finals before its rarity is believed.

### It also costs a standing assertion

`local_first_prefers_newest_equal_overlap_evidence` (LUM-0103) fails under the
change. Its fixture is an older acoustic window and a newer one over the same
speech, which is two candidates and therefore `Ambiguous`, so the row goes
unnamed and the assertion that the *newer* observation reaches the persisted
transcript can no longer hold. That assertion was not weakened or edited: it is
recorded here as a cost of the rejected design. It is worth noting the rule
cannot tell "two people overlapped this span" from "the engine revised its own
opinion about one person", and treats both as a contest.

### Verdict

Rejected on its own terms. The asymmetric bar for this work was that unnamed
rows must not grow beyond the interjections thereby separated; the interjections
separated is **zero** and the growth is a third of one vendor's transcript. It
is a regression against a P0 buying nothing for the P1.

The tree is back at its baseline: Rust 1314 passing, desktop 18 failed / 1603
passed, repository-privacy OK. The paid captures were restored from a byte-for-byte
backup and verified with `cmp` after the substitution experiment.

This closes the second option above by measurement. The owner question the
previous section names is unchanged and still open — but it should now be asked
about `resolveTurnIdentities`, which is the code that actually decides what a
reader sees, and not about the commit path.

### And the last bucket, checked the same way

The scope data left one untried bucket: the affected vendor's uncertain spans are
`rejected` (a run sweeping across them) and `unavailable`, not `ambiguous`. So the
obvious follow-up was to withhold the name on `rejected` too.

It does not hold up, and reading the code says so before building anything.
`local_range_evidence` only ever returns `SweepContradiction` when the span is
shorter than the embedding floor — the `sweeps_across` test is gated on
`too_brief_to_decide_itself`. And `local_speaker_at` delegates to
`local_speaker_evidence`, which applies **the same gate on the same condition**
and skips a sweeping run for exactly those spans.

So on a swept span the two functions already agree: neither will let the sweeping
cluster name the row. There is no inconsistency to close. A row in that bucket is
named only when some *other*, non-sweeping observation overlaps it — which is a
real observation, not a sweep.

That closes the last bucket the scope data pointed at, at the cost of two
commands rather than a build-and-measure cycle.

## 2026-08-15 — CORRECTION: there is no naming decision to make

Earlier entries in this ticket, and several handoffs, said the two interjection
assertions encode competing tickets (LUM-0154 P0 against LUM-0221 P1) and that an
owner must choose between them. **That is wrong.** Re-reading the assertions
against a live run shows they are not in conflict at all.

Both want the same outcome. `recall.missed` fires when an interjection is absorbed
into a neighbour's row; `recall.unnamed` fires when it gets its own row but that
row carries no speaker id. The target is one thing: **an interjection gets its own
row AND that row says who spoke.** Current state:

| vendor | outcome |
| --- | --- |
| speechmatics | own row, no name |
| soniox | one absorbed, one own-row-no-name |
| elevenlabs | absorbed |

Nothing here asks anyone to trade fewer unknown rows against fewer wrong names.
Both failures are the same unfinished capability seen from two sides.

Why the rows are unnamed is already measured and is not a policy question: at that
window every overlapping final carries no acoustic candidate at all —
`unavailable` on all eight of them on one vendor. The row is unnamed because the
engine has no opinion. Naming it anyway would be guessing, which is precisely the
defect LUM-0221 records. So the assertion is right to demand a real opinion, and
the engine cannot yet supply one.

**Consequence:** the item recorded as awaiting an owner decision is withdrawn.
There is nothing to decide. What remains is an engine limitation, already
characterised across ten closed routes and summarised in LUM-0192: the
segmentation model produces no second-speaker signal at these moments, and no
layer above it can invent one.

## The measurement rule this ticket must be worked under (2026-08-19)

A change bounding the turn ledger's vendor-token fallback was shipped and reverted the same day
(commit `daf8598b`, reverted by commit `b94f201a`). It is worth reading before attempting this again, because the
trap is not obvious and it has now caught three separate attempts on this ticket.

**Row-level purity metrics are monotonically purchasable.** `impureRows` and `crossSpeakerFinals`
both fall as rows get shorter, whatever causes the shortening. Measured: a speaker-blind rule that
starts a new row every 4.5 s — no acoustic evidence, no vendor token, no speaker id — reproduces
the shipped fix's numbers exactly (`impureRows=3`, `crossSpeakerFinals=17`). At 2 s it reaches
`impureRows=1`, beating any real fix, at 64 rows.

Two guards that look protective are not:

- **Unattributed count.** `meetingCaptionQuality.test.ts:533` counts unattributed *finals*, which is
  invariant under any regrouping. Its flatness is what the shortening hypothesis predicts.
- **Wrong-name count.** Holding constant while row count rises is dilution, not correction — the
  rate fell 23% → 14% purely by minting rows.

**The boundary-invariant numbers are the honest ones:**

| metric | where | why it cannot be bought |
| --- | --- | --- |
| finals whose `speaker_id` changed | diff two captures' final-by-final attribution | regrouping never changes a final's owner |
| `insideFinals minorityWords` | the suite already computes it (`meetingRowTruth.test.ts:878-880`) | measured inside a final, below the row |
| `finalsWithAnyMinority` | same | same |

`meetingRowTruth.test.ts:878-880` already says it: *"a green row-purity number arriving with that
count unchanged means the words are still mixed, one layer down."*

**Acceptance for any future attempt on this ticket:** it must move at least one boundary-invariant
number, and it must be compared against a speaker-blind chop of matching row count as a control.
A change that improves no attribution is not an attribution fix, whatever the row metrics say.

**Also check turn continuity.** The reverted change cut cross-speaker finals while making one
person's continuous speech span more rows (multi-row spans 5 → 8, worst case 6 → 7). That is
LUM-0207's defect, and trading into it is not progress.

## The vendor-diarization avenue is now measured and spent (2026-08-19)

Four changes have been built against this defect. None survived on evidence, and all three that
reached code failed the same way: correct mechanism, no production effect.

1. **Clock-bounded token fallback** — shipped as commit `daf8598b`, reverted by commit `b94f201a`.
   A speaker-blind 4.5 s chop reproduced its numbers exactly; final-by-final comparison of the two
   paid captures showed **zero** finals changed attribution.
2. **Floor-change boundary** via `another_voice_heard_before` — discarded before commit. That
   signal returns `false` unless the current final's evidence is `Unique`, and the arm it would
   gate is only reached when the evidence is `None`. It is `false` by construction there.
3. **Ambiguous-bridge extension** — discarded before commit. Measured on a paid live Speechmatics
   leg: `vendor_epoch_bridge` attributions stayed at **23**, unattributed finals stayed at **37**.
   Zero additional spans bridged.

### What attempt 3 proves, which is the useful part

The finalize pass runs every 10 s and again at stop, so the rule had 37 candidate spans and
repeated chances, and declined every one. For each, either the vendor gave no token, or no
same-epoch span carries that token with a confident corroborated owner, or that owner was not
among the voices the timeline heard there.

**The vendor's diarization has nothing left to say about the remaining rows.** Combined with the
`None` bridge already attributing 23 rows on a live session (commit `2bcd02a4`), that is the whole
of what the vendor knows, extracted.

### Where this ticket's residue actually lives

Not in the turn ledger. What remains is **diarization accuracy under overlapping speech** — the
segmentation and embedding models. The interjection at 35.18–38.06 s is the worked example: AMI
truth shows A speaking across D's tail and through two of B's turns, three people inside three
seconds, which is why the same failure appears at the same timestamp on all three vendors.

Work it as a model-quality problem against the speaker gates (`scripts/speaker-harness.sh` and its
published DER/F1 floors), not as another ledger rule. **A fifth ledger attempt should not be
started without first naming the lane that could show its effect** — see the lane map recorded in
the run directory, and note that anything consulting `provider_turn` is invisible to the free
replay lane because captured rows carry no vendor token.

### Traced one layer deeper: overlapped frames never become anybody's turn

`speaker_engine/segmentation.rs:377-378` — *"every maximal run of the same **single** active
speaker. **Overlap (popcount==2) and silence (0) end the run.**"* A frame where two people are
simultaneously active produces **no turn for either of them**; the audio is discarded.

Pyannote is telling us who overlaps — `segmentation.rs:13` reads *"per-frame POWERSET logits over
up to 3 LOCAL speakers"*, and line 254 takes the argmax into an active-speaker **bitmask**. The
overlap is computed, represented, then thrown away by the single-speaker run rule.

On the failing interjection, roughly a third of speaker A's 2.88 s is dropped this way, and what
survives is a sub-floor 0.39 s fragment plus one usable 1.51 s piece. That is why the same failure
appears at the same timestamp on all three vendors: it is upstream of every adapter, and no rule
consuming the segmenter's output can recover audio that never became a turn.

**The change worth making** is to let overlapped frames credit every speaker active in them for
timeline purposes, so `local_speaker_at` knows A was speaking even where B was too. That is
acoustic-core work and must be scored with `bash scripts/speaker-harness.sh` against the published
DER/F1 floors — not with the row scorers, and not as another ledger rule. `embedder.rs:50-52`
records what happens when these constants are moved without that instrument.

## Verdict on the rule-shaped fixes: a coin flip, eliminated with evidence (2026-08-20)

Six attempts. The root cause is correctly diagnosed and stands — `segmentation.rs` ends a turn on
two-speaker overlap, so overlapped audio becomes nobody's turn and is discarded, while pyannote is
already reporting who overlaps. Crediting it back moves the acoustic gate materially: overlap-aware
DER 27.65% → 18.34% unconditional, → 22.97% gated, with B3-F1 and turn counts unmoved.

**It still must not ship.** Three independent gate designs, each on its own paid Speechmatics
capture against the same baseline, scored by `meetingAttributionDeltaTruth`:

| design | gained | correct | wrong | precision |
| --- | --- | --- | --- | --- |
| unconditional | 13 | 6 | 7 | 46% |
| contiguity gate | 12 | 7 | 5 | **58%** |
| + row-coverage share | 11 | 6 | 5 | 55% |

At n ≈ 12 the standard error is roughly 14 points, so all three are statistically indistinguishable
from ~53%. Two carefully derived gates — one from instrumented failure analysis, one reusing this
codebase's own majority rule — moved precision by less than the noise. LUM-0230's rule decides it:
at a coin flip Lumen genuinely cannot tell, so the row stays unattributed.

### Eliminated, with evidence — do not retry these

- **Magnitude of the clean run** — in the clearest failing incident the *wrong* speaker's run had
  the larger ratio, 8.08x against 5.53x.
- **Slot-exhaustion refusal** — the reuse is real (two same-slot stretches at −0.075 cosine) but
  the contiguity gate already refuses all of that window's bad credits, and a window-wide rule
  additionally deletes a correct one.
- **Row-coverage share** — 58% → 55%, inside the noise.
- **Short-clip embedding similarity as a signal** — two clips from the *same* person scored 0.014
  cosine. Any design leaning on it inherits that false-positive rate.

### Where the residue actually lives

Every credit the contiguity gate keeps was cross-checked against AMI truth and **all 7 are
correct**. The finals go wrong because the credit is narrow and the row is wide — and the overlap
is precisely where two people genuinely are both speaking, while a transcript row is not divisible
below the vendor's own final.

So this is **diarization accuracy under overlap**: the segmentation and embedding models, scored by
`scripts/speaker-harness.sh` against its published DER/F1 floors. Not another rule in the turn
ledger or the timeline. The rule-shaped alternatives are now eliminated by measurement rather than
opinion, and branch `spike/overlap-precision-gate` preserves both gated versions (1366 tests
passing, harness PASS) so they can be re-tested cheaply once model precision changes.

## The model layer was tried too, and it is not the cause either (2026-08-20)

The seventh attempt, and the first below the rule layer: replace the segmenter's **non-overlapping**
10 s window walk with sliding-window inference at hop = window/2, aligning pyannote's arbitrary
per-window local speaker indices by exhaustively searching all 6 relabelings of 3 speakers and
folding overlapping predictions together.

The hypothesis was well-founded — boundary damage, slot pressure and missing aggregation are all
real properties of the non-overlapping walk, and slot reuse inside a single window had been
*measured* (two same-slot stretches at −0.075 cosine).

| leg | metric | before | after |
| --- | --- | --- | --- |
| AMI (binding) | B3-F1 | 0.905 | 0.905 |
| AMI | overlap-aware DER | 27.65% | **25.59%** |
| LibriSpeech | B3-F1 | 0.967 | **0.943** |
| LibriSpeech | DER | 14.37% | **18.46%** |

Both gates still pass, but the control leg degrades on both metrics and its B3-F1 margin falls
from 0.037 to 0.013.

**And on a fresh paid Speechmatics capture, nothing a reader sees moved:** unattributed finals 37 →
37, mislabelled rows ~5 → 5, cross-speaker finals 34 → 34, impure rows 5 → 5. Reverted.

The hop was measured, not guessed — window/4 costs ~4x and *fails* LibriSpeech's B3-F1 gate at
0.922, so smaller is worse rather than merely dearer.

### The search space, now largely eliminated by measurement

| layer | attempt | result |
| --- | --- | --- |
| turn ledger | clock-bounded token fallback | reverted — a speaker-blind chop reproduced it exactly |
| turn ledger | floor-change boundary | discarded — the signal is `false` by construction in that arm |
| turn ledger | ambiguous-bridge extension | discarded — zero additional attributions on a paid capture |
| timeline | overlap crediting, unconditional | reverted — 46% precision |
| timeline | + contiguity gate | held on a branch — 58%, inside the noise |
| timeline | + row-coverage share | held on a branch — 55%, inside the noise |
| model | sliding-window inference | reverted — no reader-visible change |

### What that leaves

Every overlap credit the contiguity gate keeps is **correct** against truth. The finals go wrong
because a transcript row cannot be divided below the vendor's own final, and the overlap is exactly
where two people are both speaking inside one final. Neither a rule nor this model's windowing can
divide it.

So the remaining options are a **segmentation/embedding model with genuinely better overlap
resolution** than pyannote-3.0 + wespeaker-resnet34, evaluated against the published floors — or
accepting the residue and rendering it honestly, which is what ships today. An eighth attempt at
this layer should not be started without new evidence that contradicts the table above.

## Concluded: the floor is the vendor's own final, and our timeline is coarser than a word (2026-08-20)

An eighth attempt gave Speechmatics and Soniox the acoustic word-level final split ElevenLabs
already has. It ended by correcting its own premise, which is the useful part.

**`insideFinals` is not ours to move.** The scorer labels it: *"minorityWords=42 …
finalsWithAnyMinority=39 (the vendor's mixing, not ours — never asserted)"*. Those 39 finals are
ones **Speechmatics emitted** spanning two speakers. It is an input, not an output, and no rule
here can change it. Per vendor: speechmatics 42/39, soniox 35/24, elevenlabs 50/20.

### The complete chain, every link measured

1. A row cannot be divided below the vendor's own final unless we split the final ourselves.
2. Splitting requires naming each piece — asking the acoustic timeline about **one word**.
3. The timeline's resolution is bounded by the embedding floor, **1.2 s** (`embedder.rs:53`;
   `:50-52` records that 0.8 s regressed short-turn DER 0.800→0.723 and normal-turn 1.000→0.919).
4. A word is typically **0.23 s** (word truth: median 0.23 s, p95 1.06 s).

**Our finest speaker evidence is ~5x coarser than the unit we would have to label.**
`local_speaker_at` already refuses queries narrower than the floor; attempt 8 reproduced what
happens when that refusal is bypassed — one clean sentence fragmented into three rows, the middle
unnamed.

### Prior art this ticket did not record

`speechmatics.rs` carries a standing comment: this exact idea was tried **2026-07-26 (LUM-0133)
and reverted** — WER quadrupled, 10 words silently dropped, turns fragmented. Attempt 8 avoided the
word-dropping cause and hit the resolution cause instead. And the decisive prior data point:
**ElevenLabs already runs this mechanism in production and its `minorityWords` is 50** — higher
than Speechmatics' 42. It does not zero the metric even where it is a vendor's only signal.

### The eight attempts

| layer | attempt | result |
| --- | --- | --- |
| turn ledger | clock-bounded token fallback | reverted — a speaker-blind chop reproduced it |
| turn ledger | floor-change boundary | discarded — signal `false` by construction |
| turn ledger | ambiguous-bridge extension | discarded — zero additional attributions |
| timeline | overlap crediting | reverted — 46% precision |
| timeline | + contiguity gate | held on a branch — 58%, inside noise |
| timeline | + row-coverage share | held on a branch — 55%, inside noise |
| model | sliding-window inference | reverted — no reader-visible change |
| adapter | acoustic word-level final split | reverted — target metric is the vendor's |

### What would actually move it — neither is a rule

1. **A speaker embedder accurate well below 1.2 s**, so a word can be labelled. A model swap
   evaluated against the published floors.
2. **Vendor finals that do not span handoffs** — vendor-side segmentation, or a vendor whose finals
   are tighter. Soniox already emits 24 mixed finals to Speechmatics' 39.

**Do not open a ninth attempt at this layer without evidence contradicting the table above.** Until
a model or a vendor changes, the honest behaviour is what ships: attribute what the evidence
supports and leave the rest visibly unattributed, which is the owner's own recorded preference.

## 2026-08-20 — the sweep only ever looked upward from the shipped threshold

`SWEEP` in `der_eval.rs` was `0.40 … 0.90`. The shipped threshold was the **floor of its
own sweep**, so no value below it had ever been measured. The standing note that "0.40 is
the only value in the sweep clearing both published floors" was true and one-sided.

Measured in a detached worktree at HEAD `2c4ff2fd` with the sweep extended downward — a
diagnostic edit, never committed. Both legs reproduce the shipped numbers exactly at 0.40,
which is what validates the run.

**AMI ES2004a 720–840 s (4 real speakers):**

```
thresh  clusters   B3-F1     DER%    conf%
  0.28         4   0.900    26.70     0.61
  0.30         5   0.925    26.72     0.63
  0.34         5   0.925    26.72     0.63
  0.38         5   0.925    26.72     0.63
  0.40         6   0.905    27.65     1.56   <- shipped
  0.45         7   0.876    28.79     2.70
```

A five-value plateau from 0.30 to 0.38 **strictly dominates the shipped 0.40** — B3-F1
0.905→0.925, DER 27.65→26.72, confusion 1.56→0.63, clusters 6→5. A plateau, not a spike,
so it is a stable region rather than one lucky value. Note 0.28 reaches the exact roster
of 4 yet scores *worse* (0.900): matching the speaker count is not the objective.

**LibriSpeech 20-speaker, same build:** 0.36–0.38 give B3-F1 0.923 and DER 21.69%, and
0.30 gives 0.866 / 35.54%. Every value below 0.40 **fails both floors** (≥0.93, ≤0.20).

### The reason they disagree, which was never written down

LibriSpeech is 20 readers spliced together and its optimum is 0.50, where the cluster
count reaches exactly 20. AMI is 4 people in a real meeting and its optimum is 0.30, at 5
clusters. **A single global cosine threshold is standing in for "how many distinct voices
should I expect", and it cannot.** 0.40 is not best for either fixture — it is the
compromise that clears both floors, and the product's real workload is the AMI shape.

### What this licenses, and what it does not

It does **not** license lowering the threshold. That buys AMI and breaks the LibriSpeech
gate. `gates.rs` stays untouched.

It sets a concrete, now demonstrably reachable target for the constrained-clustering work
(the pyannote must-link / cannot-link evidence that commit `9b9fda55` carried into the code and
left unconsumed): **AMI at 4–5 clusters with B3-F1 ≥0.925, LibriSpeech unchanged at 18
clusters / 0.944 / 17.94%.** Constraints can merge AMI's spurious clusters without
loosening the global threshold LibriSpeech depends on — which is the whole reason to
prefer evidence over retuning.

**Caveat:** AMI here is one 120 s window, 35 turns. Sub-one-point DER differences rest on
a few seconds of audio. The cluster counts and the *direction* of the two legs'
disagreement are the robust findings; the exact decimals are not.

### 2026-08-20 — approach 9 eliminated: pyannote's local slots are not trustworthy linkage

Built and measured, then reverted. The unapplied diff is kept as
`rejected-constrained-clustering.patch` in the run directory; the full trace is in
`work-constrained-clustering.md`.

The idea was the one commit `9b9fda55` set up and left unconsumed: inside a 10 s window pyannote
already assigns each run a local speaker slot, so two runs in different slots are
*different people at that moment* (cannot-link) and two runs in the same slot are
*probably one person* (must-link). Feeding that to clustering costs nothing extra.

**Measured on `bash scripts/speaker-harness.sh`, verified independently in this tree after
the agent reported it — both legs get worse, and both gates fail:**

| leg | metric | before | after |
| --- | --- | ---: | ---: |
| AMI ES2004a | B3-F1 | 0.905 | **0.876** (floor 0.90) |
| | DER | 27.65% | 28.75% |
| | clusters vs roster 4 | 6 | **7** |
| LibriSpeech 20-spk | B3-F1 | 0.944 | **0.912** (floor 0.93) |
| | DER | 17.94% | **20.19%** (bound 20.00%) |
| | clusters vs roster 20 | 18 | 20 |

**The instructive detail:** on LibriSpeech the constrained run reaches *exactly* 20 clusters
for 20 readers — the perfect count — and B3-F1 still falls 0.944 → 0.912. Right number,
wrong grouping. This is the same lesson the threshold sweep gave at 0.28, and it is worth
stating as a rule: **cluster count is a diagnostic, never the objective.** A change that
fixes the count while shuffling membership is not a fix.

**Why it fails, traced rather than guessed.** The brief asserted that cannot-link could be
trusted absolutely — pyannote saying two slots are simultaneously active ought to be
unarguable. That assumption is false. Tracing every clustering decision on both fixtures
found pyannote assigning the *same* slot to two different physical people twice, and
*different* slots to one person once. On AMI, a cannot-link edge blocked a correct match
and pushed speaker B's words into speaker A's row — **the exact defect this ticket
exists to fix, caused by the fix.** On LibriSpeech, one reader's continuous speech was
split into two invented speakers.

Slot reuse under speaker pressure was already on record (two same-slot stretches at −0.075
cosine). What is new is that the *cannot*-link direction is unreliable too, so neither
direction of this evidence source is safe, and the asymmetric design that was supposed to
contain the known failure does not contain the unknown one.

**Consequence for the ticket:** the local-slot evidence carried by commit `9b9fda55` should stay
unconsumed. It is not a missing wire; it is a signal too noisy to use. No tenth approach on
this evidence source.

## 2026-08-22 — the scorer side of "the floor is the vendor's own final", decided

This ticket concluded (2026-08-20, above) that a row cannot be split below a vendor final —
the engine cannot do better than the vendor's own segmentation. `mislabel-trace.md`
(`.plumbline/runs/20260819-vendor-diarization-and-transcript-readability/`) traced what that
floor means for `meetingRowTruth.test.ts`'s own mislabel scorer: 4 of 5 rows it flagged on
Speechmatics/ElevenLabs were exactly this shape — one vendor final whose span provably holds
two speakers' words, the row's credited majority a 1:1 midpoint tie, and the engine's label
already correct for the words the vendor actually sent. No engine change can pass these
honestly, because the floor this ticket concluded says so; the honest change was scorer-side.

Decided and implemented: the row-majority now carries the same `MIN_MINORITY_WORDS` floor the
scorer already applied to a row's minorities — a disagreement under that floor is reported,
always, on a separate "vendor-mixed rows" line rather than counted as a mislabel. Red-proofed
against the archived capture the trace itself analysed: the one row the trace
called a genuine engine defect (35.4-37.5s, margin 6) still trips; the four tie rows
(margin ≤ 1) do not. Full numbers, rationale, and the exact in-file comment:
`.plumbline/runs/20260819-vendor-diarization-and-transcript-readability/findings/scorer-semantics.md`;
also recorded in LUM-0230's 2026-08-22 entry. This closes the scorer-side half of what this
ticket's concluded floor implied without reopening any of the ten eliminated routes above —
membership, boundaries, and the timeline are all untouched.

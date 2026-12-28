# LUM-0206 — A new speaker's opening words stay "Unknown speaker" forever

**Status:** In Progress
**Issue:** #271
**Track:** desktop-quality
**Priority:** P0
**Type:** bug
**Owner:** Unassigned
**Created:** 2026-08-05
**Updated:** 2026-08-11
**Related:** LUM-0205 (fixed the moving), LUM-0192 (attribution latency), LUM-0134 (voice tags)

## Reopened 2026-08-07 — it was closed while its own gate was still failing

Marked Done on 2026-08-05 on the strength of a meeting capture that showed zero "Unknown speaker"
rows. That measurement read the **last frame** of the capture, which is the end of the meeting and
not what anybody experiences. When the same capture was re-scored frame by frame against the
speaker roster as it stood *at each frame*, the worst row read "Unknown speaker" for 38 frames —
about 9.1 seconds. `meetingCaptionQuality.test.ts` has carried that as a running `.fails`
acceptance test since commit `ce2bd574`, so this ticket has been Done and failing at the same time.

The owner reported it again on 2026-08-07 in the same breath as three other live-caption defects:
"Still a lot of transcriptions are falling under unknown speaker."

Status corrected to In Progress. The acceptance criterion is now the existing test's own budget:
no row may read "Unknown speaker" for longer than the promotion gate needs, with `.fails` removed
rather than the budget relaxed.

## Problem

Reported with a real transcript, which is the clearest evidence this defect has had:

```
Gitlab Host:            At commit? ... Now, what do you think, Sydney
, B  Unknown speaker:   ? Yeah, I think I was inclined to
Gitlab Old Lady:        group some things to say like vulnerability management ...
, D  Unknown speaker:   Absolutely. Yeah.
Gitlab Host:            Yeah. And vulnerability management was one of the ...
```

LUM-0205 stopped the words *moving*. They no longer appear under one speaker and jump. What is left
is worse in one way: at a speaker change, the incoming speaker's first words land under
"Unknown speaker" and **stay there for the rest of the meeting**.

## Why LUM-0205 does not cover it

That fix merges a segment with **no speaker at all** into the turn on screen. These rows are not
that. They carry a provisional cluster — note the `B` and `D` voice tags, which only render where a
diarization id exists — so the engine did assert *an* identity, just not a named one. LUM-0205
deliberately left those standing alone, on the reasoning that an asserted identity deserves its own
row. That reasoning is wrong here.

## Why the existing repair does not fire

`coalesceTrailingProvisionalTurn` exists to heal exactly this shape, and refuses these:

- It merges a provisional run only when the confirmed turns on **both sides share a speaker**
  ("one-sided or different-speaker adjacency is not identity evidence"). Here the run sits at a
  genuine speaker change — Host before, Old Lady after — so the rule correctly declines to guess.
- The refusal is right. Guessing between two different neighbours is how a row gets attributed to
  the wrong person, which is worse than leaving it unnamed.

So the run is unnamed not through a bug but because nothing in the pipeline ever resolves it, and
LUM-0192 says why: the acoustic engine needs roughly one to two seconds of a new voice before it can
attribute, and these openings are shorter than that.

## What this needs

Not a display change. The engine has to attribute the opening of a turn retroactively once it has
heard enough of that voice — the provisional cluster and the confirmed one that follows are the same
person, and the evidence to say so arrives a second later. Candidates, none measured:

1. **Merge the provisional cluster into the confirmed one that follows** when their centroids match
   above the same-voice threshold. The evidence already exists; nothing reads it for this case.
2. **Re-embed the opening span** once the following turn is attributed, and re-run assignment.
3. **Defer the row's speaker chrome** for a bounded window rather than committing to
   "Unknown speaker" as soon as the row commits.

(1) is the cheapest and uses machinery that already exists. It must be measured against the
brief-speaker replay and both harness legs before it is believed — a merge rule that is too eager is
how two people become one.

## Acceptance criteria

1. A new speaker's opening words carry that speaker's name once the engine has attributed them.
2. No row is attributed to a speaker whose centroid does not match it.
3. Measured on real meeting audio with several speaker changes, not synthetic fixtures.
4. Release harness unchanged: LibriSpeech DER 14.37% / B³-F1 0.967, AMI 27.65% / 0.905.

## Notes / updates

- 2026-08-05 — Filed from the owner's pasted transcript. Also recorded: the owner is right that this
  should have been found by running the real app against the meeting fixtures rather than waiting
  for a report. Every capture so far has been the LibriSpeech reader set, which has clean turn
  boundaries and long turns — precisely the shape that hides this.

## 2026-08-05 — measured on meeting audio, and the leading candidate falsified

**The capture that should have existed from the start.** Every caption capture in this run used the
four-reader LibriSpeech fixture: one voice at a time, long turns, clean boundaries. It cannot show a
speaker change mishandled. `speechmatics_meeting_attribution_of_turn_openings` drives a real
Speechmatics session on the AMI ES2004a slice instead — **23 speaker changes, 21 of 36 turns under
two seconds** — and refuses to fall back to the reader fixture rather than skipping quietly.

**What it found.** 265 rows, 28 unattributed, and none of them resolved. Their durations are
160–1240 ms, **median 400 ms** — "Yeah.", "The main", "that's".

**The leading candidate was wrong, and the measurement said so.** This ticket assumed the rows
carried a provisional cluster whose centroid could be compared against the following speaker's.
**Zero of them carry a cluster.** `MIN_EMBED_SAMPLES` is 1.2 s and the median row is 400 ms, so most
are physically too short to embed and no acoustic evidence for them can ever exist. The centroid
comparison was implemented, measured, found to change nothing (21 → 22, inside run-to-run noise) and
reverted.

**What actually fixes it is in the caption path, not the engine.** 27 of the 28 already fold into
the turn on screen since LUM-0205. The one remaining was a length split landing on an unattributed
segment, which opened a row with no speaker in the middle of somebody's sentence — a row that opens
while the speaker is unchanged opened *because the previous one grew too long*, so it is the same
turn continuing and now carries that turn's speaker.

Replayed through the caption rule: **18 rows a reader sees, zero of them "Unknown speaker."**

**Not closed.** The engine still mints six clusters for four people on this fixture
(`engine_speakers=6 durable_speakers=4/4`), which is the phantom-participant problem from a
different angle and is not addressed here. The rows are no longer visible as Unknown, but the
clustering underneath is still wrong.

### The six-clusters-for-four question, answered rather than left open

The same capture shows `engine_speakers=6` against four real participants, rows distributed
94 / 85 / 43 / 7 / 5 / 3. The obvious next move is to merge clusters whose centroids match. **That
was already tried, measured, and rejected**, and the reasoning is in `consolidate_local_first`:

> `assign_turn_acoustically` is already the local-first cluster decision: it compares each context
> with the current centroids at the session's managed threshold. Re-running a centroid-to-centroid
> merge afterwards is not an independent confirmation. In particular, two adjacent people can each
> have several internally consistent contexts yet still be close enough to collapse here, as the
> labelled native Soniox replay demonstrated (**15 readers became 13**).

It returns `Vec::new()` on purpose. Local-first is the path this capture exercises
(`live_transcript_buffer.rs:2375`), so the six clusters are the accepted cost of not merging, and
the alternative was measured as worse — losing two real people out of fifteen.

Gating a merge on authority instead does not help here either: the three small clusters are small
*because* they have few observations, so an authority-gated rule cannot reach them, while an
ungated one is the rule that lost two readers.

**So this is a clustering-quality limit, not a defect with a rule fix.** It is bounded by the
release harness — AMI ES2004a B³-F1 0.905 against a 0.90 floor, which is a thin margin worth
watching — and improving it means better evidence per turn, not better merging of the evidence
already there. Recorded here so the next reader does not re-run the experiment that already failed.

## 2026-08-07 — the "zero Unknown speaker rows" result is withdrawn. It was measuring the wrong thing.

**Reopened.** The capture above proved something narrower than it was reported as, and the
difference is the whole ticket.

`meetingCaptionQuality.test.ts` asserted `sentence.speakerId === null`. A row whose cluster the
engine never promoted carries a perfectly ordinary cluster id, so it passed that check — and still
renders **"Unknown speaker"**, because `buildSpeakerNameMap` maps a provisional cluster onto that
sentinel and `speakerCaptionName` returns it. "No row has a null speaker" and "no reader sees
Unknown" are different claims. The second one is the report.

The capture could not tell them apart either: it wrote `snapshot_segments()` and discarded
`snapshot_speakers_for_ui()`, which is the only place `match_source` lives.

**Fixed the evidence, then re-ran the paid leg.** The capture now writes the speaker list beside the
rows (one writer for all three vendors — Speechmatics had its own copy, and the drift its own
comment predicted is what hid this). Fresh Speechmatics AMI capture, 2026-08-07:

```
266 rows, 21 unattributed, durable_speakers=4/4, engine_speakers=6
A1 unknown   A2 unknown   A3 PROVISIONAL   A4 PROVISIONAL   A5 unknown   A6 unknown
```

Replayed through the caption path and resolved through the app's own `speakerCaptionName`:
**two rows render as "Unknown speaker"** —

- *"of symbols. You could think of. When"*
- *"at. It's obvious what you're"*

That is the owner's report, reproduced in a test for the first time. The test is now
`it.fails(...)`: it is the acceptance criterion, running, and fixing the defect turns it red so
nobody can leave it behind.

### Why the obvious repair is not the repair

Production already folds these. `LiveTranscript.tsx` and `LiveTranscriptPartialLayer.tsx` pass
`isProvisionalRowSpeaker` to `coalesceTrailingProvisionalTurn`, which is true for an attributed-but-
unpromoted cluster — so the fold rewrites the row's speaker id to the neighbour's. When the
unpromoted cluster is a real second person interjecting between two turns by the same speaker, that
puts one person's words under another person's name and erases the voice tag that exists to tell
them apart. Verified shape: `[A "Do you want"] [B "yeah"] [A "to take that one"]` renders as one
row, *"Ada: Do you want yeah to take that one"*.

Every test of this fold passes `speakerId == null` instead — the weaker predicate — so **the tests
have never exercised the rule production runs.** Same disease as the fixture blindness, one layer
down.

### Where the fix actually belongs

A3 and A4 are not two more participants. There are four people and six clusters, so they are
fragments of people who already have a cluster. Promoting them would show six participants;
folding them can attribute words to the wrong one. Both are wrong because the input is wrong.

This is the same root as **LUM-0209**: at the threshold the product ships, the engine splits four
people into seven clusters (0.45) or nine (0.55) — not the six measured at the sweep-best 0.40 that
every earlier report quoted. Fewer, truer clusters is the repair; the caption rule cannot invent
identity the engine did not establish.

**Blocked on the owner decision recorded in `ATTENTION.md`** (which threshold ships, or fix the
evidence first via LUM-0210).

## 2026-08-07 (later) — all three vendors measured, and the threshold was not the cause

The threshold shipped at 0.40 (LUM-0209) and **the visible symptom survived it**. Fresh paid
captures on all three vendors, each carrying its speaker list, replayed through the app's own
`speakerCaptionName`:

| vendor | rows a reader sees as "Unknown speaker" |
| --- | --- |
| speechmatics | 2 |
| soniox | 2 |
| elevenlabs | 2 |

Two on every vendor, and the same two lines each time. Identical across three independent vendors is
conclusive that this is the local engine, not an integration.

**The cluster table says exactly what is happening.** Four real participants, six clusters, on every
vendor:

| cluster | speechmatics | soniox | elevenlabs | promoted? |
| --- | --- | --- | --- | --- |
| A1 | 85 rows / 39.0 s | 19 / 33.4 s | 9 / 33.4 s | yes |
| A2 | 94 rows / 45.7 s | 23 / 38.9 s | 9 / 41.3 s | yes |
| A5 | 43 rows / 15.6 s | 9 / 14.1 s | 2 / 16.8 s | yes |
| **A6** | 7 rows / **2.8 s** | 1 / **2.6 s** | **0 rows / 0.0 s** | **yes** |
| **A3** | 5 rows / **1.6 s** | 1 / **2.0 s** | 1 / **1.8 s** | no — provisional |
| **A4** | 3 rows / **2.0 s** | 1 / **1.9 s** | 1 / **2.0 s** | no — provisional |

Three real people are A1/A2/A5. The fourth is somewhere in A3/A4/A6, which are all sub-three-second
fragments of people who already have a cluster.

**Two separate visible defects, not one:**

1. **A3 and A4 stay provisional and render "Unknown speaker".** This is the reported defect.
2. **A6 is promoted on the same evidence and renders as "Speaker N" — a phantom participant.** On
   ElevenLabs it owns **zero rows and zero seconds** and is still in the visible roster.

**The promotion gate is the inconsistency, not the clustering threshold.** A6 at 2.8 s is promoted
while A4 at 2.0 s is held. Lowering the match threshold cannot help either one: the problem is that
a two-second fragment has too little evidence to be joined to the forty-second turn it belongs to,
and the gate then either hides it (Unknown) or invents a participant (phantom).

**This is what LUM-0210 is for.** pyannote already decides which of *its* local speakers each frame
belongs to, which is direct must-link/cannot-link evidence — "this two-second fragment is the same
voice as that forty-second turn" — and it was computed, used for padding, and thrown away. It is now
carried out of segmentation (commit `f74af98b`) and nothing consumes it yet. Consuming it is the
repair for both defects above, and it does not require trading one fixture against another the way
a threshold move does.


## 2026-08-07 — fixed, and it was not the promotion gate either

The repair is upstream of both the caption and the gate. pyannote's segmentation
pass already assigns every run in a window a local speaker, so it has **already decided** which
sub-turns are one voice. That verdict was computed, spent on choosing padding frames, and then
discarded — every sub-turn was re-clustered from scratch by embedding cosine. Asking a 1.8-second
fragment to re-derive from audio what the model had just told us for free is what minted the extra
clusters.

Now a job's label-less sub-turns are grouped by `TurnOrigin::same_speaker_as`, the group decides its
cluster once from its strongest member, and the rest bind to that answer.

**Measured on the AMI ES2004a slice, all three vendors, after independent review:**

| | before | after |
| --- | --- | --- |
| engine clusters (4 real participants) | 6 | **4** |
| provisional clusters | 2 | **0** |
| rows a reader reads as "Unknown speaker" | 2 | **0** |
| durable speakers | 4/4 | 4/4 |

Identical on Speechmatics, Soniox and ElevenLabs — which is what settles it as the local engine
rather than any vendor integration. `meetingCaptionQuality.test.ts` now asserts the reader-facing
label directly instead of `it.fails`, and the release harness is unchanged and green at the shipped
threshold (LibriSpeech B³-F1 0.944 / DER 17.94%, AMI 0.905 / 27.65%).

### What the review caught, because it matters more than the result

Two independent reviewers blocked on the same defect in the first version, and both were right:
`observe_embedding_for_cluster` folded **padded** audio into a centroid with no gate. A recovered
short run's embedding window deliberately reaches into its neighbours' audio, and where both
neighbours are other voices `embedding_window` falls back to a symmetric window with no mask check
at all — so the vector can be mostly somebody else. LUM-0192 tolerates that on the stated grounds
that it "costs at most one mislabelled row and can never invent a participant". Folding it breaks
precisely that: at `embedding_count = 1`, which is a cluster's entire first window, the next fold
lands at weight one half and drags the voice half-way toward a stranger permanently. It also pushed
the count to `MIN_EMBEDDING_OBSERVATIONS_FOR_AUTHORITY`, lowering the bar for naming that voice from
the library and arming it to veto a correct merge — the over-splitting this ticket exists to fix,
made durable.

A padded turn now takes the group's identity and never teaches it. The reused id and its timeline
span are the whole repair; the fold contributed nothing, and re-measuring after removing it produced
identical numbers.

Four further defects from the same review, all fixed: a width mismatch silently erased an
established centroid instead of refusing (its sibling `observe_turn_embedding` refuses); the
method's `bool` return was documented as the guard against attributing an unusable embedding or a
merged-away cluster and then dropped at its only call site; the give-up return after twenty
consecutive embedding failures skipped the span flush, losing spans the previous code had already
written and which are the last that session records; and groups were ordered by pyannote's speaker
index, a number explicitly meaningless on its own, rather than by earliest start — which put the
engine's identity decisions in an arbitrary order.

Engine tests now cover the contract, including the two cases that failed against the first version.

## 2026-08-11 — Tracker synchronization

GitHub issue #271 and every required Project field are now synchronized. The work selected
`ai-regression-testing` for short-turn, failed-embedding, ordering, and all-vendor mutations.

## 2026-08-12 — the owner tested the shipped product, and this is what changed

The owner ran the real desktop app and reported five symptoms. Work landed the same day, verified in
the native interactive lane and by red-before/green-after tests. Commits on
`feat/phase1-app-hardening`:

- `62902f4` a brief speaker gets their own name
- `a23cd5d` live captions open themselves while recording
- `369a0cc` a speaker's name is never taken away once shown
- `7c4e8fe` a merge keeps the speaker with more evidence, not the earlier one
- `97a2dcd` a long same-speaker paragraph has room to breathe
- `04309c8` a name survives the merge that takes its cluster away

Measured in the native lane on the registered AMI clip: **the live-caption lag is the vendor, not
Lumen** — every final took 4.8–5.6 s at Soniox against a 0.0–0.1 s Lumen uplink, 13 of 13.

# LUM-0206 — A new speaker's opening words stay "Unknown speaker" forever

**Status:** Open
**Track:** desktop-quality
**Priority:** P0
**Owner:** Unassigned
**Created:** 2026-08-05
**Updated:** 2026-08-05
**Related:** LUM-0205 (fixed the moving), LUM-0192 (attribution latency), LUM-0134 (voice tags)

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

# LUM-0277 — The device owner is known, and the engine still has to guess

**Status:** In Review — landed on main; the guarantee is enforced, the overlap fixture that would let it pay is not built
**Track:** desktop-quality
**Priority:** P0
**Type:** bug
**Owner:** Numan Ibn Mazid
**Created:** 2026-09-02
**Updated:** 2026-09-02
**Issue:** #365
**Landed:** commit 6e795cd8
**Related:** LUM-0276 (the cohort-normalised assignment this builds on, and
where the provenance signal was first measured and set aside)

## Problem

After LUM-0276 the engine no longer names the wrong person on a degraded call —
wrong rows went to zero. It pays for that with silence: **43% of rows on the
degraded fixture have no owner at all**, measured and split, every one of them
an attribution failure rather than a missing name.

Those rows are unowned because `local_range_evidence` refuses to guess: two
overlapping clusters make a row `Ambiguous`, and a single cluster covering less
than half of it yields `None`. Both bars are deliberate and both were tuned
across LUM-0267; loosening either trades directly back into wrong names, which
is the failure this product cares about most.

So the unnamed rate cannot be won back by relaxing confidence. It can only be
won back by giving the engine **more evidence**.

## The evidence it already has and throws away

Lumen records two physically separate sources: the **microphone**, which is the
person at this machine, and **system audio**, which is every remote
participant. Which channel carried a sound is not a similarity score to be
thresholded — it is a fact, and it is free.

`Mixer::drain_one_chunk` computes it fifty times a second:

```rust
*state.mic_rms_out.lock().unwrap() = mic_rms;
*state.sys_rms_out.lock().unwrap() = sys_rms;
```

and writes it into a `Mutex<f32>` that is overwritten on the next tick. The only
reader in the codebase is the UI level meter (`mic_rms().max(system_rms())`).
Nothing timestamps it. Nothing retains it. By the time diarization sees the
audio it is a single summed mono stream with no memory of where anything came
from.

## Measured, on the conference fixture

The fixture renders reader A as the local microphone and B/C/D as a far end, so
channel truth is exact:

```text
provenance verdict correct on 30/30 turns

spk  turns   speech   share  channel
A        9    32.3s   33.4%  MIC (local)
B        7    19.1s   19.7%  SYSTEM (far end)
C        7    24.6s   25.4%  SYSTEM (far end)
D        7    20.8s   21.5%  SYSTEM (far end)
```

**Thirty turns out of thirty.** A third of all speech in that meeting belongs to
a speaker the product can identify with certainty and currently identifies by
guessing from a compressed cosine.

## Why this was set aside once already, and why that was too narrow

LUM-0276 tested provenance and found it worth about three DER points, with
clustering unaffected. That test asked whether *summing* the channels degrades
clustering, and the answer was genuinely no.

It was the wrong question. The value is not in undoing the sum — it is that
provenance is **continuous** where embeddings are **sparse**. A row with only
40% embedding coverage, which `local_range_evidence` must currently refuse, can
have 100% provenance coverage saying the entire row came from one channel. That
is exactly the gap the unnamed rate lives in, and it is invisible to a DER
measurement of clustering quality.

## Approach

1. Retain provenance: a timestamped, bounded per-tick track written beside the
   audio, carrying the mic and system energy the mixer already computes.
2. Make it queryable for any `[start, end)` window, answering with the fraction
   of the window each channel carried, or nothing when the window is not
   covered.
3. Use it as a **constraint, never a guess**: a window carried entirely by one
   channel cannot belong to a cluster established on the other. This removes
   wrong candidates; it never invents an owner.
4. Feed the replay lane a real provenance track derived from the conference
   fixture's separate channels, so every claim here is measured on the same
   harness as the rest.

## Out of scope

- Un-summing the mixed stream, or changing what is recorded or sent to any
  vendor. This reads a signal that already exists.
- Separating the far-end voices from one another. They share one channel and
  provenance says nothing about which of them is talking; that stays the
  embedder's job.
- Windows and Linux behaviour differences. The signal is the mixer's own RMS and
  is platform-independent.

## Acceptance criteria

1. Provenance is retained per tick and queryable for an arbitrary window.
2. A window confidently carried by one channel is never assigned to a cluster
   established on the other.
3. On the conference fixture, unowned rows fall, and wrong rows stay at zero.
4. Every existing harness leg stays inside its gate.

## Verification

- `scripts/speaker-harness.sh` — every leg.
- The conference leg, whose `unidentified split` line is the number this ticket
  exists to move.
- `cargo nextest run` for the desktop binary.

---

## Update — 2026-09-02: built, enforced, and honest about what it moves

The track is built, wired from the mixer to the engine, and measured. It works,
and it does **not** move a single scored number on any fixture in this
repository. Both halves of that need saying.

### It works, and here is the evidence

The conference fixture's own two channels generate a real provenance track —
the same RMS pair `Mixer::drain_one_chunk` computes, at the same 20 ms cadence,
from the same audio before the sum. Fed through the live replay, the per-cluster
channel tally comes out:

```text
track=true tallied_clusters=6 sole_local=Some(<local cluster>)
  cluster-1: l14/r0 = Local   <- the device owner, 14 observations, not one wrong
  cluster-2: l0/r10 = Remote
  cluster-3: l0/r3  = Remote
  cluster-4: l0/r8  = Remote
  cluster-5: l0/r5  = Remote
  cluster-6: l2/r1  = None      <- mixed history, correctly refuses to claim either
```

Fourteen out of fourteen on the local speaker, four far-end clusters correct,
and the one cluster with a mixed history declining to assert an affinity rather
than guessing from a majority of three. The standalone verdict rule is covered
by eight unit tests including speaker leakage into the microphone, overlapping
speech, silence, and the difference between "not recorded" and "cannot tell".

### It moves nothing measurable, and the reason is structural

Every unnamed row on the conference fixture is a far-end row. Reader A is the
local microphone, is not codec-degraded, and is never confused; the confusion is
entirely among B, C and D, who **share one channel**. Provenance has nothing to
say about which of three people on the same cable is talking, and it never
claimed to.

So the fixture that reproduces the reported bug is the wrong fixture for this
signal, and building one designed to show it off would be constructing a test to
justify a change rather than to check it.

### Why it ships anyway, unlike the promotion pass

The previous attempt (LUM-0276) was reverted for moving nothing. This is
different in a way worth being precise about: that attempt had a mechanism whose
*only* purpose was to move a number, and it did not. This one makes a class of
error **impossible**, and the guarantee is enforced:

> A row the microphone carried is never attributed to a cluster whose every
> observation arrived from the far end.

That is the owner's "detects another speaker as one speaker" — their own voice
welded to a remote participant — and it is the one failure no threshold can fix,
because a cosine cannot know which cable a sound arrived on.

`a_microphone_row_is_never_given_to_a_far_end_cluster` asserts it. **Verified
non-vacuous**: with the rule removed the test fails with "a row the microphone
carried was handed to a far-end cluster". The first version of that test passed
either way — the coverage bar was refusing the row for unrelated reasons — and
checking it against the rule removed is what caught both that and a real gap,
because the constraint had not been applied on the well-covered path at all.

### Measured

Every harness leg unchanged: LibriSpeech-20 DER 17.94%, meeting 14.87%, AMI
22.74%, live 22/1/7 with 4/4 readers, conference 17/0/13 with 4/4.
`cargo nextest run` 1563 passed, 0 failed. No new clippy warnings.

### What would make it pay

An overlap fixture. When the owner talks over a remote participant the two
voices genuinely blend in the summed stream, and provenance is the only signal
that still separates them. Nothing here models that yet, and it is the next
thing worth building for this ticket.

---

## Update — 2026-09-02 (last): four fixtures, and why none of them pays

The update above said an overlap fixture was what would let this show a benefit.
Three more were built first, because they are cheaper and each tests a different
reason the local speaker might be confusable. None moved a number, and together
they explain why.

| fixture | local speaker | with vs without provenance |
|---|---|---|
| conference 24k | clean mic, 33% of speech | identical |
| conference 8k | clean mic, 33% of speech | identical |
| degraded local mic (200-4000 Hz + pink noise at -26 dB) | noisy mic, 33% of speech | identical |
| brief local speaker | noisy mic, **4.0 s of 108 s** | identical |

The last one was the most promising and the most conclusive. It models the
person who mostly listens — "yeah", "agreed", "wait, which one?" — which is the
host on most calls and the hardest speaker in a room to keep separate, because a
brief speaker forms a weak cluster late and that is exactly when a stronger one
absorbs them.

It did not fail for the reason it was built to test. The instrumented tally
shows the machinery working on the case it was supposed to struggle with:

```text
clusters=4 sole_local=Some(<local cluster>)
  <local>:   l3/r0  = Local     <- 3 observations from 4 seconds of speech, correct
  <remote1>: l0/r30 = Remote
  <remote2>: l0/r12 = Remote
  <remote3>: l0/r1  = None
```

The local speaker is identified, the rule fires, and no row changes.

### The finding

**In every fixture that can be built from this corpus, the local speaker is
handled correctly by acoustics alone.** Every failure is a far-end confusion:
three readers sharing one channel and one codec, which provenance cannot divide
and never claimed to. The signal is correct — 30 of 30 turns even with a
degraded, noisy microphone, because it does not depend on audio quality at all —
and it is correct about something these fixtures never get wrong.

That is not a reason to remove it. The guarantee it enforces is real, is tested
against its own removal, and describes a failure that was actually reported. But
it is a reason to stop trying to demonstrate it here, and to say plainly that
its value is currently unmeasured rather than implied.

### What would actually test it

Genuine overlap: somebody talking **over** a remote participant, so two voices
blend in the summed stream rather than alternating in it. Every fixture in this
repository, including all four above, has exactly one person speaking at a
time — so the sum never destroys anything and there is nothing for provenance to
recover. Building that means a reference with concurrent segments and a
row-truth lane that can express a row two people share, which the scorer already
half-anticipates ("rows shared by two speakers (unattributable as one row)").

That is the next piece of work for this ticket, and it is a fixture problem
rather than an engine one.

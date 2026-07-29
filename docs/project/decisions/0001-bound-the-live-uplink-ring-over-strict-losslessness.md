# 0001 — Bound the live uplink ring; strict losslessness loses to bounded liveness

**Date:** 2026-07-28  
**Status:** Accepted  
**Decider:** Product owner (acting CEO)  
**Related:** LUM-0090, LUM-0144, LUM-0063, LUM-0130

## Context

Lumen's Soniox live path keeps a **lossless** uplink ring: every captured sample
is retained until the vendor socket accepts it. There is no cap and no eviction
(`apps/desktop/src-tauri/src/audio/buffer.rs:10`, `push` at `:49-54`). The only
shed path, `skip_to_live` (`buffer.rs:98-106`, invoked at
`soniox.rs:446-462`), is **off by default** (`settings.rs:789-791`).
`max_ring_seconds = 2.0` caps nothing — it is only a log threshold inside the
disabled branch (`soniox.rs:463-468`).

The intent was honourable: never drop a word the user said.

**Measured outcome on a real 37-minute meeting (2026-07-28):** end-to-end delay
from speech-end to committed line ran to a **median of 74.6 s and a peak of
167.2 s**, with **149.92 s** of audio retained in the ring. Sustained recovery
drains at only **1.16× realtime**, so clearing a 167 s backlog needs 17.3 minutes
of continuous speech. It never recovers inside a normal meeting. The owner's
report was *"more than 1 minute delay"* — an understatement.

Worse, an unbounded ring interacts with the stop path: `receive_loop` arms its
15 s finalization deadline the moment stop is pressed
(`soniox.rs:606-613`) while `flush_and_finalize` (`soniox.rs:501-522`) is still
pushing the entire ring. A short session whose audio never drained can therefore
commit **nothing at all**. Strict losslessness degrades into total loss.

## Decision

**Bound the uplink ring unconditionally, independent of the `skip_to_live`
setting.** Past a cap, shed the oldest retained audio, record it through the
existing `record_dropped_audio` so the loss is typed and durable, and let the
existing LUM-0130 reliability machinery mark the transcript
`completion_state: incomplete`.

Liveness is the feature. A caption that arrives 167 seconds late has already
failed the user, and holding it hostage to completeness converts a degraded
meeting into a lost one.

## Why the usual objection does not apply

The recorded audio is **not** at risk. The WAV writer is fed independently of the
uplink ring (`mixer.rs:427-434` vs `:436`), so shedding uplink backlog **cannot
gap the recording**. The full audio remains on disk, encrypted, and can be
re-transcribed in batch. We are choosing to degrade the *live caption* for a
window of audio, not to destroy the audio.

The speaker-identity objection was already engineered away by LUM-0063: the
acoustic tap is fed at drain, not at push, so shedding does not corrupt the
speaker timeline.

So the real trade is: **a marked, bounded gap in live captions** versus **an
unbounded delay that can end in a transcript with nothing in it**. That is not a
close call.

## Consequences

- Live captions stay near realtime under backpressure.
- Some audio will not be transcribed live. It must be surfaced honestly — a
  typed `dropped_audio_ms`, an incomplete transcript state, and a visible
  indication rather than a silent hole. Failing loudly is the point.
- Batch re-transcription becomes the recovery story for shed windows, and should
  be offered rather than assumed.
- Accuracy scoring must treat shed audio as missing, not as an error, so vendor
  bakeoff numbers stay comparable.

## What would reverse this

A measurement showing that a bounded ring materially degrades WER or attribution
on a real meeting *without* a corresponding liveness gain. The cap value itself is
a tuning question and is deliberately not fixed here; it belongs in LUM-0090 with
a measurement attached.

## Notes

This decision is about the **default**. Users who genuinely prefer completeness
over liveness can keep a lossless mode, but it must not be the unmarked default,
because its failure mode is invisible until the meeting is over and unrepeatable.

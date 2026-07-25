# Speaker identification and live transcription labelled audit — 2026-07-25

**Tickets:** LUM-0090, LUM-0103, LUM-0119  
**Status:** implementation complete; owner live verification remains  
**Scope:** managed Soniox live transport, local diarization/clustering, named voice-library matching,
and the benchmark contract used to judge them

## Executive result

The reported `44.4s lag · 44.4s arrival` was not on-device acoustic inference time. Both values were
the same upstream timestamp deficit. The relay trace showed 44.46 seconds between PCM accepted from
the desktop and PCM whose Soniox WebSocket send callback had completed. That deficit decomposed into
the relay's 30-second hidden socket allowance, its two-second application queue, and 12.5 seconds of
silently discarded audio.

The production route now uses Soniox's scoped temporary API key and connects the desktop directly to
Soniox. This is the provider's documented lowest-latency architecture. The relay remains available
as fallback, but its hidden socket allowance is capped at three seconds and its application queue
holds 60 seconds so a repeat of this incident cannot silently delete audio and permanently desync
speaker-extraction timestamps.

The speaker benchmark also had a material validity defect. Its “full pipeline” headline scored only
turns that segmentation found and the embedder accepted. A missed reference speaker disappeared
from the denominator, allowing the difficult four-speaker fixture to print B3-F1 `1.000` after the
pipeline found only two speakers. The harness now reports zero-collar, overlap-aware, time-weighted
DER with missed speech, false alarm, and confusion components.

## Live-lag evidence

The owner session began healthy and then accumulated transport backlog:

| Session point | Relay queue | Vendor gap | Finality | Dropped | Arrival/caption gap |
|---|---:|---:|---:|---:|---:|
| Start | 0.0 s | 0.4 s | 4.1 s | 0.0 s | about 5 s |
| Growing | 7.0 s | about 4 s | about 4 s | 0.0 s | 10.9 s |
| Failure peak | 44.5 s | reported negative because the send-callback clock froze | 4.1 s | 12.5 s | 44.4 s |

At the peak, the relay reported:

- desktop PCM accepted: `234180 ms`;
- Soniox send callbacks completed: `189720 ms`;
- Soniox total processed clock: `194400 ms`;
- Soniox final processed clock: `190320 ms`;
- application queue: `2000 ms`;
- dropped audio: `12500 ms`.

The apparent negative vendor gap was physically impossible. It occurred because
`upstreamAudioSentMs` advanced in the WebSocket completion callback while Soniox's processed clock
continued to arrive. The metric now advances when the transport accepts a chunk; callback errors
still close the failed stream.

The 12.5-second audio deletion was not only a transcript-completeness problem. Soniox timestamps
subsequent tokens on the shortened audio stream, while the desktop acoustic tap remains on the full
capture timeline. Every later local speaker window is therefore read from the wrong place. This is
a direct mechanism by which one transport stall degrades speaker identification after the network
appears to recover.

Soniox documents that realtime audio should be sent at realtime or near-realtime speed and that
large catch-up bursts can terminate a connection. For that reason, a sustained 2–3× relay drain was
tested but rejected. Soniox separately recommends direct streaming when lowest latency is the goal,
and supports client-safe, short-lived `transcribe_websocket` keys with single-use and session-duration
limits. See [realtime considerations](https://soniox.com/docs/stt/core-concepts/real-time-considerations),
[direct stream](https://soniox.com/docs/guides/direct-stream),
[proxy stream](https://soniox.com/docs/guides/proxy-stream), and
[temporary key API](https://soniox.com/docs/api-reference/auth/create_temporary_api_key).

## Corrected diarization metric

The new scorer follows the standard DER definition:

```text
DER = (missed speaker time + false-alarm speaker time + confused speaker time)
      / total reference speaker time
```

It applies an optimal global one-to-one speaker mapping, uses no forgiveness collar, and includes
overlap. Unit tests cover label permutation, a missed 250 ms overlapping speaker, false speech, and
speaker confusion. This matches the metric contract documented by
[DIHARD dscore](https://github.com/nryant/dscore).

B3-F1 and purity remain useful clustering diagnostics, but they are no longer presented as DER and
cannot pass a pipeline that omitted reference speech.

## Labelled clean-audio results

Executed inputs:

- locally cached VoxConverse `cqfmj` and `fuzfh` audio with exact JSON/RTTM truth;
- 20 distinct readers from the official LibriSpeech `test-clean` release, concatenated at exact
  known boundaries. Source: [OpenSLR SLR12](https://www.openslr.org/12/).

VoxConverse's owner page currently says its audio is unavailable, so these existing fixtures remain
useful regressions but are not a new reproducible download path. Source status:
[Oxford VGG VoxConverse](https://www.robots.ox.ac.uk/~vgg/data/voxconverse/).

### Shipping pipeline at acoustic clustering threshold 0.45

| Fixture | Truth | Hypothesis clusters | B3-F1 | DER | Miss | False alarm | Confusion |
|---|---:|---:|---:|---:|---:|---:|---:|
| `cqfmj` clean | 4 | 2 | 1.000 | 12.34% | 11.12% | 1.15% | 0.07% |
| `fuzfh` clean | 3 | 3 | 1.000 | 12.81% | 4.72% | 4.35% | 3.74% |
| LibriSpeech exact-boundary mixture | 20 | 19 | 0.980 | 17.05% | 10.62% | 0.00% | 6.43% |

The exact-count failure on `cqfmj` is dominated by two brief interjection speakers. The old score
hid them. On the 20-reader fixture, threshold 0.60 produced the exact count and the best measured
DER (`15.95%`), but the same threshold worsened `cqfmj` to `13.90%`. A global threshold increase is
therefore not justified by the current set.

### Segmentation experiments

| Fixture/mode | Shipping-threshold DER | Best swept DER | Result |
|---|---:|---:|---|
| `cqfmj` production | 12.34% | 12.34% | two of four speakers represented |
| `cqfmj` padded | 11.57% | 10.83% | improves short-turn coverage, still only three clusters |
| `cqfmj` padded-dense | 11.57% | 9.12% at threshold 0.50 | strongest difficult-fixture result |
| `fuzfh` production | 12.81% | 12.81% | baseline |
| `fuzfh` padded | 12.81% | 12.81% | no benefit |
| `fuzfh` padded-dense | 17.52% | 17.52% | regression from false speech/over-segmentation |

Padding and dense candidates are not enabled in production. The cross-fixture regression proves
that shipping either globally would be tuning to one meeting rather than improving the product.

## Deterministic bad-audio results

The `cqfmj` reference timing was preserved while FFmpeg generated temporary, uncommitted variants
from the byte-identical clean source. Fixed transform parameters and seed `20260725` were used.

| Variant | Shipping-threshold DER | Change from clean | Dominant effect |
|---|---:|---:|---|
| clean | 12.34% | — | short-speaker misses |
| level reduced 24 dB | 12.32% | -0.02 pp | no meaningful change |
| hard clipped after +18 dB gain | 13.24% | +0.90 pp | additional missed speech |
| 8 kHz narrowband, upsampled to 16 kHz | 15.46% | +3.12 pp | additional missed speech |
| white noise at 0 dB SNR | 30.05% | +17.71 pp | 17.65% confusion |

On the 0 dB SNR variant, threshold 0.50 reduced DER to `15.25%`; this did not degrade clean `cqfmj`,
but broader natural-meeting validation is required before changing the global clustering floor.
Noise from [MUSAN](https://www.openslr.org/17/) and RIR/noise from
[OpenSLR SLR28](https://www.openslr.org/28/) are the next provenance-controlled corruption sources.

## Named speaker-identification safety

A new ignored, opt-in test opens the profile database with SQLite read-only flags and compares
labelled public impostors against the exact device-local library without printing profile names or
writing learning data.

Results against the 18 profiles loaded in the reported session:

| Input | Public impostors | False accepts, one observation | False accepts, two-observation authority |
|---|---:|---:|---:|
| LibriSpeech clean | 20 | 0 | 0 |
| LibriSpeech + deterministic 0 dB SNR white noise | 20 | 0 | 0 |

For clean impostors, the best-profile cosine was `0.254` at p50, `0.362` at p95, and `0.401` max,
below both the authority floor and the stricter single-observation floor. At 0 dB SNR, max cosine
was `0.377`. This supports retaining the current precision-first profile matching gates.

The present speaker problem is therefore not an observed open-set tendency to attach one of the 18
known names to arbitrary public voices. The measured problems are short-speaker omission, noisy
cluster confusion, and transport-induced timestamp loss.

## Terminal `Unknown speaker` audit

Read-only inspection of the newest completed local session found 10/88
user-visible unknown rows (11.4%): six rows had no speaker reference and four
referenced evidence-bearing but still-provisional local clusters. The older
relay-stalled session contained 125/466 (26.8%), consistent with the documented
audio-clock misalignment.

The newest four provisional rows totalled only 2.82 seconds. One 120 ms
interjection lay between close rows attributed to the same durable speaker and
is safe to collapse. The other fragments were at startup or between different
speakers and must not be named by adjacency alone. The stop-time repair now:

- first assigns a null row when every overlapping acoustic observation agrees
  and covers at least half of the text-final span;
- then repairs a short null/provisional run only when both close neighbours
  carry the same speaker;
- otherwise keeps the explicit terminal `Unknown speaker` label.

Focused tests cover late evidence, conflicting evidence, same-speaker
interjections, different-speaker handoffs, one-sided tails, and long unknown
runs. A fresh isolated native replay is still needed to measure the
post-change row ratio; zero unknowns is not an honest goal on overlap, clipped
speech, or insufficient acoustic evidence.

## Implemented changes

1. Managed Soniox provisioning mints a server-side, single-use, 60-second temporary key scoped to
   `transcribe_websocket`, with a 3,600-second connection ceiling and the Lumen session id bound as
   `client_reference_id`. The master key never reaches the desktop.
2. The desktop dispatches a direct Soniox grant to its native Soniox streamer and applies the signed
   endpoint policy. BYOK Soniox remains direct and preserves its existing endpoint default.
3. The relay fallback caps hidden WebSocket audio at three seconds, holds 60 seconds in its observable
   application queue, and no longer measures sent audio using a callback delayed by the failure.
4. The diagnostic label now says `Live captions + acoustic ID`; the two upstream-derived values are
   called `caption gap` and `upstream`, preventing them from being read as ONNX inference latency.
5. The real-audio harness reports true time-weighted DER components and includes missed reference
   speakers in its denominator.
6. The opt-in open-set test measures false accepts against a read-only real profile library.
7. Stop-time speaker convergence replays late local acoustic evidence over null transcript rows,
   and collapses a brief provisional fragment only when close left/right neighbours agree on the
   same speaker. Conflicting evidence, one-sided tails, and real handoffs remain `Unknown speaker`.
8. Soniox direct uplink now coalesces the 20 ms capture ticks into 100 ms wire messages, drains the
   final partial batch, requests one stop-time manual finalization, and waits up to 15 seconds for
   the documented `<fin>` acknowledgement. It does not periodically force finalization during a
   meeting, preserving Soniox's available diarization context.
9. ElevenLabs direct uplink likewise uses 100 ms wire chunks, drains its final capture tail, pairs
   the bare and timestamped committed events into one durable result, and retains a bounded
   stop-time fallback when only the bare event arrives. Because one commit can span several people,
   timestamped words are split at local acoustic-speaker changes before durable rows are written.
10. The desktop consumes the managed direct grant's `wssUrl` for Speechmatics, Soniox, and
    ElevenLabs after validating that the host belongs to the selected vendor. A managed temporary
    token can neither be silently sent to another host nor drift from the server-selected endpoint.

## Credentialed all-vendor live verification

The repository has exactly three implemented live desktop adapters:
Speechmatics, Soniox, and ElevenLabs. AssemblyAI is implemented for batch/recap
capabilities but is not a Lumen live backend. The new
`pnpm --filter @lumen/api live:probe` runner minted fresh scoped credentials,
paced byte-identical PCM16 mono 16 kHz audio from the sample clock, retained
partial/final/completion events, and never persisted credential values.

### Exact-transcript lane

The same complete 20.055-second LibriSpeech `1089-134691-0009` utterance was
sent in 100 ms chunks. Its 49-word owner transcript describes the entire
selected waveform; unlike the separate 8-second-per-reader fixture, it is valid
WER truth.

| Vendor | Result | First partial | First stable final | Completion | WER | p95 final arrival lag |
|---|---|---:|---:|---:|---:|---:|
| Speechmatics | Pass, full tail | 1.275 s | 2.669 s | 20.389 s | 0/49 (0.00%) | 1.940 s |
| Soniox | Pass, `<fin>` and both cursors at 20.160 s | 1.377 s | 7.028 s | 20.656 s | 2/49 (4.08%) | 8.757 s |
| ElevenLabs | Pass, post-commit quiet completion | 2.650 s | 20.609 s | 21.361 s | 0/49 (0.00%) | 1.010 s |

ElevenLabs' first stable final at Stop is expected for this uninterrupted
utterance under VAD commit; its partial stream is therefore a required part of
the live UI, not optional decoration. Soniox partials were prompt, but its
stable-final distribution remained materially slower than Speechmatics and
must stay visible as a separate metric.

### Three-reader speaker-label lane

The first 24 seconds of the exact-boundary LibriSpeech reader fixture contains
three known, non-overlapping readers. It was used only for speaker labels and
completion: its source utterances are intentionally clipped to eight seconds,
so their full sentence text was rejected as WER reference.

| Vendor | Anonymous live speaker labels | Expected contract | First partial | Completion |
|---|---|---|---:|---:|
| Speechmatics | `S1`, `S2`, `S3` | Three vendor-diarized readers | 1.234 s | 24.388 s |
| Soniox | `1`, `2`, `3` | Three vendor-diarized readers; cursors 24.120 s | 1.378 s | 24.324 s |
| ElevenLabs | none | Realtime API has no diarization; local acoustic engine owns speakers | 2.446 s | 25.469 s |

The ElevenLabs row verifies the vendor contract, not local identity accuracy.
The production normalizer now prevents a long no-diarization commit from being
assigned wholesale to one person by splitting its words on Lumen's completed
local acoustic timeline. The frozen native replay remains the acceptance gate
for the resulting identities.

### Soniox failure retained, not discarded

The original empty-frame EOS probes authenticated but did not return
`finished:true`; one ended in `request_timeout` after finalization. With a
stop-time `finalize` request, Soniox returned `<fin>`, the complete text, and
processing cursors beyond the fixture tail. On repeated eight-second runs,
100 ms chunks completed at 9.185 s versus 18.645 s for 20 ms chunks. This is
not enough repetition to claim a universal 2× speed-up, but it is consistent
with the owner's 100–120 ms examples and justifies the lower-message-rate
production cadence.

Raw reports remain outside Git under `${TMPDIR}`:

- `lumen-live-probe-exact-librispeech-all-vendors-2026-07-25.json`;
- `lumen-live-probe-three-reader-all-vendors-2026-07-25.json`;
- `lumen-live-probe-soniox-finalize-close-{20,100}ms-2026-07-25.json`.

One credentialed pass is protocol and regression evidence, not a claim of
statistical production perfection. The frozen multi-meeting and adverse lanes
below remain required for final acceptance.

## Acceptance suite and remaining gates

The corpus selection, exact subsets, licenses, adverse transforms, and metric definitions are in
[the labelled-corpus research note](../research/speaker-identification-live-transcription-labelled-audit-corpora-2026-07-25.md).
The primary next acceptance set is eight frozen NOTSOFAR-1 meetings, pairing close-talk enrollment
with far-field identity and diarization. NOTSOFAR-1 is specifically designed for multi-talker,
far-field meeting transcription and publishes meeting metadata and scoring tooling:
[official repository](https://github.com/microsoft/NOTSOFAR1-Challenge).

Before LUM-0090 or LUM-0119 can close:

- owner live verification must confirm the managed grant is `direct/soniox`, not `relay`;
- run at least 60 minutes of sample-clock-paced clean audio with no monotonic backlog and no event
  above ten seconds;
- record capture, engine-enqueue, vendor-processed, result-receipt, and UI-commit clocks separately;
- verify final processed duration is within one packet of source duration and the stop tail is kept;
- run the frozen NOTSOFAR suite plus the MUSAN/RIR fault matrix;
- report DER/JER, WER/tcpWER, short-turn and overlap recall, named identity false accept/reject, and
  partial first-emission/stability latency;
- choose segmentation or threshold changes only on development meetings, then evaluate the frozen
  acceptance set once.

The direct route removes the concrete 44-second relay backlog mechanism. It does not constitute an
owner-live pass by itself, and no “perfect” speaker-quality claim is made from the current fixtures.

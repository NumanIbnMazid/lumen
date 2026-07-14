# Live transcription and speaker experience standard — 2026-07-14

## Scope and method

This note defines a product and QA standard for Lumen's live transcript and
speaker experience. It uses current first-party vendor documentation and public
API contracts. Product targets below are Lumen engineering targets inferred from
those documented capabilities; they are not vendor SLAs.

## Executive conclusion

A high-quality live transcript has two visually distinct data lanes:

1. **Committed history** is append-only. Final text and its row position never
   change.
2. **One provisional tail** is replaced in place as the vendor revises it. It is
   never appended as a second row, never reserves a permanent speaker number,
   and becomes committed atomically when final text arrives.

Speaker diarization and speaker identity are also different jobs. A provider's
live label answers “which current voice cluster?” and can be temporarily wrong.
A stable name such as “Alice” must come from a confidence-gated enrolled identity
layer. Lumen should show uncertain live identity honestly, keep the row stable,
and revise only the badge in place.

The current vendor contracts make “instant, final, and always correct” impossible:
both vendors explicitly trade context for latency. The correct objective is
sub-500 ms provisional feedback, bounded finalization, stable UI, measurable
speaker-set accuracy, and no confident false name.

## The experience contract

### Transcript presentation

- Render finalized segments as immutable, timestamp-ordered history.
- Maintain exactly one mutable partial tail per active stream/channel. Replace
  its contents on every vendor partial event; do not append partial snapshots.
- Preserve the tail's DOM/virtual-list identity while its text or speaker hint
  changes. A revision must not animate as a new row, reorder history, or trigger
  auto-scroll by itself.
- Distinguish provisional text without harming readability: use the existing
  subdued token color and a short status such as “Live”. Avoid spinners and
  repeated “Identifying…” rows.
- Auto-follow only while the user is already at the live edge. Once the user
  scrolls up, revisions and new finals must not pull the viewport away; provide
  one explicit “Jump to live” control.
- At finalization, replace/merge the provisional tail atomically. There must be
  no blank frame, duplicate line, or text jumping between rows.

This matches the public contracts used across major streaming APIs. Speechmatics
defines partials as immediately emitted and revisable, while finals are never
updated; its current guide says partials typically arrive in under 500 ms.
[Speechmatics output and latency](https://docs.speechmatics.com/speech-to-text/realtime/output)
Soniox says non-final tokens can change, disappear, or be replaced; final tokens
arrive once and never change. Its official example resets the non-final token
list on every response.
[Soniox real-time transcription](https://soniox.com/docs/stt/rt/real-time-transcription)
Google exposes the same split as `isFinal` plus interim `stability`, while AWS
adds word-level `Stable` flags and recommends visually distinguishing unstable
words rather than waiting for text bursts.
[Google StreamingRecognitionResult](https://docs.cloud.google.com/speech-to-text/docs/reference/rest/v2/StreamingRecognitionResult)
[AWS streaming partial results](https://docs.aws.amazon.com/transcribe/latest/dg/streaming-partial-results.html)

### Speaker presentation

- Treat provider labels (`S1`, `S2`, Soniox token `speaker`) as session-local,
  provisional cluster hints, not person identity.
- Until a cluster is sufficiently supported, show a neutral state such as
  “Identifying…” and do not allocate a visible `Speaker N` slot. The first
  confirmed anonymous voice is `Speaker 1`; discarded hypotheses leave no gap.
- A provisional speaker change updates only the current badge. It never creates
  a second line for the same words.
- Once a finalized row has a confirmed internal speaker identity, later rolling
  windows must not rewrite it unless an explicit, auditable reconciliation pass
  has stronger evidence. User corrections always win.
- Prefer “Unknown speaker” over a low-confidence known-person guess. False
  naming is more harmful than delayed naming.
- Names are canonical Lumen voice-profile IDs. Provider labels and vendor-native
  identifiers are evidence attached to that identity, not primary keys. This is
  required for Speechmatics ↔ Soniox continuity because Soniox's current
  WebSocket contract documents diarization labels but no known-speaker enrollment
  input.

Speaker identification is part of accessible caption meaning: W3C's explanation
of live captions includes identifying who is speaking, not just dialogue.
[W3C WCAG 2.1, live captions](https://www.w3.org/WAI/WCAG21/Understanding/captions-live.html)

### Measure latency as a pipeline, not one number

Record these timestamps for every result without logging audio or vendor keys:

- `audio_end_ms`: end of the newest represented audio/word on the vendor clock.
- `vendor_processed_ms`: vendor processing cursor when available.
- `socket_received_at_ms`: local monotonic time when the response arrives.
- `ipc_emitted_at_ms`: host-to-WebView event emission.
- `painted_at_ms`: next animation frame after the UI applies the event.
- `finalized_at_ms`: receipt time of the immutable result.
- `speaker_stable_at_ms`: first time the displayed internal speaker/name stops
  changing for that turn.

Report separately:

- **First-text latency:** first provisional paint minus represented audio end.
- **Arrival lag:** socket receipt minus represented audio end.
- **UI overhead:** painted minus socket receipt.
- **Finalization lag:** final receipt minus final word end.
- **Processing backlog:** sent/captured audio cursor minus vendor processed cursor.
- **Speaker stabilization lag:** stable identity time minus speaker-turn start and
  turn end.

Soniox directly supplies `total_audio_proc_ms` (final plus provisional progress)
and `final_audio_proc_ms` (final progress); Lumen should retain both in diagnostics.
[Soniox audio progress tracking](https://soniox.com/docs/stt/rt/real-time-transcription#audio-progress-tracking)
Speechmatics defines `max_delay` relative to the end of a spoken word, which makes
the same finalization-lag measurement possible from word timestamps.
[Speechmatics latency configuration](https://docs.speechmatics.com/speech-to-text/realtime/output#latency)

## Vendor behavior and recommended Lumen policy

| Concern | Speechmatics | Soniox | Lumen policy |
|---|---|---|---|
| Partial/final contract | `AddPartialTranscript` is mutable; `AddTranscript` is final. Partials typically <500 ms. | Non-final token tail is replaced each response; final tokens append once. | Normalize both to one replace-in-place tail plus append-only finals. |
| Final latency | `max_delay` 0.7–4 s; docs recommend 2 s for captions/contact centers (~1% relative degradation), 0.7–1.5 s for voice agents, and 4 s for batch-equivalent accuracy. `flexible` may wait for entity formatting. | Finalization depends on context; endpointing/manual finalize can shorten it. | Default meeting/caption mode should favor 2 s-class finals plus instant partials. Keep a separate voice-agent mode. |
| Live diarization | `diarization: "speaker"`; results use `S#`, with `UU` for unidentified/background-noise speech. | `enable_speaker_diarization: true`; temporary switches may stabilize with context. | Map labels into an internal session cluster; expose provider labels only in diagnostics. |
| Speaker-count control | `max_speakers` limits generic speakers only; enrolled speakers are additional. `speaker_sensitivity` higher ⇒ more speakers. | Up to 15 speakers/session; accuracy can fall for similar voices. No documented max-speaker tuning input. | Use a total Lumen budget and subtract enrollments for Speechmatics. Do not claim Soniox acceptance above 15 speakers. |
| False-switch control | `prefer_current_speaker: true` reduces false switching but can miss short similar-voice turns. Punctuation helps correct isolated labels. | More audio context improves diarization; early finalization hurts it. | Tune against short-turn fixtures; keep punctuation enabled; never mask mistakes by rewriting finalized rows silently. |
| Known-speaker identity | Supports enrollment via `GetSpeakers`/`get_speakers`, later `speakers` hints, and `speakers_sensitivity`. | Current real-time WebSocket docs expose speaker labels but no equivalent enrollment parameter. | Lumen's local confidence-gated voice library remains canonical across vendors. |

Sources:
[Speechmatics realtime diarization](https://docs.speechmatics.com/speech-to-text/realtime/realtime-diarization),
[Speechmatics realtime speaker identification](https://docs.speechmatics.com/speech-to-text/realtime/speaker-identification),
[Soniox speaker diarization](https://soniox.com/docs/stt/concepts/speaker-diarization),
[Soniox WebSocket API](https://soniox.com/docs/api-reference/stt/websocket-api).

## Immediate implications for Lumen

### 1. Disable Soniox endpoint detection in meeting mode

`apps/desktop/src-tauri/src/transcription/soniox.rs` currently sends:

```json
{
  "enable_endpoint_detection": true,
  "endpoint_latency_adjustment_level": 2,
  "endpoint_sensitivity": 0.3,
  "max_endpoint_delay_ms": 1500
}
```

That is Soniox's published low-latency **voice-agent** starting point. The same
Soniox page explicitly says endpoint detection forces early finalization, reduces
diarization accuracy, and should be disabled for the highest diarization quality.
For Lumen's meeting mode, remove/disable endpoint detection and let non-final
tokens provide immediate UI feedback. Retain the current preset only in a
separate voice-agent/command mode where turn-response latency is the product goal.
[Soniox endpoint detection](https://soniox.com/docs/stt/rt/endpoint-detection)

### 2. Make balanced Speechmatics the meeting baseline

Lumen's `speed` preset uses `max_delay=0.7` with `fixed` mode. Speechmatics
documents this range for ultra-fast voice agents and warns of an accuracy cost;
it recommends 2 seconds for captioning/contact-center use. Lumen can preserve the
sub-500 ms feel through partials while using a 1.5–2.0 s final budget for better
wording and speaker evidence. Keep `speed` opt-in, and measure it separately from
the meeting-quality default.

### 3. Instrument vendor cursor lag

The Soniox adapter currently consumes token content but not
`final_audio_proc_ms`/`total_audio_proc_ms`. Add those fields to diagnostics and
alarm on sustained backlog. For Speechmatics, calculate lag from result word-end
timestamps. A wall-clock “recording age minus newest transcript timestamp” alone
cannot distinguish vendor backlog, network delay, IPC delay, and UI paint delay.

### 4. Keep provider diarization and person identity separate

Speechmatics enrollment is useful evidence, but its documented `max_speakers`
caps only new generic speakers; enrolled labels can appear in addition. Lumen's
existing subtraction of enrollments from the generic budget is therefore correct
and should be regression-tested. Soniox cannot provide the same cross-session
contract, so local voice profiles must resolve both vendors into the same person.

## Measurable acceptance targets

These targets are proposed Lumen release gates, measured from at least three
real-time-paced replays per fixture/vendor. Publish p50, p95, maximum, and run-to-run
variance; never report only an average.

| Area | Release target |
|---|---|
| First provisional text | p50 ≤ 500 ms, p95 ≤ 900 ms from represented audio end to paint. |
| UI transport overhead | p95 ≤ 100 ms from socket receipt to paint; no sustained frame stalls >100 ms. |
| Finalization | Meeting mode p50 ≤ 2.0 s and p95 ≤ 3.5 s from final word end; no unexplained sustained lag >5 s. |
| Processing backlog | p95 ≤ 2 s; never >5 s for 10 consecutive seconds. A breached run fails even if it later catches up. |
| Partial semantics | Exactly one mutable tail per stream; zero duplicate provisional rows; zero mutations/reordering of committed rows. |
| Viewport stability | Zero forced jumps while user is scrolled away; zero scroll events caused only by text/speaker revision; one working “Jump to live” action. |
| Speaker-number stability | Zero skipped numbers from discarded provisional IDs; no visible renumbering once an anonymous identity is confirmed. |
| Speaker stabilization | Clean turns: p50 ≤ 1.5 s and p95 ≤ 3.0 s after turn end. Earlier provisional labels may change only in place. |
| False known-person assignment | 0 accepted high-confidence false names on the labelled regression set. Low confidence remains Unknown/Identifying. |
| Clean speaker count | Exact truth count on 2-, 4-, 8-, 12-, and 15-speaker clean fixtures in every run; no extra persisted speaker with zero attributed final duration. |
| Hard speaker count | On short-turn/overlap/noise fixtures, never exceed truth +1 and never merge known-distinct enrolled speakers. |
| Diarization quality | DER ≤10% on clean fixtures and ≤20% on hard fixtures, reported with a stated 250 ms boundary collar and overlap policy. |
| Cross-vendor identity | A named enrolled voice maps to the same Lumen voice-profile ID and display name in both vendor directions; provider-local labels may differ. |
| Stop/reconnect | Final tail is drained exactly once; no lost or duplicated words; reconnect status is visible and backlog returns below 2 s. |

Use a reproducible metric implementation and state its boundary rules. The
`pyannote.metrics` project documents NIST-style diarization scoring, decomposes
false alarm/miss/confusion, and notes the common 500 ms total collar around turn
boundaries (250 ms on each side).
[pyannote.metrics reference](https://pyannote.github.io/pyannote-metrics/reference.html)

## Required validation matrix

- Vendors: Speechmatics and Soniox, using the same normalized audio and the same
  Lumen build.
- Speaker scale: 2, 4, 8, 12, and 15 clean speakers. Soniox's documented maximum
  is 15; a 20-speaker Soniox run is only a graceful-degradation stress test, not
  a supported accuracy gate.
- Turn structure: long turns, 0.5–2 s short turns, interruptions, overlap,
  backchannels, and long silence.
- Acoustics: clean close mic, room/reverb, background speech, music/noise, and
  low volume.
- Language: monolingual English and Bengali, at least one additional language,
  and natural code-switching. Speaker metrics and WER/CER must be broken out by
  language and scenario.
- Identity: unnamed speakers, enrolled speakers, same enrolled voice across
  vendors and sessions, similar-sounding voices, and an unknown impostor.
- UX: auto-follow, manual scroll/rejoin, stop/drain, reconnect, pause/resume,
  long speaker names, RTL text, and reduced-motion mode.

Every run should retain the labelled fixture manifest, ground-truth transcript
and RTTM/turn map, normalized vendor events, Lumen events, latency trace,
screenshot/video evidence, and a machine-readable score report. Vendor responses
are nondeterministic; three runs are the minimum, not a guarantee of quality.

## Primary-source index

- [Speechmatics: realtime quickstart and partial/final latency](https://docs.speechmatics.com/speech-to-text/realtime/quickstart)
- [Speechmatics: output, latency, and accuracy trade-offs](https://docs.speechmatics.com/speech-to-text/realtime/output)
- [Speechmatics: realtime diarization controls](https://docs.speechmatics.com/speech-to-text/realtime/realtime-diarization)
- [Speechmatics: realtime speaker enrollment and identification](https://docs.speechmatics.com/speech-to-text/realtime/speaker-identification)
- [Speechmatics: realtime limits and reconnect guidance](https://docs.speechmatics.com/speech-to-text/realtime/limits)
- [Soniox: real-time token semantics and progress cursors](https://soniox.com/docs/stt/rt/real-time-transcription)
- [Soniox: realtime diarization limits and caveats](https://soniox.com/docs/stt/concepts/speaker-diarization)
- [Soniox: endpointing latency/accuracy controls](https://soniox.com/docs/stt/rt/endpoint-detection)
- [Soniox: manual finalization](https://soniox.com/docs/stt/rt/manual-finalization)
- [Soniox: WebSocket API contract](https://soniox.com/docs/api-reference/stt/websocket-api)
- [AWS: stable versus unstable partial words](https://docs.aws.amazon.com/transcribe/latest/dg/streaming-partial-results.html)
- [Google: `isFinal`, `stability`, and result end offset](https://docs.cloud.google.com/speech-to-text/docs/reference/rest/v2/StreamingRecognitionResult)
- [Azure: intermediate/final events and audio offsets](https://learn.microsoft.com/en-us/azure/ai-services/speech-service/get-speech-recognition-results)
- [W3C: live captions include speaker identity](https://www.w3.org/WAI/WCAG21/Understanding/captions-live.html)
- [pyannote.metrics: reproducible diarization scoring](https://pyannote.github.io/pyannote-metrics/)

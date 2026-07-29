# Live STT confidence and reliability evidence

**Date:** 2026-07-26  
**Scope:** Speechmatics Realtime, Soniox Realtime, and ElevenLabs Scribe v2
Realtime—the three live STT adapters implemented in Lumen  
**Evidence policy:** Current first-party protocol documentation is authoritative
for wire semantics. Repository source is used only to describe what Lumen
currently retains or discards.

## Decision

Lumen must not present a vendor's raw score as a universal “transcript
confidence” percentage.

The three vendors expose materially different evidence:

- Speechmatics supplies a `0.0`–`1.0` confidence on each final result
  alternative, but explicitly says partial confidence is meaningless.
- Soniox supplies a `0.0`–`1.0` confidence on each word or subword token and
  describes it as the model's estimated likelihood that the token was
  recognized correctly.
- ElevenLabs supplies a word `logprob` in timestamped final/committed events;
  bare and partial events have no lexical score.

None of the reviewed first-party protocol contracts claims that its scores are
calibrated probabilities or gives calibration error by language or acoustic
condition. Soniox's first-party confidence guidance is more explicit: an
uncalibrated `0.97` is not a promise of 97% correctness, thresholds must be
calibrated on the application's own audio/model data, and scores must not be
compared between providers. Finality only promises that text will not be
revised; it does not promise that it is correct.

The safe product design is therefore:

1. Preserve raw, provider-namespaced evidence.
2. Keep lexical uncertainty, transcript stability, stream health, and audio
   coverage as separate dimensions.
3. Expose a common reliability level only after calibrating each
   vendor/model/language lane against Lumen's own labelled audio.
4. Return `unknown`, not a synthetic score, whenever a required signal or a
   validated calibrator is unavailable.

## Wire-contract comparison

| Provider | Lexical score | Stable text signal | Timing and coverage evidence | Degradation/failure evidence | Safe interpretation |
|---|---|---|---|---|---|
| Speechmatics Realtime | `results[].alternatives[].confidence`, `0.0`–`1.0`, on words, punctuation, and entities | `AddTranscript`; `AddPartialTranscript` is revisable and its confidence has no meaning | Result and segment `start_time`/`end_time` in seconds; `AudioAdded.seq_no` acknowledges read audio; `EndOfTranscript` proves the server has sent all final transcripts | `Info(type=recognition_quality)` identifies `broadcast` vs `telephony`; typed `Warning`; typed terminal `Error`; WebSocket close codes | Use confidence only on final lexical items and only inside a calibrated Speechmatics lane |
| Soniox Realtime | `tokens[].confidence`, `0.0`–`1.0`, on words **or subwords**; documented as estimated token-correctness likelihood | `tokens[].is_final`; final tokens never change, non-final tokens can change/disappear | Token `start_ms`/`end_ms`; `final_audio_proc_ms`; `total_audio_proc_ms`; terminal `finished:true` | `error_code`, stable `error_type`, `error_message`, `more_info`, `request_id`; processed-audio backlog is a first-class degradation signal | Use only final token scores; reconstruct lexical units before aggregation; calibrate for Soniox model/language |
| ElevenLabs Scribe v2 Realtime | Timestamped word `logprob`; the schema defines it as log probability in `[-∞, 0]`, with higher values indicating higher model confidence | `partial_transcript` may change; `committed_transcript` and `committed_transcript_with_timestamps` will not change | Timestamped word `start`/`end` in seconds; no documented processed-audio cursor, audio acknowledgement, or terminal completion event in the receive union | Typed error events including auth, quota, throttling, rate limit, queue overflow, resource exhaustion, time limit, input/chunk/activity, and transcriber failures | Treat `logprob` as a vendor-native feature, not a percentage; it is absent from bare partial/committed text and not guaranteed on every timestamped committed word |

## Speechmatics Realtime

### Exact evidence

`AddTranscript` contains the final transcript for part of the submitted audio.
Its `metadata` includes `start_time`, `end_time`, and a formatted `transcript`.
The detailed `results[]` entries include `type`, `start_time`, `end_time`,
`is_eos`, and `alternatives[]`; each alternative can contain `content`,
`confidence`, `language`, and `speaker`. The documented confidence range is
`0.0` (least confident) through `1.0` (most confident). See the first-party
[Realtime API reference](https://docs.speechmatics.com/api-ref/realtime-transcription-websocket#addtranscript).

`AddPartialTranscript` has the same general result shape but can be replaced as
more speech arrives. Speechmatics explicitly states that the confidence field
on partial alternatives has no meaning and must not be relied on. Its product
guide also says partial accuracy is usually 10–25% below final accuracy. See
[partial transcript limitations](https://docs.speechmatics.com/speech-to-text/realtime/output#partial-transcripts)
and the
[partial event contract](https://docs.speechmatics.com/api-ref/realtime-transcription-websocket#addpartialtranscript).

The protocol supplies useful evidence that is independent of lexical
confidence:

- `AudioAdded.seq_no` acknowledges that submitted binary audio was read. The
  documentation warns that sending faster than the server reads can fill
  buffers, so acknowledgement lag and the client's buffered bytes are
  transport-health evidence.
- `EndOfTranscript` follows `EndOfStream` only after all `AddTranscript`
  messages have been sent, making it the authoritative completion barrier.
- `Info(type="recognition_quality")` returns `quality` as `broadcast` for
  high-quality audio (12 kHz or higher) or `telephony` for lower-quality audio.
  This is model-path provenance, not a word-correctness probability.
- `Warning(type="duration_limit_exceeded")` means subsequently acknowledged
  audio beyond the limit is ignored by recognition. Other warnings cover idle
  and session limits, unsupported translation, post-EOS audio, and speaker-ID
  issues.
- Any typed `Error` terminates transcription and closes the connection.

These fields and their typed values are defined in the
[received-message reference](https://docs.speechmatics.com/api-ref/realtime-transcription-websocket#received-messages).
Final stability is configuration-dependent evidence, not equal accuracy:
Speechmatics documents an accuracy/latency trade-off across `max_delay`
settings and warns that `max_delay_mode:"fixed"` can reduce the readability and
accuracy of formatted numbers, dates, and currencies. See
[accuracy/latency trade-offs](https://docs.speechmatics.com/speech-to-text/realtime/output#accuracylatency-trade-offs).

### Calibration conclusion

The current first-party reference defines ordering and range (“least” to
“most” confident), but does not define the value as an empirically calibrated
probability, publish calibration error, or authorize comparison with another
Speechmatics model or another vendor. A displayed `0.82` must therefore remain
raw Speechmatics evidence until validated against labelled data for the exact
model, language, operating point, and audio lane.

## Soniox Realtime

### Exact evidence

Every response can carry `tokens[]`. Each token includes `text`,
`confidence`, and `is_final`, and may include `start_ms`, `end_ms`, `speaker`,
`language`, `source_language`, and `translation_status`. Soniox documents
confidence as a `0.0`–`1.0` model estimate of how likely a recognized token is
correct. It is emitted by default for every recognized word or subword. Low
values commonly accompany noise, heavy accents, unclear speech, or uncommon
vocabulary. See
[Confidence scores](https://soniox.com/docs/stt/concepts/confidence-scores)
and the
[WebSocket response schema](https://soniox.com/docs/api-reference/stt/websocket-api#response).

This score is token-level, not necessarily word-level: the owner's example
splits “Beautiful” into `Beau`, `ti`, and `ful` with separate scores. A raw
mean would therefore weight a split word three times and is unsuitable for a
provider-neutral segment score.

`is_final:false` marks provisional tokens that can change, disappear, or be
replaced. `is_final:true` marks tokens that are sent once and never revised.
See
[token evolution](https://soniox.com/docs/stt/rt/real-time-transcription#how-processing-works).
Stability still does not establish correctness.

Endpoint settings also change the evidence distribution. Soniox documents that
earlier endpointing can slightly reduce word accuracy and reduces diarization
accuracy because it forces earlier finalization; the vendor recommends
disabling endpoint detection when the highest diarization accuracy is needed.
See
[Endpoint detection trade-offs](https://soniox.com/docs/stt/rt/endpoint-detection#important-tradeoff).

Every successful response also reports:

- `final_audio_proc_ms`: audio processed into final tokens;
- `total_audio_proc_ms`: audio processed into final plus non-final tokens.

At clean shutdown, `finished:true` is sent with the final processing cursors.
These clocks allow Lumen to distinguish low lexical confidence from missing or
backlogged audio. The fields and shutdown contract are in the
[WebSocket API](https://soniox.com/docs/api-reference/stt/websocket-api#field-descriptions).

Failures contain `error_code`, stable machine-readable `error_type`,
`error_message`, `more_info`, and `request_id`; Soniox explicitly directs
clients to branch on `error_type`, not the human message. See the
[error response contract](https://soniox.com/docs/api-reference/stt/websocket-api#error-response).

### Calibration conclusion

Soniox gives the strongest semantic description of the three raw signals—an
estimate of token correctness—and separately publishes unusually direct
first-party calibration guidance. It says confidence is the model's
“self-grade,” can be confidently wrong, should be used to rank review effort,
must not replace WER/entity measurement, and cannot be compared between
providers because systems compute and scale it differently. Thresholds must be
calibrated on the application's own audio and model. See
[Confidence scores in speech recognition](https://soniox.com/wiki/confidence-scores).
The guidance still does not publish a universal threshold, expected
calibration error, or stability guarantee across language, acoustic condition,
tokenization, or model release.

## ElevenLabs Scribe v2 Realtime

### Exact evidence

The current AsyncAPI receive union defines:

- `partial_transcript` with only `message_type` and `text`; it may change;
- `final_transcript`, described as final once speech settles;
- `final_transcript_with_timestamps`;
- `committed_transcript`, whose text will not change;
- `committed_transcript_with_timestamps`.

Timestamped words can contain `text`, `start`, `end`, `type`, `logprob`,
`characters`, and `speaker_id`. For the timestamped-final schema, `logprob` is
the log of the predicted word probability, ranges from negative infinity to
zero, and increases with model confidence. The timestamped-committed word
schema describes the same field as a word confidence score but does not mark
every word property as required; its `words` collection is nullable. Bare
partial and committed events contain no score. See the official
[Realtime AsyncAPI schema](https://elevenlabs.io/docs/api-reference/speech-to-text/v-1-speech-to-text-realtime).

`include_timestamps=true` is therefore required for word-level reliability
evidence. The same API contract says `filter_background_audio` cannot be
combined with timestamp inclusion, so background-speech filtering and
word-timing/logprob evidence are mutually exclusive in the current protocol.

An application may mathematically compute `exp(logprob)` as a model-native
probability-like feature, but the vendor documentation does not state that
this is calibrated correctness probability. It must remain vendor/model
specific until labelled evaluation validates that mapping.

Manual or VAD commits produce committed transcript segments. The owner
recommends committing at silence or logical boundaries and documents an
automatic commit after approximately 36 seconds if a manual commit is not
sent. It also warns that several manual commits in quick succession can
degrade model performance. See
[Transcripts and commit strategies](https://elevenlabs.io/docs/eleven-api/guides/how-to/speech-to-text/realtime/transcripts-and-commit-strategies).

The typed failure surface includes `auth_error`, `quota_exceeded`,
`commit_throttled`, `rate_limited`, `queue_overflow`, `resource_exhausted`,
`session_time_limit_exceeded`, `input_error`, `chunk_size_exceeded`,
`insufficient_audio_activity`, `transcriber_error`, and generic `error`.
ElevenLabs says an error event is sent before the socket closes. See the
[Realtime event reference](https://elevenlabs.io/docs/eleven-api/guides/how-to/speech-to-text/realtime/event-reference#error-handling).

Unlike Speechmatics and Soniox, the documented receive union has no
processed-audio cursor, audio-read acknowledgement, or terminal “all audio
processed” event. Lumen therefore cannot infer complete source coverage from a
committed segment alone; it must reconcile sent sample time, word timing,
commit state, close state, and any error.

### Documentation caveat: `speaker_id`

The shared timestamped-word schema includes an optional `speaker_id`, but the
current official Scribe v2 Realtime FAQ says real-time diarization is not
supported and directs multi-speaker use cases to batch Scribe. See
[Scribe v2 Realtime FAQ](https://elevenlabs.io/realtime-speech-to-text-api).
Until ElevenLabs' feature documentation and a live protocol probe both confirm
otherwise, Lumen must not treat the schema's optional field as available
real-time speaker evidence.

### Calibration conclusion

No reviewed first-party page provides a calibration guarantee for realtime
word `logprob`, a recommended correctness threshold, or a mapping comparable
to a `0.0`–`1.0` score from another provider. It is also unavailable on the
fast partial text that users see first. Any cross-vendor feature must handle
missing ElevenLabs lexical evidence honestly.

## What Lumen currently retains

The implementation already has a nullable segment `confidence` from
`LiveTranscriptBuffer::push_final_segment` through the SQLite transcript row,
but all three live adapters currently pass `None`:

- `transcription/speechmatics.rs` parses final text, timing, language, and
  speaker label but does not retain `alternatives[].confidence`.
- `transcription/soniox.rs` parses finality, timing, language, and speaker but
  discards `tokens[].confidence`, `final_audio_proc_ms`, and
  `total_audio_proc_ms` on the direct desktop path.
- `transcription/elevenlabs.rs` requests `include_timestamps=true`, parses
  committed word timing, but drops `words[].logprob`.

The current ElevenLabs receiver only promotes `error`, `auth_error`,
`quota_exceeded`, and `rate_limited` to a failure. Other documented terminal
conditions such as `queue_overflow`, `resource_exhausted`,
`chunk_size_exceeded`, and `transcriber_error` fall through its default arm.
The Soniox direct path recognizes numeric `error_code` but does not preserve
the stable `error_type` or processing cursors as structured evidence.
Speechmatics receives finals and the completion barrier, but does not persist
its lexical score or recognition-quality info.

These observations are secondary implementation evidence, not claims about
vendor behavior.

## Safe cross-vendor reliability contract

Do not overload the existing nullable segment `confidence` with three raw
units. Preserve an evidence object with explicit provenance and independent
dimensions:

```text
provider: speechmatics | soniox | elevenlabs
model_id / model_revision
language / language_mode
audio_mode and relevant endpoint/finality settings

lexical:
  native_kind: alternative_confidence | token_confidence | word_logprob
  raw_values: [...]
  calibrated_word_error_probability: number | unknown
  calibrator_id: string | none

stability:
  provisional | final | committed

coverage:
  sent_audio_ms
  acknowledged_or_processed_audio_ms: number | unknown
  last_word_end_ms: number | unknown
  completion_barrier_seen: boolean | unknown

stream_health:
  healthy | degraded | incomplete | failed
  typed_signals: [...]
```

The user-facing and model-facing layers should derive only coarse,
plain-language states initially:

- **Reliable enough for ordinary recap:** terminal text, complete stream, no
  degradation signal, and a validated in-domain calibrator below its risk
  threshold.
- **Review important details:** transcript is complete but fragile tokens or
  spans exceed a validated risk threshold; highlight names, numbers, dates,
  negations, decisions, and owners rather than tinting the whole meeting.
- **Transcript may be incomplete:** audio coverage or completion evidence is
  missing, backlog is excessive, or the provider reports ignored/overflowed
  input.
- **Reliability unknown:** no applicable calibrator or required native signal.

For recap and Assistant generation, a citation proves that a claim matches the
stored transcript; it does not prove that the transcript matches the audio.
High-impact claims should be marked fragile, softened, or withheld when their
source span is unreliable. The UI should say “Check this against the audio,”
not “AI confidence 62%.”

## Calibration and acceptance requirements

1. Build separate calibration datasets by provider, model, language, and
   acoustic lane. At minimum include clean, noise, echo, clipping, low gain,
   accents, code-switching, overlap, uncommon names, and numbers.
2. Score only terminal lexical units. Recompose Soniox subwords into words and
   exclude spacing/punctuation from lexical calibration unless separately
   modelled.
3. Fit and version a monotonic calibrator per supported lane. Evaluate
   reliability diagrams, expected calibration error, Brier score, AUROC for
   error detection, and coverage at each abstention threshold.
4. Revalidate after any vendor model, language, endpointing, keyterm, audio
   preprocessing, or finality-setting change.
5. Keep transport completeness as a hard prerequisite. A high mean lexical
   score over half an audio stream is still an incomplete transcript.
6. Establish separate thresholds for display hints, recap qualification, and
   high-impact Assistant claims. Do not use one global cutoff.
7. If labelled evidence is insufficient, keep the calibrated field `unknown`
   and use only factual stability/coverage messaging.

## Primary sources

- Speechmatics:
  [Realtime API reference](https://docs.speechmatics.com/api-ref/realtime-transcription-websocket),
  [Realtime output and partial limitations](https://docs.speechmatics.com/speech-to-text/realtime/output)
- Soniox:
  [WebSocket API](https://soniox.com/docs/api-reference/stt/websocket-api),
  [Realtime token evolution and progress](https://soniox.com/docs/stt/rt/real-time-transcription),
  [Confidence scores](https://soniox.com/docs/stt/concepts/confidence-scores),
  [first-party calibration guidance](https://soniox.com/wiki/confidence-scores),
  [endpoint-detection trade-offs](https://soniox.com/docs/stt/rt/endpoint-detection)
- ElevenLabs:
  [Realtime AsyncAPI reference](https://elevenlabs.io/docs/api-reference/speech-to-text/v-1-speech-to-text-realtime),
  [Commit strategies](https://elevenlabs.io/docs/eleven-api/guides/how-to/speech-to-text/realtime/transcripts-and-commit-strategies),
  [Realtime event and error reference](https://elevenlabs.io/docs/eleven-api/guides/how-to/speech-to-text/realtime/event-reference),
  [Scribe v2 Realtime feature FAQ](https://elevenlabs.io/realtime-speech-to-text-api)

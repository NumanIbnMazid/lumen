# Live STT vendor protocol and labelled verification audit

**Date:** 2026-07-25

**Scope:** the live speech-to-text vendors actually implemented in Lumen, the
current first-party wire contracts for those vendors, and a safe, reproducible
way to verify live transcription, diarization, speaker attribution, completion,
and latency against labelled audio

**Evidence policy:** vendor documentation, vendor-owned examples, repository
source, and independent ground truth from corpus owners. A vendor transcript is
never reference truth.

## Executive findings

1. **Lumen has three live desktop adapters:** Speechmatics, Soniox, and
   ElevenLabs. AssemblyAI is active in the registry for batch STT, diarization,
   recap, and chat, but Lumen has no AssemblyAI live adapter. Deepgram, Gladia,
   Google, Azure, and AWS are benchmark-only registry candidates, not usable
   live desktop backends.
2. **The existing bakeoff is not a live-streaming test.**
   `scripts/transcription-qa/run-bakeoff.mjs` calls batch/pre-recorded APIs for
   Soniox, Gladia, ElevenLabs, and Speechmatics. `scripts/benchmark/run.mjs
   --live` explicitly says that live mode is not implemented. Its request
   duration must not be reported as live caption latency.
3. **A tens-of-seconds lag symptom needs a stage-clock diagnosis, not one more
   aggregate stopwatch.** The most actionable hypothesis found in the vendor
   contracts is ElevenLabs' documented automatic commit at about 36 seconds
   when the client has not committed earlier. If the active adapter were
   ElevenLabs and the UI exposed committed text rather than partials, startup,
   network, and processing time could plausibly bring the observation near
   tens of seconds. This is a testable hypothesis, not a confirmed root cause.
4. **ElevenLabs Realtime has no speaker diarization.** Any speaker labels shown
   during an ElevenLabs live session come from Lumen's local acoustic engine,
   not the vendor. Speechmatics and Soniox do return live anonymous speaker
   labels. Their vendor DER must be scored separately from Lumen's durable
   identity assignment.
5. **The audit found Lumen's ElevenLabs sender outside the owner's recommended
   chunk range.** It emitted one base64 JSON message per 20 ms capture frame,
   while ElevenLabs recommends 0.1–1 second chunks. The implementation now
   coalesces 100 ms wire messages and retains the final short capture tail.
6. **The audit found that managed direct grants contained a `wssUrl` which the
   desktop ignored.** The implementation now consumes that URL after pinning
   it to the selected vendor's permitted host, so the API owns the endpoint
   choice without creating a temporary-token redirect vulnerability.
7. **A fair live comparison must replay identical audio at sample-clock pace,
   preserve every raw server event with local receive timestamps, send the
   vendor's real end-of-stream signal, and wait for its completion event.**
   Sending a file as fast as possible measures buffering and overload, not live
   behavior.

## Repository implementation inventory

| Vendor | Registry status | Lumen live path | Live speaker signal | Audit status |
|---|---|---|---|---|
| Speechmatics | Active; `stt.live` | Direct desktop WebSocket using a server-minted temporary key; Lumen relay is not used for the ordinary path | Word-level anonymous `S1`, `S2`, … / `UU`; enrolled opaque identifiers can be mapped to labels | Implemented; credentialed live verification required |
| Soniox | Active; `stt.live` | Direct desktop WebSocket with a scoped temporary key; server relay path also exists | Per-token speaker label, up to 15 speakers | Implemented; credentialed live verification required |
| ElevenLabs | Active; `stt.live` | Direct desktop WebSocket with a single-use token, or BYO key in the handshake | None in Realtime; local acoustic engine only | Implemented; credentialed live verification required |
| AssemblyAI | Active, but only batch STT/diarization and LLM capabilities in Lumen | No live desktop adapter or live provisioner | Owner's Streaming v3 supports diarization, but Lumen does not consume it | Do not include as a current live backend |
| Deepgram, Gladia, Google, Azure, AWS | Benchmark-only candidates | No live desktop adapter | Advertised capabilities are registry metadata, not Lumen functionality | Out of current acceptance scope |

The dispatch surface in
`apps/desktop/src-tauri/src/transcription/mod.rs` exposes only Speechmatics,
Soniox, ElevenLabs, and the Lumen relay. Managed dispatch in
`apps/desktop/src-tauri/src/ipc/transcription.rs` selects Soniox or ElevenLabs
from a direct grant and otherwise falls back to Speechmatics. API-side live
provisioning is in `apps/api/src/providers/live-provisioning.ts`.

The leading comment in `packages/ai-providers/src/vendor-seed.ts` is stale: it
still says only Speechmatics and AssemblyAI are active even though the seed now
marks Soniox and ElevenLabs active and both have live adapters.

## Credential-free versus credentialed evidence

| Evidence | No vendor key | Fresh temporary token or API key |
|---|---:|---:|
| Validate fixture checksum, PCM format, labels, and replay pacing | Yes | Yes |
| Unit-test URL/config/event parsing and secret redaction | Yes | Yes |
| Confirm an endpoint rejects absent/invalid authentication | Yes, but only as a negative smoke test | Yes |
| Complete WebSocket negotiation and model availability | No | Yes |
| Measure partial, final, completion, and backlog latency | No | Yes |
| Test graceful end-of-stream tail retention | No | Yes |
| Measure WER/CER, DER/JER, speaker attribution, and Bengali quality | No | Yes |
| Verify reconnect, overload, queue overflow, and session limits | No | Yes |
| Establish production readiness | No | Yes, on the deployed account/region/model |

Repository source and first-party documentation establish what Lumen intends to
send. Only a successful, credentialed live session establishes what the current
service accepts and returns for Lumen's account and configuration.

## Speechmatics

### Current owner contract

- Connect to `wss://global.rt.speechmatics.com/v2`,
  `wss://eu.rt.speechmatics.com/v2`, or
  `wss://us.rt.speechmatics.com/v2`. A native/server client authenticates with
  `Authorization: Bearer <key>`; a browser uses a temporary key as `?jwt=`.
- Mint a Realtime temporary key server-side with
  `POST https://mp.speechmatics.com/v1/api_keys?type=rt`, a long-lived bearer
  key, and `{"ttl":60}`. The documented TTL range is 60–86400 seconds. A
  Realtime temporary key is region-independent and is **not** documented as
  single-use.
- Send `StartRecognition`, wait for `RecognitionStarted`, then send binary
  audio. Raw input supports `pcm_s16le`, `pcm_f32le`, and `mulaw` at the declared
  sample rate. Binary audio receives `AudioAdded` sequence acknowledgements.
- Provisional `AddPartialTranscript` messages can change. `AddTranscript`
  messages are final. `max_delay` is the target delay between a spoken word's
  end and its final result, from 0.7 to 4 seconds; partials are opt-in.
- End with `EndOfStream{last_seq_no}` and keep receiving until
  `EndOfTranscript`.
- `diarization:"speaker"` adds a `speaker` value to words and punctuation.
  Anonymous speakers are `S1`, `S2`, … in encounter order and `UU` means
  unknown. Speaker identification is a separate enrollment flow: retrieve
  opaque speaker identifiers, then supply them later with client-owned labels.

First-party sources:
[authentication and endpoints](https://docs.speechmatics.com/get-started/authentication),
[Realtime API](https://docs.speechmatics.com/api-ref/realtime-transcription-websocket),
[input](https://docs.speechmatics.com/speech-to-text/realtime/input),
[output](https://docs.speechmatics.com/speech-to-text/realtime/output),
[Realtime diarization](https://docs.speechmatics.com/speech-to-text/realtime/realtime-diarization),
[speaker identification](https://docs.speechmatics.com/speech-to-text/realtime/speaker-identification),
and [languages](https://docs.speechmatics.com/speech-to-text/languages).

### Lumen wire behavior

- `apps/desktop/src-tauri/src/transcription/speechmatics.rs` captures 20 ms
  frames, sends 100 ms PCM batches, and declares raw mono `pcm_s16le` at 16 kHz.
- It enables partials, speaker diarization, `get_speakers`,
  `prefer_current_speaker`, speaker sensitivity, a bounded generic speaker
  count, and any enrolled speaker identifiers. Transcript-mode presets select
  fixed 0.7 s, fixed 1.5 s, or flexible 3.0 s final delay.
- A configured Realtime language is sent as one language. `auto` is discarded
  and the path defaults to English because generic automatic language selection
  is not a Realtime configuration. Bengali must be explicitly `bn`.
- It drains buffered audio, sends `EndOfStream`, and waits for
  `EndOfTranscript`.
- The client derives a host from Lumen's region value. Current mappings can
  produce `eu2.rt.speechmatics.com` and `au.rt.speechmatics.com`, which do not
  appear in the current public production endpoint table.

### Required credentialed probes

1. Log the grant's vendor, supplied `wssUrl`, locally derived URL, region,
   chosen language, model, and transcript-mode values without logging the
   token.
2. Preflight every configured production region. Treat DNS success alone as
   insufficient; require authenticated WebSocket negotiation and
   `RecognitionStarted`.
3. Pace a labelled 16 kHz mono stream in 100 ms sends. Record each send's source
   audio end time, WebSocket buffered bytes, `AudioAdded.seq_no`, partial
   receipt, final receipt, and `EndOfTranscript`.
4. Test `en` and explicit `bn`. Do not test Bengali with `auto`.
5. Score anonymous vendor diarization first. Then perform the documented
   close-talk enrollment flow and independently score identity assignment.

## Soniox

### Current owner contract

- Connect to
  `wss://stt-rt.soniox.com/transcribe-websocket`. The first text message is a
  JSON configuration containing a long-lived or temporary `api_key` and model,
  currently `stt-rt-v5`; audio then uses binary frames.
- Mint a scoped key with
  `POST https://api.soniox.com/v1/auth/temporary-api-key`, bearer authentication,
  and restrictions such as `usage_type:"transcribe_websocket"`,
  `expires_in_seconds`, `single_use`, `client_reference_id`, and
  `max_session_duration_seconds`.
- Raw 16-bit little-endian, 16 kHz, mono PCM is declared as
  `pcm_s16le`/`16000`/`1`. The owner's Node example sends 3,840 bytes every
  120 ms and its Python helper paces at 100 ms. Those are examples, not a
  normative minimum.
- Every response can include revisable non-final tokens and immutable final
  tokens. A token can include `speaker`, `language`, `start_ms`, and `end_ms`.
  `final_audio_proc_ms` and `total_audio_proc_ms` expose how far final and any
  transcription have progressed through the source audio.
- End with an empty binary or text frame; receive remaining messages and wait
  for `finished:true`.
- Diarization labels every token and supports up to 15 speakers. Real-time
  labels may change while more context arrives. Endpoint detection and manual
  finalization reduce latency but can reduce diarization accuracy. A manual
  `{"type":"finalize"}` produces a final `<fin>` marker; the owner advises
  avoiding frequent finalization and allowing about 200 ms of silence.

First-party sources:
[WebSocket API](https://soniox.com/docs/api-reference/stt/websocket-api),
[temporary keys](https://soniox.com/docs/api-reference/auth/create_temporary_api_key),
[Realtime transcription and audio formats](https://soniox.com/docs/stt/rt/real-time-transcription),
[diarization](https://soniox.com/docs/stt/concepts/speaker-diarization),
[endpoint detection](https://soniox.com/docs/stt/rt/endpoint-detection),
[manual finalization](https://soniox.com/docs/stt/rt/manual-finalization),
and [languages](https://soniox.com/docs/stt/concepts/supported-languages).

### Lumen wire behavior

- The desktop coalesces capture into raw 100 ms binary PCM frames. The Lumen
  relay coalesces six desktop frames into 120 ms upstream sends.
- Both paths use `stt-rt-v5`, diarization, language identification, and
  configurable endpoint detection. A configured language becomes one
  `language_hints` entry; absent/`auto` permits multilingual identification and
  code switching.
- Direct managed provisioning mints a 60-second, single-use temporary key and
  caps the vendor session at 3,600 seconds.
- Final tokens are accumulated by speaker. Speaker changes and endpoint or
  finish signals flush a segment; Lumen also flushes a finalized run at
  1,200 ms so captions do not wait for a long utterance endpoint.
- The relay records Soniox's processing cursors, but the direct desktop adapter
  does not currently expose them to the shared acoustic-engine telemetry.
- At recording Stop, the direct adapter drains every remaining sample, sends
  one manual-finalize request, and waits for `<fin>` for at most 15 seconds.
  It does not periodically finalize during the meeting.

### Required credentialed probes

1. Make `captured_audio_ms - total_audio_proc_ms` and
   `captured_audio_ms - final_audio_proc_ms` first-class backlog measures on
   both direct and relay paths.
2. Compare 20 ms direct sends with 120 ms coalesced sends while holding audio,
   model, region, and endpoint settings fixed.
3. Run two lanes:
   - a **quality lane** with endpoint detection off, for the least forced
     finalization and best available DER/WER;
   - a **product lane** with Lumen's deployed endpoint settings, for caption
     latency and user-visible speaker behavior.
4. Wait for `finished:true` and assert that its processing cursor reaches the
   fixture duration within one packet. Missing end-tail words is a failure even
   if aggregate WER appears acceptable.
5. Test English, Bengali `bn`, and a labelled English/Bengali code-switch
   mixture separately.

## ElevenLabs Scribe v2 Realtime

### Current owner contract

- Connect to
  `wss://api.elevenlabs.io/v1/speech-to-text/realtime` with model
  `scribe_v2_realtime`. A backend can send `xi-api-key`; a client should use
  `?token=<single-use-token>`.
- Mint a client token with
  `POST https://api.elevenlabs.io/v1/single-use-token/realtime_scribe` and an
  `xi-api-key`. The token expires after 15 minutes and is consumed on use.
- Send mono PCM16LE as base64 in `input_audio_chunk` JSON. Supported PCM rates
  include 8, 16, 22.05, 24, 44.1, and 48 kHz; 16 kHz is recommended.
- The owner recommends chunks from 0.1 to 1 second. Processing starts only after
  the first two seconds of audio.
- Events include `partial_transcript`, `committed_transcript`, and the separate,
  potentially later `committed_transcript_with_timestamps`. Manual commit every
  20–30 seconds is recommended; without it the service auto-commits at about
  36 seconds. VAD commit is recommended for microphone audio.
- Realtime currently has **no speaker diarization**. Batch Scribe v2's speaker
  fields must not be projected onto the Realtime product.
- The raw Realtime API does not document a server `finished` acknowledgement.
  The safest harness behavior is to commit the final audio, wait for the
  corresponding committed event, then close; this is an inference to verify,
  not a documented completion guarantee.

First-party sources:
[Realtime API](https://elevenlabs.io/docs/api-reference/speech-to-text/v-1-speech-to-text-realtime),
[single-use token](https://elevenlabs.io/docs/api-reference/tokens/create),
[audio and commit strategies](https://elevenlabs.io/docs/eleven-api/guides/how-to/speech-to-text/realtime/transcripts-and-commit-strategies),
[event reference](https://elevenlabs.io/docs/eleven-api/guides/how-to/speech-to-text/realtime/event-reference),
[client-side authentication](https://elevenlabs.io/docs/eleven-api/guides/how-to/speech-to-text/realtime/client-side-streaming),
[Realtime product limitations](https://elevenlabs.io/realtime-speech-to-text-api),
and [Scribe language coverage](https://elevenlabs.io/docs/overview/capabilities/speech-to-text/).

### Lumen wire behavior

- The adapter requests `pcm_16000`, `commit_strategy=vad`, language detection,
  and timestamps. It passes an optional configured `language_code`.
- It coalesces the 20 ms capture ticks into 100 ms base64 JSON
  `input_audio_chunk` messages, at the low end of the owner's recommended
  100–1,000 ms range.
- On stop it sends an empty audio chunk with `commit:true`.
- It consumes partials and both committed event variants and deduplicates the
  paired representations without suppressing a legitimately repeated phrase.
  The receiver drains for a bounded two seconds after Stop and retains a bare
  committed event as a fallback. Timestamped words are split at local
  acoustic-speaker changes before persistence because one commit can span
  several people. It never attaches a vendor speaker ID.
- General Scribe documentation lists Bengali as `ben` and accepts ISO-639-1 or
  ISO-639-3 for batch requests. Lumen currently sends `bn`. The Realtime page
  does not publish a separate language matrix, so `bn` and `ben` both need a
  credentialed compatibility probe rather than an assumed mapping.

### Required credentialed probes

1. Confirm the actual active adapter in an injected 30-second stall. Capture
   partial and committed timestamps separately. If partials arrive promptly
   but committed text appears near 36–45 seconds, commit/display policy—not
   network arrival—is the primary lag mechanism.
2. Compare otherwise identical 20 ms and 100 ms sends. Record message count,
   WebSocket buffered bytes, `queue_overflow`/chunk errors, first partial,
   commit request, committed text, timestamped text, and end-tail completeness.
3. Exercise explicit commit at 20 seconds, VAD commit, and no explicit commit as
   three separate lanes. Never mix them in one latency aggregate.
4. Mark vendor DER/JER as **not applicable**. Score Lumen's local acoustic
   diarization and identity layer against the same reference under its own
   system label.
5. Test both `bn` and `ben` on the same Bengali fixture and retain the accepted
   session configuration in the evidence bundle.

## AssemblyAI is not a current Lumen live vendor

AssemblyAI's current Streaming v3 product can connect to
`wss://streaming.assemblyai.com/v3/ws`, accepts signed mono PCM16, uses a plain
`Authorization` API-key header or a temporary streaming token, receives a JSON
`Terminate`, and replies with `Termination`. It supports
`speaker_labels:true`, a hard `max_speakers` cap from 1–10, a dominant
turn-level label, and final word-level speaker labels. Shorter-than-about-one
second turns can be `UNKNOWN`, overlap is assigned to one speaker, and labels
can be revised at end of session.

These capabilities do not make AssemblyAI an implemented Lumen live backend.
Adding it would require a live provisioner, adapter, dispatch branch, event
normalization, completion handling, tests, and a separate ticket. Do not route
production live traffic to it from registry metadata alone.

First-party sources:
[Streaming diarization](https://www.assemblyai.com/docs/streaming/label-speakers-and-separate-channels),
[message sequence](https://www.assemblyai.com/docs/streaming/message-sequence),
[temporary token](https://www.assemblyai.com/docs/api-reference/streaming-api/generate-streaming-token),
and [paced file replay](https://www.assemblyai.com/docs/streaming/guides/stream_prerecorded_file_realtime).

## Labelled live verification protocol

Use the frozen NOTSOFAR-1 eight-meeting suite and Bengali lanes specified in
`docs/project/research/speaker-identification-live-transcription-labelled-audit-corpora-2026-07-25.md`.
The primary source is the
[Microsoft NOTSOFAR-1 repository](https://github.com/microsoft/NOTSOFAR1-Challenge);
the owner publishes an
[open ground-truth eval-small set](https://huggingface.co/datasets/microsoft/NOTSOFAR/tree/main/benchmark-datasets/eval_set/240629.1_eval_small_with_GT).

### Frozen input rules

1. Decode every source once to mono signed PCM16LE at 16 kHz. Record source and
   decoded SHA-256, exact sample count, duration, peak, RMS, resampler and
   version.
2. Feed every vendor the same decoded sample sequence. Pace from a monotonic
   sample clock:

   `target_send_time = replay_start + samples_sent / 16000`

   Never pace by repeated relative sleeps without correcting drift.
3. Use each deployed adapter's current chunking in the **production lane**. Add
   a protocol-recommended cadence lane where it differs:
   - Speechmatics: 100 ms Lumen batches;
   - Soniox: 20 ms direct and 120 ms coalesced comparison;
   - ElevenLabs: 20 ms production and 100 ms recommended comparison.
4. Do not add vocabulary, context, prompts, or known speaker count in the fair
   baseline. Run product configuration as a separately named second lane.
5. Use a fresh scoped token for every attempt. Redact tokens, API keys, query
   strings, authorization headers, and speaker identifiers from persisted
   logs.
6. Repeat every clean vendor/configuration lane at least three times. Randomize
   vendor order to reduce time-of-day and transient service bias.
7. Send the documented end signal and wait for the documented completion
   condition. A socket close without acknowledged completion is an incomplete
   run.

### Required event ledger

For each run, record these monotonic timestamps and source-audio positions:

| Stage | Required fields |
|---|---|
| Capture/replay | source sample start/end, capture timestamp, ring enqueue/dequeue timestamp |
| Uplink | vendor, model, region/URL host, packet sequence, source-audio end ms, send timestamp, payload bytes, WebSocket buffered bytes |
| Vendor progress | Speechmatics `AudioAdded.seq_no`; Soniox `total_audio_proc_ms` and `final_audio_proc_ms`; equivalent acknowledgement when available |
| Text | raw event type, receive timestamp, hypothesis text, word start/end, final flag, anonymous speaker label, language |
| Local speaker engine | segment admitted, embedding queued/completed, anonymous cluster, durable profile decision, confidence/threshold, UI emit timestamp |
| Completion | local end requested, EOS/commit sent, final event received, completion acknowledgement, socket close code |

Persist the raw vendor event body only after secret scrubbing. Preserve ordering
and duplicates; normalization bugs are invisible if the harness stores only the
final transcript.

### Stage-clock interpretation

Define:

- **capture backlog** = newest captured audio end − newest audio dequeued;
- **transport backlog** = newest sent audio end − vendor receipt/progress cursor;
- **inference backlog** = newest sent audio end − newest partially processed
  audio end;
- **finalization backlog** = newest sent audio end − newest finalized audio end;
- **first-emission latency** = first matching hypothesis receipt − reference
  word end;
- **stable-prefix latency** = time until the word enters a prefix that never
  changes again;
- **final latency** = final matching word receipt − reference word end;
- **UI latency** = UI application − reference word end;
- **completion latency** = completion acknowledgement − source audio end;
- **real-time factor** = processing wall time / source-audio duration.

The Acoustic Engine's current `lag` and `arrival` values must be traceable to
one of these differences. Two equal lag and arrival UI values may be duplicate
renderings of one backlog cursor, not independent proof of two slow stages.

## Vendor-independent quality metrics

| Concern | Metric | Scoring rule |
|---|---|---|
| Transcript correctness | WER and CER | Use corpus-owner reference text and a frozen normalizer; report substitutions, deletions, and insertions |
| Speaker-attributed transcript | tcpWER and, where useful, cpWER/tcORC-WER | Optimize anonymous speaker mapping without discarding time/overlap errors |
| Who spoke when | DER and JER | Zero collar and reference overlap included; report missed speech, false alarm, and speaker confusion separately |
| Durable identity | speech-weighted top-1 accuracy, per-person recall, false accepts, false rejects, abstain duration | Enroll only from held-out close-talk audio; never infer truth from vendor labels |
| Speaker count | absolute count error and unsupported durable profiles | Separate vendor anonymous clusters from Lumen durable identities |
| Live responsiveness | p50/p95/p99/max first-emission, stable-prefix, final, UI, and completion latency | Align to reference word end, not request start |
| Partial stability | revisions per reference word and unstable suffix duration | Preserve every partial, including deletions and replacements |
| Stream health | backlog p50/p95/p99/max, skipped samples, packet gaps, WebSocket buffered bytes, completion rate | Report by stage and vendor; no single aggregate `lag` |
| Throughput | real-time factor and audio duration processed / captured | A live pass requires sustained RTF ≤ 1 without growing backlog |

Primary scoring implementations:
[NIST SCTK](https://github.com/usnistgov/SCTK) for ASR error accounting,
[DIHARD dscore](https://github.com/nryant/dscore) for DER/JER, and
[MeetEval](https://github.com/fgnt/meeteval) for meeting-aware WER variants.
Latency concepts should follow original streaming-ASR work on
[endpoint latency](https://research.google/pubs/a-streaming-on-device-end-to-end-model-surpassing-server-side-conventional-model-quality-and-latency/),
[emission latency](https://research.google/pubs/fastemit-low-latency-streaming-asr-with-sequence-level-emission-regularization/),
and [partial stability](https://www.isca-archive.org/interspeech_2020/shangguan20_interspeech.pdf).

## Official smoke audio versus acceptance truth

- Soniox publishes `coffee_shop.mp3` in its
  [official examples repository](https://github.com/soniox/soniox_examples/blob/master/speech_to_text/assets/coffee_shop.mp3)
  and uses it in its Realtime SDK walkthrough. It is useful for a credentialed
  protocol smoke and pacing check, not independent labelled acceptance unless
  a separate owner reference is supplied.
- ElevenLabs uses a public
  [sample audio file](https://storage.googleapis.com/eleven-public-cdn/audio/marketing/nicole.mp3)
  in its official speech-to-text cookbook. It is a single-speaker API smoke,
  not a meeting diarization fixture.
- Speechmatics publishes a
  [Realtime quickstart](https://docs.speechmatics.com/speech-to-text/realtime/quickstart)
  and Academy examples. Their example chunk sizes demonstrate client code, not
  protocol requirements or labelled quality truth.
- NOTSOFAR-1 reference audio plus `gt_transcription.json` remains the acceptance
  source for live English meeting WER, timing, speaker activity, and identity
  enrollment. The separate corpus note specifies the exact frozen files.

No-key runs can validate that these files decode, pace, and reach the expected
authentication failure. They cannot produce meaningful quality or latency
evidence.

## Adverse-data live lanes

Apply the frozen transformations from the labelled-corpus audit note without
changing the reference timeline:

- additive noise at +20, +10, 0, and −5 dB SNR;
- 10%, 20%, and 40% competing-speech overlap;
- short, medium, and long room impulse responses;
- low-level speech at −12, −24, and −36 dBFS peak;
- 1%, 5%, and 15% hard clipping;
- 8 kHz narrowband upsampled through the deployed 16 kHz path;
- deterministic late packets, short packet gaps, and one reconnect boundary;
- 10-, 30-, and 60-minute continuous streams.

Run acoustic faults through every vendor. Run transport faults only where they
do not violate service terms and never send faster than real time. A corruption
lane passes only if degradation is measured and the system remains observable:
wrong rate, missing samples, queue overflow, and incomplete EOS must be explicit
failures, not silent bad transcripts.

## Evidence gates

| Gate | Minimum evidence |
|---|---|
| Protocol construction | Unit tests for URL, auth mode, config JSON, event parsing, final deduplication, and secret redaction |
| Mock streaming | Deterministic partial/final/speaker/EOS sequences, slow receiver, queue saturation, reconnect, and missing-completion tests |
| Credentialed owner smoke | Successful current-model negotiation, one official smoke file at real-time pace, final tail retained, completion observed |
| Labelled clean acceptance | Frozen NOTSOFAR/FLEURS inputs, three runs, WER/CER, appropriate DER/JER, identity metrics, full stage-clock latency |
| Adverse acceptance | Frozen transform manifests, per-fault degradation, zero silent drops, bounded backlog |
| Production confidence | The exact managed grant, region, model, language, endpointing, chunking, local acoustic engine, and UI path used by the shipped app |

Do not call a vendor or local speaker-engine change “better” from a batch result,
a vendor demo, an unlabeled microphone conversation, or one successful socket
connection.

## Recommended implementation order

1. Add the common event ledger and show the active vendor/model/region/commit
   strategy in the Acoustic Engine diagnostics.
2. Inject a 30-second stall on one clean `MTG_32046` replay and locate the first
   growing stage delta. If ElevenLabs is active, run the explicit-commit and
   100 ms chunk probes first.
3. Honor the managed grant's `wssUrl`, or validate and deliberately document why
   each client-derived URL is authoritative. Preflight Speechmatics regions.
4. Expose Soniox's two processing cursors on the direct path and make
   completion/tail assertions vendor-independent.
5. Build a true credentialed live replay runner. Keep the existing batch
   bakeoff, but label it clearly as batch and do not reuse its `latencyMs` for
   live claims.
6. Run the clean frozen corpus, then the acoustic and transport fault matrix.
   Tune only on development fixtures and rerun the frozen acceptance set after
   thresholds are locked.

# Real-time STT vendor and labelled-corpus research

**Date:** 2026-07-14
**Scope:** Soniox and Speechmatics real-time transport, finalization, latency, and diarization controls; legally downloadable multi-speaker evaluation audio
**Source policy:** Primary sources only (vendor documentation, dataset-owner pages, and owner-maintained repositories)

## Executive findings

1. A 55–64 second live backlog is not an expected diarization revision window. Both vendors expose output intended to arrive in well under that: Soniox streams non-final tokens immediately and reports processed-audio progress, while Speechmatics documents partials typically below 500 ms and finals configurable from 0.7 to 4 seconds. The application should treat tens of seconds of `captured audio - processed audio` as transport/backpressure failure, not speaker-model latency. [Soniox real-time transcription](https://soniox.com/docs/stt/rt/real-time-transcription) [Speechmatics real-time output](https://docs.speechmatics.com/speech-to-text/realtime/output)
2. Soniox's official lowest-latency architecture is a direct client-to-vendor WebSocket authenticated with a temporary key. Its proxy guide explicitly says to prefer direct streaming when the goal is simply the lowest-latency transcription. A relay is legitimate for inspection/storage, but it creates an extra queue and network hop that must be measured and bounded. [Soniox direct-stream guide](https://soniox.com/docs/guides/direct-stream) [Soniox proxy-stream guide](https://soniox.com/docs/guides/proxy-stream)
3. Speechmatics provides controls that directly target phantom speakers: `max_speakers`, lower `speaker_sensitivity`, and `prefer_current_speaker`. There is no speaker limit by default. The last option reduces false switches but may miss short turns, so it must be benchmarked rather than enabled blindly. [Speechmatics real-time diarization](https://docs.speechmatics.com/speech-to-text/realtime/realtime-diarization)
4. Soniox does not document a maximum expected speaker count input for real-time diarization. It supports up to 15 speakers, warns that live attribution can switch temporarily as context accumulates, and says real-time diarization is less accurate than asynchronous processing. Product-side stabilization and an optional known/expected speaker cap therefore cannot be delegated to a Soniox request parameter. [Soniox speaker diarization](https://soniox.com/docs/stt/concepts/speaker-diarization)
5. Use a two-language public evaluation suite: VoxConverse for English in-the-wild diarization stress and AliMeeting/AISHELL-4 for Mandarin meetings with lexical transcription and speaker activity. VoxConverse's owner page currently says its audio is not downloadable there, so do not silently rely on third-party mirrors; use already-cached lawful fixtures or record the exact approved source before adding more. AliMeeting and AISHELL-4 are directly downloadable from OpenSLR under CC BY-SA 4.0. [VoxConverse owner page](https://www.robots.ox.ac.uk/~vgg/data/voxconverse/) [AliMeeting on OpenSLR](https://www.openslr.org/119/) [AISHELL-4 on OpenSLR](https://www.openslr.org/111/)

## Soniox real-time behavior

### Audio frames and pacing

- The protocol requires a configuration message followed by audio in binary WebSocket frames. Raw PCM requires explicit format, sample rate, and channel count. The documented example is 16-bit little-endian PCM, 16 kHz, mono. [WebSocket API](https://soniox.com/docs/api-reference/stt/websocket-api) [real-time audio formats](https://soniox.com/docs/stt/rt/real-time-transcription#audio-formats)
- Soniox's protocol-level file-replay example reads 3,840-byte chunks and sleeps 120 ms between sends. At 16 kHz, mono, 16-bit PCM, 3,840 bytes is exactly 120 ms of audio. Its browser proxy example likewise asks `MediaRecorder` for a chunk every 120 ms. This is an official example, not a documented hard maximum. [real-time code example](https://soniox.com/docs/stt/rt/real-time-transcription) [proxy-stream example](https://soniox.com/docs/guides/proxy-stream)
- The official Python proxy awaits each upstream WebSocket send, which naturally serializes forwarding. The official Node example calls `send` without publishing an application queue bound. Soniox does not document an STT flow-control message, maximum buffered byte count, or a server-side backpressure watermark. Therefore Lumen must own queue bounds and observe WebSocket send/flush time; absence of an error is not evidence that audio remains near live. [proxy-stream example](https://soniox.com/docs/guides/proxy-stream)
- Soniox's SDK examples use more than one packet cadence (including 60 ms, 100 ms, and 120 ms examples). This reinforces that these are pacing examples rather than a protocol chunk-size contract. [Python SDK real-time example](https://soniox.com/docs/sdk/python-SDK/stt/realtime-transcription) [Node SDK real-time example](https://soniox.com/docs/sdk/node-SDK/stt/realtime-transcription)
- Soniox says direct streaming removes the intermediary and produces the lowest latency. The proxy pattern is for server-side inspection, transformation, or storage. This supports retaining direct-vendor routing as the latency reference even if the production relay remains the default for control-plane reasons. [direct stream](https://soniox.com/docs/guides/direct-stream) [proxy stream](https://soniox.com/docs/guides/proxy-stream)

### Progress and backlog detection

Every Soniox response includes:

- `total_audio_proc_ms`: audio processed into final plus non-final tokens;
- `final_audio_proc_ms`: audio processed into final tokens.

These counters are the authoritative vendor progress clocks. Track at least these separate gauges:

```text
capture backlog = capture_audio_ms - relay_ingress_audio_ms
uplink backlog  = relay_ingress_audio_ms - upstream_sent_audio_ms
vendor backlog  = upstream_sent_audio_ms - total_audio_proc_ms
finality gap    = total_audio_proc_ms - final_audio_proc_ms
downlink delay  = desktop_receive_wallclock - relay_receive_wallclock
```

This decomposition is an inference from the documented Soniox progress fields and the proxy topology. A single `arrival lag` metric cannot identify which queue is growing. [WebSocket response fields](https://soniox.com/docs/api-reference/stt/websocket-api) [audio progress tracking](https://soniox.com/docs/stt/rt/real-time-transcription#audio-progress-tracking)

### Keepalive, finalization, and shutdown

- Keepalive is for intervals where no audio is sent. Send `{"type":"keepalive"}` at least every 20 seconds during such gaps; 5–10 seconds is common. It preserves session context. It is not a mechanism for draining an audio backlog. [connection keepalive](https://soniox.com/docs/stt/rt/connection-keepalive)
- To end normally, send an empty binary or text WebSocket frame, then continue receiving until `finished: true`; closing immediately can lose the tail. [WebSocket ending and finished response](https://soniox.com/docs/api-reference/stt/websocket-api)
- Manual finalization sends `{"type":"finalize"}`. Soniox warns that frequent finalization can disconnect a session, recommends approximately 200 ms of silence after speech, and says forced early finalization significantly reduces diarization accuracy. [manual finalization](https://soniox.com/docs/stt/rt/manual-finalization)
- Endpoint detection can lower transcript-final latency, with a documented 500–3,000 ms maximum endpoint-delay range, but Soniox explicitly says it reduces diarization accuracy. For highest diarization accuracy, the vendor says not to use endpoint detection. This creates a real product trade-off: immediate provisional text should not depend on early finalization. [endpoint detection](https://soniox.com/docs/stt/rt/endpoint-detection)

### Token and diarization semantics

- Non-final tokens can change or disappear. Final tokens are emitted once and do not change. A UI should replace the provisional tail on every response and append only newly final tokens. [token evolution](https://soniox.com/docs/stt/rt/real-time-transcription#how-processing-works)
- A speaker label is attached per token when diarization is enabled. Soniox says real-time speaker attribution has more errors than async and may show temporary switches that stabilize as more context arrives. This is expected provisional behavior, but it does not explain a minute-long vendor progress gap. [speaker diarization](https://soniox.com/docs/stt/concepts/speaker-diarization)
- Soniox supports up to 15 speakers per session and notes that accuracy can fall for many similar voices. The documentation does not expose an expected/max-speaker parameter for the real-time request. [speaker diarization](https://soniox.com/docs/stt/concepts/speaker-diarization)
- Confirm the route sends the current `stt-rt-v5` model rather than a retired preview identifier. Soniox's current model page identifies v5 as the real-time model and describes v5 improvements for long, noisy, overlapping, and multilingual speech. [Soniox models](https://soniox.com/docs/stt/models)

## Speechmatics real-time behavior

### Audio input and latency controls

- Speechmatics recommends raw audio unless there is a specific need for file/container input. Its real-time raw formats include `pcm_s16le`, `pcm_f32le`, and `mulaw`. [real-time input](https://docs.speechmatics.com/speech-to-text/realtime/input)
- `max_delay` controls final-result latency between the end of a spoken word and the final transcript. The current documented range is 0.7–4 seconds and the default is 4 seconds. [real-time output](https://docs.speechmatics.com/speech-to-text/realtime/output)
- `max_delay_mode: flexible` may exceed the requested delay while a formatted entity is still being spoken. `fixed` enforces a stricter bound but can reduce number/date/currency readability and accuracy. [real-time output](https://docs.speechmatics.com/speech-to-text/realtime/output#smart-formatting)
- Enabling partials provides preliminary output typically in less than 500 ms, independent of `max_delay`, but Speechmatics estimates partial accuracy at 10–25% below finals and says partial confidence is meaningless. Use partials for responsive UI and finals for durable storage. [partial transcripts](https://docs.speechmatics.com/speech-to-text/realtime/output#partial-transcripts)
- Speechmatics' guidance is 0.7–1.5 seconds for ultra-fast interaction, 2 seconds for captioning/contact-center balance, and 4 seconds for batch-equivalent accuracy. For Lumen's meeting UI, 2 seconds plus partials is the vendor's documented starting point; 0.7 seconds should be a measured low-latency mode, not an assumed universal default. [accuracy/latency guidance](https://docs.speechmatics.com/speech-to-text/realtime/output#accuracy-latency-trade-offs)

### Diarization controls that affect false speakers

- `diarization: "speaker"` assigns an `S#` speaker to each word/punctuation item. `UU` means the speaker could not be identified (including noise transcribed as speech). [real-time diarization](https://docs.speechmatics.com/speech-to-text/realtime/realtime-diarization)
- `speaker_diarization_config.speaker_sensitivity` ranges from 0 to 1, defaults to 0.5, and higher values make more unique speakers more likely. Reducing it is therefore the vendor-supported direction when over-counting, but the exact operating point needs corpus measurement. [speaker sensitivity](https://docs.speechmatics.com/speech-to-text/realtime/realtime-diarization#speaker-sensitivity)
- `speaker_diarization_config.max_speakers` accepts any integer at least 2. There is no default limit. If the dashboard/session knows that three people are expected, passing `max_speakers: 3` is the strongest vendor-side guard against 8 labels; when unknown, test a conservative product ceiling rather than leaving the space unlimited. [maximum speakers](https://docs.speechmatics.com/speech-to-text/realtime/realtime-diarization#max-speakers)
- `prefer_current_speaker: true` reduces incorrect changes between similar voices by retaining the previous speaker on close matches. The documented cost is that some short changes between similar speakers can be missed. Benchmark both false-speaker count and short-turn recall. [prefer current speaker](https://docs.speechmatics.com/speech-to-text/realtime/realtime-diarization#prefer-current-speaker)
- Punctuation participates in label correction at sentence boundaries. Disabling punctuation or restricting marks can reduce speaker accuracy. [punctuation and diarization](https://docs.speechmatics.com/speech-to-text/realtime/realtime-diarization#punctuation)
- Legacy `speaker_change` and `channel_and_speaker_change` were removed in July 2024. New routing must use `speaker`, `channel`, or `channel_and_speaker` as documented. [speaker-change notice](https://docs.speechmatics.com/speech-to-text/realtime/realtime-diarization#speaker-change-legacy)
- If speakers can be captured on separate channels, Speechmatics calls channel diarization perfect separation at the channel level and says it handles crosstalk more accurately. This is useful for future meeting-platform integrations but not for a single mixed desktop capture. [channel diarization](https://docs.speechmatics.com/speech-to-text/realtime/realtime-diarization#channel-diarization)

### Speaker identification and multilingual routing

- Speechmatics enrollment is distinct from anonymous diarization. The vendor recommends a diarization-enabled sample in which the enrolled speaker is ideally alone, and `get_speakers: true` returns the final identifiers after the stream completes. [real-time speaker identification](https://docs.speechmatics.com/speech-to-text/realtime/speaker-identification)
- During identification, `max_speakers` limits only generic, non-enrolled speakers. For example, ten enrolled speakers plus `max_speakers: 10` can still produce twenty total labels. `speakers_sensitivity` is the separate control: lower values make matching an enrolled identity more likely instead of creating a generic one. Lumen must account for enrolled and generic counts separately. [real-time speaker identification](https://docs.speechmatics.com/speech-to-text/realtime/speaker-identification#identification)
- Enhanced and Standard real-time models require a selected language or fixed bilingual/multilingual pack. The documented packs include Arabic-English, Malay-English, Mandarin-English, Mandarin-Malay-Tamil-English, Spanish-English, Tamil-English, and Tagalog-English. Automatic `auto` selection is documented as Batch-only. Dashboard tests must therefore verify the actual language/pack sent, not assume unrestricted automatic live language switching. [Speechmatics languages](https://docs.speechmatics.com/speech-to-text/languages)

## Labelled evaluation corpus

### Recommended suite

| Corpus | Language/domain | Speaker labels | Lexical reference | License/source | Practical role |
|---|---|---|---|---|---|
| AMI Meeting Corpus | English, primarily four-person meetings, headset/lapel/array/mixed signals | Manual speaker-aligned NXT XML, deterministically convertible to RTTM | Manual orthographic transcription | CC BY 4.0; owner-hosted per-meeting signal chooser and 22 MB annotation bundle | Clean, legally direct English meeting baseline with selectable capture geometry. |
| VoxConverse | Predominantly English, news/debates/interviews, overlap and background noise | RTTM | No canonical lexical transcript on the owner page | Dataset is described by Oxford VGG; owner page currently says audio is unavailable there. Do not newly fetch from an unapproved mirror. | Preserve existing lawful fixtures as the English diarization regression set; score DER/count/turn stability, not WER. |
| AliMeeting | Mandarin, real meetings, 2–4 participants, 15–30 minutes, varied overlap | Speaker activity/diarization annotations used by the owner baseline; TextGrid can be converted to RTTM | High-quality transcripts | CC BY-SA 4.0; direct OpenSLR/Alibaba downloads | Primary multilingual 2–4 speaker live replay and Mandarin CER/SA-WER evaluation. The 3.42 GB Eval archive is the smallest official split. |
| AISHELL-4 | Mandarin, conference meetings, 4–8 participants, overlap/quick turns/noise | Accurate speaker activity; owner baseline/sample trees include RTTM/TextGrid | Accurate transcription | CC BY-SA 4.0; direct OpenSLR downloads | High-count stress suite, especially exact-count protection and 5+ speaker fallback. Official test archive is 5.2 GB. |
| Mozilla Common Voice derived mixtures | Many languages; isolated validated clips from distinct pseudonymous `client_id` values | Generate exact RTTM from the deterministic mixture schedule | Supplied sentence text; generate the ordered/overlapped reference | CC0 dataset releases, subject to each release's dataset terms; keep downloaded audio local | Small multilingual synthetic gates with exact 2/3/4-speaker truth before spending vendor minutes on full meetings. Not a substitute for natural conversation. |

Sources: [AMI owner download](https://groups.inf.ed.ac.uk/ami/download/), [VoxConverse owner page](https://www.robots.ox.ac.uk/~vgg/data/voxconverse/), [AliMeeting OpenSLR page](https://www.openslr.org/119/), [AliMeeting owner baseline](https://github.com/yufan-aslp/AliMeeting), [AISHELL-4 OpenSLR page](https://www.openslr.org/111/), [Mozilla Common Voice dataset catalog](https://commonvoice.mozilla.org/datasets).

### Download and fixture policy

1. Download one official archive at a time and record the URL, date, archive checksum, corpus license, and the exact derived clip hashes in the fixture manifest. OpenSLR explicitly asks users not to run more than five simultaneous connections. [OpenSLR download guidance](https://www.openslr.org/)
2. Do not commit the full corpora. Store short, deterministic derived clips only if the dataset license and repository policy permit redistribution; otherwise store a manifest and a reproducible local preparation command.
   - For Common Voice, do not attempt identity resolution from pseudonymous speaker IDs and do not re-host downloaded audio. Keep corpus material and generated mixtures local/gitignored; commit only the generator, source release/version, manifest, and hashes after reviewing the applicable release terms.
3. For 8-channel meeting arrays, test both a single far-field channel and the exact mono downmix used by Lumen. Do not compare a vendor's mono result against a near-field headset reference without recording that mismatch.
4. Create clips that exercise distinct gates rather than random excerpts:
   - clean alternating turns;
   - rapid backchannels below one second;
   - deliberate overlap;
   - long uninterrupted speech (transport/backlog test);
   - 2, 3, 4, and 5+ speakers;
   - English, Mandarin, and a code-switch clip where the corpus truth permits it.
5. Replay at sample-clock rate, not wall-clock sleeps accumulated per chunk. Pace each send from `audio_samples_sent / sample_rate` against a monotonic start time, and log drift. The 120 ms Soniox example is a useful packet size, but sleep-after-send can accumulate scheduler and network delays over a long run.

### Metrics required per vendor route

Report transport and model quality separately:

- capture-to-partial p50/p95/p99;
- capture-to-final p50/p95/p99;
- maximum capture/vendor processed-audio backlog;
- dropped/skipped audio milliseconds and reconnect count;
- completeness: final vendor audio clock versus source duration;
- WER/CER and speaker-attributed WER/CER where lexical truth exists;
- DER with overlap scored, speaker-count error, unsupported/phantom durable identities;
- first-label delay, label revision settle time, and revisions after commit;
- short-turn recall and overlap speaker recall;
- peak resident memory, CPU, and real-time factor for the local acoustic lane.

The same audio, replay clock, UI build, and scoring code must be used when switching Soniox and Speechmatics from the dashboard. Otherwise vendor comparisons conflate routing with fixture or timing changes.

## Configuration matrix to test

| Route | Low-latency candidate | Accuracy candidate | Over-count guard |
|---|---|---|---|
| Soniox direct | partial tokens; no forced finalization; 120 ms binary frames | no endpointing, allow natural context | Lumen local stabilization/cap only; no documented vendor max-speaker control |
| Soniox relay | same model config, with bounded/measured hop queues | same, plus graceful tail drain to `finished` | same local guard; compare its processed-audio clock to direct baseline |
| Speechmatics | `enable_partials: true`, `max_delay: 0.7–1.5`, test `fixed` | `max_delay: 2`, `flexible`, punctuation enabled | explicit expected `max_speakers`, lower sensitivity from 0.5, A/B `prefer_current_speaker` |

Do not use endpoint/manual finalization as the primary Soniox latency fix while evaluating diarization: the vendor explicitly documents an accuracy loss. The correct first response to a 60-second lag is to find and bound the growing transport queue using processed-audio clocks.

## Acceptance gates

A route is not ready because one short fixture looks correct. Require all of the following:

1. No mid-session stall and no monotonic backlog growth during at least a 60-minute paced replay.
2. Vendor processed-audio clock finishes within one audio frame of the source duration after graceful drain.
3. Live UI partial p95 stays within the chosen vendor mode's measured budget; final p95 stays within the configured vendor final-delay budget plus a separately reported network allowance.
4. Exact speaker count on the 2-, 3-, and 4-speaker gates; zero unsupported durable identities.
5. The 5+ speaker test follows an explicit fallback instead of silently merging or inventing speakers.
6. No label changes after the product's committed horizon; provisional revisions are visible as provisional.
7. Every dashboard route switch is verified in the desktop session metadata and vendor telemetry, not inferred from the selected control alone.

## Source caveats

- Vendor settings and limits can change; this note reflects the documentation available on 2026-07-14.
- Soniox's 120 ms chunks are examples, not a stated protocol maximum or service-level guarantee.
- VoxConverse remains a valuable established benchmark, but its Oxford owner page currently does not host the audio. A third-party mirror's convenience and license label are not sufficient provenance by themselves.
- OpenSLR lists both AliMeeting and AISHELL-4 as CC BY-SA 4.0. Preserve attribution and share-alike obligations for redistributed derivatives; obtain product/legal review before bundling any corpus audio in a shipping app.

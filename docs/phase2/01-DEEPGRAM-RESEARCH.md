# Deepgram research appendix

> Compiled for planning. **Always re-verify with live Deepgram docs** before implementation (`llms-full.txt`, model release notes).

---

## 1. Core products relevant to Lumen

| Capability | Typical API surface | Typical use in Lumen |
| --- | --- | --- |
| Streaming STT | WebSocket `/v1/listen` (SDK helpers) | Live transcript in Pulse / overlay |
| Prerecorded STT | HTTP POST `/v1/listen` with body | Faster full-file reconcile; post-processing |
| Diarization | Query param `diarize=true` | Speaker colors / labels |
| Audio intelligence | Params on prerecord/streaming variants | Meeting insights pane |

Official overview table (snapshot): [`stt-intelligence-feature-overview`](https://developers.deepgram.com/docs/stt-intelligence-feature-overview)

---

## 2. Feature × modality matrix (from Deepgram docs, planning snapshot)

Interpretation legends:

- **Yes** — documented as supported.
- **No** — documented as unsupported for that modality.
- **Yes\*** — special model restrictions (Nova / Flux naming in Deepgram docs).

| Feature | Prerecorded | Streaming | Language notes (Deepgram docs) |
| --- | --- | --- | --- |
| Sentiment | Yes | No (per overview table Jan check) | English |
| Intent recognition | Yes | No | English |
| Topic detection | Yes | Streaming: Nova [`topic-detection`](https://developers.deepgram.com/docs/topic-detection) | Topics: English support documented |
| Summarization | Yes (`summarize=v2`) | Summarization doc header lists **Streaming: Nova** in addition to prerecorded—**verify** vs overview table discrepancy before shipping | Summarization: English-focused; warns on multilingual |
| Entity detection | Yes | Streaming: Nova/Nova 2/Nova 3/Enhanced (**not Base/Flux**) | English |
| Speaker diarization | Yes | Streaming: Nova; Streaming: Flux ([`diarization`](https://developers.deepgram.com/docs/diarization)) | Languages: “All available languages” |

**⚠ Documentation drift risk:** Individual feature pages may list streaming support while the aggregated table differs. Spike must print **capabilities + warnings** objects from raw responses across chosen model line.

---

## 3. Summarization details

Source: [`summarization`](https://developers.deepgram.com/docs/summarization)

- Params: `summarize=v2` or boolean `summarize=true` / `summarize=false`
- Minimum content: requires **>** 50 words; shorter returns original without summarization usage billing (doc claim).
- Response shape excerpt:
  - `results.summary.result` (`success`|`failure`)
  - `results.summary.short` textual summary spanning all channels consolidated.
- Errors: multilingual request may hard fail (`Bad Request`).
- Detect language path may yield **`warnings`** with `unsupported_language`.

**Product implication:** Lumen’s structured multi-section summaries (today’s templates) aren’t replicated 1:1; see `02-PRODUCT-SPEC-DELTA.md`.

---

## 4. Topic detection highlights

Source: [`topic-detection`](https://developers.deepgram.com/docs/topic-detection)

- `topics=true`, optional **`custom_topic`** (up to 100) plus `custom_topic_mode` (`extended`|`strict`).
- Output: `segments` with referencing word spans.
- Enables **novel insight UI** aligned with roadmap “Insights panel” sans LLM-rendered visuals.

---

## 5. Diarization highlights

Source: [`diarization`](https://developers.deepgram.com/docs/diarization)

- **`speaker`** index per word (+ `speaker_confidence` prerecorded).
- Guidance to pair with punctuation + utterances for readability (Deepgram UX examples).

**Lumen mapping:** convert words → aggregated segments anchored on speaker changes + punctuation boundaries for UI readability.

---

## 6. Entity detection variance

Streaming entity detection gated on compatible models (`stt-intelligence-feature-overview`). Must be surfaced in Settings as dependent toggle.

---

## 7. Operational concerns (non-functional)

### 7.1 Auth

`Authorization: Token <API_KEY>` per official examples.

### 7.2 Rate limits & concurrency

See Deepgram concurrency docs (linked from overview). Spike should capture **429** handling & jittered backoff UI.

### 7.3 Cost model (high-level)

Combination of streamed minutes × optional intelligence bundles. Detailed pricing **not mirrored here** — link to billing console docs in UX.

---

## 8. SDK vs hand-rolled HTTP

Deepgram publishes SDKs (JS, Python, Go, …). Architectural choice:

- Rust host may rely on **`reqwest` + raw WS** (`tokio-tungstenite`) vs delegating transcription child in Python with official SDK **only inside sidecar**.
- Recommendation stated in `04-ARCHITECTURE.md` once decision D-1 is resolved.

---

## 9. Gaps needing confirmation during spike

| Topic | Spike output |
| --- | --- |
| Summarization streaming on Nova | Capture sample response or error |
| Flux diarization word timing vs Pulse chunking | Align buffer schedule |
| Max audio snippet size for enrichment pass | Decide chunking boundary on long WAV |
| Silence / music heavy meetings | Observation on partial/finals ratio |

Archive spike logs under `spikes/deepgram-ws-phase2/` (throwaway workspace per developer guide ethos).

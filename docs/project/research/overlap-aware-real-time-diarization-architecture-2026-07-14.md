# Overlap-aware real-time diarization architecture

**Date:** 2026-07-14
**Scope:** Lumen desktop speaker detection and session-local labeling for mono, overlap-heavy live audio
**Source policy:** Primary sources only (official model cards, source, documentation, and papers)

## Recommendation

Use a **streaming end-to-end diarizer as the live speaker-activity authority**, and keep speaker embeddings as a separate identity layer. The first Sortformer candidate has now been measured and rejected for Lumen's current overlap gate; the two-lane architecture remains valid, but another live activity model is required:

1. Do not integrate NVIDIA `diar_streaming_sortformer_4spk-v2.1`: the 2026-07-14 local gate below found that it does not expose the missed overlap-only speaker even in its raw frame probabilities. Preserve the activity/identity adapter boundary so another streaming EEND or TS-VAD candidate can be evaluated without changing the transcript model.
2. Update a speaker's durable voice profile only from high-confidence, single-speaker spans. Use nearby clean spans to attach overlap activity to an existing profile. Do not create a new durable speaker from one mixed overlap window.
3. Show an unresolved overlap as a provisional local speaker slot, and promote it only after repeated end-to-end activity evidence plus either clean speech or separated-audio evidence. This directly targets false speakers without hiding real overlap.
4. Keep source separation out of the always-on path. Evaluate a causal two-speaker separator only for persistent, unresolved overlap regions. SepFormer is useful as an offline accuracy oracle, not as the initial live implementation.

This is a **prototype recommendation**, not a production decision. Sortformer v2.1 is capped at four speakers and uses the NVIDIA Open Model License; both the cap and license need explicit product acceptance. Keep the current path as fallback for sessions that exceed four speakers.

## Local labelled-audio decision gate (2026-07-14)

The exact public VoxConverse fixtures were run on an Apple M5 Pro (24 GB) using the official checkpoints and an isolated NeMo 2.7.3 / PyTorch 2.13 environment:

| Candidate | `fuzfh` (truth 3) | `cqfmj` (truth 4) | Runtime | Decision |
|---|---:|---:|---:|---|
| Streaming Sortformer v2.1, documented 1.04 s configuration | 3 | 3, including a 240 ms tail phantom | RTF 0.015–0.019 CPU | Reject: raw probability for the hidden `spk02` stayed near zero around 103–108 s, so threshold/post-processing changes cannot recover it. |
| Offline Sortformer v1 accuracy oracle | not needed after stress failure | 2 | RTF 0.012 CPU | Reject: the model family does not solve this fixture; checkpoint is also CC-BY-NC-4.0. |
| SpeechBrain SepFormer WHAMR 16 kHz on the 99–112 s unresolved region | n/a | two separated sources | RTF 0.352 CPU / 0.336 MPS | Keep as an asynchronous accuracy oracle, not a live label path. |

The separated outputs were then passed through Lumen's production WeSpeaker ResNet34-LM embedder. Over the overlap region their cosine was **0.215**, below the locked 0.45 match floor. When a clean pre-overlap `spk01` span was added, one separated source matched it at **0.592** while the other remained distinct; production clustering returned exactly two identities with cluster sizes `[2, 1]`. This proves the missing voice is recoverable from the mono audio after separation, while also showing why arbitrary mixed-window embeddings fail.

MPS did not materially accelerate this SepFormer checkpoint. A 13-second correction completes in about 4.4–4.6 seconds, so the next product-safe prototype must show a provisional overlap/new-speaker state immediately and run separation asynchronously only for persistent unresolved overlap. No desktop integration is justified yet.

## Why the current mixed-window embedding approach misses a secondary speaker

`pyannote/segmentation-3.0` maps ten seconds of mono audio to seven powerset classes: silence, each of three local speaker slots, and each pair of overlapping slots. Converting powerset output to multilabel therefore says *which local slots are active at a frame*; it does not produce one waveform per slot. The model card explicitly says the segmentation model cannot diarize a full recording by itself and that the full pipeline adds a speaker-embedding model. [pyannote segmentation-3.0 model card](https://huggingface.co/pyannote/segmentation-3.0)

The powerset paper likewise defines frame labels such as `{s1, s2}` for overlap. Its network is a SincNet front end followed by four bidirectional LSTMs and a classifier; it predicts activity classes, not separated audio. Speaker-slot ordering is valid only up to permutation inside a chunk. [Plaquet and Bredin, INTERSPEECH 2023](https://www.isca-archive.org/interspeech_2023/plaquet23_interspeech.pdf)

The official pyannote pipeline source demonstrates the consequence. For every `(chunk, local speaker)` it crops the **same mono waveform**, varies only a temporal activity mask, and sends that waveform and mask to the embedding model. With overlap exclusion enabled, it zeroes frames where two speakers are active; if too little clean speech remains, it falls back to the original mask. [pyannote speaker-diarization pipeline source](https://github.com/pyannote/pyannote-audio/blob/main/src/pyannote/audio/pipelines/speaker_diarization.py#L2348-L2538)

Therefore, during simultaneous speech, a time mask cannot isolate the secondary talker: both voices occupy the same samples during every selected frame. This is an inference from the model card and source above. A conventional embedding can become dominated by the louder/longer voice, while excluding overlap can leave a brief speaker with too little embedding evidence. Powerset output alone cannot be transformed into separate speaker embeddings without either:

- clean, non-overlapping frames for each local slot;
- a model trained to produce speaker-conditioned representations from mixtures; or
- actual source separation / target-speaker extraction.

## Why changing only the padding or clustering threshold is unlikely to solve it

The powerset model improves overlap *detection*, but the paper describes the complete system as local supervised segmentation followed by global unsupervised clustering of speaker embeddings. It also notes that classical cascades are not designed to assign overlap to the correct speakers without extra handling. [Plaquet and Bredin, INTERSPEECH 2023](https://www.isca-archive.org/interspeech_2023/plaquet23_interspeech.pdf)

More padding around a short overlap window supplies additional samples, but those samples are still a mixture or belong to a neighboring dominant speaker. Lowering a clustering threshold may expose the brief speaker, but it also turns within-speaker acoustic variation into extra clusters. That matches Lumen's observed trade-off and is structural, not merely a threshold-tuning problem.

## Concrete live architecture

### Lane A — immediate, session-local speaker activity

Run Streaming Sortformer on the same 16 kHz mono stream sent to STT. It outputs four independent sigmoid activities every 80 ms, so two output columns can be active during overlap. Arrival-time ordering and the Arrival-Order Speaker Cache are designed to keep speaker indices stable across streaming chunks. [Streaming Sortformer paper](https://www.isca-archive.org/interspeech_2025/medennikov25_interspeech.pdf) [NVIDIA model card](https://huggingface.co/nvidia/diar_streaming_sortformer_4spk-v2.1)

For the UI, maintain two states:

- **provisional:** low-latency activity used for the currently growing transcript;
- **committed:** activity older than the diarizer's revision horizon, used for durable transcript segments and profile learning.

This makes the unavoidable latency/accuracy trade-off explicit instead of silently renaming committed text. The paper reports input-buffer settings of 1.04 seconds (RTF 0.093) and 0.32 seconds (RTF 0.180) on an RTX 6000 Ada; computation time is additional. Accuracy degrades as latency falls, so Lumen must benchmark on target hardware rather than copy these numbers. [Streaming Sortformer paper, Tables 1–2](https://www.isca-archive.org/interspeech_2025/medennikov25_interspeech.pdf) [v2 model card latency table](https://huggingface.co/nvidia/diar_streaming_sortformer_4spk-v2#setting-up-streaming-configuration)

### Lane B — durable identity and naming

Treat Sortformer indices as session-local activity slots, not long-term voice identities. Maintain the existing voice-profile layer, but gate evidence:

- admit embeddings from committed, high-confidence spans where exactly one Sortformer speaker is active;
- never create a new durable identity from a single overlap-only embedding;
- associate an overlap slot with a known profile using clean speech before/after the overlap;
- keep an overlap-only newcomer provisional until it obtains repeated activity and clean or separated evidence;
- merge or suppress a candidate cluster that never accumulates independent evidence.

This separates two jobs that are currently conflated: end-to-end diarization answers “who is active now?”, while clean embeddings answer “is this the same person as before?”

### Optional Lane C — selective separation for unresolved overlap

If Lane A consistently detects an overlap-only newcomer that never speaks alone, run source separation on a bounded overlap region and embed each separated output. Do this asynchronously and allow it to correct committed labels; do not block live transcription.

SpeechBrain's SepFormer API returns two separated waveforms from a mono mixture, and the official checkpoint is Apache-2.0. However, SepFormer models long-term dependencies with intra- and inter-chunk Transformers and the published evaluation processes finite 1–5 second inputs; it is not presented as a causal streaming model. Use it first as an offline oracle for determining whether separation recovers the missing speaker. [SpeechBrain separation API](https://speechbrain.readthedocs.io/en/develop/API/speechbrain.inference.separation.html) [SepFormer paper](https://arxiv.org/pdf/2010.13154) [SpeechBrain SepFormer-WHAM model card](https://huggingface.co/speechbrain/sepformer-wham)

For a live separator, benchmark a causal Conv-TasNet-family model trained for Lumen's microphone/noise domain. The Conv-TasNet paper includes a causal variant, describes short-latency time-domain separation, and also warns that long-term speaker tracking and noisy/reverberant generalization remain limitations. A separator must therefore be paired with Lane B's identity tracker; it is not a diarization replacement. [Luo and Mesgarani, IEEE/ACM TASLP 2019](https://arxiv.org/abs/1809.07454)

## Feasibility and licensing

| Candidate | Live suitability | Known constraint | License signal from owner |
|---|---|---|---|
| `pyannote/segmentation-3.0` | Good overlap detector; not a complete streaming identity system | 10-second mono chunks, bidirectional model, local speaker permutations; no separated sources | Model card: MIT; pyannote.audio code: MIT ([model](https://huggingface.co/pyannote/segmentation-3.0), [code](https://github.com/pyannote/pyannote-audio)) |
| Streaming Sortformer v2.1 | Best first live prototype: frame-level overlap-aware output and speaker cache | 117M parameters in the paper; maximum four speakers; primarily English training; GPU figures are not desktop figures | NeMo code: Apache-2.0; checkpoint: NVIDIA Open Model License ([code](https://github.com/NVIDIA-NeMo/Speech), [model](https://huggingface.co/nvidia/diar_streaming_sortformer_4spk-v2.1)) |
| Streaming Sortformer v2 | Same architecture; includes documented 0.32-second setting | Maximum four speakers; older checkpoint has materially worse meeting DER than v2.1 in NVIDIA's tables | Checkpoint: CC-BY-4.0 ([model](https://huggingface.co/nvidia/diar_streaming_sortformer_4spk-v2)) |
| SpeechBrain SepFormer | Strong offline separation oracle | Fixed source count per checkpoint; published architecture is not causal streaming | Code/model card: Apache-2.0 ([code](https://github.com/speechbrain/speechbrain), [model](https://huggingface.co/speechbrain/sepformer-wham)) |
| Causal Conv-TasNet family | Plausible selective live separator | Requires a suitable checkpoint or training; tracking, reverb, and domain shift remain risks | Architecture paper does not grant a checkpoint license; license the chosen implementation and weights separately ([paper](https://arxiv.org/abs/1809.07454)) |

Model and code licenses are separate. Before distribution, legal/product review should record the exact checkpoint revision, attribution obligations, redistribution terms, and whether model download occurs at build time or runtime.

## Prototype decision gates

Do not replace the current product path until an isolated adapter prototype passes all of these on labelled mono audio:

1. **Count:** exact speaker count on the current 3-speaker and 4-speaker VoxConverse fixtures, plus a deliberate 5+ speaker fallback test.
2. **Overlap:** overlap-aware DER and per-speaker recall, including the brief speakers currently missed; score overlap rather than ignoring it.
3. **False speakers:** zero unsupported durable profiles; provisional slots must expire or merge deterministically.
4. **Latency:** p50/p95 first-label delay and revision-settle delay on target macOS hardware, measured separately from STT commit delay.
5. **Stability:** label-switch rate and number of revisions after commit.
6. **Multilingual/domain:** labelled English plus multilingual and noisy/reverberant meeting audio. NVIDIA explicitly warns of non-English and out-of-domain degradation.
7. **Resources:** sustained real-time factor below 1, CPU/GPU utilization, memory, thermal behavior, and battery impact during a 60-minute session.

If Sortformer fails resource or language gates, retain the same two-lane contract and test another streaming EEND/TS-VAD implementation. Do not return to creating global speakers directly from arbitrary mono mixed-window embeddings.

## Bottom line

The missing-secondary-speaker failure is not evidence that pyannote's powerset output is wrong; it is evidence that **activity masks and separated sources are different objects**. Lumen should let an overlap-aware streaming diarizer own immediate session-local activity, let clean embeddings own durable identity, and invoke separation only when a real speaker remains overlap-only. This architecture directly addresses both current failure modes: missing brief speakers and inventing extra speakers.

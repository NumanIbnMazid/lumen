# Lumen 2.0 research notes

**Created:** 2026-07-05  
**Related tickets:** `LUM-0031`, `LUM-0032`, `LUM-0039`, `LUM-0040`

## Source list to verify during deep research

Competitors:

- Jamie — `https://www.meetjamie.ai/en`
- Fireflies — `https://fireflies.ai/`
- Fathom — `https://www.fathom.ai/`
- tl;dv — `https://tldv.io/`
- Otter — `https://otter.ai/`
- Granola — `https://www.granola.ai/`
- Krisp AI Note Taker — `https://krisp.ai/ai-note-taker/`

Speech vendors to benchmark:

- Speechmatics
- AssemblyAI
- Deepgram
- Gladia
- Soniox
- Google Cloud Speech-to-Text
- Azure AI Speech
- AWS Transcribe, if Bengali/current multilingual support is sufficient

Payment/providers:

- Paddle
- Stripe
- Lemon Squeezy
- Regional/manual alternatives only as fallback; avoid fragmenting subscription logic.

Project management:

- GitHub Issues + Projects v2 + Actions + `gh` CLI is the default recommendation.
- Jira/Asana/Trello are not recommended as the primary source because the repo already has local tickets and PR automation is easier in GitHub.

## Research method

1. Record official source, date checked, and exact plan/feature language.
2. Separate public marketing claims from tested behavior.
3. For vendors, run the same fixtures through every candidate.
4. For competitor UX, capture screenshots only from public pages or authorized trials.
5. For pricing, preserve monthly/annual, per-seat, per-hour, overage, and MoR/tax assumptions.

## Benchmark fixture requirements

- Bengali monolingual clean speech.
- Bengali + English code-switching in the same meeting.
- Three-speaker meeting with overlapping turns.
- Noisy laptop microphone.
- Long meeting over 60 minutes.
- Meeting app audio with mic + system audio mix.
- Speaker correction cases: merge, split, reassign one segment, reassign all similar, negative match.

## Decision table template

| Candidate | Bengali | Code-switch | Live latency | Diarization | Speaker identity | Cost/hr | Privacy | Verdict |
|---|---:|---:|---:|---:|---:|---:|---|---|
| Speechmatics | TBD | TBD | TBD | TBD | TBD | TBD | TBD | Benchmark |
| AssemblyAI | TBD | TBD | TBD | TBD | TBD | TBD | TBD | Benchmark |
| Deepgram | TBD | TBD | TBD | TBD | TBD | TBD | TBD | Benchmark |
| Gladia | TBD | TBD | TBD | TBD | TBD | TBD | TBD | Benchmark |
| Soniox | TBD | TBD | TBD | TBD | TBD | TBD | TBD | Benchmark |
| Google | TBD | TBD | TBD | TBD | TBD | TBD | TBD | Benchmark |
| Azure | TBD | TBD | TBD | TBD | TBD | TBD | TBD | Benchmark |

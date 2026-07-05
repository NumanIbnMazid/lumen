# Transcription QA metrics harness

**Owner ticket:** `LUM-0018`

This harness turns transcription smoke fixtures into repeatable quality and
latency metrics without requiring a live vendor call every time.

## Command

```bash
pnpm transcription:qa
pnpm transcription:qa:test
```

`pnpm transcription:qa` reads `docs/project/redesign/quality-fixtures/transcription-qa-*.json`
and reports:

- WER: word error rate;
- CER: character error rate;
- p50/p95 caption latency: `captionFinalizedAtMs - audioEndMs` per segment;
- pass/fail against fixture thresholds.

## Fixture contract

Each fixture captures one plan/region/language/latency/accuracy combination:

```json
{
  "fixtureId": "transcription-smoke-pro-us-balanced",
  "plan": "pro",
  "region": "us1",
  "language": "en",
  "latencyMode": "balanced",
  "accuracyMode": "enhanced",
  "segments": [
    {
      "reference": "expected human transcript",
      "hypothesis": "vendor transcript",
      "audioEndMs": 1200,
      "captionFinalizedAtMs": 1680
    }
  ],
  "thresholds": {
    "maxWer": 0.08,
    "maxCer": 0.04,
    "maxP50LatencyMs": 750,
    "maxP95LatencyMs": 1000
  }
}
```

## Current smoke matrix

- `transcription-smoke-trial-eu-speed` — trial / eu2 / speed / standard.
- `transcription-smoke-managed-us-balanced` — pro / us1 / balanced / enhanced.
- `transcription-smoke-team-eu-accuracy` — team / eu2 / accuracy / enhanced.

## Live vendor QA path

For release QA, replace or extend the fixture `hypothesis` and latency timestamps
with captures from real Speechmatics sessions. The metric script stays the same,
so hosted/vendor limits only delay data collection, not harness work.

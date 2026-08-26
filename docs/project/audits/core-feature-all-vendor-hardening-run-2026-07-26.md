# Core-feature all-vendor hardening audit — sanitized record

The original development record was removed under LUM-0186 because it mixed
product conclusions with private application data, local runtime identifiers,
and non-reproducible measurements. None of that material may be restored to
Git, an issue, or a pull request.

## Durable conclusions

- Live transcription must be accepted independently for Speechmatics, Soniox,
  and ElevenLabs, and independently for managed relay and direct/BYOK routes.
- A successful provider connection is not an accuracy result. Every claimed
  transcript, speaker, recap, or Assistant outcome needs registered labelled
  truth and a pinned scorer.
- Backlog, reconnect, Stop, silence, missing entitlement, malformed response,
  and provider-unavailable paths are release-gating stability cases.
- Speaker names must remain anonymous until supported by manual correction or
  an explicitly consented matching scope.
- Recaps and Assistant answers must cite source evidence, preserve uncertainty,
  and abstain when the source is insufficient.

## Reproducible replacement

Use:

- `docs/project/testing/labelled-audio-fixture-registry.md`;
- `docs/project/testing/core-feature-hardening-handoff.md`;
- `docs/project/research/core-feature-labelled-evaluation-corpus-and-scorecard-2026-07-26.md`;
- `bash scripts/speaker-harness.sh`;
- the live vendor matrix in the continuation guide.

Only public, licensed, hash-pinned fixtures or deterministic synthetic data may
be used. Record build SHA, fixture hash, vendor/route, scorer version, and typed
outcome. Never record credentials, account identifiers, application session
identifiers, participant identities, private transcript text, or owner-machine
paths.

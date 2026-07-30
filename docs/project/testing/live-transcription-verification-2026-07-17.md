# Live-transcription verification — sanitized historical record

The previous document combined useful test ideas with private application
evidence. LUM-0186 removed that evidence; it is not valid release proof.

## Reusable procedure

1. Start the cloud services with `pnpm dev:cloud` and sign in normally.
2. In the dashboard, select exactly one live-STT vendor and read the saved
   routing policy back.
3. Start the desktop with `pnpm --filter @lumen/desktop dev`.
4. Disable system-audio capture for fixture replay.
5. Replay one hash-pinned public fixture at realtime pace.
6. Observe first-caption latency, partial/final convergence, speaker state,
   backlog/degradation UI, reconnect, and Stop.
7. Score the saved transcript against the fixture truth and inspect recap and
   Assistant behavior.
8. Repeat for Speechmatics, Soniox, and ElevenLabs through managed and direct
   routes.

The complete scenario matrix, navigation, account-handling rules, and evidence
schema are in `docs/project/testing/core-feature-hardening-handoff.md`.

## Acceptance boundary

There is no current live-vendor acceptance result in this file. Do not claim a
vendor passed until a same-version run using registered public truth is
attached to its owning ticket.

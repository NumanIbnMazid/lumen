# LUM-0094 — Headless live-session harness (drive a session without the native Record button)

**Status:** Ready
**Track:** desktop-quality
**Priority:** P0
**Owner:** Unassigned
**Created:** 2026-07-12
**Issue:** #133
**Related:** LUM-0088 (file-as-mic), LUM-0089/0090/0091 (live bugs), `speaker_engine/embedding_worker.rs`,
`live_transcript_buffer.rs`

## Why (owner directive 2026-07-12)

Autonomous agents (and CI) cannot click **Record** in the native Tauri window — the recording start is a
Tauri IPC needing managed `State`, unreachable from an in-app browser or a shell. That blocked doing
live speaker-ID/latency testing without a human. This harness removes the block for the **speaker lane**:
it wires the *real* pipeline (`LiveTranscriptBuffer` + `TurnAudioTap` + the embedding worker thread +
`SpeakerEngine`) and drives it with a **synthetic vendor** (scripted finals) over labelled audio, so a
`cargo test` run exercises the full acoustic path — no native window, no vendor auth, no billing.

## Slice 1 — headless synthetic-vendor session harness (landed 2026-07-12)

`der_eval::headless_session_speaker_correctness` (`#[ignore]`, needs the ONNX models):
- Builds a 2-speaker signal from committed clips (jfk = speaker A, a distinct qa-fixture segment =
  speaker B), pushes it into the real `TurnAudioTap`, spawns the real `spawn_embedding_worker`, and
  feeds scripted `push_final_segment` finals (A twice under one label, B under another).
- Waits for the worker to embed the turns, then asserts the acoustic engine keeps the two voices as
  **distinct speakers** (A's turns share one identity; B is a different one) — LUM-0055's core guarantee,
  now exercised end-to-end through the worker thread on real audio, headlessly.

## Remaining
- [ ] Extend to the **cross-vendor identity** scenario (LUM-0089): feed speaker A under label `S1`, then
      again under a *different* label `X9`, and assert acoustic consolidation heals them to one identity.
- [ ] **Turn-boundary latency** (LUM-0091): measure turns-until-correct-attribution at a speaker change.
- [ ] The **vendor/uplink latency** path (LUM-0090) still needs a real vendor — out of scope here (this
      harness is the local acoustic lane). A separate real-vendor path (BYOK) remains owner-gated (cost).

## Acceptance
- [ ] `cargo test … headless_session_speaker_correctness -- --ignored` runs the full acoustic pipeline
      headlessly and asserts speaker correctness on labelled audio.
- [ ] Reusable for LUM-0089/0091 scenario tests.

## Board sync — 2026-09-26

Ready: Nobody is working on this now, so it moves out of In Progress. Slice 1 landed; two well-specified extensions untouched for 2.5 months; useful for verifying the pending redesign

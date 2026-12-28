# LUM-0063 — Acoustic tap ↔ vendor clock alignment (fix wrong-window turn embeddings)

**Status:** In Review (code landed + verified green; awaiting owner on-device DER validation)
**Track:** desktop-quality
**Priority:** P1
**Owner:** Unassigned
**Created:** 2026-07-09
**Updated:** 2026-08-19
**Issue:** #103
**Landed:** commits bfec4a7 (merged to `main`)
**Related:** LUM-0055 (acoustic speaker engine), LUM-0056 (quality scorer + DER bakeoff — validation gate)

## Problem

Found in the LUM-0055 8-angle code review (2 confirmed defects, TAP-START-SKEW + SKIP-CLOCK-DESYNC). The per-turn acoustic embedding is sliced from the wrong span of audio, so the acoustic engine embeds partly the wrong speaker's voice — degrading every downstream centroid, fork, veto and (future) library match.

The turn window `[start_ms, end_ms]` comes from the **vendor STT stream clock** (`push_final_segment` → `TurnJob`, verbatim from each streamer's final handler). It is sliced against the **`TurnAudioTap` clock** in `embedding_worker.rs` (`tap.extract_range_ms`). Those two clocks do not share an origin:

- **TAP-START-SKEW** (`apps/desktop/src-tauri/src/audio/mod.rs:194-198`): the tap is attached via `mixer.set_turn_tap(...)` *after* the mixer thread is already running (`Mixer::new` spawns the loop at `mixer.rs:146-149`) and *after* the mic/system capture streams start (`mod.rs:173-186`). Every tick the mixer emits between mixer-start and tap-attach reaches the WAV writer + STT ring but **not** the tap (guarded `if let Some(tap) = ...` at `mixer.rs:399`, `:418`). So the tap's sample 0 trails the STT stream's sample 0.
- **SKIP-CLOCK-DESYNC** (`audio/buffer.rs:65 trim_to_max_samples`, `:76 skip_to_live`, called by every streamer — `soniox.rs:317/322`, `elevenlabs.rs:309/314`, `relay.rs:264/268`, `speechmatics.rs:669/681`): these drop samples from the STT ring that the vendor never receives, so the vendor clock does not advance across the gap. The tap (fed every mixer tick unconditionally) *does* advance across it. Each drop permanently shifts the two clocks apart by the dropped-sample count, so later turns slice audio from progressively earlier than the real turn.

Net effect: with `skip_to_live` enabled (default) under any backlog, `extract_range_ms(start_ms, end_ms)` returns a window offset from the actual turn — sometimes the previous speaker's audio.

## Goal

The tap and the vendor segment timestamps share one clock, so `extract_range_ms(start_ms, end_ms)` always returns exactly the audio the vendor timestamped — immune to attach ordering and to `skip_to_live` / `trim_to_max_samples` drops.

## Fix direction

Feed the tap the **exact samples the vendor consumes**, at the point of consumption, instead of from the raw mixer emit:

1. Remove the tap feed from the mixer (`mixer.rs` `turn_tap` field, `set_turn_tap`, the two `tap.push` sites).
2. Thread the `Arc<TurnAudioTap>` into each streamer's send loop (add an accessor on the recording handle; pass through the transcription dispatch in `ipc/transcription.rs`).
3. Immediately after each `ring.try_drain_chunk(frame_samples)` returns a chunk (the mixed-rate i16 the streamer is about to send), `tap.push(&chunk)`. Drops (`skip_to_live` / `trim_to_max_samples`) happen *before* the drain, so they never reach the tap — the tap and vendor clocks stay identical by construction.

The drained chunk is at `MIXED_RATE` (the tap's rate); per-vendor resampling happens after and preserves the ms timeline, so `extract_range_ms` math is unchanged.

Alternative considered (rejected): keep the mixer feed and notify the tap of every ring drop so it can advance an offset — equally invasive and couples the tap to backpressure events.

## Scope

### In scope
- Move tap feed from mixer to the streamer drain path; thread the tap Arc through dispatch.
- Update `turn_audio.rs` doc comment (its "sample 0 == stream t=0" claim only becomes true after this change).
- Unit test: a tap fed only the drained chunks, with an intervening simulated `skip_to_live` drop, extracts the correct post-drop window; a mixer-fed tap does not.

### Out of scope
- Threshold tuning (LUM-0056).
- Any change to `skip_to_live` / backpressure behavior for the transcript itself.

## Acceptance
- With `skip_to_live` triggered mid-session, the embedded turn audio matches the vendor's `[start_ms, end_ms]` (verified by a unit test over a synthetic ring + drop sequence).
- `verify-speaker-acoustic.sh` stays green.
- **Live-validation gate (LUM-0056):** on-device DER on a real 2-person meeting with induced backlog does not regress vs. pre-change; wrong-window slicing is gone from logs.

## Risk
Touches the live-transcription hot path (4 streamers + dispatch). Must land as its own slice with the DER validation above before it is trusted — do not co-mingle with unrelated changes.

## Status audit — 2026-08-19

- `**Landed:**` filled in with the commits that carry this ticket's implementation and are
  ancestors of `main`, so the `In Review` status is now backed by merged code rather than by
  assertion. Status left at `In Review` because the ticket still records an outstanding
  review or owner-verification step.

# LUM-0240 — The paid capture lane never runs the repairs the product runs

**Status:** In Progress
**Track:** desktop-quality
**Priority:** P1
**Type:** bug
**Owner:** Unassigned
**Created:** 2026-08-22
**Updated:** 2026-08-22
**Issue:** #302
**Related:** LUM-0192, LUM-0230, LUM-0234

## What is wrong

The acceptance suites score paid vendor captures. Those captures are produced by
`meeting_capture_after_start` / `finalize_meeting_capture` in
`apps/desktop/src-tauri/src/transcription/live_vendor_session.rs`, which did
`stop_and_join` → `settle_acoustic` → `terminal_snapshot` and nothing else.

Production does more. When a meeting is saved, `flush_live_transcript_buffer`
(`db/mod.rs:6892`, `:6898`) runs **two repair passes in order** —
`finalize_provider_correlated_fragments`, then `finalize_adjacent_unattributed_fragments` —
and the recording heartbeat runs the adjacency pass **every 10 s during the meeting**
(`ipc/recording.rs:337`). A grep for either name in `live_vendor_session.rs` returned **zero**.

So every capture the acceptance suite has ever scored is the buffer state **before** two repairs
the shipping app always runs. The assertion literally named *"leaves no row reading Unknown speaker
once the meeting has ended"* was being scored against a state no reader ever reaches.

## How this was found, and what it cost

Investigating why 26 rows where exactly one person is speaking still read `Unknown speaker`, the
leading hypothesis was that `FINALIZE_MAX_UNATTRIBUTED_RUN_MS` (1200 ms) was refusing runs that
measured 1240–1400 ms end to end. That hypothesis was **destroyed by evidence**: across all 502
frames of all three fresh captures, the only `speaker_update_reason` values that appear anywhere
are `local_first_window` and `vendor_epoch_bridge` — **zero** `finalize_adjacent`, **zero**
`finalize_local_timeline`. The constant refuses nothing here because the function that reads it
never executed.

Of the 26 rows, **12 are refused by nothing at all**: their runs are already inside the 1200 ms
bound, with the same named cluster on both sides and gaps of 0–1 ms against a 750 ms allowance.
Production would have named them. Only 10 would additionally meet the cap, and 4 are declined
**correctly** (the named neighbours disagree, and three of those four are the LUM-0232 span that is
now correctly unattributed rather than wrongly named).

Had the constant been raised on that hypothesis, the change would have been shipped against a
function that never runs in the lane, re-capturing would have produced an identical file, and it
would have looked harmless precisely because it was never exercised.

## Scope

Make the paid capture lane model the product it is supposed to measure:

1. Run `finalize_adjacent_unattributed_fragments` every `CAPTURE_HEARTBEAT_FRAMES` (42 capture
   frames ≈ the heartbeat's 10 s branch) during capture, so per-frame dwell measurements describe
   the shipping pipeline.
2. Run `finalize_provider_correlated_fragments` then `finalize_adjacent_unattributed_fragments` —
   production's order — after the acoustic queue settles and **before** the terminal snapshot, so
   the capture's last frame is what a reader actually sees at end of meeting. Print both counts.

## Out of scope

- Any product behaviour change. This ticket changes only what the measuring instrument does.
- `FINALIZE_MAX_UNATTRIBUTED_RUN_MS`. **No decision about that constant may be taken until the
  lane is honest**, which is the whole point of this ticket.

## Acceptance

- Fresh captures show `finalize_*` reasons where production would produce them.
- The stop-time repair line reports its two counts on every vendor.
- The acceptance suites are re-scored on honest captures, and the resulting number — better or
  worse — is recorded as the product's real one.

## Verification

- `cargo test --bin lumen -- --test-threads=1`, fmt, clippy.
- One paid meeting leg per vendor, then the four truth files re-scored.

## Notes

- 2026-08-22 — Found by the `solo-unnamed-rows` workflow (three read-only readers, one diagnosis,
  two adversarial critics). Its decisive contribution was refuting the orchestrator's own
  hypothesis with per-row evidence rather than confirming it.

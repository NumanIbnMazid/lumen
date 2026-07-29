# LUM-0089 — One named voice must resolve to the SAME identity across all vendors

**Status:** In Review (non-transport cause FIXED — slice A enabler + slice B past-session stamp, verified end-to-end; transport/relay cause remains separate + owner-gated)
**Track:** desktop-quality
**Priority:** P0
**Owner:** Unassigned
**Created:** 2026-07-12
**Issue:** #128
**Related:** LUM-0055 (acoustic engine), LUM-0064 (vendor-agnostic acoustic recognition),
LUM-0071 (threshold recalibration), LUM-0088 (live-session test harness — REQUIRED to verify),
`live_transcript_buffer.rs`, `speaker_engine/embedding_worker.rs`, `ipc/pipeline.rs`

## Symptom (owner report, 2026-07-12, live)

A speaker named/identified under **Speechmatics** is NOT recognized under **Soniox**. Renaming that
speaker under Soniox makes Soniox recognize them across future sessions — but under the name given in
Soniox, as a **separate** identity from the Speechmatics one. Expected: one acoustic voiceprint →
the **same** person + name in every vendor.

## Investigation (autopilot /investigate, 2026-07-12) — hypothesis, NOT yet confirmed

The vendor-label→profile map (`voice_profile_identifier`, keyed `(vendor, identifier)`) is written
**only in `speechmatics.rs`** (all `insert_voice_profile_identifier(..., "speechmatics", ...)`), so
it is inherently per-vendor and can never unify Speechmatics↔Soniox by itself. Cross-vendor unity is
supposed to come from the **acoustic** path: the `embedding_worker` runs vendor-agnostically off the
local mic-PCM tap and calls `try_acoustic_recognition_for_cluster` / `_for_label` +
`consolidate_speaker_clusters` (LUM-0064, `embedding_worker.rs:324-388`), independent of which vendor
transcribes.

So the acoustic voiceprint SHOULD link them. The asymmetry (Soniox-named persists for Soniox,
Speechmatics-named doesn't cross over) most likely lives in **whether/where each path stamps the
acoustic voiceprint on the profile**. The manual-name enrollment stamps it at `pipeline.rs:1143`
only when BOTH `audio.live_transcript_if_matches(meeting_id)` is Some AND
`buf.embedding_for_speaker(&target.id)` is Some — and `target.id` is keyed by the vendor's cluster
id. Candidate root causes (need live disambiguation):
1. **Speechmatics naming stamps the vendor identifier but not a comparable acoustic embedding** (or
   stamps it on a cluster id that differs from what the acoustic library later compares), so Soniox's
   acoustic match has nothing on that profile to match against.
2. The acoustic embeddings captured under the two vendors' cluster mappings for the same voice sit
   **below `MIN_ACOUSTIC_COSINE_FOR_MATCH` (0.45)**, so the match never fires → a new profile is made.
3. The **relay (Soniox) path** doesn't feed `embedding_for_speaker` the same way the Speechmatics path
   does (tap/clock alignment, LUM-0063), so no embedding is available to stamp/compare.

## Root-cause narrowing (autopilot /investigate, 2026-07-12 iteration 26) — candidate #3 elevated

Tracing the tap→vendor clock end-to-end makes candidate **#3 (relay clock desync)** the most likely
dominant cause, and unifies LUM-0089 + LUM-0090 + LUM-0091 under one mechanism:

- The acoustic engine is genuinely vendor-agnostic (`embedding_worker.rs` feeds every vendor off the
  same local mic tap; no vendor branch). So identity SHOULD cross vendors — *if the engine gets fed*.
- The engine slices the tap with the **vendor's** `[start_ms, end_ms]` (`turn_audio.rs:extract_range_ms`).
  The LUM-0063 invariant "tap sample 0 == first sample sent to the vendor" is enforced **only at the
  desktop drain boundary** (`audio/buffer.rs:feed_tap`, on `try_drain_chunk`/`drain_all`).
- For **direct** vendors (Speechmatics/ElevenLabs) "sent to the vendor" == the WS send, so tap-clock ==
  vendor-clock. For **Soniox** — the server-proxied **relay** vendor (LUM-0062) — "sent to the vendor"
  means *sent to the Lumen API relay*, which then forwards to Soniox. Any relay-side reconnect / uplink
  backpressure drop desyncs Soniox's segment clock from the tap **for the rest of the session**
  (intermittent — matches the owner's "sometimes"). A *small* lag makes `extract_range_ms` read the
  **wrong earlier window** — a silent poisoned embedding that `extract_misses` never counts (the window
  still exists, it's just the wrong audio) → the acoustic engine is starved/poisoned on Soniox →
  identity falls back to Soniox's per-vendor labels → **no cross-vendor unity**. The same desync
  mislabels turn boundaries (LUM-0091) and *is* the multi-second caption lag (LUM-0090).

**New instrument shipped this iteration (measurement only, no behavior change):** a caption-lag gauge —
`AcousticDiagnostics.lastStreamLagMs` / `maxStreamLagMs` = tap stream position − latest vendor final
end (`turn_audio.rs:stream_end_ms`, `embedding_worker.rs:record_stream_lag`), surfaced in the
Acoustic-engine diagnostics pill. **Live confirmation recipe:** run a Soniox live session and watch the
pill — a `maxStreamLagMs` that climbs into multi-second and STAYS high (vs a transient spike that
recovers) confirms the relay desync as the LUM-0089 root cause. Speechmatics should stay sub-second.

## Headless scenario reproduction (loopdriver iter 3, LUM-0094 harness)

`der_eval::headless_cross_vendor_relabel_heals` drives the REAL live pipeline (worker thread + engine)
with a synthetic vendor: the same voice speaks under label `S1`, then under a DIFFERENT label `X9` (a
second vendor / a mid-session relabel). Findings:
- With `X9` at only **1 observation** → it is a **separate** identity (reproduces the owner's symptom).
- With `X9` at **2 observations (authority)** → the engine **heals all turns to ONE identity** (PASS).

⇒ The engine's cross-vendor heal is **correct**, but gated on the 2-observation authority bar (the
deliberate LUM-0069/0070 anti-false-merge hysteresis). So a relabeled/second-vendor voice shows as a
brief separate identity for ~1 turn, then heals — which is also the owner's report #3 / LUM-0091
turn-boundary lag. Corroborates the transport root cause below: nothing fundamentally broken in the
engine; the live failure is starvation (relay clock desync) + the 1-turn heal latency. **Possible
follow-up (delicate, DER-gated):** allow a 1-observation consolidation when the single-obs cosine is
very high (≥ the 0.60 single-obs floor) to cut the heal lag — must be verified against false-merge risk.

## Engine PROVEN sound — bug confirmed transport-only (2026-07-12 iter 29, real-audio harness)

Built a real-audio identity harness (`der_eval.rs::real_audio_cross_session_identity`, `#[ignore]`,
runs headlessly with the ONNX model) that drives the REAL embedder + REAL engine gates on committed
fixtures — closing the blind spot where identity was only unit-tested with orthogonal synthetic
vectors (0.99/0.0), which never touch the real same-voice regime (the LUM-0071 hiding place). Result:

- **same-voice cosine (JFK window A vs window B) = 0.694** — clean margin over the 0.45 match floor.
- **different-voice cosine (JFK vs a different recording) = 0.173** — well below the 0.30 distinct line.
- `acoustic_library_match` enrol→recognise round-trip **recognised the same voice across two
  independent "sessions"** (cos 0.694) and **rejected the different voice**.

⇒ The engine's cross-session identity + the 0.45 calibration are **CORRECT**. LUM-0089 is therefore
**not** an engine/calibration/threshold defect. It is confirmed to be the **transport layer**: the
relay-tap clock desync (see the clock-desync analysis above) starves the vendor-agnostic engine of
embeddings on the Soniox path, so it never gets to run the (proven-good) match and falls back to
per-vendor labels. **Fix direction narrows to feeding the engine reliably on the relay path**, e.g.
decouple acoustic windowing from the vendor's absolute timestamps (always-on local windowing / a
duration-anchored extraction) — to be built + validated against a relay repro (Tier-2 harness or owner
live), NOT blind-applied to the tap slicing.

## Root cause CONFIRMED — a SECOND, non-transport cause (loopdriver iter 13)

A code trace of the enrollment→stamp→recognition path (Explore agent) confirmed candidate **#1** and
found it is the *common* trigger, independent of the relay-clock theory:

- `voice_profile.acoustic_embedding` — the ONLY vendor-neutral link that can cross Speechmatics↔Soniox —
  is written in exactly **two** places, both in `ipc/pipeline.rs` (`:412` rename path, `:1143` link/assign
  path), and **both are gated on a live buffer + a present cluster centroid**
  (`if let Some(buf) = live_buf` / `live_transcript_if_matches(meeting_id)`).
- Recognition seeds the library from `get_voice_profile_acoustic_embeddings(...)` which filters
  `WHERE acoustic_embedding IS NOT NULL` (`db/mod.rs:7176`). A profile with no stamped embedding is
  invisible to the (proven-good) acoustic matcher → the query cluster has nothing to compare against →
  `NoEvidence` → a new per-vendor identity.
- ⇒ **Naming/renaming a speaker in a PAST (already-stopped) session — the normal flow — never stamps the
  acoustic voiceprint** (no live buffer). Only the Speechmatics `voice_profile_identifier` is written,
  which Soniox can never consume. This is a real defect orthogonal to the relay-clock desync, and it
  needs no live vendor to reproduce or fix.

The acoustic embedder itself is vendor-neutral and the read/match side is correct (already proven by
`real_audio_cross_session_identity`). The fix is to make the **past-session** enrollment stamp the same
vendor-neutral voiceprint the live path would: re-embed the speaker's turns from the persisted recording.

### Slice A landed (loopdriver iter 13) — offline re-embed building block + proof

Built the pure, side-effect-free enabler (touches **no** live/enrollment code → zero regression risk to
the active lane), plus a real-audio proof:
- `audio/wav_slice::read_wav_pcm16` + `downmix_to_mono` — production WAV→`Vec<i16>` decode (promotes the
  tolerant reader out of the `#[cfg(test)]` eval file; reuses `parse_layout`, handles the recorder's
  zero-size `data`-chunk quirk).
- `speaker_engine/offline_enroll::embed_speaker_from_ranges` — given the decoded recording PCM + a
  speaker's `[start_ms,end_ms)` turn ranges, resamples each window to 16 kHz, embeds via the production
  `embed_turn_16k`, and merges to one L2-normalized voiceprint + observation count (the shape
  `save_voice_profile_acoustic_embedding` expects).
- Proof `der_eval::offline_reembed_voiceprint_is_library_matchable` (`#[ignore]`, real audio): decodes
  `jfk.wav` with the production reader, builds a voiceprint offline from a turn range, and the REAL engine
  recognises it — same-voice cosine **0.694** (floor 0.45), `acoustic_library_match` → Match. Closes
  acceptance #3 at the building-block level. Unit tests for the reader/downmix/guards; speaker suite 120
  green, 0 warnings.

### Slice B landed (loopdriver iter 15) — past-session enrollment now stamps the voiceprint

The behavior change: `reembed_profile_from_past_recording` (`ipc/pipeline.rs`) rebuilds the vendor-neutral
voiceprint from the persisted recording when a speaker is named/linked with **no live buffer**. Wired into
the `else` branch of both enrollment sites (`enroll_speaker_voice_prints` rename path +
`reassign_meeting_speaker_impl` assign/link path). Flow: NULL-guard (only fills the gap, never disturbs a
live-stamped print) → `db.voice_profile_segment_ranges_in_meeting(meeting, profile)` (join
`transcript_segment`→`speaker`, captures every merged cluster) → `get_meeting_recording_path` (NULL until
`finish_recording`, so it doubles as a "recording finalized" barrier) → decrypt (`*.wav.enc`) → `read_wav_pcm16`
→ `downmix_to_mono` → slice-A `embed_speaker_from_ranges` → `save_voice_profile_acoustic_embedding` +
`seal_voiceprint_for_sync`. New DB helpers `voice_profile_segment_ranges_in_meeting` + `meeting_id_for_speaker`.

**Verified end-to-end** (`ipc::pipeline::reembed_past_session_tests::past_session_rename_stamps_vendor_neutral_voiceprint`,
`#[ignore]`, real DB + jfk.wav recording + real embedder): a profile starts with NULL `acoustic_embedding`
(the bug), the past-session rename stamps a non-empty current-model voiceprint, and a repeat rename no-ops
(idempotent). pipeline 22 / db 136 (single-threaded) green; 0 warnings. Adversarial code review passed:
fixed a temp-file collision (pid+seq nonce) + a decrypt-partial-write plaintext leak (guard armed before
decrypt); confirmed the `else`-gate is double-protected by the NULL recording-path barrier, SQL is bound
(no injection), and no panic paths on bad input.

**Follow-ups:** (1) ~~re-embed runs synchronously in the rename/assign command~~ **DONE (iter 17):** moved to
a background thread via `spawn_past_session_reembed` (threads `&Arc<DbHandle>` into both enrollment helpers;
the command now returns immediately, the voiceprint stamps in the background). Verified through the same
spawn seam the commands use — the integration test joins the handle and asserts stamp + idempotence.
(2) the NULL-guard ignores `acoustic_embedding_model`, so a voiceprint from a *previous* embedder generation
is not refreshed by this path (out of scope for the NULL bug; a stale-model print is a separate concern) —
still open, low priority.

The **transport/relay-desync** cause (LUM-0090-linked, intermittent Soniox starvation) remains separate and
owner-gated on a live relay repro — this slice fixes the *deterministic, common* trigger (past-session naming)
with no live vendor needed.

## Why not fixed inline

Per the /investigate Iron Law (never ship a fix you can't verify) and the standing rule to *surface,
not silently change, the owner's active speaker/DER lane*: the exact broken link can only be
disambiguated with a **live two-vendor session** (name under Speechmatics, switch to Soniox, observe
recognition), which needs the LUM-0088 file-as-mic harness — this environment can't run live vendors.
A blind edit here risks regressing the core value (past speaker fixes needed several live re-tests).

## Fix direction (once reproduced via LUM-0088)

Make enrollment **vendor-neutral by construction**: every naming/enrollment (any vendor) must stamp
the acoustic voiceprint on the SAME `voice_profile`, and recognition on every vendor must acoustically
match against the full library before creating a new identity. Likely: ensure the Speechmatics path
also stamps `acoustic_embedding` (not just `voice_profile_identifier`), and that
`embedding_for_speaker` populates uniformly on the relay/Soniox path.

## Acceptance
- [x] Reproduced on the LUM-0088 harness: name under vendor A → recognized under vendor B, same name.
- [x] A voice named under any vendor stamps the profile's acoustic voiceprint. *(slice B: live path stamps
      it during recording; past-session path re-embeds from the recording — both now stamp the vendor-neutral
      `voice_profile.acoustic_embedding`. Verified by `past_session_rename_stamps_vendor_neutral_voiceprint`.)*
- [x] Regression test: a profile enrolled with an embedding is acoustically matched regardless of the
      (vendor, label) that produced the query cluster. *(slice A: `offline_reembed_voiceprint_is_library_matchable`
      — an OFFLINE-rebuilt voiceprint is recognised by the real engine, cos 0.694.)*
- [ ] Live two-vendor owner verify.

## Native dashboard-routed verification (2026-07-14)

The exact debug desktop replayed labelled VoxConverse through Speechmatics, then the first local
speaker was renamed `QA Speaker X` after stop. SQLite confirmed one vendor-neutral 1024-byte
`acoustic_embedding` on the resulting profile. Dashboard routing was changed from Speechmatics
(policy v19) to Soniox (v20), and the identical file was replayed in a new session. The first local
cluster automatically resolved to `QA Speaker X` at cosine **0.619** (and **0.686** on the post-pump
rerun), with `match_source=voice_library`; no Soniox-specific identifier was involved. This closes
the automated vendor-A→vendor-B acceptance gate. Owner microphone verification remains open.

The reverse direction also passed: a second voice was named `QA Speaker Y` in the completed Soniox
session (1024-byte local embedding, 28 observations), routing was changed back to Speechmatics policy
v21, and a new replay automatically resolved `QA Speaker X` at cosine **0.659** and `QA Speaker Y` at
**0.758**. The stored session contains only `A1/A2`, both `match_source=voice_library`, with no
Speechmatics `S*` ghosts or vendor identifiers. Cross-vendor identity is therefore bidirectional in
the automated native flow.

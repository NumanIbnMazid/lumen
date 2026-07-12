# LUM-0089 — One named voice must resolve to the SAME identity across all vendors

**Status:** Todo
**Track:** desktop-quality
**Priority:** P0
**Owner:** Unassigned
**Created:** 2026-07-12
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
- [ ] Reproduced on the LUM-0088 harness: name under vendor A → recognized under vendor B, same name.
- [ ] A voice named under any vendor stamps the profile's acoustic voiceprint.
- [ ] Regression test: a profile enrolled with an embedding is acoustically matched regardless of the
      (vendor, label) that produced the query cluster.
- [ ] Live two-vendor owner verify.

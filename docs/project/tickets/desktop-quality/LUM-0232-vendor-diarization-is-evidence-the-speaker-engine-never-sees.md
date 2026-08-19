# LUM-0232 — Vendor diarization is evidence the speaker engine never sees

**Status:** In Progress
**Landed:** <not merged — at commit 2bcd02a4 (the bridge) and commit f51fff45 (Soniox label shape covered) on `feat/phase1-app-hardening`; `main` is not a descendant, so the status guard keeps this In Progress>
**Track:** desktop-quality
**Priority:** P0
**Type:** bug
**Owner:** Unassigned
**Created:** 2026-08-19
**Updated:** 2026-08-19
**Related:** LUM-0223, LUM-0192, LUM-0230, LUM-0055

## What the owner sees

> Still one speaker's transcription line falls into other speaker.
> Also check if the vendor itself provides speaker diarization data and can we use that to help
> our acoustic engine.

## The measurement

Across all three committed captures of the same 120 s slice, **every attributed row** carries
`speaker_update_reason: "local_first_window"` — 241 of 264 Speechmatics rows, 54 of 59 Soniox
rows, 20 of 32 ElevenLabs rows; the remainder are unattributed. Not one row in any capture was
attributed with help from the vendor.

Meanwhile the vendors are sending it:

| vendor | realtime diarization | batch diarization | what we do with it |
| --- | --- | --- | --- |
| Soniox | yes — `speaker` per token, we request `enable_speaker_diarization: true` (`soniox.rs:377`) | yes (`stt-async-v5`) | parsed at `soniox.rs:1630`, used only to close a segment. `SonioxBoundaryComparison` (`soniox.rs:1286`) strips the label and emits a **label-free change position** |
| Speechmatics | yes — `alternatives[0].speaker`, we request `get_speakers` / `speaker_sensitivity` / `max_speakers` and send enrollment profiles (`speechmatics.rs:609-635`) | yes | parsed at `speechmatics.rs:2286-2300`, used to split a message at a handoff; a test asserts the label never reaches the frontend (`speechmatics.rs:5129`) |
| ElevenLabs | none (`elevenlabs.rs:15`) | **yes** — `scribe_v1` returns `speaker_0..n` | nothing |

## Precisely what is and is not used

The label is **not** entirely discarded, and the accurate version matters for the fix.

`TurnEvidence.provider_token` (`live_transcript_buffer.rs:1763`) carries the vendor label into
`LiveTurnLedger::reserve` (line 1963), where `provider_compatible` uses it to decide **which turn
a final joins**. That part works.

What the label never touches is **who the turn belongs to**. That is deliberate and documented at
`live_transcript_buffer.rs:4601-4606`: local-first attribution re-points every committed final
onto the local acoustic timeline *"independent of the vendor's diarization label"*.

So the accurate statement is: **the vendor label constrains membership and is deliberately
ignored for attribution.** The 315 `local_first_window` rows are that policy working as designed,
not a bug.

The gap worth closing is narrower and safer than "use the vendor's speakers": when the local
timeline has **no** owner for a span, we render `Unknown speaker` even though the vendor has told
us that span shares a speaker token with a neighbouring span we did attribute confidently.

## The rule this ticket adds

> Where the local timeline gives no owner for a span, and the vendor labelled that span with the
> same token as another span in the same epoch that local acoustics attributed confidently to
> cluster C, attribute the span to C.

It is relational, never nominal: we never learn that token `S3` *is* anyone. It fires only where
local evidence is absent, so acoustics still win every contest they enter. And it is not the
adjacency guess LUM-0230 records as traced-and-withdrawn — adjacency infers from what surrounds a
span, while the vendor's diarization is independent evidence about the span itself.

## What this ticket does and does not change

`LUM-0055` stands: **a vendor diarization label is never an identity and never a display name.**
Nothing here weakens that.

But "never an identity" is not "never evidence". When Soniox says two finals carry the same
token, that is the vendor asserting *the same mouth produced both* — a relative constraint, with
no name in it. Fusing that constraint into local clustering is fully compatible with LUM-0055,
and it is the largest unused signal available to the attribution problem.

## Scope

- Carry the vendor label from the adapter into the turn ledger's reuse decision as a
  same-speaker / different-speaker constraint, scoped to one vendor epoch.
- Use it to attribute short interjections the acoustic engine leaves unresolved, and to refuse a
  reuse the vendor contradicts.
- Extend the evidence capture to record the vendor label, so the free lane can score this at all.

## Out of scope

- Any vendor label reaching the frontend, an export, or a persisted speaker identity.
- ElevenLabs realtime, which sends none.
- Changing the acoustic engine's own clustering.

## Acceptance

- `never renders a row mixing finals attributed to two different people` passes on Speechmatics
  and ElevenLabs.
- `never prints one person's name on another person's row` passes on all three vendors.
- `assert_no_raw_provider_label` and the LUM-0055 guards stay green — no label escapes.
- Proven live on Soniox and Speechmatics, per `docs/guides/11-LIVE-DESKTOP-TESTING.md`.

## Note for whoever verifies this

The committed captures **cannot** prove this fix: they record our resolved `speaker_id` only, and
the vendor label was already discarded when they were written. Extending the capture is part of
the work, not an optional extra.

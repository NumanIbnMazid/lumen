# LUM-0234 — Two vendors' row-sequence legs can never measure anything

**Status:** Done
**Landed:** commit `52e794f0` and commit `e31d6f4b` (merged to `main` via merge commit `156a1fa5`, PR #242)
**Track:** desktop-quality
**Priority:** P2
**Type:** bug
**Owner:** Unassigned
**Created:** 2026-08-19
**Updated:** 2026-08-26
**Issue:** #295
**Related:** LUM-0227, LUM-0230, LUM-0232

## What happens

`transcription::live_vendor_session::{soniox,elevenlabs}_row_sequence_never_rewrites_a_committed_row`
spend real vendor money and then fail on their own precondition:

```
soniox: the capture holds 11 row(s) and 0 speaker resolution(s), so it cannot contain the
reported jump and a clean replay of it would certify nothing.
```

```
elevenlabs: the capture holds 18 row(s) and 0 speaker resolution(s), …
```

Speechmatics is fine — 61 rows, 14 speaker resolutions.

## Why it is not a product defect

`assert_capture_can_answer_the_question` (`live_vendor_session.rs:3292`) requires the capture to
contain at least one row whose **speaker resolved after the row was drawn**. Its reasoning is
sound: a clean sequence proves nothing unless it contains the event the defect is about.

But on this fixture:

- **Soniox** attributes every row at draw time (`unattributed=0` in the sequence leg), so there is
  no later resolution to observe. The leg fails *because the engine did well.*
- **ElevenLabs** commits only on a detected pause, so near-continuous read speech yields too few
  rows. The runbook already predicts this: *"ElevenLabs commits on detected pauses … near-continuous
  fixtures need a separate naturally paused leg; do not turn a row-count limitation into a false
  speaker verdict."*

## Why it was invisible until now

`assert_no_committed_row_was_rewritten` runs **first** (`live_vendor_session.rs:3257`). Until
2026-08-19 the Soniox leg always panicked there, so the precondition below it was never reached.
Fixing the rewrite defect is what surfaced this.

## It is not only the paid legs

The same precondition fails in TypeScript once a fresh capture is present:

```
realVendorReflow.test.ts > a real soniox session … > never moves a settled row's words to another line
  no speaker ever resolved in the soniox capture: expected 0 to be greater than 0
```

Identical on ElevenLabs; Speechmatics passes. So this blocks the **reflow regression guard** too —
the test that would catch a settled row's words moving. Four of that file's six tests pass, and
the assertion itself is fine; two vendors simply cannot reach it.

## Scope

- Give ElevenLabs a naturally paused registered fixture, which the minimum all-vendor matrix
  already lists as leg 6.
- Decide what the Soniox leg should assert when the engine resolves everything immediately.
  Failing a paid leg because attribution was *too good* is the wrong signal; "no late attribution
  occurred, and none was needed" is a pass, not an unmeasurable.

## Out of scope

- Weakening `assert_no_committed_row_was_rewritten`. That invariant is correct and caught a real
  regression the same day this was written.

## Acceptance

- All three vendors' row-sequence legs either pass or fail for a product reason, never because the
  fixture cannot express the question.
- A leg that measured nothing still says so loudly rather than passing quietly.

## 2026-08-21 — the fixture exists; wiring the legs to it remains

One correction to this ticket's framing, established from the captures themselves: the
row-sequence legs do not stream the AMI window — they stream `fixture()`, the four LibriSpeech
readers back to back, 32 s with zero silence (`SESSION_SECONDS = 32`). That is exactly why a
VAD-commit vendor produces too few rows and a fast vendor resolves everything at draw.

`paused-meeting-late-entry` (v1, registered, checksum-pinned, 105.1 s, 27 turns, four CC BY
readers) makes both missing events certain by construction: every turn is followed by ≥800 ms of
sub-floor silence, and two speakers enter with sub-embed-floor utterances placed 400 ms before a
context boundary and then earn promotion tens of seconds later. The deterministic build
(`scripts/transcription-qa/build-paused-meeting-fixture.mjs`, tested) refuses to write unless
every guarantee measures true in the produced audio. Landed at commit `52e794f0`.

Remaining scope: point the two vendors' row-sequence legs (and the TS reflow guard's captures)
at this fixture and run one paid validation leg per vendor. If Soniox still attributes
everything at draw time on genuinely paused audio, the fix moves to the assertion's semantics,
not the fixture.

## 2026-08-21 — wired and run: ElevenLabs measures cleanly; Soniox confirms the hypothesis

Wiring landed. `paused_meeting_fixture()` (`live_vendor_session.rs:3612`) loads
`.qa-fixtures/generated/paused-meeting-late-entry-v1.wav`, decodes it, and checksums the raw PCM
against the registry's `pcm_sha256` (constants at `:67-71`) before a single byte reaches a vendor
— refuses (panics) on any drift, mirroring `ami_meeting_fixture`'s attestation. Only the two named
legs were repointed: `soniox_row_sequence_never_rewrites_a_committed_row` (`:3480`) and
`elevenlabs_row_sequence_never_rewrites_a_committed_row` (`:3511`). Speechmatics, the three
baseline legs, the three AMI-meeting-attribution legs, and the public boundary probe are
byte-for-byte unchanged. `run_row_sequence_leg`'s shared doc comment was corrected — it used to
claim "identical audio" across all three vendors, which is no longer true.

Both paid legs ran once each (~105 s realtime audio apiece, ≈3.5 vendor-minutes total):

```
[fixture paused-meeting-late-entry] attested 1681600 samples (105100 ms) against the registry, pcm_sha256=ad492addb810574da47859d288c89dee21d09283050511733b6ed2319587e37b
[live soniox] rows=37 characters=1044 unattributed=0 durable_speakers=4/4 engine_speakers=4 sent_audio_ms=105100 session_elapsed=105.392100333s
[live-evidence soniox] worker_started=true embedder_loaded=true acoustic_settled=true uplink_wire_audio_ms=105100 dropped_audio_ms=0
[live soniox sequence] frames=439 final_rows=37 speaker_resolutions=0
```

```
[fixture paused-meeting-late-entry] attested 1681600 samples (105100 ms) against the registry, pcm_sha256=ad492addb810574da47859d288c89dee21d09283050511733b6ed2319587e37b
[live elevenlabs] rows=47 characters=1011 unattributed=15 durable_speakers=4/4 engine_speakers=4 sent_audio_ms=105100 session_elapsed=107.1076725s
[live-evidence elevenlabs] worker_started=true embedder_loaded=true acoustic_settled=true uplink_wire_audio_ms=not-reported dropped_audio_ms=0
[live elevenlabs sequence] frames=439 final_rows=47 speaker_resolutions=4
```

**ElevenLabs: fixed.** Rows 18 -> 47, `speaker_resolutions=4` (was 0). Both
`assert_no_committed_row_was_rewritten` and `assert_capture_can_answer_the_question` passed —
this leg now measures exactly what it is supposed to. `realVendorReflow.test.ts`'s ElevenLabs
case ("never moves a settled row's words to another line") passes for the first time, off the
fresh capture.

**Soniox: the row-count half of the diagnosis was right; the resolution half is now a confirmed
product fact, not an open hypothesis.** Rows 11 -> 37 (every one of the 27 turns produced a row;
`unattributed=0`, `durable_speakers=4/4`, engine health checks all green — this was not a broken
run). `speaker_resolutions` stayed **0**. `assert_capture_can_answer_the_question` failed, quoting
the identical message as before, because it is the identical fact: on a fixture built specifically
to force late acoustic evidence — cold starts, 4 s-boundary straddles, and ≥800 ms silences on
every gap — Soniox still names every row's speaker before the row is drawn. The fixture cannot be
made to force this any harder than it already does; `paused-meeting-late-entry` is deliberately
adversarial to Soniox's timing and it still could not surface a counter-example. This is the
outcome this ticket's 2026-08-21 entry flagged as possible and named the consequence of: **the fix
now moves to the assertion's semantics** (this ticket's original "Scope" item 2), not to a fixture,
because no fixture is a lever on this any more. `realVendorReflow.test.ts`'s Soniox case still
fails on the same precondition ("no speaker ever resolved in the soniox capture: expected 0 to be
greater than 0") for the same reason.

Fresh captures: `.qa-fixtures/live-sequence/{soniox,elevenlabs}-rows.json` (git-ignored, local
only).

**Remaining scope, narrowed to one item:** decide and implement what the Soniox row-sequence leg
(and its TS reflow counterpart) should assert given that this vendor resolves every row's speaker
before draw on every fixture tried so far, including one engineered against it. "No late
attribution occurred, and none was needed" is the candidate reading from this ticket's original
scope — turning `assert_capture_can_answer_the_question` into a per-vendor question (or adding a
Soniox-specific companion assertion) is product-code work distinct from fixture wiring and is not
done here.

## 2026-08-21 — acceptance met on all three vendors

The remaining scope item landed: `assert_capture_can_answer_the_question` and the TS reflow
precondition now treat zero resolutions with zero ever-unattributed rows as a **loud pass**
("no late attribution occurred, and none was needed"), exactly as this ticket's scope decided,
while any ever-unattributed row keeps the failure. Proven live: the paid Soniox leg passes with
the printed line on the paused fixture, and `realVendorReflow.test.ts` is **6/6 green for the
first time** — every vendor's sequence leg and reflow guard now passes or fails for a product
reason, never because the fixture cannot express the question. Unit test pins all three shapes.

This ticket's acceptance criteria are met on the branch; it closes when the branch lands on
`main`.

## 2026-08-22 — the mirror case, in the TypeScript lane

The same shape turned up in `apps/desktop/src/lib/captionRowStability.test.ts`. Its suite guard,
`at least one committed capture can express D1-A`, exists for a good reason — it refuses to let the
D1-A tests skip silently on an empty fixture directory — but it asked for a **committed** capture
while `.qa-fixtures/` is git-ignored. No capture is ever committed, so the guard could never pass in
a clean checkout, which is every CI run. It was the single failure in the `ci-parity` TS job.

Fixed by separating the two facts the guard was conflating:

- **No capture directory at all** — a clean checkout, the paid lane simply did not run here. The
  guard skips, and the per-vendor `FRESH CAPTURE UNMEASURED` warnings already say so out loud.
- **A capture directory that exists but expresses nothing** — the lane went quiet on evidence it
  should have had. Still fails, which is the whole point of the guard.

Red-proved in all three states: absent directory skips; present-but-empty directory fails; real
captures run and pass.

## 2026-08-26 — landed

The branch merged to `main` at merge commit `156a1fa5` (PR #242). The condition this
ticket's own closing line named — "acceptance criteria are met on the branch; it closes
when the branch lands on `main`" — is now satisfied, so the status moves to Done. The
fixture wiring at commit `52e794f0` is reachable from `main`.

# LUM-0232 — Vendor diarization is evidence the speaker engine never sees

**Status:** In Progress
**Landed:** <not merged — at commit c76ee8c4 (the bridge) and commit 3d21f9d2 (Soniox label shape covered) on `feat/phase1-app-hardening`; `main` is not a descendant, so the status guard keeps this In Progress>
**Track:** desktop-quality
**Priority:** P0
**Type:** bug
**Owner:** Unassigned
**Created:** 2026-08-19
**Updated:** 2026-08-21
**Issue:** #298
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

## 2026-08-20 — measured: the gap-fill rule is 66.7%, do not ship it

The rule this ticket proposes was scored against labelled truth before being built. New
scorer: `apps/desktop/src/lib/vendorLabelLinkageTruth.test.ts`.

**On the 36 Speechmatics finals that still render with no owner, the vendor's label points
at the right person 24 times — 66.7% (95% CI 50.3–79.8%).** That is a coin-flip-plus, in
the same band as the three rules already rejected at 46% / 58% / 55%. **Do not ship.**

### The capture extension was already done

The ticket's closing note said extending the capture was part of the work. It is already
there: `<vendor>-meeting-evidence.json` records `provider_turn_token` on every final — a
hash of (salt, "provider", epoch sequence, vendor label), so equal tokens mean "same label,
same epoch" and carry no name. Populated 267/267 Speechmatics, 54/54 Soniox, 0/50
ElevenLabs. The field was proven populated *before* anything was scored with it.

The note is still right about the **free replay lane**: a replayed capture writes null on
every final, so only paid captures can score this. That gap stands.

### Per vendor

| vendor | gap-fill precision | why |
| --- | --- | --- |
| Speechmatics | **66.7%** (24/36) | the only vendor with both a label and unowned spans |
| Soniox | no population | zero finals render with no owner in this capture |
| ElevenLabs | cannot fire | sends no realtime diarization |

### Why: the label is much weaker evidence than it looks

P(two finals sharing a vendor label share a truth speaker) is **45.6%** on Speechmatics and
**32.8%** on Soniox. Speechmatics issued **3 labels for 4 people**, and its dominant label
covers 206 finals split 102 B / 88 D. Soniox issued **2 labels for 4 people**. The vendors
are not solving diarization better than we are; they are solving it worse and we were about
to trust it.

**As the ticket literally states the rule, it fires zero times on those 36 spans** — donors
under the same label always disagree with each other. That independently explains the
earlier paid-leg result where extending the bridge bridged zero additional spans.

### The trap that nearly shipped a 97.2%

Picking the *nearest* token-matched donor scores 35/36 = 97.2%. But **ignoring the vendor
label entirely** and taking the nearest confident donor already scores 31/36 = 86.1%. The
label's own contribution is 4 spans, McNemar p = 0.125. The 97.2% is mostly adjacency —
which is LUM-0230's traced-and-withdrawn idea wearing a vendor label as a disguise.

### One real positive: the shipped bridge's guards are load-bearing

The bridge already shipped in commit `c76ee8c4` scores **20/21 = 95.2%** on the 23 spans it
attributes. Its two guards — donors must agree, and each donor's span must still be
corroborated by the live local timeline — are what turn a 45.6% signal into a 95% rule.
They claim 23 of the 59 unowned spans and decline the other 36. **Keep the bridge exactly as
it is.** This is new evidence the guards are load-bearing rather than merely cautious.

### Limitation

One paid capture per vendor, and only Speechmatics has both a label and unowned spans, so
the 66.7% rests on 36 short spans (120–760 ms) in one 120 s AMI slice.

## 2026-08-21 — the one real mislabel names this ticket's unbuilt scope line

Fresh-capture tracing (run findings `mislabel-trace.md`) collapsed the acceptance suite's five
flagged mislabelled rows to **one real engine error**, and it is this ticket's territory: at
35.4–37.5 s the local-first rolling-window claim printed "Speaker 2" over speaker A's first-ever
interjection while the vendor's **novel token** (mapping to A's speech 49/49 across the capture)
contradicted the chosen cluster — the engine had just honoured that same token for membership by
opening the turn with reason `provider_boundary`, then ignored it for attribution. The fix
direction is the "refuse a reuse the vendor contradicts" line already recorded here: withhold
the window claim at a provider-boundary turn whose first-seen token contradicts the candidate
cluster, letting the shipped 95.2%-precision bridge claim the span once donors agree. It trades
a wrong name for bounded mid-meeting Unknown dwell (the owner's recorded preference) and needs a
recorded-token replay or one paid capture to prove — flagged for the owner alongside the
standing gate decision on #253. The other four flagged rows are scorer tie-break artifacts on
vendor-mixed finals (engine right about the transcribed words); narrowing the scorer's
tie-break is a gate-meaning change and stays owner-gated.

## 2026-08-21 — the window-claim withhold rule ships

Built exactly the fix sketch above: at `live_transcript_buffer.rs`, a new
`local_first_window_claim_withheld` gate sits in front of both places a `local_first_window`
claim is stamped (the commit-time immediate branch and the rolling-window sweep,
`attribute_segments_to_local_speakers_in_range`). It withholds the claim — leaves the row
unattributed instead of assigning it — only when all three hold: the row's turn was opened with
`TurnAssignmentReason::ProviderBoundary`; that provider token was never carried by any other
turn before this one in the same epoch (genuinely novel, not a returning label); and the
candidate cluster's own already-attributed finals in this epoch have a different dominant
provider token. A brand-new cluster with no tokened history (nothing to contradict) is
untouched, so Speechmatics' own correct new-cluster mint for C's first words at 110.6s keeps
working. Nothing here touches acoustic attribution, the vendor-epoch bridge, promotion gates,
membership, or any non-window claim path. This is this ticket's own unbuilt scope line, "refuse
a reuse the vendor contradicts," applied to display attribution — and the trade it makes, a
wrong name becomes a bounded unattributed row, is LUM-0230 finding 3/8's recorded preference:
"an unattributed row beats a wrong name."

**Unit tests (Rust, `live_transcript_buffer.rs` test module), red-proofed.** Six new tests
construct the documented shape directly against the ledger/attribution primitives: novel token
+ contradicting candidate → withheld (both at the commit-time site and, separately, at the
sweep site, matching where 4 of the finding's 5 mis-attributed finals actually flowed);
novel token + no conflicting candidate history → claim proceeds (mirrors the C-at-110.6s case);
non-novel token (reappeared under an earlier, different turn in the same epoch) → claim
unchanged; a no-token vendor (ElevenLabs-shaped, `provider_turn: None`) → claim unchanged, since
that reason can never be `ProviderBoundary` without a token. The withheld case was red-proofed by
temporarily forcing the new gate to always return `false`: both tests that depend on it firing
failed with the exact wrong-name assignment the finding traced (`Some("cluster-d")` /
`Some("local_first_window")`); reverting the neutralization turned both green. Full
`live_transcript_buffer::` module, six new tests included: 139/139.

**Free replay lane (`scripts/build-meeting-evidence-capture.sh`), speechmatics, before/after —
does not observe the fix, and here is exactly why.** Replayed the fresh capture
(`speechmatics-meeting-e0efb17e9c734f1b8000a5876d598996-rows.json`, the one the mislabel trace is
about) through today's engine twice — once with this fix in the tree, once with it reverted
(`git stash` scoped to the one file) — and scored both through `meetingRowTruth.test.ts`. Result:
byte-identical row/cluster shape both times, `mislabelledRows=4` in both, including the exact
same flagged rows at the exact same spans. Root cause, confirmed at the source: the replay's
`push_recovered_final` (`der_eval.rs:3905`) calls `push_final_segment` with no vendor label at
all, by design and documented there since 2026-08-19 (a per-final label used to fragment every
turn before that date) — so `provider_token` is `None` on every replayed final,
`TurnAssignmentReason::ProviderBoundary` can never be reached (it requires a token), and this
fix's gate is structurally unreachable through this replay. This is not a new problem: it is
exactly tension (b) already recorded in the run's `mislabel-trace.md` and in this ticket's own
2026-08-20 note ("the free replay lane writes `provider_turn_token: null` on every final") — now
confirmed by direct measurement rather than inference. Consequence for the acceptance numbers:
no row newly mislabelled (trivially — nothing changed), but the 35.4s row also did not flip and
the mislabelled count did not drop, via this lane. Extending the replay to carry recorded tokens
(reading the richer `-meeting-evidence.json` sidecar as its source instead of the label-blind
legacy rows) is a distinct unit of work in `speaker_engine/der_eval.rs`, outside this fix's file
territory; the live confirmation this needs rides the next scheduled paid capture regeneration,
per the standing note above and the #253 gate decision.

**The four TS truth files, current on-disk captures** (unaffected by this change either way,
for the same token-blind reason — recorded per the verification plan):
`vendorLabelLinkageTruth.test.ts` 12/12, `meetingAttributionDeltaTruth.test.ts` 5/5 (+2 skipped),
`meetingRowTruth.test.ts` 24/34 (10 pre-existing failures, unrelated to this change — the same
shape LUM-0192/LUM-0223/LUM-0230 already track), `meetingCaptionQuality.test.ts` 105/118 (13
pre-existing, same tracked shape). `mislabelledRows`: speechmatics 4, soniox 0, elevenlabs 1 —
identical before and after this change, consistent with the replay finding above.

**`bash scripts/speaker-harness.sh`** (DER/B3-F1 clustering benchmark — a different code path
entirely, segmentation+embedding+clustering, never `LiveTranscriptBuffer`'s turn ledger): run
before and after this change (fix reverted via the same scoped `git stash`), output byte-diffed.
**Byte-identical**, both legs, both runs — expected, since this rule sits above clustering and
never touches it.

**`cargo test --bin lumen` (focused + full), `cargo fmt --check`, `cargo clippy -- -D
warnings`:** all clean on this file. One pre-existing, unrelated flake
(`ipc::cloud_sync::tests::unconfigured_url_reports_fully_disabled_and_calm`, a cross-test
pollution issue that passes in isolation) observed in a full-binary run; not touched by, or
related to, this change.

**Found in passing, not fixed here (out of file territory):** `meetingRowTruth.test.ts`'s
`rowsPath`/`speakersPath` helpers hardcode the canonical `.qa-fixtures/live-sequence` directory
instead of resolving against its own `CAPTURE_DIR`, unlike the equivalent helpers in
`meetingCaptionQuality.test.ts`, `vendorLabelLinkageTruth.test.ts`, and
`meetingAttributionDeltaTruth.test.ts`, which do resolve against `CAPTURE_DIR` correctly. As
shipped, `LUMEN_CAPTURE_DIR=.../regenerated pnpm test` — the documented way to score a free-replay
output — silently has no effect on `meetingRowTruth.test.ts`'s legacy-diagnostic scoring path;
verifying against a regenerated capture there requires temporarily replacing the canonical
files directly (which is what this entry's before/after numbers did, with a full backup/restore
verified byte-for-byte before and after). Worth its own ticket.

## 2026-08-21 — the withhold rule after independent review

Review found the first landing narrower in words than in code: a third production writer
(`plan_boundary_row_deltas`, reached for every relayed vendor) stamped the same claim without
consulting the gate; the candidate's token history was not epoch-scoped, so every vendor
reconnect would have withheld a correct claim; the ten-second repair pass could hand a withheld
row straight back to the contradicted cluster; a single stray row could veto; and a dominance
tie was decided by hash-map order. All fixed in the follow-up: the gate runs over a row view
shared by all three writers, dominance is counted within the current epoch only and must clear
the file's own evidentiary floor (3 finals / 2 000 ms) before it may refuse, a tie lets the
claim proceed, and the repair writers refuse to return a withheld row to the cluster the vendor
contradicted. Five more tests pin each predicate separately, including the reconnect and the
repair-after-withhold shapes. The per-context token scan now projects four fields instead of
cloning every row under the write lock.

### Live verification — 2026-08-21 night, paid Speechmatics ×2 at HEAD

The withhold rule's effect is visible on the surface the reader sees. On both fresh generations
(both fresh captures), the 35.4–37.5 s interjection that this morning rendered under "Speaker
2" now lives in **speaker A's own cluster**, separated from the neighbouring speaker on both
sides — not merely withheld, but correctly owned once A's cluster existed. The acceptance scorer
on the fresh capture reads `[speechmatics] namedRows=24 mislabelledRows=0 unnamedRows=0` with
the four clusters mapping one-to-one onto the four real people (mislabelled was 4 this morning).
Soniox stayed at 0 mislabelled with unattributed rows 5 → 3. Unattributed rows on Speechmatics
fell 34 → 20 across the two runs (the early first context's share of that is recorded on
LUM-0192).

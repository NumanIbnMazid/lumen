# Live row attribution — design and evidence

Status: In Progress under LUM-0287 / #419. Replaces the live 4-second-grid speaker writers when speaker diarization is set to the local acoustic engine (the default).

## The decision in one paragraph

During a live recording, Lumen now decides who spoke each transcript turn by listening to that turn's own audio, and it re-groups everybody heard so far about once a second. A later, clearer sentence can therefore correct an earlier guess, and the saved transcript is produced by the same method as the live view. A stability layer keeps what the reader sees steady: speaker identities carry over between passes, a new turn waits for enough audio before it shows a name, and lines that have been on screen for a while need several agreeing passes before they change. Manual corrections are never overridden.

## Why: what was measured (2026-09-26)

All numbers come from the free offline harness (local models, registered fixtures, no vendor calls) and are scored by one shared scorer (`score_dump.py` / `score_visible.py`), time-weighted over reference speaker time. "Correct / wrong / unnamed" is how much speech showed the right person, somebody else, or no name. Lane: headless native core — not native UI acceptance.

**Six synthetic meeting shapes** (LibriSpeech readers; clean, 8 kbit/s VoIP, a person who speaks once, a brief speaker, a dominant speaker, dominant over VoIP):

| | Today's live path | New design |
|---|---|---|
| With enrolled voices | 64–94% correct; 7 speakers shown for 4 on VoIP | 100% correct on all six |
| Without enrolled voices | 60–89% correct | 99–100% correct |

**AMI ES2004a natural meeting** (4 people, real overlap), with each vendor's real line cuts from frozen captures. About 16% of the speech inside vendor lines belongs to a second person, so any one-name-per-line method tops out near 84%. Scored as a reader sees it (tentative voices count as no name):

| | Today, enrolled | New, enrolled | Today, no library | New, no library |
|---|---|---|---|---|
| Soniox | 80.4% | 82.8% | 78.2% | 75.4% |
| Speechmatics | 75.1% | 77.6% | 72.6% | 71.2% |
| ElevenLabs | 72.0% | 81.5% | 69.1% | 78.5% |

Name changes after first display per 2-minute meeting: 0–2 on synthetic shapes; 0 (ElevenLabs), 3 (Soniox), 28 (Speechmatics word-sized lines) on AMI. Median time to a first name: 0.6–0.9 s after the line arrives.

## Design

- **Units vs rows.** A unit is the audio span that gets a voiceprint; a row is what the reader sees. Rows sharing the buffer's turn key form one unit, so the unit is the reader's displayed turn. Speechmatics emits word-sized finals (median 0.4 s) — one unit per final scored 6% on AMI and showed 119 speakers; grouping by turn fixes that (74–78%).
- **Observation.** Each unit is embedded once from the capture tap (`row_attribution::observe_row_samples`, same floor and embedder entry as the saved pass) and re-embedded only when its turn grows.
- **Pass.** `row_attribution::attribute_observations` — the saved pass's own decision function (found from ≥2 s units, recognise shorter ones, corroborate leftovers, name from the library, never override a correction).
- **Stable identities** (`live_rows/stable_ids.rs`). Each pass's clusters are matched to the identities already on screen by maximum-weight assignment over shared rows; a cluster with no shared rows can recover an identity through its library profile; merges (every row of an identity moves into another) apply at once.
- **Display rules.** A row whose unit has under 1.5 s of audio and whose turn is still growing waits (at most 4 s) instead of flashing a name that is about to change. A shown name changes after 2 agreeing passes, or 4 once the line is 15 s old. Corrections are locked. The pass at Stop applies the best answer at once.
- **Retired in this mode:** the grid's row writers (commit-time window claim, rolling sweep, provider correlation, adjacency fill, recluster withdrawal, unsupported-name withdrawal, late boundary partition, source correction, boundary planner). The grid keeps running for turn keys and partial captions.
- **Saved = live.** Stop runs the final pass inside the existing acoustic drain, before the transcript is saved; the separate post-stop re-derivation is skipped for recordings the live attributor finished, so the saved view does not silently change after Stop.

## Known limits and follow-ups

- Clustering cost grows with the cube of long units in the current linkage, and admission limits refuse passes past roughly 250 long units (~20–25 minutes). Live passes therefore re-cluster a bounded recent window; lines outside it keep their last display. An incremental similarity cache and an O(n²) linkage are the follow-up that removes the window.
- Without enrolled voices on natural audio, a brief or acoustically varied speaker can appear as an extra tentative voice. The roster's existing promotion rule shows thin voices as tentative tags rather than new people.
- One name per line cannot be right for lines that contain two people. Word-level splitting of such lines is a separate follow-up.
- Vendor-labelled diarization mode is unchanged.

## Verification plan

Unit tests for the matcher, display rules and attributor; the offline replay (`live_rows::eval`) on six synthetic shapes and AMI × three vendors with and without a library, compared against the current live path through the same scorer; the existing live harness legs through the real buffer and worker; focused and full Rust/TypeScript suites; native driven recording with window screenshots; independent review; clean-commit `pnpm ci:parity` before merge.

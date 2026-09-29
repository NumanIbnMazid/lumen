# Live row attribution — design and evidence

Status: In Progress under LUM-0287 / #419. Replaces the live 4-second-grid speaker writers when speaker diarization is set to the local acoustic engine (the default). Independently reviewed five times; the last round accepts it with no blocking item (see "Review").

## The decision in one paragraph

During a live recording, Lumen now decides who spoke each transcript turn by listening to that turn's own audio, and it re-groups everybody heard so far about once a second. A later, clearer sentence can therefore correct an earlier guess, and the saved transcript is produced by the same method as the live view. A stability layer keeps what the reader sees steady: speaker identities carry over between passes, a new turn waits for enough audio before it shows a name, lines that have been on screen for a while need several agreeing passes before they change, and a name is only taken away after repeated evidence. A reader's corrections are never overridden and keep steering later lines.

## What was measured (2026-09-26)

Every figure is headless: the real Rust pipeline without the desktop window (lane "headless native core"), not native UI acceptance. "Correct / wrong / unnamed" is how much speech showed the right person, somebody else, or no name, weighted by time.

### Real vendor sessions

The five-voice, 81-second held-out fixture (four enrolled from separate audio, one never enrolled) streamed to each vendor's real API, run through the full live pipeline, scored by `scripts/transcription-qa/score-speaker-reliability.mjs`. Share of known-speaker time in the saved result (the rest of the 100% is speech the vendor never transcribed):

| Vendor | Old live path | New, first version | New, reviewed |
|---|---|---|---|
| Soniox | 83.4% correct, 6.5% wrong | 66.0% correct, 23.0% wrong | 86.0% correct, 1.2% wrong (the vendor never transcribed 10%) |
| Speechmatics | 79.4% correct, 7.3% wrong, 13.3% unnamed | 89.9% correct, 10.1% wrong | 89.3% correct, 7.6% wrong, 3.1% unnamed (85–91% across runs) |
| ElevenLabs | 83.1% correct, 6.4% wrong, 8.6% unnamed | 91.7% correct, 6.4% wrong | 91.7% correct, 6.4% wrong |

The first version's Soniox loss had one cause: two enrolled people with similar voices were grouped as one speaker, because their short lines scored alike and the voice library was only asked afterwards. The library now keeps apart two lines it decisively recognises as different enrolled people (an offline replay of that session went from 67.0% correct / 23.3% wrong to 86.7% / 0.3%, with no change on any other fixture).

What the reader saw change on a line after it first appeared, counted per line from the live snapshots (a local prototype scorer; LUM-0292 adds it to `scripts/transcription-qa/`):

| Vendor | Old live path | New, first version | New, reviewed |
|---|---|---|---|
| Soniox (≈43 lines) | 0 | 21 names withdrawn | 2 names withdrawn |
| Speechmatics (169 word-sized lines) | 0 | 68 changes | 35 changes on 27 lines: 14 corrected a wrong name, 5 replaced a right one, 16 withdrew one |
| ElevenLabs (≈41 lines) | 0 | 0 | 0 |

The old path never changes a line because it never revisits one: its wrong names stay wrong. The scorer's own "identity transitions" figure also counts a line going from "no name yet" to its name, which the new path does on purpose, so it is not a flicker measure.

**Run-to-run range.** Speechmatics sends the same word-sized lines every run, yet the saved result varies between runs of the same code (85.2–90.9% correct across six runs of one intermediate version), because live turns still follow the older grid's turn keys, whose timing varies. That is the main remaining instability; LUM-0292 tracks it. Soniox and ElevenLabs gave identical results in every repeated run.

A new line shows its first name about 0.6–1.2 s after it appears (90th percentile up to 2.8 s); the old path names it at once, more often wrongly.

### A natural four-person meeting (AMI ES2004a, 2 minutes)

Each vendor's real line cuts, captured earlier, replayed through the real live buffer and speaker worker with the shipped turn tracking and the 8-second turn cap (`captured_live_local_first_replay`, `LUMEN_LIVE_REPLAY_ROW_ATTRIBUTION=1`), scored as a reader sees it (`score_visible.py`: a tentative voice counts as unnamed). About 16% of the speech inside vendor lines belongs to a second person, so any one-name-per-line method tops out near 84%.

| Vendor | Old, enrolled | New, enrolled | Old, no library | New, no library |
|---|---|---|---|---|
| Soniox | 66.5 / 15.2 / 18.3 | 84.0 / 14.7 / 1.3 | 64.4 / 14.5 / 21.1 | 80.2 / 13.2 / 6.7 |
| Speechmatics | 59.7 / 10.8 / 29.5 | 80.5 / 16.0 / 3.5 | 57.3 / 9.5 / 33.2 | 70.3 / 17.4 / 12.3 |
| ElevenLabs | 72.0 / 13.0 / 15.0 | 80.7 / 15.1 / 4.2 | 69.1 / 11.0 / 19.9 | 77.8 / 13.1 / 9.1 |

(correct / wrong / unnamed %). The new path names far more speech. On Speechmatics it also names more wrongly (+5 to +8 points), mostly on lines that hold two people. With enrolled voices every vendor now shows exactly four speakers for four people (before the review fixes, Speechmatics showed seven).

An earlier version of this table came from an offline replay that took turn keys from frozen captures, which the retired writers had produced; it is replaced by the figures above.

### Six synthetic meeting shapes

LibriSpeech readers: clean, 8 kbit/s VoIP, a person who speaks once, a brief speaker, a dominant speaker, dominant over VoIP.

- Through the real buffer (harness legs `live`, `dominant-live`, `conference`, `single-turn`): 100% of rows correct on every leg, with as many speakers shown as there are people (the conference leg showed one person twice before the review fixes).
- Offline replay with enrolled voices: 100% correct on all six; without a library 98.7–100%.

## Design

- **Units vs rows.** A unit is the audio span that gets a voiceprint; a row is what the reader sees. Rows sharing the buffer's turn key form one unit (capped at 8 s), so the unit is the reader's displayed turn. Speechmatics sends word-sized finals (median 0.4 s); judged one at a time they scored 6% on AMI with 119 speakers shown.
- **Observation.** Each unit is embedded from the capture tap (`row_attribution::observe_row_samples`, same floor and embedder entry as the saved pass). A unit that grows keeps its earlier voiceprint until the longer span is heard; a span that runs past the captured audio is judged from the audio that exists.
- **Pass.** `row_attribution::attribute_observations`, the saved pass's own decision function: found speakers from ≥2 s units, recognise shorter ones, corroborate leftovers, name from the library. A decisive library match to two different enrolled people keeps those units apart (`Opts::library_separates`, on for live and saved passes).
- **One identity per person.** Groups the library names after the same enrolled person become one speaker, so the roster never lists one person twice.
- **Stable identities** (`live_rows/stable_ids.rs`). Each pass's clusters are matched to the identities already on screen by maximum-weight assignment over shared rows. A cluster with no shared rows can recover an identity through its library profile, or through a remembered voiceprint for a speaker silent longer than the pass window. When every row of an identity moves into another, the two merge at once, unless a reader's correction points at it.
- **Display rules.** A row whose unit has under 1.5 s of audio and whose turn is still growing waits (at most 4 s), and a row shows its first speaker only after 2 passes in a row propose it (the Stop pass shows it at once; the owner chose 2 over the 3 first measured, see LUM-0296). A shown speaker changes after 3 agreeing passes, or 6 once the line is 15 s old; going back to a speaker the row already showed takes 6. A shown speaker is withdrawn only after 5 passes that heard the line and found nobody; a pass without the line's audio never withdraws it. Library names: a first name at once, a different name after 2 passes, withdrawal after 5. Only a speaker some row shows is named. (Until LUM-0296 a first speaker showed at once and a change needed 2 passes, 4 when settled; measured with nobody enrolled, that showed one line in five with the wrong speaker first and let lines swing between two speakers.)
- **Corrections.** A corrected line never changes. Its audio still takes part in the pass and it votes for its speaker, so a renamed speaker's later lines keep the reader's name. A line corrected to "nobody" is left out of the pass.
- **Captions.** The in-progress caption carries no speaker of its own (all vendors); it joins the turn on screen when it continues it.
- **Start-up.** The attributor loads the speaker model on its own thread, waiting for the file the speaker worker fetches, and takes over only once it has it. If it cannot start, or dies, the grid writers name rows again.
- **Retired in this mode:** the grid's row writers (commit-time window claim, rolling sweep, provider correlation, adjacency fill, recluster withdrawal, unsupported-name withdrawal, late boundary partition, source correction, boundary planner) and their per-context roster refresh. The grid keeps running for turn keys.
- **Saved = live.** Stop asks for a final pass inside the existing acoustic drain. It counts only if it lands while Stop is still waiting, re-clustered every row of the meeting, and no row arrived after it; then the post-stop re-derivation is skipped, so the saved view does not silently change after Stop. Otherwise the post-stop pass runs as before.

## Review

An independent reviewer (who did not write the code) reviewed it five times. The first round found five blocking defects: a rename stopped a speaker's later lines getting the name; an automatic merge could move a line the reader corrected; a timed-out final pass still counted as finished; the final pass could clear the names of the last turn; ElevenLabs captions still carried the grid's guess. It also found the same person listed twice, identities lost after the pass window, the model loaded on the recording-start path, no writer at all if the thread failed, and inherited speakers invisible to the attributor. Later rounds found defects in those fixes: phantom speakers from a numbering gap, lines from before the attributor took over never adopted, one person enrolled twice split in two, a split correction dragging the original speaker's lines along, long meetings reporting a failed Stop, and a merged-away speaker handed to a new voice. Every one is fixed with a regression test. The findings for each round live in the run directory.

## Known limits and follow-ups

- A pass re-clusters at most the most recent 700 turns (fewer with a large library, and fewer during a meeting when passes run slow). Older lines keep what they show; a voice returning after the window is recognised by its remembered voiceprint; the post-stop pass still decides a meeting longer than the window. The clustering was rewritten to avoid cubic work (identical results on one million generated cases), which is what allows 700.
- Without enrolled voices on natural audio, a brief or acoustically varied speaker can appear as an extra tentative voice; the roster shows thin voices as neutral tags rather than new people.
- Live turns follow the older grid's turn keys, whose timing varies (the Speechmatics range above): LUM-0292.
- One name per line cannot be right for lines that contain two people (the ~16% AMI ceiling and most of Speechmatics' wrong names): LUM-0133.
- The grid still does some work whose result is now discarded (source-correction crops, Soniox boundary inference and planning): CPU only, LUM-0293.
- The first-name latency above does not include the roster's own delay before it shows a brand-new anonymous voice.
- Vendor-labelled diarization mode is unchanged.

## Verification

Unit tests for the matcher, display rules, attributor, runtime Stop handshake, buffer hook and tap; the offline replay (`live_rows::eval`) on six synthetic shapes and AMI × three vendors; the real-buffer harness legs; AMI through the real buffer; paid real-vendor sessions on three vendors; full Rust (1,996 passed, 72 skipped) and affected TypeScript suites; five rounds of independent review (the last accepts with no blocking item); native driven recording with window screenshots where the host allows it; clean-commit `pnpm ci:parity` before merge.

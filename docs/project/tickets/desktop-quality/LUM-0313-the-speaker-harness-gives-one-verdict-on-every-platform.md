# LUM-0313 — The speaker harness gives one verdict on Linux and macOS

**Status:** Done
**Issue:** #476
**Created:** 2026-10-01
**Updated:** 2026-10-01
**Landed:** commit 84d40d2e (#478)
**Owner:** Numan Ibn Mazid
**Track:** desktop-quality
**Priority:** P1
**Type:** test
**Related:** LUM-0282, LUM-0286, LUM-0285, LUM-0119, LUM-0311

## Problem

Hosted CI runs again since 2026-10-01, and the speaker harness (the check that replays labelled
meetings through the speaker engine) fails on Linux on main. On the "dominant 24k VoIP" meeting
shape (one voice holding most of the call, four brief voices over a degraded call leg) one of 35
lines is left unnamed: its voice was heard but sat too close between two speakers to be placed
(`row_ambiguous`), and the gate allows no unnamed line. The same code passes on macOS.

Main (commit fa286690) and PR #474 give identical results on all six shapes, line for line, in
three Linux runs, so the failure is deterministic and older than #474.

This gate has never passed on Linux. The shape was added on 2026-09-04 and the no-unnamed ceiling
on 2026-09-26, both while hosted CI was blocked by billing; the harness last ran on Linux on
2026-09-03. Every speaker-engine change since then was checked on macOS only.

The likely cause is the test audio, not the engine. The VoIP shapes are made at test time by
encoding the far-end voices with the machine's own Opus library
(`scripts/der-meeting-turn-benchmark.sh`, ffmpeg with libopus). CI's Ubuntu 24.04 has ffmpeg 6.1
with libopus 1.4; the development Mac has ffmpeg 9.0.1 with a newer libopus. Two encoder versions
make two different recordings, so the two platforms would be scoring different audio. Not yet
proven.

## User impact

Nothing changes on macOS today. But while this check is red, no speaker-engine change can merge
with every check green, and a check that gives two verdicts for one commit cannot be trusted to
catch a real regression on either platform.

## Goals

- Find out, with evidence, why the two platforms disagree.
- One verdict per commit on every platform, with the gate exactly as strict as it is today.

## Scope

### In scope

- A checksum of every meeting the harness renders, on both platforms, and the detail of each
  unnamed line (which line, its two closest speakers and the margin between them) printed beside
  the detail the harness already prints for a wrong line.
- Swapping the audio: the Linux-rendered meeting scored on macOS (and the reverse if needed), which
  separates "different audio" from "different arithmetic".
- The fix the evidence supports, for example rendering the VoIP shapes once and pinning them by
  checksum, or fixing the engine if the arithmetic differs.

### Out of scope

- Loosening any ceiling of the gate so that it passes.
- Re-running CI on the commits merged on local evidence (LUM-0282).

## Plan

1. Add the checksums and the unnamed-line detail; run the row-anchored leg on macOS and on hosted
   Linux (a workflow dispatch on this branch).
2. Swap the audio across platforms.
3. Choose and build the fix; the harness passes on hosted Linux and on macOS at the same commit.

## Acceptance criteria

1. The cause is recorded here with evidence.
2. The speaker harness passes on hosted Linux CI and on macOS at the same commit, with every
   ceiling unchanged.
3. The harness log says enough about an unnamed line to diagnose it without a rerun.

## Verification

Hosted "Speaker harness" runs on this branch; `scripts/speaker-harness.sh rows` on macOS;
`pnpm tickets:issues`, `pnpm tickets:check` and `pnpm privacy:check`; an independent review before
merge.

## Notes

2026-10-01 — Found while resuming LUM-0311: the hosted speaker harness failed on PR #474, and the
same workflow dispatched on main (run 36868687159) failed identically. Capabilities: the catalog
lists skills (engineering, design, code review and others); this is measurement and harness work
done in place, so no skill or extra agent changes it; an independent reviewer (a separate agent)
before merge.

2026-10-01 — Cause found: the two platforms score different audio, and one short line's placement
is fragile; the engine computes the same on both.

- **The codec-encoded meetings differ.** The two meetings encoded with Opus carry different audio on
  hosted Linux (ffmpeg 6.1, libopus 1.4) and on macOS (ffmpeg 9.0.1). (The first checksums, at
  commit 43e69f04 and in hosted run 36871929197, hashed whole WAV files and so differed for all six
  meetings; the review found that the four clean meetings carry identical audio and only their
  file header's encoder tag differs. The harness now checksums the decoded audio.) The other
  shapes give identical verdicts on both.
- **The unnamed line** is 600 ms by speaker E, 78.4–79.0 s into the dominant 24k VoIP meeting. Its
  nearest enrolled voice is E (cosine 0.496), far ahead of the next, A (0.143).
- **Swapping the audio settles it.** The macOS engine scoring the Linux-rendered meeting reproduces
  the Linux result exactly: the same line, reason and similarities. So the arithmetic agrees across
  platforms, and the verdicts differ only because the audio does.
- **Why that line tips.** On these shapes founding forms only the dominant speaker's groups. A brief
  speaker's short line reaches a speaker by corroboration (at least two lines whose voices average
  z 0.6 or more), or, for a person the meeting has not met, by the library vouching for one line. E
  is already established, so vouching is refused by design: as a second opinion about a known person
  it named 76.7% of rows wrongly on the balanced leg. On the macOS rendering the line clears
  corroboration; on the Linux rendering it just misses, and stays unnamed.
- **What that means for the fix.** Pinning one rendering would give one verdict on every platform,
  but choosing the rendering that passes would be choosing the input to pass the gate. The line's
  placement is the real fragility, and it is the short-reply problem of LUM-0305 in miniature.

2026-10-01 — Fixed in the engine, measured, then pinned (the owner's choice: "Measure the fix,
then pin").

- **The change.** After corroboration, a line still left over may join a corroborated group (one
  formed from other leftover lines) when that group is its best match at the corroboration bar and
  beats every other group, founded or corroborated, by the recognition margin. Founded groups never
  qualify: they already refused the line at the stricter recognition bar, and the corroboration bar
  is not meant to choose between established speakers. The live engine applies it only in its final
  pass; saved meetings apply it when they are re-derived (`Opts::join_leftover_groups`, on by
  default; stage 3c of `row_attribution.rs`).
- **Measured on every replay leg, against today's engine** (72 runs: AMI two minutes on four
  services, the look-alike legs, three whole public AMI meetings in two line shapes, the 16 composed
  meetings, the LibriSpeech shapes and twenty readers; `regress-bench.py` in the run directory):
  - applied in every live pass, 69 of 72 runs were identical on every measure, and 3 whole-meeting
    runs showed one short line under the wrong group for a while during the meeting (about a minute
    on the two TS3004a runs) before the final pass named it as before (live wrong share up by
    0.0884, 0.0054 and 0.0001 points, one more name change each; no final result changed). Those placements scored z 1.4 to 2.0, above the stray
    reply's 0.88, so no stricter bar could keep the fix and drop them;
  - applied only in the final pass (shipped), all 72 runs were identical on every measure, live and
    final.
- **The harness line is named.** The Linux-rendered dominant 24k VoIP meeting scores 35 of 35 with
  the change (34 of 35 without), through the harness and through the live replay (final 100%
  against 99.45%).
- **Pinned.** The harness now scores the hosted Linux rendering of its two VoIP meetings, stored as
  lossless FLAC in `fixtures/audio/harness-voip/` (3.3 MB, registered in the fixture registry); the
  harness checks the decoded audio's checksum before scoring, and a manual workflow run with
  "render_voip" ticked scores a fresh rendering to make new pins. On macOS the whole row leg passes
  on the pinned audio.
- **Tests.** Three row-level tests (a leftover line joins the corroborated group it decisively
  matches; never a founded group; a line equally like two groups joins neither) and a live-engine
  test (periodic passes never use it, the final pass does). Each builds its geometry from the
  engine's own scores against the reference cohort. Undo checks: allowing founded groups, dropping
  the margin, using the recognition bar, never running the pass, and running it in every live pass
  each fail exactly the test meant to catch it. Speaker-engine, live-buffer and re-derivation tests:
  821 passed.

2026-10-01 — Independent review (PR #478) and what the evidence shows.

- **A bug in the pinning, fixed.** The pinned-audio branch of the harness reused the leg's reader
  count for the checksum, which switched "every reader named" off for both pinned meetings. Fixed;
  demanding nine readers on the pinned dominant meeting now fails as it should, and the leg passes
  with the real counts on macOS.
- **Library guard, added.** With voices enrolled, a leftover line whose voice the library
  decisively names joins only a group the library names as the same person; otherwise it is left
  for the library to vouch for, or stays unnamed. Without it, on test geometry a one-line enrolled
  speaker could take another person's name. The 72-run bench is unaffected (nobody enrolled), and
  the harness reply is still named.
- **What "identical on 72 runs" does and does not show.** Applied in the final pass only, the pass
  placed no line on any of the 72 bench runs, so the bench shows it is harmless there, not that its
  placements are right. The evidence that a placement is right is the harness reply, named
  correctly. Its only placements on real meetings came in the rejected every-pass variant, and each
  showed a wrong name for a while (about a minute on the two TS3004a runs) before the final pass.
- **Tests.** Three more: a line overlapping a group member never joins that group; a founded
  group within the recognition margin keeps a line out (the margin is taken against every group);
  a line the library names as someone else is left for the library. Undo checks (eight): allowing
  founded groups, dropping the margin, the recognition bar, never running the pass, the margin
  among leftover groups only, no membership check, no library guard, and every live pass each fail
  exactly the tests meant to catch them. Speaker-engine, live-buffer and re-derivation tests: 824
  passed. A confirmation round then found that writing the checks as early exits let a score that
  is not a number fall through to a join; the rule is written as what qualifies again, with a test
  for a non-number voice (the ninth undo check). Final: seven row-level tests and one live-engine
  test, nine undo checks, 825 passed.

2026-10-01 — Landed: PR #478 merged as commit 84d40d2e, on the owner's decision ("merge when the
harness passes"), after three review rounds and with every hosted check green on Linux at the
reviewed commit, the Speaker harness included: both pinned meetings verified by checksum, every
reader covered, all six row-anchored shapes at 100%, and the four clean meetings' decoded audio
identical to macOS's. The speaker harness passes on Linux and macOS at the same commit with every
ceiling unchanged (acceptance criterion 2); the cause is recorded (criterion 1); an unnamed line's
detail is printed in the log (criterion 3).

2026-10-01 — Verified on main: the Speaker harness dispatched on main at commit 84d40d2e (hosted run
36901473642) passes on Linux. Done.

# LUM-0324: A person's small leftover groups join them at Stop

**Status:** Done
**Issue:** #516
**Landed:** commit 379e50d4 (PR #517)
**Created:** 2026-10-07
**Updated:** 2026-10-08
**Owner:** Numan Ibn Mazid
**Track:** desktop-quality
**Priority:** P1
**Type:** bug
**Related:** LUM-0311, LUM-0318, LUM-0320

## Problem

Over a whole meeting the speaker engine leaves some of a person's lines in small groups of their
own: a few seconds each, apart from that person's main group. The speaker floor (LUM-0318) then
keeps those groups from becoming "Speaker 5", "Speaker 6", so their lines read "Unknown speaker".
That stopped the phantom speakers, but the lines stay unnamed although they belong to someone the
meeting already shows.

Measured in the real app on whole public meetings (AMI, nobody enrolled, current main): ES2002a
showed 2 speakers for 4 people, with about 15% of its speech in 13 small groups the floor held back
(20.6% unnamed in all); ES2004a held 7.3% of its speech in such groups. Most of those groups are
pieces of the people who are shown.

LUM-0311 tried to join such pieces while groups form, and every version also joined two different
people whose voices sound alike. The difference here: only at Stop, and only groups the floor holds
back anyway, each joining the one shown speaker it clearly matches.

**User impact:** in real meetings, a large share of lines read "Unknown speaker" although the person
is on screen, and some extra small speakers remain.

## Goals

At Stop, a small group the speaker floor would hide joins the shown speaker whose voice it clearly
matches; anything not clearly matched stays as it is.

## Scope

### In scope

- `apps/desktop/src-tauri/src/speaker_engine/row_attribution.rs` and
  `row_attribution/small_groups.rs`: a step at the end of grouping that joins each anonymous group
  holding less than the speaker floor (3% of all line time, 2 to 20 s) to the shown group whose
  voice average it is closest to, when the plain cosine reaches 0.50 and beats the runner-up by
  0.05. Every line of the joining group must be free to join: none overlaps or is held apart from a
  line of that group or a line already carrying its name. With fewer than two shown groups nothing
  joins. Named groups and groups holding a line a reader decided are never moved: a corrected line,
  or a line of a speaker the reader named, during the meeting or afterwards (`live_rows.rs` and the
  saved re-derivation in `speaker_rederivation` tell the step which lines those are). An option
  keeps it to the final pass in the live engine, like the leftover join (LUM-0313); the
  saved-meeting re-derivation applies it too.
- The speaker floor's calculation shared with the transcript buffer (`live_transcript_buffer.rs`),
  so the two cannot drift apart.
- A replay switch, tests, and the live testing runbook.

### Out of scope

- Joining while the meeting runs (live passes), or joining small groups with each other (measured:
  it joined pieces of different people).
- The speaker floor itself.

## Acceptance criteria

1. On the app's own recordings of whole public meetings, more speech ends under the right speaker
   and less under a wrong one at Stop, with fewer groups.
2. No replay or library run loses accuracy or gains wrong names (at Stop, live, or first shown).
   Lines changing speaker at Stop may rise; that is recorded.
3. The look-alike, composed and short-clip runs do not change.
4. Named speakers and reader decisions never move; live passes never join (tests pin it).
5. In the app, a whole public meeting shows fewer unlabelled lines than on main.

## Verification

Replay and library benches (run-local), captured-audio legs from native runs, focused tests with
undo checks, an independent review, CI, native checks (the five-voice fixture and a whole public
meeting).

## Notes

2026-10-07: Opened under the owner's unattended delegation ("Continue working on unattended mode
until the issues are resolved") after the lab below. Capabilities: the LRA replay harness with
run-local lab switches, the app's own recordings of public meetings (decrypted in-process by the
harness's production path, never copied), the replay and library benches; an independent reviewer
(a general-purpose agent briefed with `.plumbline/agents/reviewer.md`) before any merge; the
writing-for-humans skill for owner-facing text.

- **Lab** (branch `spike/lum-0311-z-relax`, not pushed): the same rule with none of the line checks
  (overlap, held apart, refused group, rejected name); the replay run below came before even the
  guard for named groups and reader decisions:
  - the app's own recordings, share of speech at Stop under the right / a wrong speaker, groups:
    ES2004a 78.3% / 15.7%, 13 to 85.7% / 8.3%, 7; ES2004a (2nd capture) 79.3% / 14.3%, 11 to 85.8% /
    7.8%, 4; ES2002a 81.3% / 13.6%, 14 to 83.6% / 11.4%, 11; ES2002a (2nd capture) 81.7% / 12.4%, 15
    to 86.6% / 7.5%, 10; TS3004a 83.5% / 9.4%, 8 to 86.7% / 6.2%, 5. Name changes rose (ES2004a 189
    to 229, the 40 added at Stop). The live view does not change by design; the replay's live and
    first-shown measures move only because the scorer matches each speaker to a person by what the
    meeting shows at Stop;
  - replay bench, 72 runs, nobody enrolled: 24 runs change; in 23 of them only the lines changing
    speaker at Stop rise; no run loses accuracy or gains wrong names. Means: whole meetings as
    stamped lines 65.1% to 68.1% right, 25.6% to 22.7% wrong, 17.4 groups to 12.1; as the speakers'
    own turns 57.2% to 61.3%, 29.3% to 25.2%, 19.4 to 12.1; the two-minute AMI clips 73.3% to 75.1%.
    Look-alike, composed and short-clip runs unchanged;
  - library bench: everyone enrolled (48 runs) and one person enrolled (54 runs): the same picture,
    only lines changing speaker at Stop rise; with one person enrolled, whole meetings 54.5% to
    57.2% (stamped) and 47.4% to 51.5% (own turns).
- **Production** (this branch: the line checks, and at least two shown groups):
  - the app's own recordings: the same as the lab on all five, number for number;
  - replay bench, 72 runs: 21 runs change; in 19 of them only name changes rise; no run loses
    accuracy or gains wrong names. Means: whole meetings as stamped lines 65.1% to 66.3% right,
    25.6% to 24.4% wrong, 17.4 groups to 14.6; as own turns 57.2% to 57.8%, 29.3% to 28.7%, 19.4 to
    17.7; the AMI clips 73.3% to 73.8%. Look-alike, composed and short-clip runs unchanged;
  - library bench: everyone enrolled, 5 of 48 runs change; one person enrolled, 17 of 54; in every
    one only name changes rise. With one person enrolled, whole meetings 54.5% to 55.4% (stamped)
    and 47.4% to 47.7% (own turns);
  - so on the benches production keeps between 7% and 40% of the lab's gain. A probe of the checks
    (AMI clips and whole meetings, 30 runs each) found that the overlap check refuses most of the
    joins the lab made there: without it, whole meetings reach 67.6% (stamped) and 59.8% (own
    turns) right, still with no run worse. The check stays: it refuses nothing on the app's own
    recordings, and it keeps a different person's short interjection over a similar voice from
    joining that voice.
- **Review** (independent, 2026-10-07 and 2026-10-08): asked for changes twice, all made. The
  target's name comes only from rows the naming step named, never from a reader's label or a row the
  neighbour fill labelled between two reader rows; joins are checked one at a time, against the
  lines already joined and every line carrying the target's name; the live engine and the saved
  re-derivation tell the step which lines a reader corrected or named (a rename in a saved meeting
  marks the speaker, not its lines); a score that is not a number never joins; refusals follow a
  joined group to its target; with one shown group nothing joins. Tests for each. Undo checks: the
  author's 34 on commit e87098ed (U31 rerun after its new test) and 8 on commit f588c4b9 are all
  caught except two that drop the reader marks on the path that loads the voice models, which no
  unit test runs (checked by reading); the reviewer's 47 on the final head catch 45, all but the
  same two. These fixes changed no bench run and no recording above. Kept as a known risk: moved
  lines keep the voice profiles their old group ruled out. The guard for a reader's decisions also
  keeps a renamed speaker's own small fragments from rejoining that speaker at Stop; they read
  "Unknown speaker" or a new speaker, as on main.
- **In the app** (driven native lane, this branch's build, nobody enrolled): the five-voice fixture
  showed 5 speakers for 5 voices, each voice under exactly one speaker, and the recap saved 21 s
  after Stop. The whole ES2002a meeting ended with 15.9% of its speech unnamed (20.6% on main,
  another capture), 76.9% under the right speaker and 3 speakers shown; replaying that same capture
  with the join off gives 19.0% unnamed and 73.9% right, with the same 3 shown speakers (the third a
  split piece of one person, which the join neither made nor grew).
- **Not taken:** joining held-back groups with each other first (it helped one recording and joined
  pieces of different people on three), and joining very similar groups while they form (LUM-0311,
  2026-10-07: it joined look-alike strangers).

2026-10-08: Landed and closed.

- PR #517 merged on main as commit 379e50d4, a squash of the reviewed and checked head,
  commit f85b30b6 (its tree is the head's tree), after an independent review and two follow-up
  reviews: changes asked for twice and all made; the last approves with nits, which this record
  carries.
- **Hosted CI could not run** on that head: the account's GitHub Actions billing stopped every job
  before it started (zero steps). The owner wrote "Skip the github billing. Manually verify by
  yourself.", so the merge followed `.rules/blocked-verification.mdc`: `pnpm ci:parity
  --commit f85b30b6...` gave `local-parity-pass`, and `bash scripts/speaker-harness.sh` passed at
  the same commit on macOS. The evidence and its coverage gaps (not Linux; workflow mechanics; Node
  22 instead of 20) are on the pull request. The previous head, commit 77b0ecf9, had passed all 14
  hosted checks. Follow-up: LUM-0243 re-runs both workflows on commit 379e50d4 when billing is back.
- **Native check** (driven native core lane, background variant, a build of commit f85b30b6): the
  five-voice fixture showed 5 speakers for 5 voices, each voice under exactly one speaker (5 of 30
  lines unnamed); the final pass decided every row; the recap saved 27 s after Stop with no banner.
  The whole ES2002a meeting ran on a build of commit 921ab1d7 (the note above); the later fixes
  change only enrolled-name and saved-rename cases that run does not exercise.
- **Gates** on commit f85b30b6: `cargo fmt --check`, `cargo nextest run --bin lumen` (2193 passed),
  both clippy forms and the docs guards pass.
- **Acceptance criteria met.** (1) On the app's own recordings of three public meetings, 2 to 7 more
  points of speech end under the right speaker at Stop and less under a wrong one, with fewer
  groups. (2) No replay or library run lost accuracy or gained wrong names; more lines change
  speaker at Stop, the accepted cost. (3) The look-alike, composed and short-clip runs did not
  change. (4) Named speakers and reader decisions never move and live passes never join; tests pin
  it. (5) In the app the whole ES2002a meeting ended with 15.9% of its speech unnamed, against 20.6%
  on main.
- **Status: Done.**

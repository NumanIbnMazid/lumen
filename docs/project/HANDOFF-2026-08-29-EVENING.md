# Handoff — 2026-08-29, second session

> Historical handoff from August 29, 2026. PR states, branch names, access limitations and merge instructions below describe that date. Use [the current status board](./status-board.md) and [live-testing runbook](../guides/11-LIVE-DESKTOP-TESTING.md) for current work.

Supersedes `HANDOFF-2026-08-29.md`, which is still correct about the speaker
engine's history and wrong about what is next. Ordered by what will cost you
most if you miss it.

`main` is unchanged at commit `b724585`. Everything below is on the branches listed in this handoff,
with open PRs at the time, none merged.

---

## 1. The mystery pushes to `main` did not happen this session

The previous handoff opens with two commits reaching `main` with no push and no
PR, and says to find the mechanism before doing more work. **It did not recur.**
`origin/main` is still at `b724585`, and no commit from this session reached it.

The likely reason is mundane and worth recording: that session ran alongside a
second worktree at `~/conductor/workspaces/lumen/belgrade` and a concurrent
tool sharing the same `.git`. Neither exists on this machine — it was
reinstalled. So the warning is not disproved, it is untested here. If you
restore that worktree or that tool, assume the hazard is back.

Also gone with the reinstall: the **five owner stashes** the previous handoff
warns never to touch. `git stash list` is empty. Do not use `git stash` here
anyway; the reason it was dangerous can come back with a restore.

---

## 2. What the reinstall actually cost, and what got fixed

The owner reported meetings present but empty: no transcripts, every voice
reading "0 sessions", "lot of data not synced".

**One cause.** `sync/mod.rs` pinned `TRANSCRIPT_BODY_SYNC_ENABLED = false` under
LUM-0160 because transcript bodies reached the sync service as plain gzip.
Correct containment, and with it in force **bodies were never uploaded at all**.
A reinstall restored the meeting list and nothing inside it.

The other symptoms are arithmetic from that one: `speaker` rows are
materialised from the transcript document, and the Voices Library counts
distinct meetings over `speaker`. No document, no rows, no counts. The
voiceprints were always intact.

Measured on the affected install, counts only:

| | rows | restored |
| --- | --- | --- |
| `meeting` | 367 | yes |
| `summary` / `voice_profile` / identifiers | 230 / 128 / 1651 | yes |
| `transcript_document` / `transcript_segment` / `speaker` | 0 / 0 / 0 | **no** |
| recording audio files on disk | 1 of 333 referenced | **no**, by design |

Every `sync_pull_cursor` was advanced except `transcript_document`, at `0`.

**Those 367 transcripts are gone.** The owner decided against probing the cloud
for pre-containment bodies and confirmed the previous machine is gone. The fix
protects the future; it does not recover the past.

---

## 3. The three open PRs, and the order to take them

| PR | ticket | state |
| --- | --- | --- |
| [#349](https://github.com/NumanIbnMazid/lumen/pull/349) | — | flaky tests + `pnpm lint` — `local-parity-pass` |
| [#346](https://github.com/NumanIbnMazid/lumen/pull/346) | LUM-0267 | speaker measurement, test+docs only — `local-parity-pass` |
| [#350](https://github.com/NumanIbnMazid/lumen/pull/350) | LUM-0267 | the speaker fix — **stacked on #346** — `local-parity-pass` |
| [#345](https://github.com/NumanIbnMazid/lumen/pull/345) | LUM-0269 | sealed transcript sync — `local-parity-pass` |
| [#347](https://github.com/NumanIbnMazid/lumen/pull/347) | LUM-0264 | folders and tags sync — **stacked on #345** — `local-parity-pass` |
| [#348](https://github.com/NumanIbnMazid/lumen/pull/348) | — | this document |

**Order.** #349 first: it makes the suite and the lint command trustworthy, and
everything else is easier to judge afterwards. Then #346 → #350 (the fix is
stacked on its own measurement). Then #345 → #347. #348 any time.

**The one thing to weigh on #345 and #347 before merging:** neither has had a
real two-device walk. #345 tests the key lifecycle with two directories
standing in for two machines, which covers everything except the libSQL
transport; #347 has no two-device evidence at all, which is exactly what its
own ticket asks for. Both are honest about it in their PR bodies.

---

## 4. Set the recovery passphrase before recording anything that matters

Sealed transcripts need a key, and a device that has none does not upload. It
says so — Settings › Cloud & sync › Transcript backup reads "Locked" — but
nothing forces the issue, and a device that never sets one backs up no
transcripts at all.

The design point worth not undoing: **reading the key never mints one.** A
device that minted its own would back up perfectly and restore nothing, which
is the original bug wearing a different hat. `crypto/transcript_key.rs` has a
test named for it.

And audio still never leaves the device. That is deliberate, it is now stated
in Settings, and no amount of passphrase changes it.

---

## 5. Speaker identity: the gate could not see the bug, and the fix is measured

The identification gate scored 98.6% correct and 0.0% wrong through every round
of the owner reporting the opposite, because its shortest chunk is 1.3 s and
the embedder's floor is 1.2 s. **The median real meeting turn is 0.94 s.** Most
real turns are shorter than the floor and are padded, not refused, and the gate
never tested a padded turn.

The new sub-floor leg does, free and deterministically:

| true speech | borrowed | correct | named as the padding voice | unnamed |
| --- | --- | --- | --- | --- |
| 600 ms | 50% | 31.2% | **26%** | 42% |
| 900 ms | 25% | 77.5% | 0 | 22% |
| 1100 ms | 8% | 91.5% | 0 | 8% |

The 600 ms row is both reported symptoms at once.

**The fix is #350**, and it is measured on the product path rather than on the
engine underneath it. `acoustic_candidate_for_turn` now refuses a turn whose
embedding window is more than a third borrowed, whatever the mask said about
those frames — the LUM-0265 guard asks *whether* the walk took unapproved
frames, which is a different question from *how much* it took, and they come
apart wherever pyannote misses overlapped speech.

| true speech | borrowed | guard off | guard on |
| --- | --- | --- | --- |
| 600 ms | 50% | correct 37, **wrong 26**, refused 17 | correct 0, **wrong 0**, refused 80 |
| 900 ms | 25% | correct 65, wrong 3, refused 12 | unchanged |
| 1100 ms | 8% | correct 53, wrong 3, refused 3 | unchanged |

26 of 32 wrong names gone, DER gates unmoved (AMI 22.74%, B3-F1 tw 0.967).

**Read this before "improving" it.** The obvious cheaper design — keep deciding
but demand a stronger score — cannot work, and that is measured too: on a
half-borrowed window the wrong answers score *more* confidently than the best
right one (z up to 7.56 against 6.10). When half the window is somebody else's
voice the embedding genuinely resembles them, so there is no threshold to tune.
`no_score_threshold_can_separate_a_half_borrowed_window` keeps that finding
alive in case a future embedder changes it.

And the threshold compares integers, not floats: a turn exactly a third borrowed
is 12 800 samples in 19 200, and `1.0 - 12800.0/19200.0` is `0.33333333333333337`
— above `1/3`, so the float form refused the case the threshold was chosen to
admit.

**The revision window (item 1 on LUM-0267) turned out to be largely built.**
The ticket calls it the highest-value change available and unwritten; it is on
by default. `audio::resolve_speaker_identity_source` returns `true` unless an
env or managed value says `vendor`, so local-first is the production default;
rolling-window rows carry `LOCAL_FIRST_WINDOW`; a later boundary pass replaces
them under `LOCAL_FIRST_RELABEL`; and `AUTO_HEAL_REASONS` in `transcript.ts`
renders that as an "auto-corrected" marker. Rows are mutable after display and
the correction reaches the reader.

What was missing was the link to the guard — refusing is only cheap if a refused
row can still be claimed — which is now a named predicate with a test pinning
both states a refusal can leave. **One real owner decision is left:** a
vendor-labelled row (`speechmatics_live`) is deliberately not repairable, and
making it so would invert the meaning of vendor-first mode rather than fix a
defect. That boundary is written at the line where somebody would otherwise
cross it by accident.

**The harness has five legs now, and one of them is the live path.** That is the
biggest change here. `captured_live_local_first_replay` needed a *captured*
meeting, not a vendor — a wav and a list of finals — and the LUM-0192 meeting
builder produces both. So `speaker-harness.sh live` drives the real live buffer,
embedding worker and rolling-window writer over a four-reader fixture with exact
ground truth, free, and reports how many people the session thinks were present
and how many rows have no name. **The paid-legs dependency for iterating on the
live path is gone.**

It found a defect on its first run: five durable speakers on a four-reader
fixture, where the offline pipeline scores exactly four. The fifth was one 1.0 s
turn whose centroid sat at most 0.204 from every real cluster — "distinct" at
the 0.30 bar, and simply noise. That bar is calibrated for authority-grade
centroids; a single embedding near the 1.2 s floor is the least reliable vector
this system makes. Fixed, and the unidentified rate did not move (3/30 before
and after), which is the number to watch: removing a spurious person by refusing
to name anyone is easy and worthless.

**Over-splitting is gated where the roster is known complete** — the gate
existed and had never been wired into the harness. AMI stays watched, and the
reason is in the numbers rather than in caution:

| fixture | clusters | roster | direction |
| --- | --- | --- | --- |
| LibriSpeech 20-speaker | 18 | 20 | **under**-split by 2 |
| meeting-shaped 4-speaker | 4 | 4 | exact |
| AMI ES2004a | 6 | 4 | **over**-split by 2 |

Same 0.40 threshold; two fixtures clean, one over, one under. That is a
threshold balanced between them, not one set too high. AMI is the fixture with
~19% real far-field overlap, which is approach item 3 on the ticket. The live
fix above does not touch it — that lives in the live buffer, and AMI's number
comes from the offline pipeline.

**Read these two numbers together before doing any more speaker work.** On the
same meeting audio: the offline leg reports conf% **1.08%**, the live leg reports
**23.3%** of rows carrying somebody else's name. Both are right. The offline
number is time-weighted, so a wrong one-second interjection barely moves it,
while a reader sees one wrong row in four. That is how every gate in this
repository stayed green through repeated reports of wrong names.

**The residue was not where LUM-0267 assumed, and attributing it by writer
found two more fixes.** With the four readers enrolled as a voice library, every
cluster is named correctly (cosine 0.92–0.96) — so the wrong rows were never
misnamed clusters, they were rows on the wrong cluster. Breaking them down by
the writer that stamped them named the culprit: `finalize_adjacent` was wrong on
**every row it wrote**, giving a short unattributed run the speaker on both
sides of it.

Two fixes followed. Overlap is now compared **per cluster rather than per span**
— the old code let a single 600 ms span beat a cluster holding 800 ms across two
spans, and the timeline fragments speech routinely, so the systematic loser was
whoever actually held the row. And above a word sliver, inheriting now needs
evidence **for** the candidate rather than merely none against them:

| | correct | wrong | unnamed |
| --- | --- | --- | --- |
| before | 66.7% | **23.3%** | 10.0% |
| after | **70.0%** | **16.7%** | 13.3% |

That second one **reverses LUM-0206** and the owner took the trade explicitly,
on the standing preference that an unattributed row beats a wrong name. **Known
cost: the reader's own short fillers now go unnamed when no window covered
them.** Two carve-outs are tested — a 150 ms sliver, and a session with no
acoustic engine at all.

**The paced lane is now a gated leg** (`speaker-harness.sh live-paced`, opt-in,
~110 s) and it is the best evidence here. It reaches the second relabel writer —
16 plans committed, 5 rows swapped — and when it first became runnable it
exposed a real defect: every row named, and a whole reader gone, 3 of 4 covered.
That is fixed, and paced now beats unpaced on every count:

| | correct | wrong | unnamed | readers |
| --- | --- | --- | --- | --- |
| unpaced | 70.0% | 16.7% | 13.3% | 4/4 |
| **paced** | **83.3%** | **13.3%** | **3.3%** | 4/4 |

Run it before and after any change to attribution. It is the only thing in the
repository that exercises the revision window end to end.

**The residue is fixed too, and it was a timing bug.** Five experiments went
after *which* cluster a row should prefer and none of them moved the number,
because the measurement pointed elsewhere: the wrong rows were **as long as the
correct ones** (3 000 ms median — not slivers, not interjections, not sub-floor
turns), written by the live commit-time path, and mostly carrying the name of
whoever spoke *before* them.

A vendor final commits the moment its words are final. The embedder needs 1.2 s
of audio plus its queue before it can have an opinion about the same span. So
when a three-second row commits, the acoustic timeline often holds exactly one
span touching it — the tail of the outgoing speaker's run, lapping past the
boundary — and max-overlap hands them the row unopposed, because the person
actually talking has no span there yet to oppose it with. The right cluster was
never a losing candidate. It was not a candidate.

Two halves, and neither works alone:

- `local_first_window_candidate` requires the winner to cover **half the row**
  before a fresh claim may name it — the bar stop-time repair always had and
  the live path never did. Withholding is cheap: the rolling sweep names the
  row as soon as the covering window is embedded.
- `dominant_local_speaker_at` replaces stop-time **unanimity** with
  **dominance**. Unanimity is right while the timeline is filling in and wrong
  once the drain has completed, and it refuses exactly the rows that need
  repair, on the strength of the outgoing speaker's last 100 ms. Coverage bar
  unchanged; the winner must also hold twice the runner-up, so a row split
  anywhere near evenly still stays unknown.

A per-row trace (`LUMEN_LIVE_REPLAY_TRACE_WRONG=1`, each wrong row printed
beside the acoustic spans underneath it) then found three more, one of them
inside the fix above:

- **The floor was on one arm of a two-armed writer.** Both the commit-time claim
  and the rolling sweep stamp `local_first_window`; only the first got it. The
  sweep was naming a 6 500 ms row from a single 1 569 ms span — 24% of itself.
  Arriving later means having *more* evidence, not being excused from having
  any. Its bar is deliberately lower (a third, not half): the sweep runs
  *because* a covering window finished embedding, so an uncovered remainder
  there is much more often a real pause inside a sentence, and a row with two
  long pauses cannot reach half however clearly one person owns it.
- **Half was a tie.** The last boundary row had 600 ms of a 1 200 ms row and no
  evidence at all about its first 600 — the mirror of the bug above, the
  incoming speaker's run reaching back rather than the outgoing speaker's tail
  lapping forward. A majority is required now in all three places that hold a
  bar. Refusing it at the acoustic writer alone was not enough: the textual
  adjacency repair inherited the same wrong name from a neighbour, so
  `unambiguous_local_speaker_at` applies the same bar, and no longer compares
  the *largest single span* against the row.
- **Coverage was summed, so it could exceed 100%.** Two spans of one cluster
  over the same audio — the rolling window's and the boundary planner's after
  re-analysing the region — summed to 1 772 ms of a 1 200 ms row. Every coverage
  rule divides by the row's own length, so that does not round oddly, it turns
  the rule off, on exactly the paced lane where both writers run. `union_ms`
  counts audio once. Score-neutral and kept anyway: a rule that does not mean
  what it says is a defect whether or not it moves a number today.

**The stop-time re-clustering pass exists now**, and it disproved its own
premise — which is why it was worth building. The premise was that spans decided
early, against centroids that barely existed, sit on the wrong cluster.
`LUMEN_DEBUG_RECLUSTER=1` prints every span with both cosines: **every span's
nearest centroid is the cluster it is already on.** Not one moved.

What that output made obvious is what the hypothesis had been hiding. Confident
spans sit at cosine 0.85–0.97; a handful sit at 0.48–0.58 — not one
distribution's tail but a second population, spans the embedder half-recognised.
Two of them, at 0.556 and 0.584, were the *entire* evidence for the largest
remaining wrong row. So the pass **demotes** rather than moves: a span no
centroid recognises at the single-observation identity bar (0.60) leaves the
named timeline and becomes unresolved — the engine heard speech and cannot say
whose.

And **a name dies with its evidence**. Demotion alone made things worse, and the
trace said why in one line: `row 77500..82000 … reason=local_first_window
spans=[]` — the row kept its name after both spans under it were gone. Not a
right name, not an honest blank, but a confident wrong name with nothing behind
it. Rows the window writers own that lose all their evidence are cleared and
stamped `recluster_evidence_withdrawn`. A name a human, recognition or a merge
chose does not read the timeline and is untouched.

| | correct | wrong | unnamed | readers |
| --- | --- | --- | --- | --- |
| unpaced, at the reported symptom | — | 23.3% | — | — |
| **unpaced, now** | 73.3% | **3.3%** | 23.3% | 4/4 |
| paced, at the reported symptom | 73.3% | 26.7% | — | 3/4 |
| **paced, now** | **86.7%** | **10.0%** | **3.3%** | 4/4 |

Paced improves on every count and is the lane that runs at real time. Unpaced
halves its wrong rows again and pays one correct row, which is the trade on
record. The fifth phantom transcript owner is gone (4 = truth). Gates: unpaced
wrong ≤5% (was 18) and unnamed ≤25%; paced wrong ≤11% (was 15) and unnamed ≤4%
(was 6).

**AMI was not over-splitting.** The 6-clusters-against-a-roster-of-4 figure that
stayed open across two attempts was measuring the wrong clusterer. The offline
sweep assigns greedily — anything failing to match founds a cluster on the spot
— and production stopped originating that way at LUM-0244, which wants a window
clearly unlike everyone known (0.30, well under the 0.40 match bar) **and**
corroborated by an earlier unmatched window resembling it, with uncorroborated
sightings settled at stop time against the roster the meeting ended with. Same
AMI turns through the shipped rule: **4 against 4.** The two "spurious
participants" are windows that looked like new people while the roster was still
empty and sit in the 0.30–0.60 gray band once it is complete. `cluster_as_shipped`
mirrors the production rule, both counts print every run, the gate asserts the
as-shipped one, and **AMI's exemption is lifted**.

| leg | greedy sweep | as shipped | roster |
| --- | --- | --- | --- |
| librispeech-20spk | 18 | 15 | 20 |
| meeting-shaped-4spk | 4 | 4 | 4 |
| ami-es2004a-720-840 | 6 | **4** | 4 |

**Six experiments that did not move the residue**, each measured and reverted,
because knowing what is ruled out is worth as much as the fixes: absorption
requiring authority-grade evidence; preferring evidence heard *inside* a row over
a span sweeping across it; embedding only the solo stretch of a run (survival
budget ~0.39 s against a ≥1.2 s run, so the solo stretch is nearly the whole run
already); raising the adjacency bar to the embedding floor; routing a turn
against the library when one exists (inert — the wrong rows come from the writer
that reads the local *timeline*, and that span was written by whichever worker
arm decided the turn, so the lookup never runs; early on there is also no named
cluster to prefer); and raising the coverage floor from a half to two thirds.

**One row is left, and it stays.** C covers 1 315 ms of it, D covers 1 299 ms,
D holds it, truth is C — by **16 ms**. The relabel bar refuses a challenger with
one supporting window, which is exactly what that bar is for; both spans clear
the confidence bar so neither is demotable, and both cover a majority of the row
because they overlap each other. Every rule gives the right answer for the right
reason and the answer is still wrong, because the row genuinely resembles two
people. Not a deferred fix — a tie.

**Run the trace before theorising.** `LUMEN_LIVE_REPLAY_TRACE_WRONG=1` on either
live leg, and `LUMEN_DEBUG_RECLUSTER=1` for the span cosines. Between them they
turned one percentage into four separate diagnoses in a single run, after five
experiments had guessed at that same number and moved nothing. Three of the four
were defects nobody had seen, and one was in the fix committed an hour earlier.

Offline baseline to move against: AMI ES2004a DER **22.74%**, B3-F1
time-weighted **0.967**, identification 138 correct (98.6%), 0 wrong.

---

## 6. This machine is missing things, and each one fails as something else

Written up properly in `docs/guides/12-FRESH-MACHINE-SETUP.md`. The short list:

- **The clone was shallow** (167 commits). `check-ticket-status.mjs` resolves
  the commit each `**Landed:**` names, so it failed on thirteen tickets and
  reported them as unbacked status claims, naming tickets and commits and never
  mentioning depth. It reads as a process violation by whoever is standing
  there. `git fetch --unshallow` → 1371 commits, gate green. **Check
  `git rev-parse --is-shallow-repository` before believing that gate.**
- **ffmpeg** and **cargo-nextest** were absent; the speaker harness and
  `ci:parity`'s Rust job need them. Both now installed.
- **Rust is not on the login PATH.** Homebrew's rustup keeps `cargo` in
  `/opt/homebrew/opt/rustup/bin`. The symptom is lefthook `pre-commit` dying on
  `cargo: command not found`, which looks like a broken hook and is not one.
  Export the path before committing.
- **`.qa-fixtures/live-sequence/` did not survive.** `meetingRowTruth` and
  `meetingCaptionQuality` skip rather than score, and say so loudly.

---

## 7. Things that will bite you

**Two of these are fixed in #349 and described here in case you are on a branch
that predates it.**

*The Rust suite failing at random under plain `cargo test`* — one to three
tests per run, each passing alone — was three shared-global collisions: four
modules writing the same replay env vars under different locks or none, two
injector tests never removing them, and a reader that took no lock because its
comment said it was env-free. Plus `BOUNDARY_PLANNING_TEST_BARRIER`, a single
global slot that a second test would overwrite, dropping the first's sender so
the wait returned `Disconnected` — which reads as a product deadlock. Fixed:
15 consecutive clean runs. If you see it again, check whether your branch has
`sync_util::TestEnvVars`.

*`pnpm lint` failing* was not the component. An override for exactly that file
and rule already existed; its glob was repo-root-relative and `turbo lint` runs
biome from `apps/desktop/`, where it never matched. Do not "fix"
`RecapTemplatePicker.tsx` — it is a deliberate custom combobox with a complete
ARIA contract, and a *bare* comment inside its JSX opening tag makes the rule
stop firing entirely, which looks like a fix and is an analyzer quirk.

**The repository privacy scanner reads possessives as provenance.** A code
comment describing a transcript with a possessive that names the account holder
trips `private-meeting-provenance` even when the text is entirely generic. It
caught this handoff, on the sentence that documents it. Rephrase rather than
suppress — the guard is right that the shape is wrong, and it cannot tell a
generic sentence from a real provenance claim, which is the correct bias.

**commitlint rejects a subject starting with a ticket id.** `LUM-0267 is…`
fails `subject-case`. Put the id in the body or the scope.

**The `gh` token cannot reach Projects.** Missing `read:project`, so #344,
#340 and #334 are **not synchronised to the Lumen Redesign board** — issues and
labels only. `gh auth refresh -s read:project,project`, then add the three
items and populate their fields. This is owner-gated; it needs a browser.

---

## 8. Where the evidence is

- `reports/ci-parity/*.json` — three `local-parity-pass` verdicts, with their
  `coverageGaps`.
- `scripts/speaker-harness.sh` — free, deterministic, no vendor key. `library`
  leg alone is the fastest signal on identification.
- The tickets: LUM-0269, LUM-0267 and LUM-0264 each carry a "what was measured
  / what was not" section rather than a claim of doneness.

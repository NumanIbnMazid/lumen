# LUM-0339: Agent builds stay inside a disk budget

**Status:** Done
**Issue:** #544
**Landed:** commit f7e04fad (PR #546)
**Created:** 2026-10-13
**Updated:** 2026-10-14
**Owner:** Numan Ibn Mazid
**Track:** operations
**Priority:** P1
**Type:** chore
**Related:** LUM-0243, LUM-0328, LUM-0330

## Problem

An agent working on this repository filled the owner's disk. Over about two weeks of work on the
speaker engine it made a new Rust build folder for each review, lab, undo check and cost run:
24 of them, about 530 GB on 2026-10-11, the largest 95 GB. Nothing measured them and nothing
deleted them. On 2026-10-13 the owner freed the disk by hand, and the cleanup also took the
run's working record, the public audio cache and part of the checkout. A day of bench results
was lost and the run stopped until the owner answered.

**User impact:** the owner's disk ran out of space and their work was interrupted.
Nothing in the product is affected.

## What is known

- A build folder for this app is 4.5 GB after a full local run of the CI gates from nothing,
  and that run takes four minutes on the development Mac. A second folder buys nothing that is
  worth its space: every use can share one, one after another.
- A build folder grows without limit when it is reused. Each rebuild of the app's own crate
  writes a full new set of object files (256 files, about 450 MB) beside the old one, under
  the same build name. The new binary reads only its own set; an old set is read again only
  for file and line numbers in the backtraces of a binary that was copied out before the
  rebuild. Measured on 2026-10-13: nine sets, 4 GB, after nine rebuilds in half an hour. One
  reused folder had reached 56 GB.
- The local CI gate (`pnpm ci:parity`) builds inside its temporary worktree unless
  `CARGO_TARGET_DIR` is set, so every run starts from nothing and an interrupted run leaves its
  worktree in the system temporary folder.
- A driven run through the app leaves its data folder, with the recording, until something
  deletes it.
- No rule in the repository says how much disk an agent may use, and no tool reports it.

## Scope

### In scope

- A committed tool that reports what agent work holds on disk, deletes what a build no longer
  needs, and fails when the total is over a written cap.
- A written rule in the agent workflow: the cap, one build folder per kind, when the tool is
  run, what is deleted after a driven run, when a worktree is removed.
- The session digest tells every agent session about the rule in one line.
- Tests for what the tool deletes and, above all, what it never deletes.

### Out of scope

- Changing how the product itself stores recordings or models.
- Deleting anything outside the folders the tool knows. A folder it does not know is reported
  and left alone.
- Moving the working record of a run into git. The record can hold machine paths and test
  captures, which is why it is ignored.

## Acceptance criteria

1. `pnpm agents:disk` prints the size of each watched place, the total against the cap and
   the free space, and exits non-zero when the total is over the cap, when it finds a stray
   (a folder in the build root that the rule does not name, a build folder inside a worktree,
   a worktree of the local CI gate left behind, a watched place that is a symbolic link), or
   when a part could not be measured.
2. `pnpm agents:disk --prune` deletes the object files a later rebuild replaced, builds of the
   app's own crate nothing has written for a week, incremental folders not written for a day
   and what a finished run of the local CI gate left in the temporary folder, and deletes
   nothing else. It never deletes a stray and never follows a symbolic link. Tests pin each of
   these, including that another crate whose name starts the same way is never touched.
3. The agent workflow states the cap (40 GB unless the owner names another), the one build
   folder per kind, and the moments the tool must be run, and the session digest points at it.
4. The tool's tests run in the same CI job as the other repository-rule tests, and the local
   CI gate runs them too.
5. An independent review approves.

## Verification

`node --test scripts/agents/disk-budget.test.mjs`; the tool run for real on the machine before
and after a full run of the local CI gate; `pnpm ci:parity`.

## Notes

- 2026-10-13: opened after the owner wrote: "I have deleted lot of cache and unnecessary files
  may be.. It was taking too much space in disk and my disk almost full. You need to find a
  better way for this." The numbers above are from that day's readings and from the session
  record of 2026-10-11.
- Capabilities selected: none of the listed skills fits a shell-and-node chore; the work is
  done inline, with one independent reviewer at review time. The reviewer's brief forbids
  sub-agents.
- 2026-10-13: independent review, by a fresh reviewer that did not write the change: request
  changes. It was right on every point that mattered, and the first is the one that would have
  made the tool useless:
  - Blocking: the first form pruned by build name and kept the newest three. A rebuild keeps
    its build name and leaves a new set of object files under it, so on the real folder the
    tool had nothing to delete while 4 GB of replaced object files sat there. Now every set
    but the newest of each build goes (the reviewer checked with `nm` that the binary reads
    only its own set). Run for real after the change: "pruned 3.99 GB in 2304 items".
  - Blocking: two cache marker files of the Swift package manager were committed by a
    careless `git add -A`. Removed, and `.build/` is ignored. What makes them: the git hook
    script written by lefthook probes `swift package lefthook` when lefthook is not installed,
    which is every commit in a worktree without `node_modules`.
  - An empty folder setting was read as the current folder, so `--prune` would have cleaned
    `./target` wherever it was run. Empty now means the default and a relative path is refused.
  - The delete path followed symbolic links and the measuring path did not. Neither follows
    one now; a linked folder is reported and skipped.
  - Reached through a path with a link in it (the macOS temporary folder is one), the tool did
    nothing and exited 0. It compares real paths now.
  - "Keep three" counted configurations, so a fourth current build was deleted on every
    prune. A build now goes only when nothing has written it for a week.
  - A gate worktree somebody kept on purpose was deleted after six hours, edits included. The
    tool now removes such a folder only when git no longer lists it as a worktree, and reports
    one git still lists.
  - A file in the build root (Finder leaves one) was a stray on every run; only folders are.
  - One file that could not be deleted crashed the run. It is reported, the rest still goes,
    and the exit status says so.
  - A build folder inside a worktree was invisible. It is counted and reported as a stray.
  - Smaller: `--also` with no value, a cap of infinity or a mistyped cap are refused; a file
    with two names is counted once; the cache folder follows `XDG_CACHE_HOME`; a build under a
    target triple is pruned too; the rule text names the folders, the settings and what to do
    when pruning is not enough.
  - The tests: the reviewer listed ten wrong forms of the tool that still passed all twelve
    tests. There are 23 tests now, and 30 small changes that each undo one rule, including
    those ten, each make at least one test fail.
  - Not taken then: taking cargo's lock while pruning. My reason, "a file deleted under a
    running build is rebuilt", was wrong; the third review showed a prune beside a build makes
    the build fail at its link step. See the third review below.
- 2026-10-13: second review, by another fresh reviewer: request changes, nothing blocking.
  It confirmed the two blocking findings of the first round fixed and found six things, each
  with a concrete input:
  - A gate worktree somebody kept was deleted whenever git could not answer (the list of
    worktrees came back empty). The tool no longer asks git for this: a gate folder that still
    has its `.git` is a worktree, of this checkout or another, and is reported and never
    deleted; one without is what a finished run left, and goes after six hours.
  - Two sets of object files tied for newest when a rebuild recompiles nothing (reused units
    are the same file under a new name, with the old time), and the set kept was whichever
    was listed first. Every set tied for newest now stays. What was freed is now the
    difference of two measurements, because the sizes of the deleted names add up to more
    than what comes back.
  - A watched place that is a symbolic link read 0.00 GB with exit 0. It is now a stray.
  - A build folder in a worktree was looked for at two fixed paths, and a real one of 6.7 GB
    sat elsewhere. The top four levels of each linked worktree are now searched for cargo's
    own marks. The main checkout is left out: its build folder is where the repository's
    cargo setting puts the owner's own build (the first real run of this rule flagged
    exactly that, while the owner was running the app).
  - A long report through a pipe was cut at 64 KiB, because the tool exited before its
    output was written.
  - Nine wrong forms of the tool passed the tests. There are 31 tests now and 49 undo
    changes, including those nine as far as they still apply, each failing at least one.
  - Smaller: a home or temporary folder that is not an absolute path is refused; a place
    named twice, or inside another, is counted once; `--also` with a path that does not
    exist is refused; the cap is digits only; the rule text says what each exit status asks
    for and what the scratch folder is.
  - Known and left: `scripts/build-meeting-evidence-capture.sh` sets its own build folder
    inside the checkout, whatever the caller passes. The tool reports that folder as a
    stray; changing the script is not part of this ticket.
- 2026-10-13: third review, by another fresh reviewer: request changes, nothing blocking. It
  found no input that makes `--prune` delete anything outside the list in the tool's header,
  and judged the two mechanisms replaced after the second review sound (gate folders told
  apart by their `.git`; the search of worktrees: 26 real worktrees in 0.28 s). Five things:
  - A prune beside a running build breaks that build: for a few milliseconds the build's new
    set of object files holds only reused files with old times, the tool took them for a
    replaced set, and the link step failed. The tool now leaves alone any build folder whose
    `deps` was written in the last two minutes, by a build or by itself, and says so. That
    narrows the risk and does not remove it, and the rule text says never to prune while a
    build runs in the folder.
  - One folder reached by two spellings of its path was counted twice, which is the normal
    case for the temporary folder on macOS. Folders are now told apart by what they are on
    disk, not by how their path is written.
  - When git could not list the worktrees, their build folders dropped out of the total with
    no word. The tool now says so and does not exit 0. An empty answer counts as no answer.
  - Fifteen of the reviewer's own undo changes passed the tests. There are 45 tests now, and
    90 undo changes, the reviewer's among them, each failing at least one.
  - The whole main checkout was left out where the reason given covers one folder. Now only
    its own configured build folder is; any other build folder there is reported.
  - Smaller: a folder that cannot be read is named as not measured; `--also ""` is refused; a
    `.git` that cannot be looked at counts as there; an object file named any other way than
    the two known shapes is never taken for a replaced one; a very large old build no longer
    crashes the tool, and a crash has its own exit status; `--dry-run` lists what `--prune`
    would delete. A file dated in the future was meant to stop pinning its set; my first form
    of that was wrong, as the fourth review showed, and is put right there.
- 2026-10-13: fourth review, by another fresh reviewer: approve with nits. Nothing blocking
  and nothing to fix first: "Nothing I found can lose a person's files or work, break on the
  CI platform, or give a false 'inside the budget' on an ordinary setup." It ran the tests on
  Node 22 and on Node 20, the 90 undo changes, and 720 random folder layouts, in each of which
  the dry run changed nothing, listed exactly what the prune then deleted, and nothing outside
  the watched places was touched. Acceptance criterion 5 is met by this review. Its nits, and
  what was done with them after the approval:
  - After a build that fails at its link step, the newest set of object files is the failed
    build's, and the tool deleted the one the binary on disk reads; the cost is file and line
    numbers in backtraces. Taken: the two newest sets of each build now stay, counted by
    distinct time, so one failed or stopped build, or a tie, no longer decides which goes.
    Two failed builds in a row still can. This only makes the tool delete less.
  - A file dated in the future still beat a current set. Taken, in two steps: see the check
    of the difference below.
  - A file that is all hole was counted at its length, not at the nothing it occupies. Found
    by the test written for the reviewer's "apparent size" remark. Fixed.
  - `LUMEN_AGENT_WORKTREES` set but empty hid every worktree. Taken: empty means ask git.
  - A folder that can be listed and not entered counted as empty. Taken: it is named as not
    measured.
  - Tests the reviewer's own undo changes passed: unreadable places other than the audio
    cache, size on disk, how git is asked, the start of the name pattern, the cut of a long
    dry-run list. Taken. Left: a test that a fault inside the tool exits 70, which would need
    a fault put into it on purpose.
  - Wording: the rule now says that the run straight after a build does not prune that
    folder, and names exit 64 and 70; the "left alone" line no longer blames a build alone.
  - Left as they are, stated here: folder identities are read as ordinary numbers; the tests
    assume a filesystem that does not compress; a prune that deletes a large old gate leftover
    while a gate run starts for the same commit could disturb that run.
  Because the first two of these change which files are kept, the difference since the
  approved commit is given to one more reviewer before the pull request.
- 2026-10-13: the difference since the approved commit, checked by one more fresh reviewer:
  approve with nits. It found the two newest sets, the sizes, the unreadable folders and the
  empty setting sound (old and new compared on 20,000 random listings: the new one deleted a
  subset every time). Its one real point was my first handling of future dates, which
  ignored such a file: after a wrong clock that could delete the set in use, or a whole
  just-rebuilt build by the week rule, where the approved version kept them. Now a file dated
  in the future is never a reason to delete anything: its build counts as written now, and
  its set stays and takes none of the two places. Also taken: a listed worktree that does not
  exist is refused instead of counting as empty; a date before 1970 is an old date.
  With that, the rule for what is deleted is a subset of the approved one in every case, and I
  checked it the same way: on 100,000 random listings, half of them with future dates, the
  head never deletes a file the approved commit kept, and deletes fewer in 81,456. No further
  review round follows for that reason: the reviewed version deleted everything this one
  deletes. 46 tests; 106 undo changes, each failing at least one.
- 2026-10-13: pull request #546 is open. It waits for a run of the local CI gate at its head,
  held while the development machine is in use, and then for the owner's written word naming
  it: hosted CI cannot run (account billing), and the three merges of this day were
  authorized one by one, not this one.
- Since 2026-10-13 the run that caused this keeps to the rule by hand with a first form of the
  tool (one `target` folder, pruned after each heavy step). Three full runs of the local CI
  gate and one of the speaker harness left 6.2 GB in the build folder and 7.9 GB in all. That
  first form did not delete replaced object files either, which is how the review's finding
  was confirmed on a real folder.
- 2026-10-14: Done. Pull request #546 merged as commit f7e04fad on the owner's written
  authorization of 2026-10-14 ("Verify , observe and merge as needed.", given for #546, #547,
  #549 and #550). Hosted CI could not run (account billing), so the merge went through the
  recorded local verification of `.rules/blocked-verification.mdc`: `pnpm ci:parity` gave
  `local-parity-pass` at the commit that merged, which held `main`. All five acceptance criteria
  are met. The hosted run is owed on the merge commit and is listed in LUM-0243 (#305).

# LUM-0339: Agent builds stay inside a disk budget

**Status:** In Progress
**Issue:** #544
**Created:** 2026-10-13
**Updated:** 2026-10-13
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
  leaves the previous test binary and its object files behind, a few hundred megabytes at a
  time. One reused folder had reached 56 GB.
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

1. `pnpm agents:disk` prints the size of each watched folder, the total against the cap and
   the free space, and exits non-zero when the total is over the cap or when a folder it does
   not know sits in the build root.
2. `pnpm agents:disk --prune` keeps the newest builds of the app's own crate and deletes older
   ones, deletes incremental folders not written for a day and temporary worktrees left by an
   interrupted run of the local CI gate, and deletes nothing else. Tests pin each of these,
   including that another crate whose name starts the same way and an unknown folder are never
   touched.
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
- Since 2026-10-13 the run that caused this keeps to the rule by hand with a first form of the
  tool (one `target` folder, pruned after each heavy step). Three full runs of the local CI
  gate and one of the speaker harness left 6.2 GB in the build folder and 7.9 GB in all.

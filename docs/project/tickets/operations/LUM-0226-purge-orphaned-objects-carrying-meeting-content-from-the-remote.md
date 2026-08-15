# LUM-0226 — Purge orphaned objects carrying meeting content from the remote

**Status:** Blocked
**Issue:** #288
**Track:** operations
**Priority:** P1
**Type:** chore
**Owner:** Repository owner — this cannot be done by an agent
**Created:** 2026-08-15
**Updated:** 2026-08-15
**Related:** LUM-0223 (the work during which the content was added and removed)

## Problem

During LUM-0223, analysis of a real recording was added to tracked files and pushed to
`origin` before review caught it. It was removed, the history was rewritten, and the branch
was force-pushed. **The current branch is clean and verified so.**

Force-pushing does not delete anything from the remote. It moves a ref. The old commits
survive on GitHub as unreachable objects and stay fetchable by hash until GitHub garbage
collects them.

This is not a theory. It was verified: an empty bare repository was created and one of the
scrubbed commits was fetched directly from `origin` by hash. It came back.

## What is in those objects

Two categories, and they differ in severity.

**Added by this work, and the reason this ticket exists** — three files across six commits:

- `apps/desktop/src-tauri/src/live_transcript_buffer.rs` — verbatim speech from a real
  recording used as fixture text, a 31-entry millisecond map of who was speaking when across
  a real ~103-second conversation, a voice-embedding similarity score between two
  identifiable people, and an age-and-sex descriptor for a participant.
- `apps/desktop/src-tauri/src/transcription/elevenlabs.rs` — the same verbatim speech as
  test payload.
- `docs/project/tickets/desktop-quality/LUM-0223-*.md` — a meeting identifier, cluster
  identifiers, the recording's wall-clock times and a build timestamp adjacent to a date.

**Pre-existing, and NOT caused by this work** — two files that already carried a fragment of
the same real sentence and the same participant descriptor at the branch point, and were
therefore already on the remote in older history:

- `apps/desktop/src/lib/transcript.test.ts`
- `apps/desktop/src/lib/speakerContinuation.test.ts`

Both are now clean at `HEAD`. Their older versions are reachable from the default branch's
own history, so a purge of *unreachable* objects will not remove those. Removing them needs a
separate decision about rewriting shared history, which is a much larger action and is out of
scope here.

## What to do

Only the repository owner can do this. It is an account-level request against GitHub.

1. Open a GitHub Support request at https://support.github.com/ for this repository.
2. Ask them to **remove unreachable objects / run garbage collection** on the repository,
   stating that a force-push removed sensitive content and the pre-rewrite commits remain
   fetchable by SHA.
3. Suggested wording:

   > A force-push removed sensitive content from a branch in this repository. The rewritten
   > branch is clean, but the pre-rewrite commits are still reachable by SHA and I would like
   > the unreachable objects purged. Please run garbage collection on the repository.

4. After they confirm, verify from a clean machine:

   ```bash
   git init --bare probe.git && cd probe.git
   git fetch git@github.com:<owner>/<repo>.git <one-of-the-orphaned-shas>
   ```

   It should fail. While it succeeds, the content is still retrievable.

The orphaned commit hashes are recorded in the run checkpoint at
`.plumbline/runs/20260812-transcript-rows-and-speaker-bulk-fix/checkpoint.md`, which is
git-ignored and stays on the machine rather than in the repository.

## Why an agent cannot do this

Filing a support request is an outward-facing action against the owner's account, in the
owner's name. It is not a repository operation and no amount of task authorisation makes it
an agent's to perform.

## Acceptance criteria

1. GitHub confirms the unreachable objects have been removed.
2. A fetch of a pre-rewrite hash from a clean machine fails.
3. This ticket records the confirmation, and moves to Done.

## Prevention, already landed

The repository privacy gate now reports **zero** findings, down from six that had stood since
it was written. The gate is pattern-based and cannot see free text — every leak in this
incident was free text — so the durable prevention is the review step that reads added prose
with human judgement before a push, which is what caught this.

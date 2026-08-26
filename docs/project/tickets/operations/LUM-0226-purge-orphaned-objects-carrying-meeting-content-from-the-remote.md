# LUM-0226 — Purge orphaned objects carrying meeting content from the remote

**Status:** Todo
**Issue:** #288
**Track:** operations
**Priority:** P3
**Type:** chore
**Owner:** Repository owner — optional tidy-up, not a blocker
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

## 2026-08-15 — CORRECTED SEVERITY: measured, not assumed

This ticket was filed at P1 on the claim that the orphaned commits are "retrievable
by anyone who knows the hash". **That claim was wrong**, and the earlier probe that
appeared to confirm it was flawed. Downgraded to P3, hygiene.

### What the flawed probe did

It fetched the orphaned commit into an empty bare repository over SSH and over
HTTPS and got a commit object back, which was read as "anonymously reachable".
It was not anonymous: git silently used the credential helper on this machine,
which holds an authenticated token. The probe proved only that *an authenticated
owner* can fetch it.

### The corrected test, and its result

Re-run with every credential path disabled:

    git init --bare anon.git && cd anon.git
    GIT_TERMINAL_PROMPT=0 GIT_CONFIG_GLOBAL=/dev/null GIT_CONFIG_SYSTEM=/dev/null \
      git -c credential.helper= fetch https://github.com/<owner>/<repo>.git <sha>

    fatal: could not read Username for 'https://github.com': terminal prompts disabled

The fetch **fails**. The objects are not anonymously reachable.

### Exposure, measured

| property | value |
| --- | --- |
| repository visibility | private |
| collaborators | 1 (the owner) |
| forks | 0 |
| network members | 0 |

A fork can retain an upstream's unreachable objects and expose them; there are
none. So the content is reachable only by the single account that already owns
the meetings the content came from.

### What this means

The remediation that mattered — rewriting the branch so no reachable commit
carries the content, and stopping it from being written again — is done and
verified. What remains is that unreachable objects linger until GitHub's own
garbage collection removes them, in a private repository with one collaborator.

That is worth doing for tidiness and worth **not** treating as an incident. If the
owner wants it cleaned immediately, the Support request text below still applies.
Otherwise this can simply be closed: there is no exposure to anyone who does not
already own the data.

### The correction that matters more than the ticket

The original claim was stated to the owner as fact across several messages before
it was measured properly. A privacy claim asserted at P1 without disabling the
credential helper is not evidence, and the same probe design would mis-measure any
private repository. Recorded here so the mistake is not repeated.

## 2026-08-15 — status corrected from Blocked to Todo

`Blocked` was carried over from when this was believed to be an exposure requiring
escalation. It is not blocked: nothing is waiting on anything, and no work is
prevented. After the severity correction above, what is left is an optional
tidy-up of unreachable objects inside a private repository with a single
collaborator and no forks — worth doing if the owner wants it, and equally
reasonable to close unactioned.

Recorded because a status of `Blocked` on the board implies something is stuck and
someone should unstick it, which would misrepresent this and pull attention it
does not need.

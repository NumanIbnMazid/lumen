# LUM-0178 — `decrypt-recording.mjs` leaves a permanent, unbounded plaintext copy of a meeting inside the recordings root

**Status:** In Progress
**Track:** desktop-quality
**Priority:** P2
**Owner:** Unassigned
**Created:** 2026-07-29
**Updated:** 2026-07-29
**Issue:** #234
**Landed:**
**Related:** LUM-0148 (encryption-at-rest on the recording paths; this is the residual its sweep
deliberately leaves behind), LUM-0166, LUM-0145 (key in the keychain), LUM-0150,
`docs/project/handoffs/session9/W41-issues-and-tickets.md` §4

## Problem

`scripts/decrypt-recording.mjs` writes its output **next to its input** — so run as documented in
its own header, `node scripts/decrypt-recording.mjs ~/.lumen/recordings/<meeting>/<file>.wav.enc`,
it drops a complete unencrypted WAV of a meeting **inside the recordings root** and leaves it
there permanently. Nothing ever deletes it. The script says so itself (`:92-94`):

```js
process.stderr.write(
  `\nnote: that is an unencrypted copy of the meeting, written at 0600 and\n      NOT cleaned up automatically. Delete it when you are done:\n      rm '${outPath}'\n`
);
```

The destination is `:73-75` — the output path is the input path with `.enc` stripped, never a
temp or cache directory:

```js
let outPath = encPath;
if (extname(outPath) === '.enc') outPath = outPath.slice(0, -4);
if (extname(outPath) !== '.wav') outPath = `${outPath}.wav`;
```

### What is already fixed — state this plainly, because it is the part most likely to be misread

The **file-mode half of this is already fixed** and is not what this ticket asks for.
`:85-86` is:

```js
writeFileSync(outPath, plaintext, { mode: 0o600 });
chmodSync(outPath, 0o600);
```

`mode` is passed to `open(2)`, so the file is never momentarily world-readable; the `chmod` covers
only a re-run over an existing file. This was done deliberately under LUM-0148, which carries the
checked criterion *"`scripts/decrypt-recording.mjs` writes its plaintext at 0600 and warns
(exercised end-to-end against an isolated fake `$HOME`)"*. The startup sweep also handles this
script's output **by name** — `apps/desktop/src-tauri/src/crypto/mod.rs:460-470` has a dedicated
branch for a `.wav` that has a `.wav.enc` sibling, whose comment cites
`scripts/decrypt-recording.mjs`, keeps the bytes, and tightens the mode
(`report.secured_redundant`). So the script does not defeat the sealing work; the sealing work
anticipated it.

**But that fix is unmerged.** `main` is `95b44b8`; this branch is 24 commits ahead and nothing has
merged. On `main` the line is still `writeFileSync(outPath, plaintext);` — the umask version,
0644 on a stock macOS account (verified: a no-mode `writeFileSync` under the ambient `umask 022`
produces `644`; with `{mode: 0o600}` it produces `600`). `sweep_orphaned_plaintext_recordings`
does not exist on `main` either. **A reader checking out `main` today sees the world-readable
behaviour and no sweep.** That is a merge-state fact, not a code defect, and it is recorded here
so nobody re-fixes an already-fixed line.

### What is actually still wrong

**The plaintext is permanent and unbounded, and the sweep is what makes it permanent.** The
`secured_redundant` branch above `continue`s after tightening the mode — by design, because the
bytes might be wanted. The consequence is that a full unencrypted meeting sits in the recordings
root indefinitely, and the only thing that will ever remove it is the user remembering a `rm` from
a stderr note printed once, possibly weeks earlier.

This is the same shape as the exposure LUM-0148 widened its own scope to cover, and it is the one
place that treatment was **not** applied. That ticket's banner measured `~/.lumen/tmp` holding
**123 plaintext WAVs, 7.9 GiB, across 73 meetings, oldest 9 days resident** — accruing on
completely successful use — and its remedy was *"the decrypt cache (`~/.lumen/tmp`) is created
0600 **and bounded**"*. `~/.lumen/recordings/` has no equivalent bound. Identical artifact, same
data root, one directory is swept and the other is not.

Severity is **P2, not P0**: the 0600 mode means this is not a cross-account exposure, which is
what the P0 in LUM-0148 was for. It is a durability-of-plaintext problem — encryption-at-rest
silently stops being true for any meeting anyone has ever debugged, and stays untrue forever.

## Goals

- A debugging decrypt does not leave permanent plaintext in the encrypted data root.
- Whatever plaintext does exist is discoverable and bounded, not dependent on the user's memory.

## Non-goals

- Re-fixing the file mode. Done (unmerged); see above.
- Removing the script. Decrypting a recording for debugging and playback is a legitimate need and
  `retranscribe_meeting` recovery depends on the same material.
- Changing the sweep's `secured_redundant` policy of never deleting bytes it did not create.
  Destroying a user's audio to satisfy a hygiene rule is the worse failure.

## User stories

- As someone who decrypted one meeting to check a bug in July, I do not want a full unencrypted
  copy of that meeting still sitting in my recordings folder in October because I forgot one `rm`.

## Scope

### In scope

- `scripts/decrypt-recording.mjs` — where the plaintext is written, and its lifecycle.
- Whether the existing bounded decrypt cache is the right destination.
- Making already-created copies findable.

### Out of scope

- The sweep's delete policy, the recorder's staging WAV, `~/.lumen/.env`, key storage.

## Implementation plan

Candidate directions, to be chosen during implementation rather than pre-decided here:

- **Default the output to the bounded decrypt cache** (`~/.lumen/tmp`, which LUM-0148 already made
  0600 and bounded) instead of beside the input, with an explicit `--out <path>` for a caller who
  genuinely wants it elsewhere. This inherits an existing, already-verified bound rather than
  inventing a second one.
- **Or** keep the destination and give the script an opt-in self-cleanup — e.g. a `--keep` flag,
  defaulting to removing the plaintext when the script exits, so persistence is a choice.
- **Either way**, make existing copies discoverable: a `--list` mode, or a line in the sweep's
  existing `log::warn!` summary reporting how many `secured_redundant` files it tightened and
  where. The sweep already counts them (`report.secured_redundant`) and already logs the count —
  it just is not surfaced anywhere a user looks.

Verify against `apps/desktop/src-tauri/src/crypto/mod.rs` that whatever destination is chosen is
one the sweep still tightens, so the mode guarantee is not lost by moving the file.

## Data model / migrations

None.

## Acceptance criteria

- [ ] Running the script in its documented form does not leave a permanent plaintext WAV inside
      `~/.lumen/recordings/` once the user's task is finished.
- [ ] Any plaintext the script does produce is 0600 at creation (**already true** — must not
      regress).
- [ ] Any plaintext the script does produce lives somewhere with a bound on age or count, or is
      removed by the script itself.
- [ ] A user can enumerate existing plaintext copies without knowing the paths in advance.
- [ ] The sweep's no-delete policy for bytes it did not create is unchanged.
- [ ] The ticket's claim about `main` is re-checked at merge time and struck once merged.

## Verification

- [ ] Exercise the script end-to-end against an **isolated fake `$HOME`**, never `~/.lumen` —
      the method LUM-0148 used for the same script.
- [ ] Assert the resulting mode and location programmatically, not by eye.
- [ ] Run the sweep over that fake root afterwards and confirm it still classifies the output as
      expected.
- [ ] Read every test result from the `test result:` / summary line, not the shell exit code.

## Risks / edge cases

- **Auto-deleting could destroy the only copy.** LUM-0148 §Verification found five orphaned
  plaintext WAVs that were *alone in their meeting directory* with no `.wav.enc` sibling — for
  those, the plaintext was the only copy. Any cleanup must key on the `.wav.enc` sibling existing,
  exactly as the sweep's `secured_redundant` branch already does.
- **Moving the output may break someone's muscle memory**, since the script prints an `open …`
  hint with the path. Keep printing the resolved path.
- A bound on `~/.lumen/tmp` that is too tight could evict a file the user is still playing.

## Notes / updates

- 2026-07-29 (W41) — Filed. Destination, mode and the `main`-vs-branch divergence were read
  directly from `scripts/decrypt-recording.mjs`, `git show main:scripts/decrypt-recording.mjs` and
  `crypto/mod.rs`; the script was **never executed**. The framing this ticket was requested under
  ("the script undoes the 0600 sealing work") did not survive that read and was corrected before
  filing — see `docs/project/handoffs/session9/W41-issues-and-tickets.md` §1.2.

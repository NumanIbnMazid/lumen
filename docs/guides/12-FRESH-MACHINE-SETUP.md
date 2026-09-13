# Setting this repository up on a new machine

Written after a reinstall in which the app kept its meetings and lost
everything inside them, and the working tree looked fine while three gates
were quietly wrong. Both classes of loss are silent, which is the only reason
this page exists: nothing here announces itself.

## What the app loses, and what it does not

Restoring the app on a new machine and signing in brings back the meeting
list, summaries, voice profiles and their identifiers, session chat, private
notes, preferences, and recording *metadata*.

It does not bring back:

| lost | why |
| --- | --- |
| **Audio recordings** | Deliberate. Only the `recording` row syncs; the encrypted audio stays on the device that made it. Nothing recovers this. |
| **Transcripts** | LUM-0269. Bodies never left the device while LUM-0160's containment was in force. With the sealed format they do — after a recovery passphrase is set. Existing eligible local transcripts are also queued for backup. Transcripts lost before they were uploaded cannot be recovered. |
| **Voice-library session counts** | Follows from transcripts: `speaker` rows are materialised from the transcript document, and the counts are computed over them. They return when the transcripts do. |
| **Folders and tags** | LUM-0264. Never wired into sync at all. |

**Set the recovery passphrase before recording anything you care about.**
Settings → Cloud & sync → Transcript backup → **Set up backup** for an account
that has never configured backup. On a reinstall, use **Unlock** with the
previous recovery passphrase. Setup verifies whether the account already has a
backup before creating a key; an unavailable lookup does not initialize one.
Until setup or unlock succeeds, this device holds no key and transcripts do not
upload. Starting over after a lost passphrase is a separate destructive action.

## What the toolchain needs, beyond `pnpm install`

None of these are installed by cloning, and each one fails in a way that reads
as something else.

```bash
brew install ffmpeg              # scripts/speaker-harness.sh exits 1 without it
cargo install cargo-nextest --locked   # ci-parity's Rust job cannot run without it
```

`scripts/install-test-tools.sh` covers the Cargo side and more.

Rust may not be on the login PATH even when it is installed — Homebrew's
`rustup` puts `cargo` in `/opt/homebrew/opt/rustup/bin`, which is not added to
`PATH` by default. The symptom is a lefthook `pre-commit` failing with
`cargo: command not found`, which looks like a broken hook and is not one.

## Clone the whole history, not a shallow copy

**A shallow clone silently fails `check-ticket-status.mjs`.** The guard resolves
the commit each `**Landed:**` names; commits outside the shallow depth do not
exist locally, so it reports them as unbacked status claims. The failure names
tickets and commits and says nothing about depth, so it reads as a process
violation by whoever is standing there.

Check and repair:

```bash
git rev-parse --is-shallow-repository   # must print false
git fetch --unshallow
```

Measured on this reinstall: 167 commits before, 1371 after, and the gate went
from failing on 13 tickets to passing.

## Private test fixtures do not come back either

`.qa-fixtures/live-sequence/` holds captured vendor responses and is
gitignored, correctly — it is private meeting data. After a reinstall it is
gone, and `meetingRowTruth.test.ts` and `meetingCaptionQuality.test.ts` skip
rather than score. They say `SKIPPED, not passed`, loudly, which is to their
credit; a suite that quietly passed on no data would be worse.

Rebuilding those captures costs paid vendor sessions. The commands are in each
test's own header comment.

## The gates that do not need any of this

`scripts/speaker-harness.sh` (once ffmpeg is present) runs entirely on
committed CC BY 4.0 audio and token-free model downloads. No vendor key, no
private data, no network beyond the model and AMI fetches. It is the cheapest
honest signal available on a fresh machine.

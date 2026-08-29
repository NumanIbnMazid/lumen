# Handoff — 2026-08-29, second session

Supersedes `HANDOFF-2026-08-29.md`, which is still correct about the speaker
engine's history and wrong about what is next. Ordered by what will cost you
most if you miss it.

`main` is unchanged at commit `0f91fbc`. Everything below is on three branches
with open PRs, none merged.

---

## 1. The mystery pushes to `main` did not happen this session

The previous handoff opens with two commits reaching `main` with no push and no
PR, and says to find the mechanism before doing more work. **It did not recur.**
`origin/main` is still at `0f91fbc`, and no commit from this session reached it.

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
| [#345](https://github.com/NumanIbnMazid/lumen/pull/345) | LUM-0269 | sealed transcript sync — `local-parity-pass` |
| [#346](https://github.com/NumanIbnMazid/lumen/pull/346) | LUM-0267 | speaker measurement, test+docs only — `local-parity-pass` |
| [#347](https://github.com/NumanIbnMazid/lumen/pull/347) | LUM-0264 | folders and tags sync — **stacked on #345** |

#346 is independent and carries no behaviour change; it can go any time. #345
then #347, in that order — #347 contains #345's commits.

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

## 5. Speaker identity: the gate could not see the bug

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

**No fix shipped, deliberately.** Only the paid live legs reach
`acoustic_candidate_for_turn`, and shipping a speaker change no local gate can
see is what LUM-0265 did. The gap that row points at: the guard keys on
*whether* the mask approved the borrowed frames, not *how much* was borrowed,
and those come apart wherever pyannote misses overlapped speech — 86% of its
error. `the_guard_admits_a_window_that_is_mostly_not_this_speaker` names the
number without changing it, and carries a warning not to "fix" it by flipping
the assertion.

**Second lead, unexplored.** The harness prints and does not gate:
`OVER-SPLIT WATCH: clusters 6 vs truth roster 4`. Four people, six clusters.
When one person splits across two clusters only one can carry the name and the
other reads "Speaker N" however well identification worked. That is a different
mechanism from contamination with the same appearance on screen, and it needs a
different fix. Separate them before assuming the revision window covers both.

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

**The Rust suite is not reliably green under plain `cargo test`.** Three
consecutive full runs on `origin/main` in a clean worktree gave 1, 2 and 1
failures — `ipc::cloud_sync::tests::unconfigured_url_reports_fully_disabled_and_calm`
and two `speaker_engine::embedding_worker` paused-planner tests — each passing
in isolation. **Under `nextest` it is 1567/1567.** So `ci:parity` is unaffected,
and a bare `cargo test` failure is probably not yours. Shared-process state;
filed separately.

**`pnpm lint` fails and it is not a gate.** Two pre-existing
`lint/a11y/useSemanticElements` errors in `RecapTemplatePicker.tsx`. That is
`turbo lint` running the desktop package's `biome check --write src/`;
parity's lint job runs `biome check .` at the root and passes. Do not
"fix" the component to make the developer command quiet.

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

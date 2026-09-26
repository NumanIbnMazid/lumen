# Speaker reliability and integration checkpoint — September 14

The work is unfinished. Speaker accuracy and native live/saved acceptance have
not passed. The latest user clarification covers all reported speaker problems
and both live and saved time/display behavior.

## Landed on main

| PR | Result | Merge commit | Remaining QA |
| --- | --- | --- | --- |
| #349 | Test lock and isolation repairs | `2c2f712f` | Recorded in PR |
| #348 | Historical handoff documentation | `f44ffbb8` | No new feature acceptance |
| #345 | Encrypted transcript recovery | `a78e25ef` | Real two-device restoration |
| #347 | Folder/tag convergence and offline discovery | `c7390fbf` | Real two-device account walkthrough |

PR #347's exact reviewed candidate `cc5c2be4` passed all applicable clean local
parity gates: 2,651 TypeScript tests passed/84 skipped and 1,676 Rust tests
passed/51 skipped. The squash tree matches the candidate. Hosted run 34778057417
failed before any steps because of billing. The full report, coverage gaps and
specific owner authorization are in the PR; #390 tracks the hosted rerun.
Issues #344 and #334 remain In Review awaiting their real two-device QA.

## Remaining work

PR #418 contains the saved-row attribution repair. Review found overlap
constraints bypassed by short assignment and profile naming, manual-lock loss
in the all-short fallback, and a saved fallback that restored a refused name.
The final repair is committed as `879ef26aaaf6c23fec47280f61555bf5ae87e390`
and independently accepted: 77 focused tests passed; the author package gate
passed 1,693 tests with 59 skips. The 24 committed files match the reviewed
hashes. It is based on `a78e25ef`; integration onto current main `c7390fbf`,
review of any integration changes and full clean-commit parity remain pending.
Do not merge an earlier reviewed-but-rejected patch.

PR #423 contains provider integrations, local/vendor configuration, shared
identity guards and live/saved UI changes. It remains open on the feature
branch. Eleven frozen caption-quality checks still fail. Valid fresh headless
replay conserves all 267 rows but leaves 17 unidentified rows totalling 9.8 seconds.
These are measured failures, not evidence of perfect diarization.

## What the latest diagnosis established

Pinned AMI word annotations divide the unidentified intervals into 4.37 seconds
with one annotated speaker, 4.25 seconds with overlap and 1.18 seconds without an
annotated lexical word; the last category does not prove silence. Debug replays
confirm two distinct mechanisms: a successful embedding in the matching gray
zone is refused; a later originated voice leaves earlier pending words unidentified; safe
separation-constraint retention is missing. Exact corroborating-observation
identity still needs to be proved. The
read-only recovery plan does not constitute an implementation. No threshold or
frozen quality assertion was changed. Temporary test instrumentation was
restored exactly, and raw diagnostic artifacts remain ignored.

## Native test and exact continuation

The isolated native replay was interrupted when human controls changed. Its
cleanup remains paused pending coordination; it is not a scored capture.
The owned test process and services must be checked before any new recording.
Do not restart the old API during an active capture or operate an owner-used
window. The next safe cleanup is Stop, await finalization, restore the original
Speechmatics route and close only the run-owned services.

The authoritative local continuation record is
`.plumbline/runs/20260908-speaker-provider-continuity/checkpoint.md`. It records
exact worktrees, commits, source hashes, outstanding review, test artifacts,
owned process/session IDs and the next command. Raw runtime evidence is kept
local; this public record contains only scrubbed progress and acceptance limits.

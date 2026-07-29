# LUM-0179 — An agent's edit under `src-tauri/src/` hot-restarts the owner's live app against his real `~/.lumen`

**Status:** In Progress
**Track:** operations
**Priority:** P1
**Owner:** Unassigned
**Created:** 2026-07-29
**Updated:** 2026-07-29
**Issue:** #236
**Landed:**
**Related:** LUM-0162 (`cargo test` against the real data root — the same hazard class, one layer
down), LUM-0148, `docs/project/handoffs/agent-findings-2026-07-28.md` §"SESSION 9 / ORCHESTRATOR —
NEW HAZARD", `docs/project/handoffs/session8/W36-open-tickets.md:21-24`,
`docs/project/handoffs/session8/W38-a11y-interaction.md` §1.1

## Problem

When an agent edits any file under `apps/desktop/src-tauri/src/`, the owner's long-running
`tauri dev` watcher rebuilds and **relaunches his live desktop app**. That relaunched process
carries none of the isolation variables, so it resolves the real `~/.lumen` and opens his meeting
database read-write — without any action by him, at an arbitrary moment, against whatever state
the tree happens to be in.

### Measured, read-only (nothing was killed, signalled, or reconfigured)

| fact | how |
|---|---|
| Owner's `tauri dev` running since **10:54:41**, PID 30101 | `ps -o pid,ppid,lstart` |
| It spawned a fresh `target/debug/lumen` (PID 22123) at **18:06:40** | `ps`, PPID = 30101 |
| `src-tauri/src/main.rs` mtime moved at **18:06:39** — one second earlier | `stat` |
| `main.rs` **content** unchanged (`git diff --stat HEAD` unchanged) | mtime alone trips the watcher |
| That process had **no** `LUMEN_TEST_*` variables and a real `HOME` | `ps eww` |
| It held the real DB open **read-write** | `lsof` |
| DB size unchanged at 66,985,984; mode still 0600 | `stat` before/after |

**Independently re-confirmed during W41, and it is recurring rather than a one-off.** PID 30101 is
still the owner's `tauri dev`. Its child at the time of writing is **PID 47735, started 18:15:31**
— a *different, later* process than the 22123 above, from a binary rebuilt at 18:15:34. Checked
read-only: **0** `LUMEN_TEST_*` variables and a real `HOME`. So the relaunch happened again, ~9
minutes after the original observation, while agents were working.

### Mechanism, confirmed from source

`apps/desktop/src-tauri/src/runtime_paths.rs::lumen_data_dir()` resolves in three steps: the
four-variable replay quartet, then `is_test_process()` → a per-process scratch root, then
`normal_lumen_data_dir()`. A binary launched by `tauri dev` is **neither** a replay harness nor a
test process, so it falls through to the third branch — the owner's real `~/.lumen`. That is
correct behaviour for a developer running their own app; it is only a hazard because the *trigger*
is an agent's file write rather than the developer's decision.

### Why this matters more than its blast radius today

This is the **same fail-open hazard class as LUM-0162, one layer up**. LUM-0162 closed the channel
for `cargo test` — its own docstring says *"A control that fails open is not a control"*. The
replay quartet closes it for QA app instances. **Nobody closed it for the owner's own dev
watcher.** Eight sessions of careful isolation left this door open.

The consequence is not hypothetical in kind, only in outcome: agent-authored code is compiled and
executed against the owner's real meeting database without his action.
`session8/W36-open-tickets.md:21-24` independently records that `cargo check` saw *"2–8 errors from
in-flight edits across a 3-minute window before going clean"* — at the moments it **was** clean,
the watcher had a compilable but semantically unreviewed binary available to launch. Nothing in
the current process prevents an in-flight migration, sweep, or delete path from running against
real data this way.

**No damage is claimed and none was observed.** DB size and mode are unchanged and the activity is
consistent with ordinary startup and WAL checkpointing. The honest statement is the one this
project already earned on LUM-0162: **it has not fired; that is luck, not design.**

A second-order consequence is already documented and cost a previous round real time:
`session8/W38-a11y-interaction.md` §1.1 found the owner's DB digest changing mid-session and had to
reason carefully to attribute it to a WAL checkpoint rather than to itself. That handoff's
conclusion — *"an md5 ledger over `~/.lumen/lumen.db` is not a usable safety instrument in a
session where a dev watch is running"* — is a direct consequence of this defect. It quietly
invalidates the isolation-verification technique several agents rely on.

## Goals

- An agent editing Rust source cannot cause code to execute against the owner's real data root.
- Whatever remedy is chosen is visible to the owner rather than silently imposed on his machine.
- Agents keep a *usable* way to verify owner-data isolation.

## Non-goals

- Changing `lumen_data_dir()`'s resolution order for a genuine developer run. A developer running
  their own app against their own data is the correct default and must stay.
- Preventing agents from editing Rust. That is the work.

## ⚠ Constraint — the remedy may NOT touch the owner's running processes

**Killing, signalling, `pkill`-ing, or reconfiguring the owner's `tauri dev` (or any process on his
workstation) is a destructive action on his machine and is owner-gated.** It was deliberately not
done when this was found, and it must not be done as part of implementing this ticket either. Any
remedy that begins "first stop the watcher" must be a *documented instruction to the owner*, never
an automated action.

## User stories

- As the owner, I want to know that an agent's edit cannot silently restart my app against my real
  meetings while I am using it.
- As an agent, I want a way to prove my edits did not touch the owner's data root, which the
  current arrangement makes impossible.

## Scope

### In scope

- The process/tooling arrangement under which agents edit `apps/desktop/src-tauri/src/`.
- Documentation of the hazard in the places agents actually read (`AGENTS.md`, `CLAUDE.md`,
  `docs/project/PROCESS.md`).
- Optionally, a runtime refusal in the app itself.

### Out of scope

- `lumen_data_dir()`'s existing branches; LUM-0162's fix stays as is.
- Anything that terminates or reconfigures a running owner process.

## Implementation plan

**Candidate remedies, listed rather than chosen — the trade-offs are the owner's to make.**

1. **Agents work in a git worktree.** Edits land on a different path, so the owner's watcher never
   sees them. Cleanest isolation; costs a build cache per worktree and complicates the "shared
   live tree" the current arrangement depends on.
2. **A documented "stop the dev watcher before a hardening round" step**, owner-executed, checked
   at the start of a session. Cheapest; relies on a human remembering, which is the failure mode
   this project keeps rediscovering.
3. **The app refuses the real root when the binary is newer than a marker** the owner sets — i.e.
   a debug build only opens `~/.lumen` if it was built from a tree the owner blessed. Strongest
   in-product control; risks getting in a genuine developer's way and needs a clear override.
4. **A watcher-scope change** — narrow what `tauri dev` rebuilds on, or have agents touch source
   through a staging path. Smallest change; probably only narrows the window rather than closing
   it, since any real edit must eventually land in the watched tree.

Each of 1–4 is compatible with the constraint above. **Do not pick one without the owner**; this
is a workstation-workflow decision, not a code decision.

## Data model / migrations

None.

## Acceptance criteria

- [ ] An agent editing a file under `apps/desktop/src-tauri/src/` cannot cause a binary to launch
      against the real `~/.lumen`, **or** the residual is documented and accepted explicitly.
- [ ] The chosen remedy performs no action against a running owner process.
- [ ] The hazard is documented where agents will meet it before editing Rust, alongside LUM-0162.
- [ ] The isolation-verification guidance is corrected: an md5/mtime ledger over
      `~/.lumen/lumen.db` is **not** a valid instrument while a dev watcher runs, and a usable
      substitute is named.

## Verification

- [ ] With the remedy in place, touch a file under `src-tauri/src/` and confirm read-only
      (`ps`/`lsof`) that no new process opens the real data root.
- [ ] Confirm a genuine developer run is unaffected.
- [ ] Re-check that no owner process was signalled at any point.

## Risks / edge cases

- **The residual question is unanswered:** whether agent-authored code has *ever* actually executed
  against the owner's real database this way. Settling it needs the app log for the relevant PID
  correlated against the agent edit timeline. **Deliberately not read** — that log is the owner's
  live application data and outside the read-only boundary this work set. Do not treat "no damage
  observed" as "never happened"; it is "not observed, and not looked for in the one place that
  would show it".
- **A worktree split can cause its own accidents** if an agent edits the wrong copy, and the arc
  already has a standing rule against git state changes precisely because a subagent once popped
  the owner's stash.
- **A build-marker refusal could lock the owner out of his own app** after an ordinary edit; it
  needs an obvious, documented override or it will be disabled on first contact.

## Notes / updates

- 2026-07-29 (W41) — Filed at the orchestrator's request from evidence it persisted in
  `agent-findings-2026-07-28.md`. The mechanism was re-derived from `runtime_paths.rs` and the
  hazard re-confirmed live and read-only against a **later** process (PID 47735, 18:15:31) than
  the one originally reported, which shows it recurs rather than being a single event. No process
  was killed, signalled, or reconfigured; `~/.lumen` was never written.

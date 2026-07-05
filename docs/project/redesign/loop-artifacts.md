# Loop run-log and state artifacts

**Created:** 2026-07-05
**Related:** [`LUM-0049`](../tickets/operations/LUM-0049-document-loop-run-artifacts.md), [`../../../AUTOMATION.md`](../../../AUTOMATION.md), [`ai-loop-engineering.md`](./ai-loop-engineering.md)

The AI loop writes several runtime artifacts as it plans, gates, and executes
turns. Most live under `docs/project/redesign/loop-runs/` and are **gitignored**
— they are the loop's on-disk memory, not committed history. This doc is the
single reference for what each file is, when it is written, and what it holds.

The guiding principle (see [`ai-loop-engineering.md`](./ai-loop-engineering.md)):
**the repo is the memory, conversation history is a cache.** These artifacts let
the next agent — or the next model/provider — resume without reading prior chat.

## Artifacts

| Artifact | Written when | What it contains |
|---|---|---|
| `loop-runs/runs.jsonl` | Every loop event | Append-only JSONL, one line per event: `plan`, `gated`, `blocked`, `guard_reject`, `turn_complete`, `budget_stop`. Each record carries `ts`, `event`, `mode`, `executor`, `ticket`, `branch`, `tokens`, and event-specific fields (e.g. `risk`/`action` on `plan`, `commit`/`changedFiles`/`notify` on `turn_complete`). |
| `loop-runs/checkpoint-<ts>-<TICKET>.md` | Each dry-run/turn | Human-readable checkpoint: when, ticket, status, a summary of the selection + mode/executor/risk/action, context-bundle size, and numbered resume steps. |
| `loop-runs/notifications.log` | Every owner notification | Independent local record of every alert (blocker, action needed, safe resume command), appended regardless of whether email/WhatsApp delivery succeeds — a guaranteed audit trail. |
| `loop-runs/loop-state.json` | Each token-spending turn | Persistent, crash-safe loop state: `daily` token tally per UTC day (enforces the daily cap), `seenRuns` (deduped commits so retries don't double-count), and `greenSinceRed` (green-since-last-red counter used for starvation/selection nudges). |
| `loop-runs/msmtp-errors.log` | Real email sends | Stderr captured from `msmtp` during Gmail SMTP delivery. Empty on success; non-empty means the email did not send (e.g. Keychain secret missing) — the alert is still in `notifications.log`. |

## See also

- [`../../../AUTOMATION.md`](../../../AUTOMATION.md) — full automation guide: autonomy modes, risk classification, notifications, going live, token limits, resuming.
- [`ai-loop-engineering.md`](./ai-loop-engineering.md) — the operating model and runner design behind these artifacts.

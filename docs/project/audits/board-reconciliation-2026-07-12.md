# Board reconciliation — 2026-07-12

Full pass over the GitHub "Lumen Redesign" project board (#2) to bring every
item's **Status** into line with reality and the source-of-truth
`docs/project/status-board.md`. Triggered by owner feedback that too many items
were sitting in *In Progress* / *In Review* and the board was drifting.

## What was wrong

- **7 new cloud-sync tickets (LUM-0081–0087)** had **no Status set at all** on the
  GitHub board — they were added to the repo but never placed in a column.
- **LUM-0058** (cloud-sync redesign) was `Todo` on GitHub but `In Review` in board.md.
- **LUM-0080** (prod migration 0014 deploy) was `Todo` on GitHub but already moved
  to `Blocked` in board.md (owner-gated prod DB write).
- **LUM-0063 / 0064 / 0065** were `In Progress` but are **code-complete + verified
  green** — only owner action remains (on-device DER for 63/64; redeploy+confirm
  for 65). They were masquerading as active AI work.

## Changes applied (GitHub board + board.md + ticket files)

| Ticket | From | To | Why |
|---|---|---|---|
| LUM-0081 | (none) | **Done** | Landed; board.md source of truth had it Done |
| LUM-0082–0087 | (none) | **Todo** | Cloud-sync phase backlog, not started |
| LUM-0058 | Todo | **In Review** | Design doc done; matches board.md |
| LUM-0080 | Todo | **Blocked** | Pure prod-DB migration — owner-only (issue #119) |
| LUM-0063 | In Progress | **In Review** | Code-complete + green; awaiting owner on-device DER |
| LUM-0064 | In Progress | **In Review** | Code-complete + green; awaiting owner on-device DER |
| LUM-0065 | In Progress | **In Review** | Fix landed + green; awaiting owner redeploy + confirm |

Board distribution after: **Done 22 · In Review 17 · In Progress 12 · Todo 18 ·
Deferred 6 · Blocked 10** (was Done 21 · In Review 13 · In Progress 15 · Todo 14 ·
Deferred 6 · Blocked 9 · **unset 7**).

## ⚠️ Needs owner action (Blocked — cannot progress without you)

These are the only items genuinely waiting on the owner; everything else is either
Done, actively worked, or an AI-verifiable Todo.

- **On-device speaker DER** (needs a machine with the ONNX models + a real mic):
  LUM-0067, 0068, 0069, 0070, 0071 (all code-complete, re-verify the fix); LUM-0074
  (run the wired DER gate); LUM-0075 (flip the managed default once 0074 passes).
- **GDPR Art. 9 biometric sign-off** (legal decision on voiceprint egress + consent):
  LUM-0076, 0077 — desktop/server dark slices landed; push/pull waits on the decision.
- **Production migration deploy**: LUM-0080 — run migration 0014 (0.70→0.45 acoustic
  floor) against the prod DB per the issue #119 runbook. Code already shipped (7dd8ea6).

*In Review* items (0010, 0017, 0018, 0021, 0022, 0025, 0030, 0041, 0044, 0050, 0054,
0058, 0060, 0062, 0063, 0064, 0065) are awaiting the owner's review/verification but do
not block other work.

## Process commitment (standing, per owner directive 2026-07-12)

1. **Every iteration** ends with the GitHub board Status + board.md + ticket file in
   sync for anything touched — flip the field, don't just append notes.
2. Code-complete-but-owner-gated work moves to **In Review** (verify) or **Blocked**
   (needs a decision), never left in *In Progress*.
3. App is exercised by actually running it and clicking through user flows to find
   flaws/improvements; findings + decisions documented under `docs/project/audits/`.

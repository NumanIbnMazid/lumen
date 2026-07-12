# Ticket status reconciliation — 2026-07-12 (branch `redesign/phase-2`)

Evidence-backed audit of every ticket whose **file** `**Status:**` is not `Todo`/`Done`, plus
board/file disagreements. Board = [`status-board.md`](../status-board.md). Read-only audit; corrections
applied separately (see the commit that lands this file).

## Corrections applied

### File-status flips (ticket file was stale)
- **LUM-0052** In Progress → **Done** — close commit `9058fc0` ("docs: close lum-0052 … persisted
  contract deferred as YAGNI"); panel wired (`5add338`/`55dd5d0`/`1eae61c`) + browser-verified. Board
  already had it under Done.
- **LUM-0058** Todo → **In Review** — design doc `cloud-sync-redesign-2026-07-12.md` landed and split
  into LUM-0081–0087; board already In Review.

### Board section/label corrections (code landed; board lagged)
| Ticket | Board was | Should be | Evidence |
|---|---|---|---|
| LUM-0092 | In Progress | **In Progress** ✓ | CORRECTION (iter 16): board was right. 4 commits landed — `4edfd83` (collapse insights), `de28ca7` (widen recap max-w-5xl), `86871ea` (compact speaker block), `7e2b870` (assistant verified; "not intuitive" escalated for owner specifics). The audit's "not started" was wrong — it missed the lowercase `lum-0092` commits. Layout fixes done; AI-assistant UX is the only owner-gated remainder. |
| LUM-0082 | Todo (in "0058 slices") | **In Progress** | `b494e61` + `20b01f3` composite pull cursor landed, flag-gated. |
| LUM-0085 | In Progress (note) | **In Review** | Both slices landed: `822b652` backend + `d6853a3` frontend. |
| LUM-0089 | Todo | **In Progress** | `5353d6d` slice A (offline re-embed enabler + proof, cos 0.694). |
| LUM-0088 | Backlog (note "In Progress") | **In Progress** | `b362bfc` file-as-mic enabler landed. |

### Missing from the board entirely (have landed commits + non-terminal file status)
| Ticket | Status | Evidence |
|---|---|---|
| LUM-0050 | In Review | `5ccc2ec` Speechmatics diarization adapter. |
| LUM-0072 | In Review | `a288e2f` load enrolled voice library into live engine; `3e89fef` root-cause doc. |
| LUM-0093 | In Review | `5d2a5c0` CoreML EP seam; `8ac90f9` RTF benchmark (seam only — NOT the latency fix). |
| LUM-0094 | In Progress | `3acb8dd` + `2e14626` headless full-pipeline / relabel harness. |

## Genuinely Blocked on owner — with the exact ask (all match board; no change needed)
- **LUM-0076 / LUM-0077** — owner/legal **GDPR Art. 9** biometric-voiceprint egress + consent sign-off
  (issues #115/#116). Code (desktop dark slice, server escrow schema) landed and waiting.
- **LUM-0080** — owner runs the **production DB SQL for migration 0014** (0.70→0.45 acoustic floor),
  runbook in #119. Code shipped (`7dd8ea6`); pure prod write.
- **LUM-0067/0068/0069/0070/0071** — owner **on-device verification** of the shipped speaker-identity
  fixes (issues #107–#111). Paste acoustic-diag logs if 0071 still over-splits.
- **LUM-0074** — owner runs the wired **DER gate on a device with the ONNX models** (command in #113).
  **LUM-0075** is blocked *behind* 0074 (ticket-dependency, not a direct owner gate).

## Cosmetic / label normalization (deferred, non-blocking)
LUM-0043 ("In Review" wrapper vs board In Progress), LUM-0073 ("Design" vs board Todo), LUM-0053
("Ready" vs board Todo), LUM-0066 ("In Progress" while siblings 0063/0064 are "In Review" for the same
on-device-DER gate). Candidates for an owner Done-call: LUM-0030 (program artifact), LUM-0063/0064
(code landed + green, only on-device DER remains).

## Everything else — file and board agree (spot-checked, no action)
LUM-0084, 0083, 0051, 0061, 0056, 0055, 0034, 0013, 0019, 0042, 0038, 0037, 0060, 0041, 0022, 0030,
0025, 0021, 0018, 0017, 0010, 0044, 0054, 0062, 0063, 0064, 0065, 0066 — all consistent with landed
commits; remaining work on each is the owner-gated live/on-device verify already noted per ticket.

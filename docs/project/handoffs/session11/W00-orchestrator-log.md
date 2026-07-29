# Session 11 — orchestrator log (#8)

HEAD `cb3637d` on `feat/lum-0119-speaker-harness`. Read-only git, nothing committed.
Owner data baseline recorded at session start: `~/.lumen/lumen.db` mode `0600`,
size `66985984`, mtime `Jul 29 18:45:43`; `dev.key` `0600`; `~/.lumen/tmp` = 128 files.

## 🔴 THE OWNER'S LIVE ENVIRONMENT IS RUNNING RIGHT NOW — LUM-0179 is armed

Verified by `ps`/`lsof` at session start, not relayed:

| PID | what |
|---|---|
| 62306 | `tauri dev` — the watcher that rebuilds and relaunches his LIVE app on any mtime change under `src-tauri/src/` |
| 62454 | desktop vite on `[::1]:1420` |
| 62249 | **his live API on `*:8787`** |
| 62214 / 62216 | dashboard `127.0.0.1:1440` / landing `127.0.0.1:1450` |

Mitigation in force this session: an **APFS clone of the whole repo** at
`…/scratchpad/clone` (`cp -c -R`, near-zero disk). Every agent was briefed to do all
editing and all `cargo` runs there and to sync back to the owner's tree only in ONE
batched pass, after reporting. This is the session-10 W43 pattern.

## Claims I was handed that are FALSE or STALE — corrected before any work started

1. **`start.sh` defaults to `PORT=8787`** — false as stated for `scripts/start.sh`, which
   contains no `PORT` at all and simply runs `pnpm dev` for the desktop app. The claim is
   true of a *different* file: the LUM-0161 listening harness at
   `…/scratchpad/harness/start.sh:10` (`PORT="${1:-8787}"`) with `serve.mjs:18` matching.
   **Fixed and proven** — see below.
2. **`recap_builtin_manifest.json` is under `apps/desktop/src-tauri/prompts/`** — false.
   It is at `apps/desktop/meeting-intelligence/recap_builtin_manifest.json`,
   `include_str!`'d by `db/summary_custom_template.rs:79` and `ipc/recap_summary.rs:49`.
   The `"Verbatim evidence"` required section is real and sits at lines ~406-414. Path
   corrected in the W54 brief before dispatch.
3. **"LUM-0146 shipped while its ticket said Todo"** — stale. The ticket
   (`desktop-quality/LUM-0146-…md:3,9`) now reads `**Status:** In Progress` with
   `**Landed:** 510e286 … not merged to main`. The process defect it describes was already
   corrected; the *substance* (it moves on-screen Unknown lines from 73/88 to 82/97–89/106)
   is what W53 is measuring.
4. **`relay.rs` has zero uplink instrumentation** — false. `relay.rs:469/522/529/533` do call
   `record_uplink_backlog_ms` / `_send_blocked_ms` / `_wire`. What relay genuinely lacks is
   `record_uplink_iteration` + `close_iteration`. The **true** blind spots are
   `speechmatics.rs` and `elevenlabs.rs`, which have **zero** `record_uplink_*` calls —
   verified by `grep -rn record_uplink apps/desktop/src-tauri/src/`.

Verified as stated: `record_uplink_iteration` (`live_transcript_buffer.rs:550`) has exactly
one caller (`soniox.rs:705`); `close_iteration` (`live_common.rs:272`) has exactly one caller
(`soniox.rs:695`); `validate_builtin_recap_output` is still gated behind
`if let Some(contract)` at `assemblyai_gateway_recap.rs:1560-1561` (LUM-0167 unfixed);
`assemblyai_gateway_recap.rs:797` classifies on `error.contains("no supported content")`
while LUM-0172's own error strings at `:1528`/`:1536` contain that substring;
`capture_failure.rs:70` defines `CODE_NO_SPEECH_DETECTED`.

## ✅ FIXED AND PROVEN THIS SESSION (orchestrator's own work)

**The LUM-0161 listening-pass runbook pointed the owner at his own live API port.**
`harness/start.sh:10` defaulted to `8787` and `serve.mjs:18` matched; the W37 runbook said
`./start.sh` then *"open http://127.0.0.1:8787"*. `set -euo pipefail` means the harness would
have died on `EADDRINUSE` rather than stealing the port — so this was a broken instruction,
not a second port seizure — but it pointed him at the wrong server either way.

Both defaults are now **8861** (QA range 8850–8899 only), with the reason written into the
source so it cannot be re-derived away, and
`docs/project/handoffs/session8/W37-lum0161-truth-harness.md:16-31` now says
`./start.sh 8861` with a correction note preserving the original text.

**Evidence tier: native run, not a doc edit.** Started the harness on 8861, blinding verifier
passed (it refuses to serve if it fails), `curl` returned **`http_code=200`**, listener was
PID 64801 on `127.0.0.1:8861`, the owner's 8787 was **still PID 62249 throughout**, and 8861
released cleanly on stop. `node --check serve.mjs` and `bash -n start.sh` both clean.

Sweep of the rest of `docs/` for `127.0.0.1:8787` found only legitimate references that
*describe* the owner's own API in setup guides. Nothing else instructs an agent to bind it.

### And the pass itself is intact and genuinely blinded — I checked rather than trusting the gate

The harness survived the scratchpad: **88 items, 88 clip files**. Blinding verified two ways.
`verify-blinding.mjs:30-37` refuses to serve if any of `_engine_speaker_id`,
`_engine_speaker_name`, `_engine_speaker_label`, `_engine_match_source` reach the served file —
and independently, the key sets differ exactly as they should:

- **served** `data/public/items.json`: `item_id, meeting, meeting_id, text, row_start_ms,
  row_end_ms, row_dur_ms, clip_file, clip_start_ms, clip_end_ms, focus_offset_ms,
  focus_end_offset_ms, order, peaks`
- **truth** `data/items.json` additionally has `segment_id, stratum, repeat_of,
  _engine_speaker_id, _engine_speaker_label, _engine_speaker_name, _engine_match_source`

The only `speaker_id` occurrences in the served file (7) are the **roster** — the answer
*options*, i.e. the meetings' real participants (4 in `a6ee2513`, 3 in `0e2e0bee`), which is
what the UI must show. Not a leak.

**Consequence: core feature 4's blocking measurement is now runnable safely.** It costs the
owner ~35–45 minutes and nothing else can substitute for it (WhisperX/MFA are pyannote-based —
the same architecture as the mechanism under test — and the `manual_*` corpus is the engine's
own output byte-for-byte, so it cannot falsify the engine).

## Workstreams dispatched

| id | agent | question |
|---|---|---|
| W50 | realtime-audio-engineer | instrument `speechmatics.rs` + `elevenlabs.rs` (zero `record_uplink_*` today) and `relay.rs`'s missing iteration gap; then measure lag per hop, per vendor, uncensored |
| W51 | speaker-identity-engineer | **SPEAKER DETECTION LATENCY — never measured.** Define it, instrument it, measure the distribution on the owner's real meetings |
| W52 | staff-engineer | a zero-line session persists nothing (`transcript_document.rs:535` → `db/mod.rs:6400-6403` → DELETE `:1024-1037`); and `capture-failures.json` writes the FALSE cause `no_speech_detected` for uplink stalls |
| W53 | speaker-identity-engineer | is LUM-0161 **demotion** shippable independently of the blocked abstention half? Measure; report (a) repaired (b) attributed (c) fraction CORRECT |
| W54 | staff-engineer | LUM-0173 manifest "Verbatim evidence" vs the pin test; LUM-0172 misclassification wasting the one paid repair; LUM-0172's predicate satisfiable by `[1]` or `999999.0`; LUM-0167 |

Every brief carried: the live-watcher warning, the clone path, ports 8850–8899 only,
never write `~/.lumen`, no git state-changing commands, read `test result:` not exit codes,
report (a)/(b)/(c) for any attribution change, and "your return value may never be read —
persist as you go".

# Meeting clips & shareable moments — requirements (LUM-0047)

**Date:** 2026-07-25 · **Status:** Proposed (In Review) · **Owner ticket:** LUM-0047
**Related:** LUM-0031 (competitive synthesis), LUM-0053 (annotations — highlights are the clip
source), LUM-0034 (desktop surfaces), `apps/desktop/src-tauri/src/audio/wav_slice.rs`

## Decision in one paragraph

A clip is **not a new entity** — it is a *rendering* of a LUM-0053 highlight annotation (anchor →
timestamp range → text + audio slice). Phase **C1 ships local-only sharing**: "Copy moment" (quoted
text + timestamp) and "Export clip" (WAV slice + transcript excerpt), built on the already-shipped
`extract_wav_range_ms` and audited through the existing `export_log`. Phase **C2 (cloud share
links) is deliberately deferred** — the ticket's own precondition ("only after … retention,
permissions, and export surfaces are robust") is not yet met, and link-sharing needs signed URLs,
expiry, revocation, and abuse handling — a separate owner-reviewed cloud surface. This keeps the
privacy wedge intact: Fathom/tl;dv clips live on their cloud; Lumen's first clips never leave the
device without an explicit file export.

## Borrow / adapt / reject (vs. Fathom / tl;dv per LUM-0031)

| Competitor pattern | Verdict | Rationale |
|---|---|---|
| One-click highlight → clip | **Borrow** | Maps 1:1 onto LUM-0053 highlights; zero new data model. |
| Cloud clip pages + share links | **Defer (C2)** | Needs retention/permissions/revocation infra Lumen doesn't have yet; owner-gated new cloud surface (cost + abuse + privacy review). |
| Auto-generated "best moments" AI reels | **Reject** | Wedge dilution; recap + citations already serve "what mattered"; reels invite hallucinated emphasis. |
| Video clips | **Reject (for now)** | Lumen captures audio, not meeting video — honest scope is audio + text. |

## C1 requirements (local clips)

1. **Copy moment** — from a transcript selection or an existing highlight: copies quoted text +
   speaker + `[MM:SS-MM:SS]` citation + meeting title. Pure frontend; no new backend.
2. **Export clip** — for a highlight annotation: decrypt the session recording (explicit user
   action), slice via `extract_wav_range_ms` with ±2 s padding (clamped to capture bounds), write
   `<meeting>-<range>.wav` + optional `.md` transcript excerpt beside it, record an `export_log`
   row. Requires extending the `export_log.kind` CHECK to include `'clip'` (local schema change,
   additive) and reusing the existing save-dialog + reveal-in-folder flow of transcript exports.
3. Clip bounds snap to segment boundaries by default (anchor → segment start/end ms), with the
   citation range as the tighter option — no free-hand waveform trimming in C1.
4. A deleted/tombstoned highlight does not delete an already-exported file (files are the user's),
   but the `export_log` row keeps the audit trail; hard-deleting the meeting purges the log row
   (per LUM-0116's sweep, which already covers `export_log`).

## Privacy / security / cost review

- Recordings are **encrypted at rest**; clip export is a deliberate decrypt-to-file act by the
  user, identical in kind to the existing recording/transcript export paths — plaintext output is
  the point of an export. No silent decryption; no background clip generation.
- **No cloud egress in C1.** No new vendor, no billing/margin change, no new API surface. The
  highlight annotations themselves sync via LUM-0053's OCC channel (text + anchors only — never
  audio).
- C2 preconditions (explicitly owner-gated): retention policy for shared objects, permission
  model (who can open a link), revocation + expiry, storage cost review through
  `packages/billing-core`.

## Named surfaces (C1)

- **Desktop**: transcript selection menu + highlight rail action ("Copy moment" / "Export clip…");
  `ipc/` export command mirroring the existing transcript-export command (decrypt → slice →
  save-dialog → `export_log`); `db/mod.rs` `export_log` kind extension + drift-guard test update.
- **Dashboard / landing / API**: none in C1 (landing copy may mention local clips once shipped).

## Verification plan

- Unit: slice-bounds math (citation range → padded/clamped ms range → `extract_wav_range_ms`
  output length), `export_log` row shape with `kind='clip'`, schema-guard test update.
- Manual smoke: create a highlight, export the clip, play the WAV, confirm the excerpt text and
  the `export_log` row; delete the meeting and confirm the log row purges (LUM-0116 sweep).

## Follow-ups

- C1 implementation ticket when prioritized (this doc is its requirements input; explicitly does
  not block the current redesign ships).
- C2 (share links) requires an owner decision on the retention/permission model before any design
  work starts.

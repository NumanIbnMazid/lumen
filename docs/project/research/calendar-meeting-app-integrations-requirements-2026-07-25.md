# Calendar & meeting-app integrations — requirements (LUM-0035)

**Date:** 2026-07-25 · **Status:** Proposed (In Review) · **Owner ticket:** LUM-0035
**Related:** LUM-0108 (mute privacy sync — the mute-reflection leg), LUM-0046 (integration
settings precedent), LUM-0036 (mobile companion consumes the same metadata)

## Decision in one paragraph

Calendar awareness ships **local-first and OAuth-free**: **C1** reads calendars via macOS
EventKit (covers Google/Microsoft/iCloud accounts the user already added to macOS Calendar) plus
a universal **ICS subscription URL** fallback (works on every platform, read-only, zero server
involvement) — enough for "meeting starting — record?" notifications and titling sessions with
event metadata. **C2** (direct Google Calendar / Microsoft Graph OAuth) is deferred and
owner-gated: it requires a Lumen-owned OAuth app, Google's restricted-scope verification, and
cloud token custody — real cost and a privacy posture change, justified only if Windows demand
proves out (Windows has no EventKit equivalent). Meeting-app integration stays **bot-free**:
detect the active meeting app, deep-link to join, and *document* mute reflection honestly —
actual mute control/actuation belongs to LUM-0108 and is not promised here. Bot-join services
(Recall.ai-style) are rejected outright; they are the category Lumen exists to oppose.

## Calendar integration (borrow / adapt / reject)

| Option | Verdict | Rationale |
|---|---|---|
| macOS EventKit (local calendar store) | **Adopt (C1)** | One OS permission prompt; covers Google/MS/iCloud accounts already on the Mac; offline; no tokens to custody. |
| ICS subscription URL (user pastes secret address) | **Adopt (C1)** | Universal (incl. Windows), read-only, revocable by regenerating the URL; polled locally; zero server involvement. |
| Google Calendar API / Microsoft Graph OAuth | **Defer (C2, owner-gated)** | Needs Lumen OAuth app + Google restricted-scope audit + token custody + revocation UX. Do only when Windows usage justifies it. |
| Writing to calendars (create events, drop recap links) | **Reject (for now)** | Write scopes escalate the audit burden massively for marginal value; recap links have no cloud home yet (LUM-0047 C2). |

**C1 behaviors:** upcoming-meeting notification with one-tap "Record now"; session pre-titled
from the event (title/time/attendee names); attendee names offered as *local* speaker-name
suggestions in the correction UI (never auto-applied — suggestion only, keeps voiceprint
integrity). All metadata stays on device; it may ride existing content-plane sync as part of the
meeting row (no new server readability).

## Meeting-app capabilities (documented honestly)

| App | Join/deep-link | Detect running | Mute reflection |
|---|---|---|---|
| Zoom | `zoommtg://` deep link from event URL | Process/window detection | No public local API for a third party to read/set mute reliably; SDK route means becoming a Zoom app (ToS + review) — **defer to LUM-0108 evidence** |
| Google Meet | Browser URL from event | Browser-tab detection is fragile — best-effort only | None available to desktop third parties — **document as not possible** |
| Teams | `msteams:` deep link | Process detection | Graph/comms APIs are cloud-side and org-permissioned; no local mute API — **document as not possible** |

Consequence: the settings UI promises *detection + join links + recording prompts*, never mute
control. LUM-0108 (blocked, needs live repro) owns any future mute-sync behavior; this doc's
platform table is its input.

## Permission & settings flows

- Integrations pane (shared with LUM-0046): calendar source picker (EventKit grant / ICS URL
  field), per-source enable, notification lead-time, and a visible "what Lumen can see" summary.
- Revocation: EventKit → OS Settings deep link; ICS → clear URL (and advise regenerating it);
  every source removable in one click (ticket non-goal: no integration without revocation UX).

## Privacy / security / cost review

- C1: no new server surface, no tokens, no billing change; ICS URLs are secrets → keychain, never
  synced, never logged. Event metadata is processed locally; attendee names never leave the
  device except inside the user's own encrypted-content sync.
- C2 (if ever): OAuth app ownership, restricted-scope audit, token refresh custody — a separate
  security review + cost line before any design work.

## Named surfaces

- **Desktop**: EventKit bridge (Rust, macOS-gated) + ICS poller (reqwest, background, offline-
  tolerant); notification scheduling; session pre-title hook at recording start; Integrations
  pane sections. **Dashboard/API/contracts**: none in C1. **Landing**: "works with your calendar,
  without handing us your calendar" copy once shipped.

## Verification plan

- Unit: ICS parse → next-meeting computation (fixtures incl. recurring events + timezones);
  notification lead-time math; pre-title mapping; suggestion list never auto-applies.
- Manual smoke: subscribe a test ICS, receive the prompt, start recording, confirm pre-title +
  local attendee suggestions; revoke and confirm silence.

## Follow-ups

- C1 implementation ticket when prioritized. C2 OAuth ticket only on owner go. Mute-sync stays
  with LUM-0108 (this doc contributes the per-platform capability table).

# LUM-0236 — Record fails with an unactionable "UNEXPECTED"

**Status:** Todo
**Track:** desktop-quality
**Priority:** P2
**Type:** bug
**Owner:** Unassigned
**Created:** 2026-08-20
**Updated:** 2026-08-20
**Related:** LUM-0230

## What happens

On a signed-out desktop session, pressing **Start recording** fails and the reader is shown:

```
An unexpected problem occurred. Try again. If it keeps happening, use Copy details
below when reporting the issue.

Lumen issue report (safe to share)
Time: 2026-08-19T22:18:07.131Z
Reference: <uuid>
Code: UNEXPECTED
Unexpected error while completing the action.
```

Observed in the **native interactive** lane on a debug replay build, on a fresh disposable data
root, with local isolation verified by `lsof` (the process held only the replay root's `lumen.db`,
never the normal one).

## Why it matters

The top-right of the same window reads **Sign in**, and recording needs an authenticated account
for managed vendor routing and entitlement. So the likely cause is visible on screen — and the
error says none of it.

`Code: UNEXPECTED` with "Unexpected error while completing the action" tells the reader nothing
they can act on. A person hitting this has no way to know that signing in would fix it, and the
copyable report carries no cause either, so it does not help whoever receives it. The app log
(`lumen.log`) records nothing at all for this failure — the whole event is client-side.

## Scope

- A failure to start recording names its cause. Not signed in, no entitlement, no microphone
  permission, and vendor unreachable are different problems and should read differently.
- The copyable issue report carries the typed cause, not just `UNEXPECTED`.
- The backend logs the failure, so the log is not silent on an error the user was shown.

## Out of scope

- Changing what recording requires. If sign-in is genuinely required, say so; do not remove it.

## Acceptance

- Attempting to record while signed out produces a message naming sign-in as the cause and
  offering the sign-in action.
- Each distinct precondition failure produces a distinct, typed code, and the log carries it.
- `UNEXPECTED` is reserved for genuinely unclassified failures.

## How it was found

Native interactive lane, `docs/guides/11-LIVE-DESKTOP-TESTING.md`. Reproduce by launching the
replay build without an authenticated session and pressing Start recording.

## A second defect on the same surface: the error blocks the app

Observed on the next launch, native interactive lane:

- **It renders without its panel.** The heading, body, `Details` disclosure and buttons draw
  directly over the page content behind them — no backdrop, no card, overlapping text. The
  screenshot reads as two interfaces on top of each other.
- **It does not dismiss.** Neither the banner's `×` nor the dialog's own `Copy details` / `OK`
  controls cleared it across repeated attempts, and the app stayed unusable behind it — a click on
  the sidebar's Settings never reached Settings.
- **It survives a relaunch onto a brand-new data root.** The same report reappeared with a byte-
  identical `Time: 2026-08-19T22:18:07.131Z` and the same `Reference` uuid on a fresh
  `LUMEN_TEST_DATA_DIR`. So it is persisted in webview storage keyed by origin
  (`http://localhost:1420`), not in the app database — which means a disposable data root does not
  clear it, and in a packaged build it would follow the user across restarts.

Taken together: a user who hits one unexplained failure is left with an undismissable overlay that
covers the app, survives restarting, and names no cause.

## Extra acceptance for the above

- The error surface renders as a contained dialog with its own backdrop, never drawn over page
  content.
- Its dismiss controls work, and `Escape` closes it.
- It does not outlive the session that produced it, and never reappears on a fresh data root.

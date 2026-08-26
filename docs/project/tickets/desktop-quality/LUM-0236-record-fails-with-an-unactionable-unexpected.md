# LUM-0236 — Record fails with an unactionable "UNEXPECTED"

**Status:** In Progress
**Track:** desktop-quality
**Priority:** P2
**Type:** bug
**Owner:** Unassigned
**Created:** 2026-08-20
**Updated:** 2026-08-21
**Issue:** #293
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

## Correction, and what is actually established (2026-08-20)

**A claim in the investigation of this ticket was wrong and is withdrawn.** It was reported that
`themes.css` has 16 theme blocks with `--lumen-glass-fill-strong` missing from 10 and
`--lumen-glass-border-strong` / `--lumen-glass-shadow-strong` missing from 12. That came from
splitting the file on every `:root` selector, which counts the `data-glass` and `data-accent`
blocks — which legitimately override only a few tokens each — as if they were themes.

There are **four** themes (`midnight`, `eclipse`, `daybreak`, `aurora`, per `ThemeKey` in
`documentTheme.ts`), and **all four define all three tokens**, each derived from its own palette.
`themes.css` was correctly left untouched.

### What was fixed anyway, and why it stands on its own

The panel styled its background, border and shadow from those tokens with **no fallbacks**, while
the scrim directly above it already had one. An undefined custom property invalidates the whole
declaration. For this surface that is not hypothetical: the global handler is installed at boot and
can fire **before stylesheets finish loading**, which is exactly when a legible error matters most.
Every `var()` in the panel subtree now carries a literal fallback (commit `4a117587`), with five
regression tests.

### Dismissal — not a code defect

The close, backdrop and `Escape` paths were read and exercised, in jsdom and in a real Chromium
via Playwright, in both themes: a real pointer click on **OK** closes the dialog. The observed
non-dismissal is best explained by an invisible panel — no visible edges to aim at, and a
legitimate full-screen click-catching backdrop around it. Fixing the rendering fixes the practical
symptom.

### Still unexplained, and worth saying so

**Why the panel rendered invisible in that session is not established.** The tokens were defined,
and the page behind it was fully styled — so "stylesheets had not loaded" does not obviously fit
what was seen. The scrim did not appear to render either, though it has a fallback. No write path
was found that would explain the report reappearing on a fresh data root with a byte-identical
timestamp and reference.

The fallbacks make the surface robust regardless, but **the root cause of the original observation
remains open**, and this ticket should not be closed on the strength of the hardening alone.

## Second correction: the observations were of a different app instance (2026-08-20)

**Withdrawn: "renders without its panel", "does not dismiss", and "survives a relaunch onto a
brand-new data root".** All three were observed in a window belonging to
`/Applications/Lumen.app` — the **installed** build — not the dev replay instance under test.

How it was established: with a replay instance running as pid 27813 and its isolation confirmed by
`lsof`, `ps` showed `/Applications/Lumen.app/Contents/MacOS/lumen` also running as pid 16754. The
two share the bundle id `app.lumen.desktop`, so activating by process id does not guarantee the
*screenshot* captures the intended one. Meanwhile Vite was serving the corrected source (7 fallback
literals present), so the unstyled render could not have come from the code under test.

That also explains the byte-identical `Time: 2026-08-19T22:18:07.131Z` and `Reference` across what
looked like fresh launches: it was one long-running instance holding one old error, never a
persistence bug. **There is no origin-scoped persistence defect.** The earlier "Extra acceptance"
items derived from it are withdrawn.

### What survives, and it is the original report

**Start recording fails with an unactionable `UNEXPECTED`.** That was observed on the replay
instance itself, with `lumen.log` silent. It stands, and so does the scope above: distinguish not
signed in, no entitlement, no microphone permission, and vendor unreachable, and log the cause.

The fallback hardening (commit `4a117587`) also stands on its own reasoning — the global handler is
installed at boot and can fire before stylesheets load — but it is **not** evidenced by anything in
this ticket, and no rendering defect in the current source has been demonstrated.

### The operational lesson, now in the runbook

Two Lumen instances sharing a bundle id cannot be told apart by activation alone. **Identify the
window by its content before trusting a screenshot** — or have the operator quit the installed app
for the duration, which is the only reliable separation. This mis-attribution happened twice in one
session before it was caught.

## Final position: none of these observations is safely attributable (2026-08-20)

After two corrections in opposite directions, the honest conclusion is that **no observation in
this ticket can be assigned to a specific app instance**, and the ticket should be treated as
unverified until it is re-run under conditions that make attribution possible.

### Why attribution failed, established with evidence

Two Lumen instances were running: a dev replay build and `/Applications/Lumen.app`. Every method
tried to tell their windows apart failed:

| method | result |
| --- | --- |
| bundle id activation | both are `app.lumen.desktop` |
| activation **by process id** | succeeded — `System Events` confirmed the replay pid was frontmost |
| window **name** | both `Lumen` |
| window **position and size** | **identical** — both `(0, 33)`, `1512 x 898` |
| screenshot content | indistinguishable; both show the same cloud-synced session list |

So the replay instance was frontmost by every check available, and the visible window still showed
an error stamped `2026-08-19T22:18:07.131Z` on a **freshly created** data root.

### The persistence theory is also disproved

`~/Library/WebKit/` holds `app.lumen.desktop`, `app.lumen.desktop.currentreplay` and
`app.lumen.desktop.currentreplay2` — webview stores outside `LUMEN_TEST_DATA_DIR`, which looked
like the mechanism. It is not: the reference uuid appears in none of them, and both replay stores
were last written **2026-07-22**, months before this session. No write path for the report exists
in the frontend either.

So there is no persistence bug, **and** no explanation for a stale error appearing in a
fresh-root instance — which means the premise (that it *was* the fresh-root instance) is the part
that should be doubted.

### What this ticket is worth as it stands

- **The `UNEXPECTED` report itself**: recorded, but attribution is uncertain for the same reason
  as everything else here. Re-run it before acting.
- **Withdrawn and staying withdrawn**: the panel-rendering, non-dismissal and persistence claims.
- **Commit `4a117587`** (fallbacks in `globalErrorHandlers.ts`) stands on its own reasoning — the
  handler is installed at boot and can fire before stylesheets load — and is **not** evidenced by
  anything here.

### How to make this ticket answerable

Quit `/Applications/Lumen.app` so exactly one instance exists, then re-run. That is the only
reliable separation, and the runbook now says so. Nothing short of it worked.

## Confirmed, cleanly attributed (2026-08-20)

Re-run with the installed app quit, so **exactly one Lumen instance existed** — the condition the
earlier corrections said was needed. Verified before acting: `ps` showed one instance; `lsof`
showed it holding only the disposable root's `lumen.db`; the frontmost process id matched it.

**The core report reproduces.** Pressing Start recording while signed out produces
`An unexpected problem occurred… Code: UNEXPECTED`, and **`lumen.log` records nothing whatsoever** —
no error, no warning, not even an attempt. The whole failure is invisible to the backend log.

So the ticket's original scope stands and is now evidenced rather than suspected:

- name the cause (not signed in / no entitlement / no microphone permission / vendor unreachable
  are different problems);
- carry that cause in the copyable report instead of `UNEXPECTED`;
- **log it** — a failure the user was shown must not leave the log silent.

## The rendering complaint is resolved — it was the older installed build

In this run the error surface rendered **correctly**: a properly styled banner with a working
dismiss control, over an unobscured page. That is the same code path that appeared unstyled and
undismissable in earlier observations, which is now explained — those were the installed
`/Applications/Lumen.app`, a build predating the current source.

**Withdrawn for good:** the panel-rendering, non-dismissal and persistence claims. The
fallbacks at commit `4a117587` remain justified on their own reasoning (the handler is installed at boot
and can fire before stylesheets load) but were never evidenced by this ticket, and nothing here
should be read as a rendering regression.

## Still open

Whether sign-in is the actual cause. The window shows **Sign in**, and managed vendor routing needs
an authenticated account — but that is inference, and the whole point of this ticket is that the
product should say so rather than leave anyone inferring. Confirm by signing in and retrying.

## The cause is confirmed, and the app already writes the right message one tab away

Settings → Transcription, on the same signed-out session that fails to record, says:

> **Managed transcription & AI** — Sign in under Cloud & sync to use live captions, recaps, and the
> AI Assistant with your Lumen plan. No API keys are required — your subscription covers vendor
> access.

and reports **`Live caption backend: None (idle)`**.

So the product **knows** why recording cannot start, states it clearly, and offers the remedy — in
a different tab. Pressing Record produces `Code: UNEXPECTED` instead, with the backend log silent.

That reduces this ticket to something small and concrete: the precondition is already modelled and
already has copy. **Record should surface the same sentence and route to Cloud & sync**, rather
than reporting an unclassified failure.

Two further facts from the same screen:

- **There is no local on-device vendor option exposed here.** `zipformer-en-v1` and
  `moonshine/en-medium_streaming` are present under `~/.lumen/models/`, but Settings offers no way
  to route live captions to them — so a signed-out desktop session cannot transcribe at all, and
  the native interactive recording matrix genuinely requires sign-in. That is a product fact, not
  an inference, and it is worth knowing before planning any offline test lane.
- `Live caption backend: None (idle)` is a precise, already-computed state. It is exactly what the
  failure message should carry.

## Revised acceptance

- Pressing Record while the live caption backend is `None (idle)` shows the Cloud & sync sentence
  and a route to that tab — not `UNEXPECTED`.
- The backend logs the refusal with its typed reason.
- `UNEXPECTED` is reserved for genuinely unclassified failures.

## Resolved: the silence is fixed; the cause is narrowed to one candidate (2026-08-20)

**The silent log had a mundane cause.** Roughly fifty lines of `start_recording`
(`ipc/recording.rs`) carried four failure paths and not one logging statement. Logging was never
broken — nobody had put a line there. Fixed at commit `d17759f6`: a request is logged when it
arrives, and a failure names which of the four steps produced it. The risky section moved into
`begin_recording` so it can be tested directly, and the test was proven to catch the defect by
removing just the new log lines and watching it fail with nothing captured.

### Two causes eliminated with evidence

- **Not a missing microphone permission.** `audio/mic.rs:86-179` opens the device on a background
  thread that reports failures only to stderr, never back to the code deciding whether recording
  started. A denied permission would therefore produce a recording *with no audio*, not a refusal.
  A throwaway probe also confirmed this machine enumerates a working default microphone.
- **Not a database or file-permission failure.** `userFacingError.ts:181-420` already classifies
  both, and either would have shown its own specific message. The generic text is itself evidence
  the failure said neither "permission" nor "database" — a real clue rather than an absence.

### The leading candidate, stated as a candidate

The debug **file-as-mic** feature arms from environment variables alone and is independent of auth
state — `sync/supabase_auth.rs:993-998`'s `sign_out()` clears the session and leaves it armed. So a
signed-out session can still try to play a fixture that may no longer exist at its path, and that
failure matches every fact of the report, including the generic wording.

This **cannot be proven** against a process that is long gone, and it is recorded as the best fit
rather than the answer.

### What is settled

A failed recording start can never be invisible again, whatever the cause. The next occurrence will
name itself in `lumen.log`, which is what this ticket was really about.

## 2026-08-21 — the attribution hazard that plagued this ticket is structurally gone

`/Applications/Lumen.app` is no longer installed (verified: no bundle in `/Applications`, no
running process). Every earlier mis-attribution here came from two indistinguishable instances;
with only the dev replay instance possible, native observations are attributable again. The
background lane (LUM-0237) adds window-id-only screenshots and pid-scoped automation, which is
the observation discipline this ticket's history demanded. Remaining scope is unchanged: the
typed, actionable message with the Cloud & sync route when the live caption backend is
`None (idle)`.

## 2026-08-21 — the refusal now routes the reader to the fix

Landed at commit `d633c51e` (worktree commit `7a363486`, review round applied in full). The trace
established that pressing Record never fails outright for a signed-out user — the consequence
flows through the already-typed `live-captions-blocked` mechanism (`reason: "not_signed_in"`,
typed and logged since commit `4a7a0b86` and commit `d17759f6`). The real gap was Pulse: both surfaces that render
the sign-in sentence (the plan notice banner and the transcript empty-state) offered no route.

Both now carry a **Go to Cloud & sync** button. Pulse has no router, so the button invokes a new
`open_cloud_sync_settings` command that raises the main window (honoring the LUM-0237
background-replay guard) and navigates it to Settings → Cloud & sync via a cross-window event
whose name is pinned by a shared constants file and tests on both sides. The route keys on the
typed reason, with the copy match kept only as an explicit fallback; a failed invoke logs
instead of leaving a silently inert button.

Verified: focused Rust (`ipc::` 98 passed single-threaded), 75 TS tests across five files (the
new wiring, predicates, both surfaces; red-proofed by stash), typecheck clean. Remaining before
Done: the live signed-out check in the WATCHED lane (the background lane deliberately skips
`set_focus`, so click-raises-window cannot be proven there), and the theming hover pass in a
real browser lane.

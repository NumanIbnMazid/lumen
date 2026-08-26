# Testing Lumen's surfaces

Which lane proves what, and where the procedure for each one lives. Applies to
any work that claims a surface behaves correctly — desktop, dashboard, landing,
or overlay.

## Name the lane, every time

The lanes answer different questions and are not interchangeable. A result that
does not name its lane is not evidence.

| Lane | What is operated | What it proves | What it does **not** prove |
| --- | --- | --- | --- |
| Native interactive | The real Tauri app, real macOS permissions, real buttons | Native window, IPC, recording lifecycle, persistence, post-meeting UI, managed routing | Another OS or device, or an untested vendor/fixture |
| Browser design QA | The real React frontend in Vite with the dev-only Tauri bridge | Layout, keyboard and focus, accessibility tree, responsive states, rendering cadence | Native IPC, macOS capture, vendor quality, persistence |
| Headless native core | The real Rust streamer, ring, acoustic tap and speaker engine under `tauri::test::mock_app()` | The production pipeline below the Record button | First-row latency, pointer navigation, permission prompts, WebView behaviour |
| Direct protocol probe | One vendor's API with sample-clock audio | Vendor protocol, partial/final timing, normalised WER/CER | The desktop mixer, local speaker engine, recording UI, persisted session |

Never shorten "the headless core passed" to "the desktop passed", and never call
a direct probe an end-to-end run.

## Procedures

- **Desktop and dashboard:** [`docs/guides/11-LIVE-DESKTOP-TESTING.md`](../../docs/guides/11-LIVE-DESKTOP-TESTING.md)
  is canonical. **Read it from disk before the first native action of a
  session** — labels, routes, replay guards and permission behaviour change, and
  a remembered UI is the failure this rule exists to prevent. It carries the
  focus/occlusion/multi-display guard, deterministic file-as-mic replay, the
  test-account and entitlement procedures, the evidence template, and cleanup.
- **Fixtures:** [`docs/project/testing/labelled-audio-fixture-registry.md`](../../docs/project/testing/labelled-audio-fixture-registry.md)
  is the catalogue and the provenance boundary.

## Keep them true

The runbook and the app change together. When a change alters a user flow, a
control label, an accessible name, a route, a permission prompt, a replay guard,
or what a surface shows, **update the runbook in the same change** — the way a
schema change carries its migration.

That includes surfaces that are *added*, not only ones that move. A new live
surface an operator would not think to check is exactly the gap that lets a
regression through: the main-window captions pane shipped claiming to be
listening after the backend had refused the stream, and nothing in the runbook
told anyone to look.

## Non-negotiable while operating any surface

These restate the runbook's boundary because they are the ones that cost
something real when skipped.

- Registered fixtures and synthetic data only. Never a private recording,
  transcript, meeting title, participant identity, or the normal application
  database.
- Never bypass authentication, entitlements, quota, macOS permissions, vendor
  routing, or release-build guards. A denied permission is a result, not an
  obstacle. **Credentials are entered by the owner, never by an agent.**
- Do not stop, kill, or reconfigure a process you did not start. Inspect and
  reuse a healthy owner process, or record the blocker.
- A fresh disposable data root for every scored replay, so test voices cannot
  enter a human voice library and human voices cannot contaminate a benchmark.
- Screenshot the window you mean, by its own window id. A whole-screen or
  region capture on a machine somebody is working on will pick up their content.
- Automation yields to a person. If the machine is in use, stop issuing input at
  the first pointer, keystroke or app switch, and reacquire state from scratch
  before resuming. Verify the intended window is frontmost *immediately* before
  each action — a click aimed at Lumen has landed in the the user's chat window
  because focus moved between the observation and the click.

## An agent driving the app

Prefer, in order: a dedicated MCP for the surface; the browser tools for a web
surface; accessibility-API automation scoped to one process id; screen
coordinates last. Coordinate clicks are the only option that can act on the
wrong window, and they are the one to reach for last.

`scripts/agents/native-lane/ax-press.swift` (AXPress resolved from the target
pid's own accessibility tree) is the implementation of the pid-scoped rank for
the desktop app, paired with window-id-only screenshots — see the background
lane in `docs/guides/11-LIVE-DESKTOP-TESTING.md` Part I §3a and Part III §1
(LUM-0237).

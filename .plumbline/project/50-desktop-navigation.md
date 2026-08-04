# Operating the real desktop app

> Lane definitions, the dashboard, and the shared non-negotiables now live in
> [`60-surface-testing.md`](./60-surface-testing.md). This file is the
> desktop-specific detail.

Applies whenever work requires driving Lumen's actual desktop application or the
admin dashboard — starting a recording, clicking through a session, checking a
live surface, reproducing a report against the real UI. It does not apply to
unit tests, headless harnesses, or the browser design-QA lane on its own.

## The runbook is the procedure

[`docs/guides/11-LIVE-DESKTOP-TESTING.md`](../../docs/guides/11-LIVE-DESKTOP-TESTING.md)
is the canonical operator guide. **Read it from disk before the first native
action of a session**, not from memory of a previous one — labels, routes,
replay guards and permission behaviour change.

It carries what cannot be re-derived at the keyboard:

- which execution lane proves what, and the claims each lane does *not* support;
- the focus, occlusion and multi-display guard to run before every click, and
  the rule that automation yields the moment a person touches the machine;
- deterministic file-as-mic replay, which drives the real app from registered
  labelled audio with no microphone and no room audio;
- the test-account, entitlement, bonus-grant and vendor-routing procedures;
- the evidence template, the privacy boundary, and cleanup.

## Keep it true

The runbook and the app change together. When a change alters a user flow, a
control label, an accessible name, a route, a permission prompt, a replay guard,
or what a surface shows, **update the runbook in the same change** — the same
way a schema change carries its migration. An operator following a remembered UI
is the failure this rule exists to prevent.

That includes surfaces that are added, not only ones that move: a new live
surface an operator would not think to check is exactly the gap that lets a
regression through.

## Non-negotiable while operating the app

These restate the runbook's boundary because they are the ones that cost
something real when skipped:

- Registered fixtures and synthetic data only. Never a private recording,
  transcript, meeting title, participant identity, or the normal application
  database.
- Never bypass authentication, entitlements, quota, macOS permissions, vendor
  routing, or release-build guards. A denied permission is a result, not an
  obstacle. Credentials are entered by the owner, never by an agent.
- Do not stop, kill, or reconfigure a process you did not start. Inspect and
  reuse a healthy owner process, or record the blocker.
- A fresh disposable data root for every scored replay, so test voices cannot
  enter a human voice library and human voices cannot contaminate a benchmark.
- Screenshot only what you need, of the window you mean. A whole-screen or
  whole-region capture on a machine somebody is working on will pick up their
  content — capture the target window by its own window id instead.
- Name the lane in every result. "The headless core passed" is never "the
  desktop passed", and a direct vendor probe is never an end-to-end run.

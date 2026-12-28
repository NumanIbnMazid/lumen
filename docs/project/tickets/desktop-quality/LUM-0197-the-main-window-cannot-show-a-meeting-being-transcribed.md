# LUM-0197 — The main window cannot show a meeting being transcribed

**Status:** In Review
**Track:** desktop-quality
**Priority:** P1
**Owner:** Unassigned
**Created:** 2026-07-31
**Updated:** 2026-09-26
**Issue:** #258
**Landed:** commit 62902f4fa07850fa21586890eb713f1308151844, commit a23cd5dfe359dd1e1b77232fabe206e8f9096a6f, commit 369a0cc345068038cb533cfbe61af9d4b0a5da46, commit 7c4e8fe5451636421465c090f1f2572de351aa07, commit 97a2dcdff9143045c0cebbc17705eb2218341202, commit 04309c87892524d8cc9c81e0674994855e789986
**Related:** LUM-0196 (caption hint), LUM-0191 (live caption reflow), LUM-0174 (Pulse plan notice)

## Problem

While a meeting is recording, the main window shows a timer and an "Open live" link and nothing
else. There are **zero** caption nodes in the document. Every word of the live transcript lives in
the separate Pulse window, so if Pulse is closed, minimised behind something, or simply never
noticed, there is no way to watch a meeting being transcribed without starting a hunt for another
window.

Confirmed by inspecting the running app during a live recording: the main window at `/` contains no
transcript or caption element at all.

The owner's decision, recorded here because it is a product judgement rather than a defect
diagnosis: **the main window should be able to show live captions, and the section should stay
collapsed by default.** Collapsed keeps the landing surface calm and preserves Pulse as the
dedicated always-on view; being able to expand it means the main window is never a dead end.

## Goals

- A user recording a meeting can read their live transcript in the main window.
- The section is collapsed by default, so nothing about the current landing surface changes for
  someone who does not want it.
- Expanding costs one obvious click and the state is remembered for the session.

## Non-goals

- Changing Pulse, its default collapsed captions pane (LUM-0196), or the "Open live" affordance.
- Making the main window a replacement for Pulse.
- Persisting the expanded state across app restarts.

## Scope

`apps/desktop/src/pages/Home.tsx`, reusing the existing `LiveTranscript` component. Out of scope:
the Pulse window and the transcript components themselves.

## Acceptance criteria

1. While recording, the main window offers a live captions section.
2. It is collapsed by default; the landing surface is otherwise unchanged.
3. Expanded, it renders the live transcript for the active meeting and follows the live tail.
4. It is absent when nothing is recording.
5. A regression test covers the collapsed default and the recording-only presence.

## Verification

- `pnpm --filter @lumen/desktop test`
- `pnpm verify`
- Observation in the running app during a live simulated session

## Risks / edge cases

- Two live transcript surfaces subscribe to the same meeting when Pulse is also open. The shared
  transcript store already refcounts subscribers and serves one snapshot and one poll for all of
  them, so this adds a consumer rather than a second data path.
- Rendering the transcript while collapsed would pay the cost for no benefit; it must not mount
  until expanded.

## Notes / updates

- 2026-07-31 — Opened after the owner reviewed the observation from the LUM-0191 UI pass and chose
  "show live captions, keep collapsed by default".
- 2026-07-31 — Verified in the real native app, not only in the browser lane: a guarded file-as-mic
  replay on a disposable data root, streaming a 105 s four-speaker labelled fixture. The collapsed
  bar, the recording-only presence, and the expanded pane all behaved as specified.

  The same run found a defect this ticket introduced. The backend refused the stream
  (`subscription_inactive`, returned at second zero), and for the whole meeting the expanded pane
  said **"Listening… First words appear after ~2 s of speech"** while Pulse, two windows away in the
  same app, correctly said *"Captions off — Live captions need an active Lumen plan…"*. Reusing
  `LiveTranscript` brought its optimistic empty state along with it — the same class of defect as
  LUM-0174, on a new surface. Fixed: the header reads **Captions off · Why** and the pane shows the
  reason instead of mounting a transcript that will never receive a word. Both regression tests fail
  against the version that shipped an hour earlier.

  Also observed in that run: bounded stop at 3 s, one persisted meeting of 238.4 s, and **zero**
  transcript segments — the honest empty state, with no invented transcript.

## 2026-08-12 — the owner tested the shipped product, and this is what changed

The owner ran the real desktop app and reported five symptoms. Work landed the same day, verified in
the native interactive lane and by red-before/green-after tests. Commits on
`feat/phase1-app-hardening`:

- `62902f4` a brief speaker gets their own name
- `a23cd5d` live captions open themselves while recording
- `369a0cc` a speaker's name is never taken away once shown
- `7c4e8fe` a merge keeps the speaker with more evidence, not the earlier one
- `97a2dcd` a long same-speaker paragraph has room to breathe
- `04309c8` a name survives the merge that takes its cluster away

Measured in the native lane on the registered AMI clip: **the live-caption lag is the vendor, not
Lumen** — every final took 4.8–5.6 s at Soniox against a 0.0–0.1 s Lumen uplink, 13 of 13.

## Board sync — 2026-09-26

In Review: Owner tested this exact symptom on the shipped app on 2026-08-12 and 6 named commits fixed it

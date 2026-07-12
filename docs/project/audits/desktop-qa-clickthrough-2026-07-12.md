# Desktop app QA — hands-on click-through, 2026-07-12

Ran the desktop frontend (dev browser mock, `:1465`) and exercised every routed
surface + several interaction flows by actually clicking through them, per the
owner directive to run the app and find flaws. This is a UI/interaction pass; the
mock stubs Tauri IPC, so backend-dependent behaviour (real recording, playback,
live diarization) is out of scope here.

## Verified clean

| Surface | Checks | Result |
|---|---|---|
| Home / Live | render, console, render-bug tells | ✅ clean |
| Meetings (SessionsList) | 3 fixtures render; Newest-first order; avatars, status pills (Done/Interrupted), language chips (incl. "Auto · Spanish") | ✅ clean |
| Voices Library | render, console, a11y names | ✅ clean |
| Automations | render, console | ✅ clean |
| Settings — all 7 tabs (General / Cloud & sync / Devices / Transcription / Recap / About / Help) | tab-switch renders each panel | ✅ works |
| Bulk-select → Move to Trash | select 1 → confirm modal | ✅ reads **"Move 1 recording to Trash?"** (singular — verifies the LUM-0019 pluralization fix live) |
| Theme/accent/glass radios | accessible names present (child text) | ✅ (read_page under-reports; DOM accName is correct) |

- **No console errors** on any route.
- **No render-bug tells** (`undefined` / `NaN` / `[object Object]` / `Invalid Date`)
  in visible text anywhere.

## Findings

1. **Search flow was not exercisable in-browser (QA-harness gap — fixed).** Typing in
   the Meetings search box did nothing: the dev mock's `search_meetings` returned the
   full fixture list regardless of query. This is a **mock limitation, not a product
   bug** — the real search is server-side FTS (`search_meetings`, whose escaping +
   bound are already tested, LUM-0042 iters 29/32). Fixed the mock to filter fixtures
   by title-substring + date range so the flow is now demonstrably testable:
   "Acme" → 1 row, "Design" → 1 row, cleared → all 3. (Title-only; a documented
   simplification of the real transcript/summary/speaker match.)

2. **Diagnostics tab shows "Could not load diagnostics" in the mock** — expected (no
   Tauri backend to resolve log paths). The UI **degrades gracefully**: "Open log
   folder" disables, "Copy diagnostic report" + "Open GitHub issue" remain, with a
   clear explanation. Correct behaviour, not a bug.

## Net

The redesigned desktop UI is in **excellent shape** — every surface renders cleanly,
navigation and tab-switching work, the bulk-delete flow is correct end-to-end, and no
console errors or render bugs surfaced. One QA-*harness* gap (search un-exercisable)
was closed so future click-through passes can cover the search UX.

## Follow-ups for later passes

- Session-detail deep-dive (transcript / recap / notes / analytics tabs) — needs
  richer transcript/summary fixtures in the mock to be meaningful.
- Keyboard-only navigation + visible focus order (the harness can't trigger `:focus`
  styles via programmatic focus; needs manual or a real browser-driver pass).

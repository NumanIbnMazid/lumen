# Summary, template, and Assistant live QA

**Date:** 2026-07-19
**Ticket:** LUM-0114
**Branch:** `feat/lum-0114-summary-template-assistant-redesign`
**Environment:** owner MacBook, native Tauri debug app and Vite browser harness using the same React surfaces

## Decision

The redesigned recap, template, and Assistant workflows pass the owner-machine
visual, interaction, responsive, theme, keyboard, zoom, and reduced-motion gate.
No horizontal document overflow was present at the supported 768 px narrow desktop
width in any theme. A 375 px stress pass remained bounded to the viewport; Lumen is a
desktop product, so 768 px is the supported compact-window evidence.

The baseline before state and identified failures are recorded in
[`summary-template-assistant-baseline-2026-07-19.md`](./summary-template-assistant-baseline-2026-07-19.md).
The images below are after-state evidence captured from the running implementation.

## Verification matrix

| Area                    | Scenario                                                                                                          | Result | Evidence                                                                                                                               |
| ----------------------- | ----------------------------------------------------------------------------------------------------------------- | ------ | -------------------------------------------------------------------------------------------------------------------------------------- |
| Recap                   | Existing populated recap, evidence toggle, copy, tune controls                                                    | Pass   | Native and browser dogfood                                                                                                             |
| Regeneration            | Generate while preserving current recap; compare new/previous; keep, restore, and merge selected sections/actions | Pass   | Native/browser interaction plus React test                                                                                             |
| History                 | Restore creates a new latest version without mutating old versions                                                | Pass   | Live dogfood plus Rust persistence tests                                                                                               |
| Templates               | Search all 16 jobs, keyboard arrows/Enter/Escape, preview, create, duplicate, save/discard, immutable built-ins   | Pass   | Native/browser interaction plus React/catalog tests                                                                                    |
| Assistant               | Empty starters, grounded answer, citation jump, copy, private-note save, categorical feedback                     | Pass   | Native/browser interaction plus React test                                                                                             |
| Assistant recovery      | Provider/auth/offline/timeout/invalid response, retry, cancellation/Stop                                          | Pass   | Native 401 flow, browser Stop flow, hook/Rust tests                                                                                    |
| Keyboard                | Picker opens from trigger, focuses combobox, exposes 16 options, Escape closes and restores trigger focus         | Pass   | Automated live browser check                                                                                                           |
| Dialog focus            | Template manager traps focus, closes with Escape, restores trigger/fallback focus                                 | Pass   | React interaction test and native dogfood                                                                                              |
| Screen-reader semantics | Named controls, combobox/listbox/option state, pressed feedback state, status outputs, decorative SVG hiding      | Pass   | DOM role/name inspection plus Biome a11y gate                                                                                          |
| Narrow window           | 768 × 900 recap comparison and Assistant                                                                          | Pass   | `scrollWidth === clientWidth === 768`                                                                                                  |
| Zoom                    | Assistant at 200% browser zoom simulation                                                                         | Pass   | No document overflow; core content and controls remained available                                                                     |
| Reduced motion          | `prefers-reduced-motion: reduce`                                                                                  | Pass   | Zero running animations in the redesigned surface                                                                                      |
| Themes                  | Midnight, Eclipse, Daybreak, Aurora at 768 × 900                                                                  | Pass   | Four live screenshots and token tests                                                                                                  |
| Native app              | Recap, history, picker/library, Assistant, provider-error recovery in Tauri                                       | Pass   | Owner-machine native dogfood in Midnight and Daybreak; shared theme/token rendering additionally checked for Eclipse/Aurora in browser |

## After-state evidence

- [Midnight recap, 768 px](./evidence/lum-0114/recap-midnight-768.png)
- [Eclipse recap, 768 px](./evidence/lum-0114/recap-eclipse-768.png)
- [Daybreak recap, 768 px](./evidence/lum-0114/recap-daybreak-768.png)
- [Aurora recap, 768 px](./evidence/lum-0114/recap-aurora-768.png)
- [Midnight Assistant, 768 px](./evidence/lum-0114/assistant-midnight-768.png)
- [Midnight Assistant, 200% zoom](./evidence/lum-0114/assistant-midnight-200-percent-zoom.png)

## Live defects found and corrected

1. React Strict Mode exposed duplicate dev-event listeners, producing duplicate
   Assistant answers. Listener unregistering now removes the exact callback.
2. The recap template combobox closed on Escape but initially left focus in the
   removed portal input. Escape and keyboard selection now restore focus to the
   trigger.
3. A first provider candidate promoted capability wording ("we can") into an
   action. The generation contract and action-precision fixture were tightened.
4. Provider and malformed/ungrounded responses originally shared one generic UI
   error. They now have distinct recovery messages.
5. Generated recap JSON was prompted to follow template contracts but not rejected
   when it violated them. Runtime now validates exact titles/order/count, section
   word limits, empty behavior, inline evidence, action evidence, and timestamp
   bounds before storage/rendering.
6. Post-commit exhaustive QA found that closing the template manager from body focus
   could leave focus on the document. The dialog cleanup now rejects body/document
   as restore targets and focuses the recap-template trigger instead. A dedicated
   regression test and live Escape re-test cover the path.

## Limitations

This is an owner-machine release audit, not a formal assistive-technology lab study.
Independent VoiceOver user testing and a larger natural-meeting quality program are
appropriate follow-up work; ongoing model-quality measurement is tracked by LUM-0115.

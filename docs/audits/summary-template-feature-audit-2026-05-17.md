# Audit: summary-template feature (full feature pass)

**Date:** 2026-05-17  
**Base:** `main` @ `02e0abc7a4bd60ce15bccab6698019ad9148fa9a`  
**Head:** `main` @ `02e0abc7a4bd60ce15bccab6698019ad9148fa9a`  
**Scope:** Feature / module inventory on `main` (not a single-PR diff)  
**Auditor:** Automated pass against `docs/guides/05-CODE_AUDIT.md`

---

## Audit scope & intent

This audit covers the **end-to-end recap / summary template** surface on `main`: built-in templates in `summaryTemplateCatalog.ts`, personal templates stored in `Settings.summaryCustomTemplates`, sanitization on read/write in Rust and TS, UI pickers (`RecapTemplatePicker`, `SummaryTemplateManagerModal`, `SessionRecapTab`, `RecordingInputControls`), prompt contracts for AssemblyAI LLM Gateway (`assemblyai_gateway_recap.rs`, `sidecar_summarize.rs`, `recap_builtin_manifest.json`), and persistence of `summary.template` on `summary` rows plus `post_meeting` / `pipeline` wiring.

---

## Verdict

**Ship with follow-ups.** The feature is coherent and mostly well-tested, but there are **two High** issues (incomplete-template selection on the recording path, and Rust/TS sanitizer drift) plus several **Medium** UX/a11y/theming and prompt-clarity gaps. None are catastrophic data-loss by themselves; address High items before treating the feature “done.”

---

## Counts

| Severity | Count |
|----------|-------|
| Critical | 0 |
| High | 2 |
| Medium | 4 |
| Low | 3 |
| Nit | 2 |
| **Total** | **11** |

---

## Findings

### [H1] Recording path allows incomplete personal template as default

- **Severity:** High  
- **Category:** Correctness | UX  
- **Location:** `apps/desktop/src/components/RecordingInputControls.tsx:272-276` vs `apps/desktop/src/components/SessionRecapTab.tsx:502-512`  
- **Problem:** `SessionRecapTab.regenerate` refuses to run when the selected `custom:` template fails `isTemplateValid`. `RecordingInputControls` passes every picker value straight to `patch({ summaryTemplate: id })` with no equivalent guard, so users can set a default **incomplete** personal template from the sidebar/settings-style picker. Later, post-recording recap or other flows can fail at runtime with a less friendly backend error (e.g. missing guidance).  
- **Impact:** “It worked in session recap but broke after my next recording” class of bugs; wasted LLM/STT cycles.  
- **Recommendation:** Reuse `isTemplateValid` / the same messaging as `SessionRecapTab` when `id.startsWith('custom:')`, or disable selection of `valid: false` rows at the picker level for this variant.  
- **Effort:** S

### [H2] `sanitize_recap_template_id` (Rust) and `normalizeRecapTemplateId` (TS) disagree on provider slugs

- **Severity:** High  
- **Category:** Correctness | Architecture  
- **Location:** `apps/desktop/src-tauri/src/db/mod.rs:691-701` and `apps/desktop/src/lib/summaryTemplateCatalog.ts:591-605`  
- **Problem:** Rust maps `deepgram` and `whisper` (case-folded) to `"meeting"`. TypeScript’s `normalizeRecapTemplateId` omits those literals (it maps `speechmatics` variants, `unknown`, `voxtral` only). A user JSON file or older client can therefore show or persist a template id the **other** layer would rewrite differently on the next save vs first hydrate.  
- **Impact:** Subtle inconsistency in `summaryTemplate` / UI label vs what recap actually uses; harder support/debugging.  
- **Recommendation:** Single source of truth: export a shared list from one layer, or generate TS constants from the Rust match in a small build script; at minimum align the two string sets and add a parity test.  
- **Effort:** S

### [M1] System prompt labels “slug” but injects the desktop template id, not the mapped sidecar slug

- **Severity:** Medium  
- **Category:** Observability | Architecture  
- **Location:** `apps/desktop/src-tauri/src/assemblyai_gateway_recap.rs:241-244` and `277-279`  
- **Problem:** `tpl` is derived from `sidecar_builtin_template_id(recap_template_id)` and used for `builtin_template_notes(tpl)`, but the string embedded in the system prompt uses `recap_template_id` (e.g. `technical_product_meeting`) in the sentence `Meeting template slug: \`{recap_template_id}\``. That value is **not** the same as `tpl` (`engineering`) for several templates.  
- **Impact:** Logs/prompts mislead operators and the model about which “slug” is authoritative; weak correlation when debugging recap quality.  
- **Recommendation:** Emit both `desktop_template_id` and `prompt_library_slug`, or only emit the slug actually used for notes/contracts.  
- **Effort:** S

### [M2] Session recap error banner uses hardcoded rose palette (theme regression)

- **Severity:** Medium  
- **Category:** UX | Standards  
- **Location:** `apps/desktop/src/components/SessionRecapTab.tsx:687-694`  
- **Problem:** Inline `borderColor` / `color` / `background` use fixed `rgb(244 63 94 / …)` style rose tones instead of `--lumen-status-*` tokens required for all three themes (see `.cursor/rules/lumen-theming.mdc`).  
- **Impact:** Poor contrast or clash on `daybreak`; violates project UI standards.  
- **Recommendation:** Replace with `.lumen-pill-warn` or status token variables used elsewhere for errors.  
- **Effort:** S

### [M3] `RecapTemplatePicker` trigger lacks combobox ARIA wiring

- **Severity:** Medium  
- **Category:** UX | Accessibility  
- **Location:** `apps/desktop/src/components/RecapTemplatePicker.tsx:425-450` (trigger `<button>`), dropdown at `199-223`  
- **Problem:** Custom combobox pattern: no `aria-expanded`, `aria-haspopup="listbox"`, or `aria-controls` pointing at the portaled list; list options are `<button>`s without `role="option"` / `id` pairing. Keyboard support exists for the input, but SR users get limited structure.  
- **Impact:** Accessibility gap on a settings- and session-visible control.  
- **Recommendation:** Follow WAI-ARIA combobox example (`aria-expanded` on trigger, listbox `id`, `role="option"` on rows) or adopt a headless primitive already in the repo if one exists.  
- **Effort:** M

### [M4] Two parallel “build instructions” implementations must stay manually in sync

- **Severity:** Medium  
- **Category:** Architecture | Testing  
- **Location:** `apps/desktop/src/lib/summaryTemplateCatalog.ts:66-109` and `apps/desktop/src-tauri/src/ipc/sidecar_summarize.rs:127-179`  
- **Problem:** `buildInstructions` (TS) and `build_instructions_from_custom_template` (Rust) duplicate grouping and numbering semantics for custom templates. Comments claim parity, but nothing enforces it.  
- **Impact:** Future edit to one path silently breaks default-edit / import / gateway prompt alignment.  
- **Recommendation:** Contract test with a frozen fixture JSON passed through both implementations (FFI or golden strings in both languages), or consolidate generation in one tier only.  
- **Effort:** M

### [L1] Unknown built-in ids get “meeting” sidecar notes but no strict JSON section contract

- **Severity:** Low  
- **Category:** Correctness  
- **Location:** `apps/desktop/src-tauri/src/ipc/sidecar_summarize.rs:203-220` and `74-104`; manifest `apps/sidecar/lumen_ai/prompt_library/recap_builtin_manifest.json`  
- **Problem:** `sidecar_builtin_template_id` falls through to `"meeting"` for unknown ids, while `format_builtin_template_contract` returns `None` when the desktop id is missing from `recap_builtin_manifest`. Prompt therefore mixes generic “meeting” notes with **no** “EXACTLY N sections” contract.  
- **Impact:** Weaker JSON-shape guarantees for mistyped or legacy ids that survive sanitization (e.g. odd stored strings).  
- **Recommendation:** If manifest lookup fails, either skip `builtin_template_notes` mismatch or log once at `warn` with the offending id.  
- **Effort:** S

### [L2] Large template import JSON parsed synchronously on the UI thread

- **Severity:** Low  
- **Category:** Performance  
- **Location:** `apps/desktop/src/components/SummaryTemplateManagerModal.tsx:342-347`  
- **Problem:** `await file.text()` + `JSON.parse` for import runs entirely client-side without size limits.  
- **Impact:** A very large hostile file could freeze the renderer briefly (self-inflicted).  
- **Recommendation:** Reject files over a modest size (e.g. 512 KiB) before `JSON.parse`.  
- **Effort:** S

### [L3] No automated test asserting Rust/TS sanitizer parity

- **Severity:** Low  
- **Category:** Testing  
- **Location:** `apps/desktop/src/lib/summaryTemplateCatalog.test.ts` vs `apps/desktop/src-tauri/src/db/mod.rs` (`sanitize_recap_template_id_tests`)  
- **Problem:** Each side has its own unit tests; no shared fixture list.  
- **Impact:** Drift (see H2) reappears silently.  
- **Recommendation:** Checked-in `template_slug_normalization.json` consumed by both test modules, or a small Vitest that shells out to `cargo test` — pick one maintainable approach.  
- **Effort:** S

### [N1] Portaled dropdown uses magic `zIndex: 100000`

- **Severity:** Nit  
- **Category:** UX  
- **Location:** `apps/desktop/src/components/RecapTemplatePicker.tsx:207-214`  
- **Problem:** Fixed z-index can still lose to other portals/modals depending on mount order.  
- **Impact:** Rare stacking bugs.  
- **Recommendation:** Centralize layering tokens or reuse an existing overlay z-index scale.  
- **Effort:** S

### [N2] Duplicate adjacent doc comments in `summaryTemplateCatalog.ts`

- **Severity:** Nit  
- **Category:** Standards  
- **Location:** `apps/desktop/src/lib/summaryTemplateCatalog.ts:137-138`  
- **Problem:** Two `/** … */` blocks back-to-back before `resolvedRecapTemplate`.  
- **Impact:** Noise only.  
- **Recommendation:** Merge into one comment.  
- **Effort:** S

---

## Out of scope

- AssemblyAI / Speechmatics network reliability, pricing, or third-party API changes.  
- unrelated `summary` table migrations or cloud-sync replication of templates (only briefly checked for `sanitize_recap_template_id` on `summary.template` writes).  
- Sidecar Python runtime behavior beyond manifest JSON alignment.

---

## Positive notes (not counted as findings)

- `recap_builtin_manifest.json` keys align with `DEFAULT_SUMMARY_TEMPLATES` ids for shipped built-ins.  
- `sanitize_summary_custom_templates` in `ipc/settings.rs` provides dedupe, hollow `default-edit:` shell removal, and stable ids — solid defensive ingestion.  
- `summaryTemplateCatalog.test.ts` gives good coverage for normalize, `resolvedRecapTemplate`, and dropdown construction.

---

## Fix pass (follow-up)

| ID | Status |
|----|--------|
| H1 | Addressed: `RecordingInputControls` blocks incomplete `custom:` picks on the picker and on `onApplyTemplate` from the template manager; shared message constant; warn-token alert under the picker. |
| H2 | Addressed: `normalizeRecapTemplateId` maps `deepgram` / `whisper` like Rust; Vitest extended. |
| M1 | Addressed: `assemblyai_gateway_recap` logs missing manifest contract once; system prompt includes desktop id and `tpl` slug. |
| M2 | Addressed: `SessionRecapTab` error banner uses `--lumen-status-warn-*` tokens. |
| M3 | Addressed: combobox input (`role="combobox"`, `aria-controls`, `aria-activedescendant`, `aria-autocomplete`), listbox `id` + `tabIndex={-1}`, options `role="option"` + `aria-selected`; trigger `aria-label`, `aria-controls` when open. `useSemanticElements` is disabled for this file in root `biome.json` (native `<select>`/`<option>` cannot host search + rich rows). |
| M4 | Addressed: golden strings in `apps/desktop/fixtures/recap-template-contract-fixtures.json` asserted by Vitest (`buildInstructions`) and Rust (`build_instructions_from_custom_template`). |
| L3 | Addressed: same fixture drives `normalizeRecapTemplateId` Vitest rows and `sanitize_recap_template_id` Rust test. |
| N1 | Addressed: picker portal `zIndex` reduced. |
| N2 | Addressed: duplicate doc comments merged in `summaryTemplateCatalog.ts`. |

---

## One-screen summary

| Verdict | Ship with follow-ups |
|--------|----------------------|
| Critical | 0 |
| High | 2 |
| Medium | 4 |
| Low | 3 |
| Nit | 2 |

**Report path:** `/Users/numanibnmazid/Workspace/Personal/Projects/lumen/docs/audits/summary-template-feature-audit-2026-05-17.md`

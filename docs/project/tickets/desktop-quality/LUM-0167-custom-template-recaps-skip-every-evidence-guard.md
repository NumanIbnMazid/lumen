# LUM-0167 — Custom-template recaps skip every evidence guard, and the abstention allowlist is English-only

**Status:** In Progress
**Track:** desktop-quality
**Priority:** P0
**Owner:** Unassigned
**Created:** 2026-07-29
**Updated:** 2026-07-29
**Issue:** #208
**Landed:**
**Related:** LUM-0132 (empty-recap floor), LUM-0129 (honest empty recap for near-silent audio), LUM-0158 (recap output language collapse), LUM-0166 (managed **chat** path drops `finish_reason` — this ticket covers the **recap** path, which that one does not), `docs/project/handoffs/session7/W21-summary-path-audit.md`

<!-- Left at In Progress deliberately: nothing here is committed, and the branch
     (feat/lum-0119-speaker-harness) is not an ancestor of main, so LUM-0147's
     guard cannot be satisfied. In Review would be unfalsifiable. -->

## Problem

Static audit (W21, session 7) of the recap generation path found that the product's
grounding guards do not run on the path with the most fabrication licence, and that
the one escape hatch permitting an honest "nothing to report" is English-only in a
product that ships eleven output languages.

Recaps are one of Lumen's four core features and the only one never measured against
the owner's real data. Everything below is **shipped** on
`feat/lum-0119-speaker-harness` as of `46ae469`.

**1. Custom templates run with no validator at all.**
`builtin_template_section_contract` returns `None` for any `custom:` id
(`apps/desktop/src-tauri/src/ipc/recap_summary.rs:109-112`). That `None` reaches
`apps/desktop/src-tauri/src/assemblyai_gateway_recap.rs:1222-1224`, which skips
`validate_builtin_recap_output`. That function is the **only** call site of the
per-bullet citation check (`:948-956`), the action-item citation requirement
(`:977-984`), the key-timestamp in-range check (`:985-994`), the per-section word
maximum, and the section anchor check. A custom-template recap can therefore contain
uncited action items and key timestamps beyond the end of the recording, and nothing
rejects it.

**2. The custom prompt has no permission to leave a heading empty.** For built-ins,
`format_manifest_contract` (`recap_summary.rs:73`) carries *"When a section has no
supported content, use an empty string… Never fill an empty section with generic
advice or plausible completion."* `format_builtin_template_contract` returns `None`
for `custom:` (`:134-137`), so the custom path receives only
`build_instructions_from_custom_template`'s *"Sections to include"* — a positive
enumeration of user-authored headings with no counterweight. The user asked for the
heading, so the model has maximum licence to fill it, and (per 1) nothing checks
what it filled it with.

**3. The abstention allowlist is English-only.**
`safe_empty_evidence_statement` (`assemblyai_gateway_recap.rs:843-863`) is the only
way a bullet may lack a timestamp citation, and it matches hard-coded English
strings. Recap prose language is user-selectable
(`ipc/recap_prompt.rs:114-119` instructs the model to write everything in the target
language), and two manifest sections (`meeting_minutes` → `Motions & decisions`,
`sales_discovery` → `Buying context`) carry `empty_behavior: "not-discussed"`, so the
model **must** emit visible text there. In Bengali/Chinese/Japanese that text fails
`markdown_units_have_evidence`, and the repair instruction fired
(`:585-587`) reads *"Every factual sentence and bullet in every non-empty section must
end with its own valid, in-range timestamp citation."* — which, applied to a "nothing
was discussed" line, can only be satisfied by attaching a timestamp to a statement
with no source. **The product's own repair prompt asks a non-English user's model to
manufacture evidence.**

That this is an oversight rather than a decision is visible 150 lines below:
`MULTI_PARTY_TITLE_TERMS` (`:1019-1067`) carries the same kind of rule in eleven
languages, with a comment saying it must not be English-only.
`validate_recap_identity_certainty`'s `promotes_marker` (`:1002-1005`) has the same
English-only defect.

**4. Degraded recaps are unauditable after the fact.** `summary.fallback_notice`
exists in the local schema, the Turso bootstrap schema, both sync directions and
every SELECT — and is hard-coded to `None` at
`apps/desktop/src-tauri/src/post_meeting.rs:425`, and read by no UI code. A recap
that needed a validation repair, was reconciled from chunks, or hit the token
ceiling is indistinguishable from a clean one, forever. The meeting is unrepeatable,
so an unaudited recap is unauditable permanently.

## Goals

- No recap path persists a claim without the evidence checks the built-in path
  already applies.
- A legitimately empty section is expressible in every supported output language
  without triggering a repair pass that demands a fabricated citation.
- A degraded recap is distinguishable from a clean one from persisted state alone.

## Non-goals

- **Raising decision/action recall.** The standing conclusion after the typed
  outcome-ledger rollback (103.163 s / $0.005933, still 0% recall) is that another
  prompt-or-schema-only pass is not an acceptable fix. Nothing here is aimed at
  recall; items 1–3 remove states in which the product *invites* fabrication, and
  item 4 makes fabrication detectable. Those are different claims and are measured
  differently.
- Reintroducing any free-form recap rewrite, or any second pass triggered by named
  empty categories (the removed "empty Decisions+Actions" experiment).
- A lexical span-support check for citations. Nothing in the product currently
  verifies that a cited timestamp supports the claim
  (`assemblyai_gateway_recap.rs:809-841` checks only that the digits parse and are
  ≤ the meeting length). Fixing that is a real mechanism with no measurement behind
  it and belongs in its own ticket after the precision baseline exists.

## User stories

- As a user with a personal recap template, I want a heading the meeting did not
  cover to come back empty, so that I do not act on an invented commitment.
- As a Bengali-language user, I want an honest "not discussed" section, so that my
  recap does not fail or, worse, gain a fabricated timestamp.
- As the owner reviewing an old recap, I want to know whether it was repaired,
  chunked, or truncated, so that a suspect recap can be re-run rather than trusted.

## Scope

### In scope

- Split the evidence rules (action-item citation, key-timestamp range, per-section
  unit citation) out of `validate_builtin_recap_output` into a contract-free
  validator that runs for **every** template, including `custom:` and any id absent
  from `recap_builtin_manifest.json` (`:319-323` logs that case today and proceeds).
- Add the empty-section permission to `build_instructions_from_custom_template`.
- Make the abstention marker language-independent (a `[no-source]` sentinel mandated
  by `json_contract.md`, keeping the English strings for already-persisted recaps).
- Make `promotes_marker` multilingual, matching `MULTI_PARTY_TITLE_TERMS`.
- Write `summary.fallback_notice` with chunk count / repair class / stop reason.
- Thread `finish_reason` through `proxy_recap`
  (`apps/desktop/src-tauri/src/cloud/api_client.rs:675-677` currently drops it with
  `.map(|completion| completion.content)`) and add it to `ChatRespChoice`
  (`assemblyai_gateway_recap.rs:123-126`) on the direct path.

### Out of scope

- Span-support verification (see Non-goals).
- Re-chunking the reconciliation prompt (`:449-462`); log-only for now.
- Custom-template prompt-injection hardening — split to its own item, see
  Implementation plan note.

## Implementation plan

- `apps/desktop/src-tauri/src/assemblyai_gateway_recap.rs` — add
  `validate_recap_evidence_contract_free()`; move the action-item and key-timestamp
  checks out of `validate_builtin_recap_output`; call it unconditionally after the
  contract branch. Add the `[no-source]` sentinel to
  `safe_empty_evidence_statement`. Replace `promotes_marker`'s two ASCII strings
  with a multilingual list and `to_lowercase()`.
- `apps/desktop/src-tauri/src/ipc/recap_summary.rs` —
  `build_instructions_from_custom_template` gains one line granting an empty
  section. **This changes a golden fixture**:
  `apps/desktop/fixtures/recap-template-contract-fixtures.json` is asserted
  byte-for-byte at `recap_summary.rs:377-407`, and `buildInstructions` in
  `apps/desktop/src/lib/summaryTemplateCatalog.ts` is its TypeScript twin. Update
  all three together or the Rust and TS prompts diverge silently.
- `apps/desktop/src-tauri/prompts/summarize/json_contract.md` — one line defining
  `[no-source]`.
- `apps/desktop/src-tauri/src/cloud/api_client.rs` — `proxy_recap` returns
  `(String, Option<String>)`.
- `apps/desktop/src-tauri/src/post_meeting.rs` — write `fallback_notice` from recap
  provenance instead of `None`. **W20 is editing this file concurrently; rebase
  before touching it.**
- Delete unreferenced prompt files that misrepresent the live prompt:
  `prompts/summarize/retry_empty_extra.md` (contains a hard numeric quota — *"You
  MUST include at least 3 sections… at least 2 action_items"* — i.e. the removed
  experiment's fabrication pressure, sitting unused where the next person will find
  it), `prompts/summarize/language_instruction.md` (superseded by the inline string
  at `ipc/recap_prompt.rs:114-119`), `prompts/summarize/custom_template_intro.md`.
  Confirmed unreferenced:
  `grep -rn "retry_empty\|language_instruction.md\|custom_template_intro" --include="*.rs" --include="*.ts" --include="*.tsx" .`
  returns only the files themselves.

Prompt-injection hardening of custom-template text (unbounded, unfenced,
interpolated into the **system** message at `assemblyai_gateway_recap.rs:349-354`
while the transcript gets a fence at `:650-658`; `sanitize_summary_custom_templates`
at `ipc/settings.rs:91-153` only trims) should be a separate ticket — it is a
security-shaped change and wants `/cso` review, not this ticket's grounding review.

## Data model / migrations

None. `summary.fallback_notice` already exists in `db/mod.rs:360` and
`sync/turso_bootstrap.rs:101`, and is already carried in both sync directions.

## Acceptance criteria

- [ ] A `custom:` recap whose action items lack citations is **rejected**, proven by
      a test that passes `contract: None` and asserts the action-evidence error.
- [ ] A recap for a template id absent from `recap_builtin_manifest.json` takes the
      same rejection path (covers `:319-323`'s "contract skipped" branch).
- [ ] `build_instructions_from_custom_template` output contains the empty-section
      permission, and the golden fixture and TS twin are updated in the same commit.
- [ ] `safe_empty_evidence_statement` accepts a non-English abstention carrying
      `[no-source]` and still rejects `"Mina approved launch: Not discussed"` (the
      existing label-prefix bypass test at `:1424-1436` must still fail closed).
- [ ] `promotes_marker` rejects a Bengali and a Chinese rendering of "unidentified
      speaker".
- [ ] `summary.fallback_notice` is non-NULL for a chunked recap and for a repaired
      recap, and NULL for a clean single-pass one.
- [ ] A managed recap reporting `finishReason: "length"` produces a message naming
      truncation, not the current
      *"Recap remained invalid after one bounded repair attempt. Try generating it
      again."* (`assemblyai_gateway_recap.rs:640`), which asserts transience for a
      deterministic failure.

## Verification

- [ ] `cargo test -p lumen assemblyai_gateway_recap` with the LUM-0162 quartet set
      (`LUMEN_TEST_REPLAY=1`, `LUMEN_TEST_DATA_DIR`, `LUMEN_TEST_API_TOKEN`,
      `LUMEN_TEST_API_USER_ID`) — never a bare `cargo test`. Read the
      `test result:` line, not the exit code.
- [ ] `pnpm -C apps/desktop vitest run summaryTemplateCatalog` for the TS twin.
- [ ] **Native replay, not unit tests, is the gate.** Unit-test green is the weakest
      tier and a prior fix in this repo was unit-green and regressed real accuracy
      3× under native replay. Before this ticket is closed: run one real recap per
      changed path — `custom:` template with an unsupported heading, and
      `output_language = "bn"` with `meeting_minutes` — against the owner's
      37-minute meeting, and record whether the custom heading came back empty and
      whether the Bengali run needed a repair.
- [ ] Cheapest independent check, no build required: query `apps/api` usage events
      for `kind = 'recap.complete'` with `outTokens = 16384` (= `RECAP_MAX_TOKENS`,
      `apps/api/src/app.ts:181`). A non-zero count proves recaps are being truncated
      in production today and that the discarded `finish_reason` is load-bearing.

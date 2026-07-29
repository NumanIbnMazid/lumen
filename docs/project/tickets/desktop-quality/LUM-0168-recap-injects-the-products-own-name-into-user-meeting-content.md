# LUM-0168 — Recap injects the product's own name into the user's meeting content

**Status:** In Progress
**Track:** desktop-quality
**Priority:** P1
**Owner:** Unassigned
**Created:** 2026-07-29
**Updated:** 2026-07-29
**Issue:** #209
**Landed:**
**Related:** `docs/project/handoffs/session7/W20-summary-real-meetings.md`, LUM-0136, LUM-0167

## Problem

On the owner's real meeting `0e2e0bee` ("Sentrana - 07/28"), the recap's **Decisions** section
names **"Lumen"** — the recording product itself — as a party to the customer's integration
architecture. The transcript contains the token zero times (exact and whitespace-glued search).

Transcript, at the exact span the recap cites:

> Abheek 102.84 s: "Meanwhile, Flick is pulling **our system** using our token to see if it is ready."

Generated (arm A, shipped prompt, `gpt-5.2` / `smart_recap` / `concise` / `en`):

> "Bulk API approach: … Flick continues polling **Lumen** side with its token. [01:28-02:01]"

Also observed: `Lumen's`, `Lender's`, and `` `rate.com` `` where the transcript only says "Rate".

**Every existing guard passes this.** The citation is well-formed, in range, and correctly
anchored to the exact span. Number grounding passes. `transcript_evidence` verifies. An LLM
judge (`gemini-2.5-flash`, different vendor) marked the claim **`entailed`** and supplied a
verifying quote that itself contains "our system". Only mechanical proper-noun grounding
catches it.

User impact: a user reading their own decision record sees their meeting-recording vendor
named as a participant in their company's integration design. It is confidently wrong and
unverifiable by the reader, which is worse than a transcription error they can hear.

## Root cause

The token "Lumen" appears exactly three times in the assembled system prompt and nowhere else
in the model's context:

- `prompts/summarize/system_role.md:1` — "You are **Lumen's** meeting-intelligence document engine."
- `prompts/summarize/json_contract.md:14` — "never prefix with the recording app's product name (**\"Lumen\"**)"
- `prompts/summarize/json_contract.md:15` — "do not inject **\"Lumen\"** or software/tool names"

Two of the three are instructions *not* to use it. Naming a token in a prohibition puts it in
context and makes it the most available proper noun. Where the transcript uses a deictic
("our system", "his system", "him"), the model resolves it to a name, and the only company
name available is the one the prompt supplied.

## Goals

- No recap ever contains an entity name absent from its transcript and its speaker roster.
- Deictics stay deictic when the source gives no name.

## Non-goals

- Any free-form recap rewrite or second pass (measured and removed previously).
- Re-litigating decision/action recall.

## Scope

### In scope

- Remove the literal product name from every prompt asset that enters the system prompt.
- A mechanical post-generation guard: reject/strip a proper noun that appears in neither the
  transcript nor the meeting's speaker roster.

### Out of scope

- Bengali/non-Latin transliteration of entity names (LUM-0170).

## Implementation plan

- `apps/desktop/src-tauri/prompts/summarize/system_role.md` — "You are a meeting-intelligence
  document engine."
- `apps/desktop/src-tauri/prompts/summarize/json_contract.md` — replace both literals with a
  non-instantiated phrasing ("the recording app's or summarisation tool's product name").
- `apps/desktop/src-tauri/src/assemblyai_gateway_recap.rs` — add proper-noun grounding to the
  response validator, as a new `RecapValidationClass`, so the bounded repair loop can act on
  it. The prompt change alone is measured but unguarded; the validator is what makes it hold
  across model changes.

## Data model / migrations

None.

## Acceptance criteria

- [ ] Zero occurrences of the product name in any file under `prompts/summarize/`.
- [ ] A recap containing a proper noun absent from transcript + roster fails validation.
- [ ] n ≥ 10 generations per arm on ≥ 3 real meetings show 0 fabricated entity names.
- [ ] No degradation in citation validity, anchoring, empty-section rate or section stability.

## Verification

- [ ] `cargo test -p lumen --bins` (bare — do NOT set the LUMEN_TEST_* quartet, LUM-0162 is fixed).
- [ ] Paired-arm replay via `post_meeting.rs :: w20_real_meeting_recap`, scored with
      `<scratchpad>/w20/score.mjs`.

## Risks / edge cases

- A meeting genuinely about Lumen must still be able to name it — the grounding guard handles
  this automatically, since the token would then be in the transcript.
- Proper-noun grounding must tolerate ASR spelling drift (roster "Abheek" vs transcript
  "Abhik") and hyphenated compounds ("SQL-centric", "AI-driven"), or it will produce false
  positives. Both were observed while building the scorer.

## Notes / updates

- 2026-07-29 — Measured, both arms through the real production function against the live
  gateway. Arm A (shipped prompt) vs arm B (product name removed), n=6 each on `0e2e0bee`:
  the matched decision slot went **6/6 fabricated → 0/6**, Fisher one-sided **p = 0.00108**.
  Arm B did **not** buy it with abstention: all 6 still name a party, all 6 correctly
  ("this system" / "your system" / "us"). Pooled claim-level entity precision
  **97.31 % (95 % CI 94.96–98.58) → 100 % (95 % CI 98.29–100)**. Invariant meeting
  `a6ee2513`, n=3 per arm: no mechanical metric degraded. **Not shipped** — the invariant is
  certified only at n=3 on one meeting; needs n ≥ 10 on ≥ 3 meetings first. Prompt files were
  restored byte-identically after the measurement (md5 verified).

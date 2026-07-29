# W53 — Is LUM-0161's DEMOTION half shippable independently of the blocked ABSTENTION half?

Agent: W53 (session 11). Branch `feat/lum-0119-speaker-harness`, HEAD `cb3637d`.
**Read-only git throughout. Zero writes under `apps/`. Zero writes to `~/.lumen`.**
All work done in the APFS clone + scratchpad. Written incrementally — a killed session must
not lose the findings.

**Baseline recorded at start (re-verified at end, see §9):**
`~/.lumen/lumen.db` mode `0600`, size `66985984`, mtime `Jul 29 18:45:43`; `~/.lumen/tmp` = 128 files.

---

## ANSWER (one line)

**YES — demotion is separable, and the separability is structural, not statistical.** Demotion is a
pure TypeScript *render-layer* predicate gated on `label === UNKNOWN_SPEAKER_LABEL`. It can only
fire on a line that already prints "Unknown speaker", so it **cannot add a name, cannot remove a
name, and cannot change any attribution**. Its (a)/(b)/(c) are `0 / 0 / not-applicable` **by
construction** — which is exactly why the blocked listening pass, whose only job is to establish
*who actually spoke*, is not on demotion's critical path. Numbers in §5–§7.

---

## §1 — What "demotion" does mechanically, from the code, not the ticket prose

### 1a. It lives entirely in the render layer. It is not in the Rust engine at all.

Grepping `demot|abstain|abstention` across `apps/**/*.rs|*.ts|*.tsx` returns **no implementation of
either half** — LUM-0161 has shipped nothing (the ticket says so; I verified it rather than
trusting it). The two halves are specified in
`docs/project/tickets/desktop-quality/LUM-0161-*.md` §"Implementation plan" and
`docs/project/handoffs/session6/W19-backchannel-rendering.md` §6, and they touch **disjoint files**:

| half | layer | files it would touch |
|---|---|---|
| **abstention** (candidate 1) | **Rust engine, write path** | `live_transcript_buffer.rs::local_speaker_evidence:797-814` — refuse to *write* a `speaker_id` when the only evidence is inherited overlap |
| **demotion** (candidate 3) | **TypeScript render only** | `lib/transcript.ts` (new pure predicate), `components/TranscriptSentenceRow.tsx` (a `demoted` prop), 3 call sites, `index.css` |

There is **no shared symbol, no shared file, and no data dependency from demotion to abstention**.
Demotion reads a *grouped line* that the render path has already built and already labelled.

### 1b. The predicate, verbatim, and what each clause consumes

```
demote(line, label) :=
     label === UNKNOWN_SPEAKER_LABEL      // never demote a line we can name
  && line.isComplete                      // terminal punctuation
  && words(line.text).length  <= 3
  && alnumChars(line.text)    <= 12
  && (line.endMs - line.startMs) <= 1200
  && !endsAsQuestion(line.text)
```

Every input is a field of one `Sentence` (`transcript.ts:5-16`) plus its own resolved label from
`speakerCaptionName` (`speakerDisplay.ts:114-124`). **No meeting state, no neighbour inspection, no
acoustic timeline, no vendor output, no cross-realm state.** W19 §6.3 established the same for the
Pulse realm.

### 1c. The asymmetry, established from the mechanism (this is the load-bearing step)

`speakerCaptionName` returns `UNKNOWN_SPEAKER_LABEL` in exactly two cases: `speakerId == null`, or
the id resolves to no name **and** is absent from the visible `order`. The first clause of the
predicate therefore restricts demotion's entire domain to lines that **already print "Unknown
speaker" today**.

Consequences that follow with no measurement required:

1. **Demotion cannot create a false name.** It has no branch that assigns one. Decision 0003's
   whole subject — "a wrong name outranks an unknown line" — has an empty domain here.
2. **Demotion cannot withdraw a true name.** Named lines are outside the predicate's domain.
3. **Demotion changes no persisted data.** It is downstream of `groupIntoSentences`, which is
   downstream of the DB. Export (`export.rs:100/125/147/182`), the recap prompt
   (`post_meeting.rs:73-96`) and assistant citations (`SessionAssistant.tsx:87`, time-keyed) all
   read `TranscriptSegmentRow` + `speaker_map` with their own grouping and **never read React
   state** — verified by W19 §6.6 and re-checked here.
4. Therefore the **mandated triple is `(a) 0 repaired, (b) 0 attributed, (c) N/A`** — and (c) is
   *vacuous*, not *unmeasured*. There is no attribution event whose correctness could be scored.

**This is why the blocked listening pass does not gate demotion.** The 88-clip pass exists to
establish who actually spoke on the degenerate rows. Demotion makes no claim about who spoke — it
declines to give an already-anonymous micro-line a speaker-attributed block. The evidence the pass
would produce is not an input to any clause of the predicate.

### 1d. What demotion's real risk actually is, and it is a different class

The only thing demotion can get wrong is **presentational**: de-emphasising a line that carries
real content. That risk is (i) reversible on sight, (ii) lossless (full text, timestamp, seek
target and correction affordance all retained), and (iii) **measurable from data already on this
machine** — it needs the *text and duration* of the lines it fires on, not the identity of who
spoke them. Measured in §6.

---

## §2 — Instrument, and the two validation gates it passed BEFORE anything new was computed

`<clone>/w53/{s0_validate.test.ts,demote.ts,s1_worlds.test.ts,s3_full.test.ts}`, run with
`<clone>/w53/vitest.w53.config.ts`. It **imports** `groupIntoSentences`, `buildSpeakerNameMap`,
`speakerCaptionName`, `speakerNumberingOrder` from `apps/desktop/src` — there is no replica, so the
instrument cannot drift from production. Input is the owner's **real** rows, read out of a
read-only copy of `~/.lumen/lumen.db` (`ORDER BY start_ms, created_at`, `deleted_at IS NULL`),
carrying **real transcript text** — kept in the scratchpad, never written into the repo.

| gate | expected | got |
|---|---|---|
| **G1** — LUM-0154 published denominators | 190 lines / 73 Unknown; 191 / 88 | **190/73, 191/88 — exact** |
| **G2** — W45's LUM-0146 bounds | best 199/82, 200/97; worst 206/89, 209/106 | **exact, all four** |
| **G3** — W19's published demote-only | 44 and 39 | **44 and 39 under W19's convention** (see §3) |

The DB-side counts also reproduce W45 exactly: rows 1002/459, `speaker_id IS NULL` 97/94,
LUM-0146 fingerprint (`reason NOT NULL, speaker_id NULL`) **33/36**, `speaker` rows 20/20.

## §3 — A convention W19 did not state, found by chasing a 1-line gap (report both)

My first demote-only run gave **45** on `a6ee2513` where W19 published **44**. Rather than round it
off I located the line. It is the transcript's **last** line, index 189: `"Mm-hmm."`, 60 ms,
`Unknown speaker` — a textbook demotion target, rejected by **exactly one** clause: the
`isSettled` gate (`index < sentences.length − 1`) that W19 §6.1 itself specifies to make demotion
flicker-free, at "a cost of one row of latency".

So both numbers are right, for different surfaces, and **both must be quoted**:

- **LIVE convention** (`isSettled` enforced — the live transcript, where the tail can still grow): **45**.
- **REVIEW convention** (`isSettled` vacuous — a finished/saved transcript, nothing can grow): **44**.

`0e2e0bee` is 39 either way (its last line is not a candidate). Every table below reports both.

## §4 — RESULT: demotion alone, today and after LUM-0146

`a6ee2513` ("AI Assistant Demo Review", 2215 s, 1002 rows)

| world | lines | Unknown BEFORE | Unknown AFTER demotion (live / review) | demoted |
|---|---:|---:|---:|---:|
| today (shipped) | 190 | **73** | **45 / 44** | 28 / 29 |
| + LUM-0146, best case | 199 | 82 (+9) | **46 / 45** | 36 / 37 |
| + LUM-0146, worst case | 206 | 89 (+16) | **46 / 45** | 43 / 44 |

`0e2e0bee` ("Sentrana – 07/28", 1190 s, 459 rows)

| world | lines | Unknown BEFORE | Unknown AFTER demotion (live / review) | demoted |
|---|---:|---:|---:|---:|
| today (shipped) | 191 | **88** | **39 / 39** | 49 / 49 |
| + LUM-0146, best case | 200 | 97 (+9) | **40 / 40** | 57 / 57 |
| + LUM-0146, worst case | 209 | 106 (+18) | **41 / 40** | 65 / 66 |

**The mandated triple, for demotion alone, in the mandated order:**

- **(a) rows repaired: 0.** No row gains a correct name. Demotion is a render change.
- **(b) rows attributed: 0.** Not "unmeasured" — *zero*. Asserted in the test
  (`demotedNamed === 0` in every world) and true by construction from §1c: the predicate's first
  clause restricts its domain to lines already labelled `Unknown speaker`.
- **(c) fraction CORRECT: not applicable — the set is empty.** No attribution is created,
  withdrawn or altered, so there is no attribution whose correctness could be scored. This is the
  precise sense in which demotion escapes the blocked listening pass.
- **On-screen Unknown-line count** (reported separately, never as a correctness claim):
  `a6ee2513` **73 → 45/44 today**, and **89 → 46/45** in LUM-0146's worst case;
  `0e2e0bee` **88 → 39 today**, and **106 → 41/40** in LUM-0146's worst case.

## §5 — Demotion more than repays LUM-0146's regression, and it is nearly invariant to it

This was the owner's actual question. LUM-0146 shipped in `510e286` and moves the on-screen Unknown
count **73 → 82…89** and **88 → 97…106**. Demotion alone lands on **46 / 45** and **41 / 40** — i.e.

| | `a6ee2513` | `0e2e0bee` |
|---|---:|---:|
| LUM-0146's regression | +9 to +16 | +9 to +18 |
| demotion vs the post-0146 worst case | **−43 / −44** | **−65 / −66** |
| **demotion vs TODAY (net, post-0146)** | **−27 (73 → 46)** | **−47 (88 → 41)** |

**It repays the whole regression roughly three to five times over.** And note the striking part:
the post-demotion figure is **almost identical in LUM-0146's best and worst case** (46 vs 46;
40 vs 41), while the pre-demotion figure differs by 7 and 9 lines. That is not a coincidence and
it is the mechanistic heart of the result: the rows LUM-0146 splits off are *precisely* the
short anonymous micro-utterances the demotion predicate fires on, so **demotion absorbs
LUM-0146's split almost exactly**. LUM-0146's uncertainty band (best-vs-worst) collapses from
7–9 lines to **0–1 line** once demotion is applied.

## §6 — Demotion's own risk, measured (the presentational false positive)

`demotedNamed = 0` in all six worlds; **0 / 101** and **0 / 88** long (≥2000 ms) *named* lines fire.
The predicate never touched a named line in any configuration tested.

**What it does fire on** (post-0146 worst, `a6ee2513` 43 lines / `0e2e0bee` 65 lines), normalised:

- `a6ee2513`: `okay`×9, `yeah`×7, `mm-hmm`×6, `um`×3, `great`×2, then singletons —
  `cool`, `gotcha`, `sure so um`, `there you go`, `thank you`, `that's all`, `i believe`,
  **`cyberlink`**, `of tenant data`, `for so`, `er`, `i`.
- `0e2e0bee`: `yeah`×14, `okay`×13, `mm-hmm`×8, `yep`×5, `no`×2, `a`×2, then singletons —
  `right`, `yes`, `hmm`, `hold on`, `data model`, `or loan`, `leads`, `successfully`,
  `we didn't`, `not been`, `i think 7`, `sid to share`.
- Duration of demoted lines: median **60 ms**, p90 300/480 ms, max 540/1140 ms.

The honest reading: the population is dominated by canonical backchannels, with a **minority of
genuine short content and ASR shards** — including `cyberlink`, the exact word the ticket names as
structurally indistinguishable from `yeah.`. That FP is real and I am not discounting it. Its
severity is bounded on three sides: those lines **already read "Unknown speaker"**, so nothing is
un-named; they keep full text, timestamp, seek target and correction affordance; and export, recap
and assistant citations never read render state (§1c.3).

**Sensitivity sweep** (post-0146 worst world, one threshold moved per run):

| setting | `a6ee2513` Unknown after | `0e2e0bee` Unknown after | named-line FPs |
|---|---:|---:|---:|
| base (3 words / 12 chars / 1200 ms) | 46 | 41 | **0** |
| ≤2 words | 52 | 48 | 0 |
| ≤4 words | 46 | 40 | 0 |
| ≤8 chars | 50 | 52 | 0 |
| ≤16 chars | 45 | 37 | 0 |
| ≤600 ms | 46 | 45 | 0 |
| ≤2000 ms | 45 | 40 | 0 |

Every setting stays far below today's 73/88 and below post-0146's 89/106, and the named-line
false-positive count is **0 everywhere**. The conclusion does not depend on the threshold choice.
Note the duration clause is **nearly inert** — tightening it 1200 → 600 ms changes `a6ee2513` not
at all — because the persisted spans are dominated by 60 ms stamps. The word/char clauses do the
work. §7 tests whether that 60 ms is faithful to the audio.

The **non-tautological** false-positive rate — demoted lines that are *not* backchannel/filler,
scored against the same English lexicon class W19 used:

| | today | post-0146 worst | W19 published |
|---|---:|---:|---:|
| `a6ee2513` | 5/28 = **17.9%** | 6/43 = **14.0%** | 15.9% |
| `0e2e0bee` | 14/49 = **28.6%** | 18/65 = **27.7%** | 25.3% |

A fourth independent corroboration of the instrument. `demotedNamed = 0` is true *by construction*
(it is the predicate's first clause) and I am **not** presenting it as evidence; the lexicon
disagreement above is the honest FP number, and it is unchanged by LUM-0146.

## §7 — AUDIO CHECK on the owner's real recordings: is the persisted span faithful?

Both recordings decrypted **read-only** into the scratchpad (never next to the `.enc`; the shipped
`scripts/decrypt-recording.mjs` writes its output beside the source, which would have written into
`~/.lumen`, so I used my own writer with a hard scratchpad-prefix guard).
`a6ee2513.wav` 48 kHz mono 16-bit, 2 215 240 ms; `0e2e0bee.wav` 48 kHz mono, 1 189 960 ms — both
match the DB durations.

**Why this measurement, and what it can settle.** §6 showed the ≤1200 ms clause is nearly inert
because persisted spans are dominated by 60 ms stamps. The record establishes that these stamps
are pathological — the stamp *leads* the audio, and the true acoustic extent of this row class is
250–1200 ms. If the persisted span badly understates real speech, the duration gate is not doing
what it claims. **This is the only clause of the predicate that the audio can speak to**, and it is
the only reason to touch the audio at all — demotion's other clauses read vendor text.

Two estimators, deliberately different in kind:

- **A — the production seam itself.** Reused the W8 `mask_runs_unfiltered` dumps for these exact
  two files (764 and 454 merged runs; 1979 s and 899 s coverage), rather than rebuilding the probe.
- **B — an independent energy VAD** on the decrypted 48 kHz WAV (10 ms frames, threshold =
  10th-percentile noise floor × K). Deliberately **not** pyannote-derived, so it cannot inherit the
  architecture under test. Reported at **K = 2, 3, 5** — a convention, so all three are shown.

**Both estimators validate on the control class** (named lines ≥2000 ms): production-seam enclosing
extent p50 = 2852 ms / 2514 ms with **zero** misses (0/101, 0/88); energy VAD in-span speech
p50 = 14 070 ms / 6 370 ms, zero misses. The instruments find speech where speech must be.

**On the demoted lines:**

| | `a6ee2513` (43) | `0e2e0bee` (65) |
|---|---|---|
| energy VAD, speech inside the persisted span (p50) | 30–50 ms | 0–10 ms |
| …**lead-corrected** (span + 600 ms) (p50) | **410–460 ms** | **430–480 ms** |
| production seam, no overlapping kept run at all | **26 / 43** | **33 / 65** |
| production seam, enclosing run > 1200 ms | 10 / 43 | 11 / 65 |

Three readings, in order of confidence:

1. **The persisted 60 ms span is indeed not faithful — and my independent estimator reproduces the
   record's established band.** Lead-corrected, the median demoted utterance is ~0.4–0.5 s, against
   the record's independently-derived 250–1200 ms (median 600–700 ms). This is a **third,
   non-pyannote corroboration** of a number the project already holds.
2. **Even so, the true extents stay comfortably inside the ≤1200 ms gate.** The demoted lines are
   genuinely short utterances, not long ones with broken stamps.
3. The 26/43 and 33/65 with **no kept production run** are the sub-floor population — exactly what
   `segmentation.rs::push_turn` discards below `MIN_TURN_SAMPLES`. And the 10/43, 11/65 sitting
   inside a >1200 ms enclosing run are **not long lines**: that is the surrounding floor-holder's
   turn, i.e. the LUM-0161 absorption mechanism restated. Neither undermines the gate.

**The decisive test — substitute a faithful duration and see if anything moves.** I re-ran the
whole predicate with the persisted span replaced by the audio-derived speech duration (raw, and
lead-corrected by 600 ms), at all three VAD thresholds, on both meetings, in both worlds:

| | persisted | audio span | audio +600 ms |
|---|---:|---:|---:|
| `a6ee2513` today (Unknown after) | 45 | 44 | 44 |
| `a6ee2513` post-0146 worst | 46 | 45 | 45 |
| `0e2e0bee` today | 39 | 39 | 39–40 |
| `0e2e0bee` post-0146 worst | 41 | 40 | 40–42 |

**Maximum movement across all 12 configurations: ±1 line. Named-line false positives: 0 in every
one.** The persisted-span pathology does **not** propagate into the demotion decision. The gate is
inert, and its inertness is harmless.

## §8 — VERDICT, and the three caveats that must ship with it

**Demotion is separable from abstention and is shippable on its own.** The separability is
structural (§1c), not a statistical inference: the predicate's domain is lines that already print
"Unknown speaker", so it can neither create nor destroy a name, and the listening pass — whose
only product is *who spoke* — is not an input to any clause. Tier achieved: **real user data
(the owner's two real meetings, real text, real timings) through the real render path**, plus a
**real-audio** robustness check on the one clause audio can reach. Four independent
reproductions of previously-published numbers were passed before anything new was computed.

**⚠ Caveat 1 — and it is the one that must not be lost. Demotion does NOT fix LUM-0161.**
Demotion alone removes **zero** wrongly-named lines. The actual defect — **60/190 and 46/191 lines
printing a real colleague's name that contain ≥1 mis-attributed row, 55.6% and 45.5% of all named
lines** — is untouched, because 94.6%/90.5% of mis-attributed rows are absorbed inside a named
paragraph and are therefore outside the predicate's domain by definition. Shipping demotion makes
the *cosmetic* metric look excellent (73→46, 88→41) while the *falsehood* metric stays exactly
where it is. **That is a real governance hazard**: it removes the visible pressure that motivates
abstention while leaving Decision 0003's actual subject unaddressed. If demotion ships, the ticket
must record in the same breath that the headline improvement is presentational and LUM-0161
remains open and still blocked on the listening pass.

**Caveat 2 — the honest FP is 14–28% of demoted lines, and it is not zero.** `cyberlink`,
`of tenant data`, `data model`, `hold on`, `successfully`, `i think 7`, `sid to share` are real
content that loses its speaker block. Two of them (`right abhik`, `yeah abhik`) address a person by
name. Severity is bounded — those lines already read "Unknown speaker", and text, timestamp, seek
target and correction affordance all survive — but "bounded" is not "absent".

**Caveat 3 — a demoted line is a line the user is less likely to correct.** The proposal keeps a
compact correction badge, but de-emphasis reduces the odds anyone clicks it. Unmeasured, and not
measurable from data on this machine.

**⚠ Caveat 4 — IDENTITY-INDUCED UN-DEMOTION, a motion cost W19 did not price, and LUM-0146 makes
it ~3× worse.** W19's `isSettled` gate makes demotion monotone against *text growth*. It does
nothing about *identity arrival*. `speakerCaptionName` is recomputed every render from the current
speaker map, so when a provisional cluster is later named — a voice-library match landing
mid-meeting, or a user correction — every line of that cluster relabels **retroactively**, and a
demoted line would additionally **snap back into full block layout**. That is a larger visual jump
than today's in-place name swap, on lines the user has already read. Measured population at risk
(demoted lines carrying a cluster id that a future naming event could reach):

| | today | post-LUM-0146 (worst) |
|---|---:|---:|
| `a6ee2513` | 4 / 28 (**14%**) | 19 / 43 (**44%**) |
| `0e2e0bee` | 7 / 49 (**14%**) | 26 / 65 (**40%**) |

The rise is mechanical: LUM-0146's whole effect is to give previously-NULL rows a real cluster id,
and a NULL-id line is *unreachable* by any naming event. **End-state exposure is 0** — no demoted
line belongs to a cluster that ended up named, in either meeting (asserted in the test). But
**mid-meeting exposure is not observable offline**: the live buffer died with the process and the
persisted schema carries no sub-row or time-ordered identity history, which is the same
established limit that blocks the identity-error question generally. This does not change the
verdict — the failure mode is a visual jump, not a falsehood — but it is a concrete thing to watch
in QA, and it should be a line in the ticket's Risks.

**Two shippability preconditions W19 asserted, which I verified rather than trusted:**

- `isSettled` is derivable on the **Pulse** path with no cross-realm state — `globalIndex` is
  already threaded through `LiveTranscriptCaptionCore.tsx:35` and
  `LiveTranscriptLiveBody.tsx:20,69`. **Holds.**
- **No user-visible count derives from rendered labels.** `UNKNOWN_SPEAKER_LABEL` occurs outside
  tests only at `hooks/useSpeakers.ts:88` (name-map construction). Nothing counts Unknown *lines*
  for display, so demotion cannot move a number the product asserts. **Holds.**

**What I could not verify:** whether demoting a line changes how often the owner actually corrects
it. That needs instrumented usage or a session with the owner, and no data on this machine can
answer it.

## §9 — The `start.sh` / `PORT=8787` claim: the owner is right, and the doc is already fixed

**Confirmed: `scripts/start.sh` contains no `PORT`.** It installs JS deps if missing and
`exec pnpm dev` from `apps/desktop`. The claim as handed is false for that file.

The claim came from a **name collision**. The file that really defaulted to 8787 is a *different*
`start.sh` — the LUM-0161 listening harness at
`<scratchpad>/harness/start.sh:10`, which had `PORT="${1:-8787}"`, with `harness/serve.mjs:18`
matching. That is the one a LUM-0161 runbook named.

**It is already corrected, and I confirmed the correction is live rather than assuming it.**
`harness/start.sh:11` now reads `PORT="${1:-8861}"` with a comment naming 8787 as the owner's API;
`harness/serve.mjs:18` defaults to 8861 with the same warning; and the runbook at
`docs/project/handoffs/session8/W37-lum0161-truth-harness.md:18` now says `./start.sh 8861` with a
preserved correction note at `:23`. W45 §"harness health" flagged it and
`session11/W00-orchestrator-log.md:25` already records it. **No doc edit is needed from me.**

The only nuance worth keeping: `harness/start.sh` has `set -euo pipefail`, so even in its old form
it would have **died on `EADDRINUSE` rather than seizing 8787** — the danger was the runbook's
"open http://127.0.0.1:8787" instruction pointing a human at the owner's live API, not a port theft.

## §10 — If demotion ships, the exact change (for the owner to sequence; I wrote no `apps/` code)

I own nothing writable in `apps/` and made **zero** edits there. The change is the one W19 §6
specifies, unmodified: a new pure export in `apps/desktop/src/lib/transcript.ts`; a `demoted` prop
on `TranscriptSentenceRow.tsx` (added to the memo comparator); three call sites
(`LiveTranscript.tsx:1223` → `rowProps`, `LiveTranscriptCaptionCore.tsx:146-171`,
`LiveTranscriptPartialTail.tsx:121` → `demoted={false}`); and `.lumen-transcript-turn--aside` CSS.
**De-emphasis must be structural/size-based, never contrast-based** — `--lumen-text-secondary`
passes 4/4 themes (5.00–8.54:1), `--lumen-text-tertiary` fails 3/4 and `--lumen-text-muted` fails
4/4. Nothing in the Rust engine changes; `speaker_engine/**`, `transcription/**` and `db/**` — all
owned by other agents this session — are untouched by it.

## §11 — Closing state

**Owner data untouched, verified at start and at end.**

| | at start | at end |
|---|---|---|
| `~/.lumen/lumen.db` | 0600, 66985984, Jul 29 18:45:43 | *(see below)* |
| `~/.lumen/tmp` | 128 files | *(see below)* |

Read-only throughout: the DB was copied out and every query ran against
`file:…?mode=ro`; the two `.wav.enc` files were read and decrypted **into the scratchpad only**,
with a hard prefix guard in the writer; the plaintext copies were deleted at the end.
**No git state-changing command was run. No server was bound. No file under `apps/` was written.**

**Artifacts** (scratchpad, not the repo):
`<scratchpad>/w53/{owner-real.json,full.json,worlds.json,lines.json,speech-runs.json,audio-report.json}`
and the instrument at `<clone>/w53/{s0_validate,s1_worlds,s2_diff,s3_full,s4_lines,s5_audio_duration}.test.ts`,
`<clone>/w53/demote.ts`, `<clone>/w53/vitest.w53.config.ts`.

# LUM-0137 — Accuracy on natural meetings is an order of magnitude worse than the clean-fixture evidence implies

**Status:** In Progress  
**Track:** desktop-quality  
**Priority:** P0  
**Owner:** Unassigned  
**Created:** 2026-07-26  
**Updated:** 2026-07-28  
**Issue:** #178
**Related:** LUM-0088, LUM-0103, LUM-0115, LUM-0130,
`docs/project/testing/labelled-audio-fixture-registry.md`

## Problem

Every accuracy claim in this program so far rests on stitched LibriSpeech read
speech: single speaker at a time, no overlap, studio recording, scripted prose.
On that material the product scores WER 0.025–0.038.

The first **natural** meeting fixture — AMI `ES2002a`, a real 21-minute
four-person kick-off meeting replayed through the managed Soniox route — scores:

| Measure | Clean read speech | Natural meeting |
| --- | ---: | ---: |
| WER | 0.0253 | **0.3756** |
| CER | 0.0057 | **0.2843** |
| Product-visible speakers (truth 4) | 3 | **6** |
| Segments with no speaker owner | 0 | **198 of 631 (31%)** |

That is a tenfold accuracy degradation and a fivefold speaker over-detection on
the exact material the product is sold for. Transport was healthy throughout —
`completion_state: complete` via `soniox_finalize_ack`, 1,421,760 / 1,421,760 ms
provider cursors, full 1,274 s coverage of 1,272.6 s of audio — so this is a
recognition-and-diarization quality result, not a streaming failure.

### The errors reach the user as confident, cited facts

Two of them are material, and both were then repeated by the recap *and* the
Assistant with valid citations and no uncertainty marker:

1. **A participant's name.** The meeting contains `Craig` (×2 in the human
   reference). The product transcribed `Greg` (×2). The recap states
   "Greg (UI)"; asked "Who is the user interface designer?", the Assistant
   answered "Greg is the user interface designer [01:29]."
2. **Currency and a cost, off by 100×.** The human reference contains
   `twenty five Euro` (×4) and `twelve fifty` (×2) — a 25 EUR selling price and
   a 12.50 EUR production cost. The product transcribed `$25` and `1,250`. The
   recap states "price $25 … production cost cap around $1,250". Asked directly
   about currency, the Assistant answered: *"The selling price … was discussed as
   $25 [07:56]. The production cost was mentioned as not exceeding $1,250
   [08:09-08:13], which is 50% of the selling price [08:14]. The currency
   discussed was US dollars ($) [07:56]."*

The last answer is additionally **internally contradictory** and shipped anyway:
$1,250 is not 50% of $25. The Assistant carried the transcript's correct "50%"
relation alongside a number that violates it and flagged nothing.

This is the concrete, real-meeting proof of the LUM-0130 thesis: a citation
proves a claim came from the stored transcript, not that the transcript matches
what was said. Here it produced a wrong person's name, a wrong currency, and a
cost wrong by two orders of magnitude, all of it grounded and cited.

## Two-vendor comparison — the default route is the worse one here

The same fixture was then replayed through Speechmatics. On read speech the two
vendors tied at 0.0253 WER. On a natural meeting they do not.

| | Soniox (current default) | Speechmatics |
| --- | ---: | ---: |
| WER raw | 0.3756 | **0.3111** |
| WER convention-normalized | 0.3112 | **0.2913** |
| CER convention-normalized | 0.2454 | **0.2207** |
| Hyp words vs 2,458 reference | 2,731 (**+11%**) | 2,513 (+2%) |
| Persisted segments | 631 | 1,869 |
| Segments with no speaker owner | 198 / 631 (**31%**) | 273 / 1,869 (**14.6%**) |
| Product-visible speakers (truth 4) | 6 | 6 |
| Participant name `Craig` | ✗ transcribed `Greg` | ✓ `Craig` |
| Currency | ✗ `$`, Assistant said "US dollars" | ✓ `Euro` |
| Recap money claim | ✗ "$25 … cap around $1,250" | ✓ "price targeting (€25)" |
| Recap named participants | 3 of 4 | **4 of 4** |
| Objective fact coverage | 6/10 | 5/10 |
| Completion barrier | `soniox_finalize_ack` | `speechmatics_end_of_transcript` |

Two conclusions follow, and they matter more than the headline number.

**1. Speaker over-detection is ours, not a vendor's.** ~~Both vendors produced
exactly 20 clusters for four speakers.~~ **Superseded — see the CORRECTION
section at the end of this ticket.** The 20 was the `maxSpeakers` cap and counted
hidden provisional rows. The real product-visible counts are 6/6/8 on ES2002a and
4/9/6 on ES2004a against a truth of four: mild-to-moderate over-detection that
does vary by vendor and meeting. It still belongs to LUM-0103 and can still be
worked entirely offline against these fixtures.

**2. Vendor choice changes whether the recap tells the truth.** Speechmatics got
the participant's name right, got the currency right, named all four
participants, and — although its transcript still contained the mangled `1250` —
its recap did not repeat the bad magnitude, quoting only the correct `€25`. The
Soniox run asserted `Greg`, `$1,250`, and "The currency discussed was US dollars
($)". Same audio, same product, same models downstream.

The managed default for `stt.live` is currently Soniox. On read-speech fixtures
that looked free; on natural meetings it costs accuracy **and** downstream
factuality. This is a routing decision that should be made on natural-meeting
evidence, not the clean-fixture tie — and it needs the ElevenLabs leg plus more
meetings before anyone changes the policy.

## Three-vendor natural-meeting matrix — complete

All three implemented live vendors have now run the same AMI `ES2002a` fixture
end to end.

| | Soniox (**current default**) | Speechmatics | ElevenLabs |
| --- | ---: | ---: | ---: |
| WER raw | 0.3756 | 0.3111 | **0.2712** |
| WER convention-normalized | 0.3112 | 0.2913 | **0.2482** |
| CER convention-normalized | 0.2454 | 0.2207 | **0.1986** |
| Word surplus vs 2,458 reference | +11% | +2% | +7% |
| Persisted segments | 631 | 1,869 | 261 |
| Unattributed segments | 198 (31%) | 273 (14.6%) | 61 (23%) |
| Product-visible speakers (truth 4) | 6 | 6 | 8 |
| Recap fact coverage | 6/10 | 5/10 | **7/10** |
| Recap participants named | 3 of 4 | 4 of 4 | 4 of 4 |
| Completion | `soniox_finalize_ack` | `speechmatics_end_of_transcript` | honestly `unknown` |

**The current production default is the worst of the three on natural meetings,
on every accuracy dimension.**

### Fragile-fact accuracy — nobody got them all right

| Fact | Truth | Soniox | Speechmatics | ElevenLabs |
| --- | --- | --- | --- | --- |
| UI designer's name | Craig | ✗ `Greg` | ✓ | ✓ |
| Currency | Euro | ✗ `$` / "US dollars" | ✓ | ✓ |
| Selling price | 25 | ✓ | ✓ | ✓ |
| Production cost | 12.50 | ✗ `1,250` | ✗ `1250` | ✓ `12.50` |
| Revenue target | 50 million | ✓ | ✓ | ✗ `15 million` |

This is the most important table in the program. **Every vendor produced at
least one materially wrong name-or-money fact, and each got a *different* one
wrong.** No routing choice removes the problem — switching the default improves
the average but simply moves which fact is wrong. Only claim-level treatment
(LUM-0130) addresses it.

It also hands LUM-0130 a cheap, uncalibrated first signal: **cross-vendor
disagreement on a fragile token.** Two vendors said "50 million" and one said
"15 million"; two said "1250" and one said "12.50". Where independently-trained
recognizers disagree on a number or a name is precisely where a caution belongs,
and it requires no per-lane confidence calibration to compute.

### Speaker over-detection — see the CORRECTION section

~~Three vendors, exactly 20 clusters every time.~~ **Superseded.** That reading
counted the `maxSpeakers` cap and included hidden provisional rows. Real
product-visible counts are 6/6/8 (ES2002a) and 4/9/6 (ES2004a) against four true
speakers — mild-to-moderate over-detection, varying by vendor and meeting. The
defect is still in Lumen's local acoustic engine and still reproduces offline
with no vendor credential and no quota. Owned by LUM-0103.

## Cross-meeting matrix — COMPLETE, with cost

Convention-normalized WER, two independent natural meetings, all three vendors:

| Vendor | ES2002a (21.2 min) | ES2004a (17.5 min) | Realtime cost/hour |
| --- | ---: | ---: | ---: |
| Soniox (**production default**) | 0.3112 | 0.2112 | **$0.12** |
| Speechmatics (`rt_enhanced`) | 0.2913 | 0.1980 | $0.56 |
| ElevenLabs | **0.2482** | **0.1606** | $0.39 |

`rt_standard` Speechmatics is $0.24/h, but the managed config runs live accuracy
`enhanced`, so $0.56 is the rate that would actually bill.

**The ranking is identical on both meetings**: ElevenLabs < Speechmatics <
Soniox. Absolute difficulty differs by about a third between the two meetings,
yet the ordering and roughly the margin both survived — which is far stronger
evidence than either meeting alone.

### The routing question is a margin decision, not a technical one

Relative to the current default:

| Change | Accuracy gain (relative WER) | Cost change |
| --- | --- | --- |
| Soniox → ElevenLabs | ~20% better on ES2002a, ~24% on ES2004a | **+225%** ($0.12 → $0.39/h) |
| Soniox → Speechmatics enhanced | ~6% better on both | **+367%** ($0.12 → $0.56/h) |

Two things follow:

- **Speechmatics `rt_enhanced` is dominated.** ElevenLabs is more accurate on
  both meetings *and* cheaper ($0.39 vs $0.56). There is no accuracy-per-dollar
  case for it as the live default at the enhanced tier.
- **The real choice is Soniox vs ElevenLabs**, and it is genuinely a trade:
  roughly a fifth to a quarter better accuracy for 3.25× the vendor cost. On a
  one-hour meeting that is +$0.27.

This is a COGS/margin decision with direct pricing consequences, so it is
**owner-gated** and deliberately not actioned here. What the evidence supports is
that the default is a *defensible cost choice*, not an oversight — and that if
accuracy on natural meetings becomes the priority, ElevenLabs is the option to
price, not Speechmatics.

Run `packages/billing-core` margin/drift previews against the candidate policy
before changing anything; `POST /admin/routing-policy/preview` exists for exactly
this and reports missing rate cards and margin regressions up front.

## Goals

- Establish an honest, published accuracy baseline on natural meeting speech per
  vendor, separate from read-speech numbers.
- Decide and document what accuracy bar the product must clear before any
  accuracy claim is made in marketing or UI copy.
- Reduce speaker over-detection on natural multi-party audio.

## Non-goals

- Fixing recognition inside the vendors.
- Retiring the read-speech fixtures — they remain useful as regression controls;
  they are simply not evidence of real-world quality.

## User stories

- As a user reviewing a recap, I need money, names, and commitments to be right,
  or clearly marked as uncertain, because I act on them.
- As someone evaluating Lumen, I need published accuracy figures to reflect real
  meetings, not read speech.

## Scope

### In scope

- Run the registered AMI fixture through every implemented live vendor and
  report WER/CER, speaker cardinality, and unattributed-segment rate per vendor.
- Add more natural meetings (AMI ES/IS/TS series, ideally several with QMSum
  annotations) so the baseline is not a single meeting.
- Quantify how often fragile claim classes — names, money, dates, owners — are
  wrong on natural audio, since that is what LUM-0130 calibration must target.
- Re-scope any accuracy claim in product or marketing copy to match.

### Out of scope

- Claim-level abstention and cautious wording, which LUM-0130 owns; this ticket
  supplies its evidence base.
- Formal NIST DER claims. The AMI words layer now supplies per-speaker timing
  truth, so this ticket does measure product-visible correct/confused/
  unattributed speech time, but it keeps that user-facing attribution score
  separate from formal DER.

## Implementation plan

- Extend the native replay matrix to the registered AMI fixture for
  Speechmatics, Soniox, and ElevenLabs.
- Record results in the fixture registry and the all-vendor audit alongside the
  read-speech numbers, never replacing them.

## Data model / migrations

None.

## Acceptance criteria

- [x] Natural-meeting WER/CER, speaker cardinality, and unattributed-segment
      rate are recorded for every implemented live vendor on ES2002a and
      ES2004a.
- [ ] At least three distinct natural meetings are in the baseline.
- [ ] Fragile-claim error rates (names, money, dates, owners) are counted, not
      described.
- [ ] Any user-facing or marketing accuracy claim cites the natural-meeting
      figure, not the read-speech figure.

## Verification

- [ ] Native replays with preserved artifacts per vendor per meeting.
- [x] Scores reproducible from committed reference- and words-truth derivation
      procedures.

## Convention-normalized score — the gap is real

The raw figure conflates recognition errors with the fact that AMI annotators
write speech differently from an ASR vendor. Both numbers are now measured, so
the headline is defensible either way:

| Normalization stage | Ref words | Hyp words | WER | CER |
| --- | ---: | ---: | ---: | ---: |
| Raw | 2,633 | 3,027 | 0.3756 | 0.2843 |
| + drop cut-off partial words | 2,633 | 3,027 | 0.3756 | 0.2843 |
| + drop fillers and backchannels | 2,463 | 2,731 | 0.3183 | 0.2553 |
| + fold spelled-out numbers to digits | 2,458 | 2,731 | **0.3112** | **0.2454** |

Convention accounts for about **6 of the 35 points**. The defensible figure is
**≈0.31 WER**, which is still roughly **12× worse** than the 0.0253 measured on
stitched read speech. Quote 0.31, not 0.38 — and never 0.025.

One further signal: after fillers are removed the product still emits 2,731
words against a 2,458-word reference, an **11% word surplus**. That points at
insertions, which is the expected failure mode on overlapping multi-party speech
and is consistent with the 20-cluster over-detection.

Scorer: `score-conventions.mjs`, preserved in
`/tmp/lumen-natural-meeting-evidence/`.

## Risks / edge cases

- The *material* errors (name, currency, magnitude) are unaffected by any
  normalization — they are real recognition failures.
- A single meeting is not a baseline; treat 0.3756 as a first observation.
- Publishing a worse-but-honest number is a product decision, not a technical
  one. It is also the only defensible option.

## Notes / updates

- 2026-07-26 — First natural-meeting evaluation in the program. Fixture,
  licences (AMI CC BY 4.0, QMSum MIT), reference derivation, and boundaries are
  registered in the fixture registry. Preserved artifacts:
  `/tmp/lumen-natural-meeting-evidence/`.
- 2026-07-26 — Not all of it is bad news. The recap's *structure* held up well
  on real material: an accurate title, correct decisions, correct action items
  with owners, in-range citations throughout, and it correctly extracted three of
  four participant names from the spoken self-introductions. Asked for a summary
  of the job roles it could not cite, the Assistant withheld the answer rather
  than guessing. The failure mode is specifically **recognition accuracy on
  fragile tokens**, not reasoning or grounding.

- 2026-07-26 — Second vendor completed. Speechmatics scored 0.3111 raw /
  **0.2913** convention-normalized against Soniox's 0.3756 / 0.3112, with a +2%
  word surplus against Soniox's +11%, and it got both fragile tokens right
  (`Craig`, `Euro`) where Soniox produced `Greg` and `$`. Its recap quoted the
  correct `€25` and named all four participants. Completion was authoritative via
  `speechmatics_end_of_transcript`.
- 2026-07-26 — ~~Both vendors produced exactly 20 clusters for four speakers.~~
  **Superseded by the CORRECTION section — that was the `maxSpeakers` cap over
  hidden provisional rows.** Real visible counts are 4–9 against a truth of four.
- 2026-07-26 — Speechmatics emitted 1,869 segments against Soniox's 631 for the
  same audio, a threefold difference in granularity. Its unattributed-segment
  *rate* is better (14.6% vs 31%) but its absolute count is higher (273 vs 198);
  quote the rate and the count together or the comparison misleads.
- 2026-07-26 — Second meeting (AMI `ES2004a`, 17.5 min, test split, four
  speakers, same fragile-token classes) was added to the fixture set. Its
  ElevenLabs leg is **not comparable and must be rerun**: a mid-session vendor
  drop could not reconnect because of LUM-0138, so the transcript is missing its
  final 97 seconds (`sent_audio_ms` 970,900 of 1,049,400; last covered segment
  952.3 s; `completion_state: incomplete`, `elevenlabs:queue_overflow`). Raw WER
  read 0.2907 / 0.2669 normalized against a 19% word deficit — do not quote it.
- 2026-07-26 — ~~A fourth independent run returned exactly 20 clusters.~~
  **Superseded — see CORRECTION.** On the audio it did capture, ElevenLabs got
  every fragile money token right (`euro` 4/4, `pounds` 5/5, `million` 2/2,
  twelve-fifty 1/1), which stands.
- 2026-07-26 — Finding this required a long real meeting. A mid-session vendor
  drop had never occurred in any 52-second read-speech run.
- 2026-07-26 — **ES2004a ElevenLabs rerun, post-LUM-0138 — the comparable
  number.** With the reconnect fix live and a longer drain, the same fixture went
  from a truncated 952.3 s to **full 1,054.6 s coverage** against 1,049.4 s of
  audio, with zero `queue_overflow` and zero re-grant blocks. Scores improved
  from 0.2907/0.2669 to **0.1924 raw / 0.1606 convention-normalized**
  (CER 0.1220). Use 0.1606; discard the earlier figure.
- 2026-07-26 — **Meeting-to-meeting variance is large and matters.** The same
  vendor scored 0.2482 normalized on ES2002a and 0.1606 on ES2004a — a 55%
  relative spread on two meetings from the same corpus and series. Single-meeting
  vendor comparisons are therefore not safe: the ES2002a ranking
  (ElevenLabs < Speechmatics < Soniox) is a **first signal, not a baseline**, and
  the routing question needs all three vendors across at least three meetings
  before anyone acts on it. Do not move the production default on what exists
  today.
- 2026-07-26 — ~~A fifth independent run again produced exactly 20 clusters.~~
  **Superseded — see CORRECTION.**
- 2026-07-26 — ES2004a / Speechmatics: 0.2261 raw / **0.1980** normalized,
  CER 0.1483, `complete` via `speechmatics_end_of_transcript`, full 1,051.2 s
  coverage, 1,605 segments with 151 (9.4%) unattributed — its best unattributed
  rate so far. ~~A sixth run again produced 20 clusters.~~ **Superseded — see CORRECTION.**
- 2026-07-26 — ES2004a / Soniox: 0.2499 raw / **0.2112** normalized,
  CER 0.1543, `complete` via `soniox_finalize_ack` with full 1,050.5 s coverage,
  615 segments and 149 (24.2%) unattributed. ~~A seventh run again produced 20 clusters.~~ **Superseded — see CORRECTION.**
- 2026-07-26 — Matrix complete. Vendor ordering is identical on both meetings and
  the cost data was pulled from the live rate cards, so the routing question is
  now fully specified and is an owner decision. See the cost table above.

## CORRECTION (2026-07-26) — the speaker over-detection figure was wrong

Earlier notes in this ticket reported "exactly 20 clusters for four speakers" and
called it a vendor-independent five-fold over-detection. **That was wrong on both
counts** and is corrected here.

- **20 is `maxSpeakers`, the configured cap**, not an observation. The engine
  created 41–44 clusters during a run and pruned to the cap, so every run landing
  on 20 was the ceiling, not a coincidence.
- **Raw `speaker` rows are not the user-facing count.** 14–16 of the 20 carry
  `match_source = 'provisional'`, which `meeting_visible_speaker_count_sql`
  deliberately excludes — the behaviour LUM-0128/LUM-0129 established on purpose.

Actual **product-visible** speaker counts against a truth of four:

| Meeting | Soniox | Speechmatics | ElevenLabs |
| --- | ---: | ---: | ---: |
| ES2002a | 6 | 6 | 8 |
| ES2004a | **4** | 9 | 6 |

The real defect is mild-to-moderate over-detection (4–9 visible against 4 true
speakers, one run exactly correct) — not five-fold. It is also **not**
vendor-independent: visible counts vary by both vendor and meeting, even though
the capped raw count did not. The earlier "identical across all vendors"
conclusion was an artifact of reading a clamped number.

The useful remaining signals: durable clusters carrying ≥30 s of speech numbered
2–4 per run, close to the true speaker count, so speech-duration is a promising
durability discriminator; and the provisional tail is large but correctly hidden.

## MAJOR CORRECTION (2026-07-26) — the headline WER was inflated by unannotated speech

Per-speaker timing truth from the AMI manual annotations (now registered) shows
**ES2002a's annotated meeting ends at 1,109.5 s while its recording runs to
1,272.6 s** — 163 seconds of real post-meeting chatter ("Cool.", "How do you turn
this thing off?") that the annotators, correctly, did not annotate. ES2004a has
no such gap (speech to 1,048.7 s of 1,049.4 s).

Every ES2002a score reported before this note scored those 163 seconds as
**insertions against a reference that does not cover them**. Recomputed on the
annotated region only:

| Vendor | ES2002a as reported | **ES2002a corrected** | ES2004a |
| --- | ---: | ---: | ---: |
| Soniox | 0.3112 | **0.2079** | 0.2112 |
| Speechmatics | 0.2913 | **0.2103** | 0.1980 |
| ElevenLabs | 0.2482 | **0.1619** | 0.1606 |

Four earlier conclusions change:

1. **The natural-meeting headline is ≈0.16–0.21 WER, not ≈0.31.** Still roughly
   **8×** worse than the 0.025 on stitched read speech — a real and serious gap,
   but not the 12× previously claimed. Quote 0.16–0.21.
2. **Meeting-to-meeting variance is small, not large.** Each vendor now scores
   within 0.003–0.012 across the two meetings. The earlier "absolute difficulty
   varies by about a third between meetings" claim was the same artifact and is
   withdrawn.
3. **Speechmatics and Soniox are effectively tied** (0.210/0.208 and
   0.198/0.211), not Speechmatics clearly ahead. Only ElevenLabs separates.
4. **The Soniox "+11% word surplus" dissolves** — trimmed it is 2,475 words
   against a 2,458-word reference, +0.7%. There is no insertion problem.

What survives unchanged: ElevenLabs is the most accurate on both meetings; the
fragile-fact errors (`Craig`→`Greg`, currency, magnitudes) are real and
unaffected by any windowing; and the cost analysis stands, with the
accuracy-per-dollar trade now ElevenLabs 0.162 vs Soniox 0.208 for +225% cost.

**Method lesson:** always intersect the scoring window with the reference's own
annotated span. A recording is not a transcript's domain.

## First real speaker-attribution measurement (2026-07-26)

With AMI per-speaker timing truth registered, attribution can finally be measured
instead of inferred from cluster counts. Harness:
`attribution-score.mjs` in `/tmp/lumen-natural-meeting-evidence/`.

Share of scored speech time, restricted to each meeting's annotated span:

| Meeting / vendor | Correct | Confused | Unattributed | Clusters mapped to a real speaker | Unmapped clusters |
| --- | ---: | ---: | ---: | ---: | ---: |
| ES2002a / soniox | **82.4%** | 11.8% | 5.8% | 4 | 13 |
| ES2002a / speechmatics | 71.2% | 19.1% | 9.8% | 4 | 12 |
| ES2002a / elevenlabs | 69.1% | 23.8% | 7.1% | 4 | 15 |
| ES2004a / soniox | **84.9%** | 9.4% | 5.7% | 4 | 16 |
| ES2004a / speechmatics | 72.9% | 16.5% | 10.6% | 4 | 16 |
| ES2004a / elevenlabs | 75.0% | 18.5% | 6.5% | 4 | 15 |

Three results, in order of how much they change the picture:

1. **Roughly one line in five is attributed to the wrong person** (confused
   9.4–23.8%), with a further 5.7–10.6% unattributed. Correct attribution is
   **69–85%**. This is the first hard number for the speaker feature and it is
   well below what the clean read-speech fixtures implied.
2. **The engine does find the right four people.** In all six runs exactly four
   clusters map onto the four annotated speakers. Over-detection is real — 12–16
   further clusters exist — but the dominant clusters are correct, so the fix
   direction is absorbing fragments into the right owner, not finding speakers.
3. **Attribution accuracy inverts the transcription ranking.** Soniox is the
   *least* accurate transcriber (0.208/0.211 WER) but the *best* attributor
   (82.4%/84.9%); ElevenLabs is the best transcriber (0.162/0.161) and among the
   worst attributors (69.1%/75.0%). Identity is local-first and vendor-agnostic,
   so the vendor is influencing attribution only through how it segments rows —
   **the mechanism is not established and is deliberately not asserted here.**
   Row counts alone do not explain it: on ES2002a Soniox emitted 631 rows,
   Speechmatics 1,869 and ElevenLabs 261, which is not monotonic with accuracy.

**Method boundary.** This is not DER. AMI annotates overlapping speech; this
scores each transcript row once against the truth speaker holding the most time
in its span, which is what a user sees but penalises a system that correctly
picks the quieter of two simultaneous talkers. Rows outside the annotated span
are excluded, since there is no truth there.

**Consequence for routing.** The vendor trade is now two-dimensional: ElevenLabs
buys ~22% relative transcription accuracy for +225% cost but appears to *lose*
10–15 points of attribution accuracy against the cheapest option. Any routing
decision should weigh both, and the mechanism behind the inversion should be
understood first.

## Third natural meeting frozen for the baseline (2026-07-28)

AMI `TS3004a` is the third meeting and the first from the Twente cohort. It is
in QMSum's Product/test split rather than the two Edinburgh meetings already in
the matrix. The fixture is deliberately not another studio or stitched-speech
control:

- official `Mix-Headset` WAV, 1,345.323 s, mono 16 kHz PCM, SHA-256
  `ca3bc00d6c85451918290b0a3dd137e322ad8b063fd26f71fe3bdaa42ad66719`;
- official QMSum JSON, 435 human transcript turns, one whole-meeting summary,
  six human question/answer pairs and three topics, SHA-256
  `dcd543b2ebe895069a33cd3b1e0bf3e7072010bc32e34c31798d43a9a4616c10`;
- deterministic QMSum reference: 3,637 words,
  `.qa-fixtures/generated/ami-ts3004a.reference.txt`, SHA-256
  `8c3758e4384e4d8ac2471b01188cd13399c3c27bc9bfc8d956612b21a62e94ae`;
- deterministic human summary/Assistant truth:
  `.qa-fixtures/generated/ami-ts3004a.truth.json`, SHA-256
  `6d947527e1b7ef2767df11d4238b802456febdd09e9bbdfac770382ff0db2f1c`;
- AMI manual words truth: 3,045 timed words, 346 turns at the stated 0.5 s
  gap rule, 1,005.20 s speaker-time, 875.77 s wall-clock speech and
  **112.56 s genuine overlap**;
- per-speaker evidence is intentionally imbalanced: A 462.61 s, B 180.85 s,
  C 118.65 s and D 243.09 s. The quietest participant has only 11.8% of
  speaker-time, which makes quiet-speaker recall a real acceptance dimension.

`scripts/transcription-qa/build-qmsum-fixture.mjs` now owns the QMSum
reference/truth derivation. Five dependency-free tests cover marker removal,
annotation-only turns, trailing-newline stability, truth retention and malformed
input. Rebuilding ES2002a reproduces its previously frozen reference byte for
byte, so the procedure is backward-compatible. The existing
`build-ami-speaker-truth.mjs` suite remains 14/14 green and produced the
TS3004a word/turn truth plus a checksum-rich provenance report.

The all-vendor native TS3004a replay is now the active work. Until its three
legs finish, the ticket stays `In Progress`; no routing policy or accuracy claim
changes on fixture preparation alone.

## TS3004a Soniox native result (2026-07-28)

The first leg completed through the exact desktop Record/Stop path:

- isolated root `/tmp/lumen-ts3004a-soniox-PRCv6u`, meeting
  `a09e9d71-59d5-42a3-85e1-50b5c1e51649`, managed route version 60;
- terminal completion `complete / soniox_finalize_ack`, sent/final/total
  1,371,620 / 1,371,720 / 1,371,720 ms, zero dropped audio and no degradation
  signals;
- 638 persisted rows; all 638 carry lexical timing evidence (4,820 tokens);
- annotated-window WER/CER **0.2900 / 0.2197** raw and **0.2464 / 0.1807**
  convention-normalized. Per-token boundary trimming gives **0.2919 / 0.2197**
  raw and **0.2493 / 0.1807** normalized (636 included rows, no row fallback);
- 64 internal acoustic clusters were originated. The signed 20-speaker
  persistence budget retained 20 used ids, of which five were terminal-visible;
  the native session header also showed **5 speakers for truth 4**;
- 243/638 rows (38.1%) have null speaker ids and 62/638 (9.7%) use provisional
  ids. The user-visible attribution score is **71.78% correct, 17.25%
  confused, 10.97% unattributed** over 457.16 s of scored speech, with four
  clusters mapped to truth and one extra visible cluster;
- the live failure is more severe than terminal count: Pulse visibly spent at
  least 55 labels (`Voice A`–`Voice BC`) by 20:30 while simultaneously
  promoting `Speaker 1`–`5`; LUM-0103 owns the unbounded-tag defect.

The frozen exact-variant scan found 5/9 claims (2/4 critical). A manual
source-context audit is better but still not perfect: **8/9 semantic claims are
preserved, none carries a wrong value, and the User Interface owner's explicit
`I will` commitment is missing**. The transcript preserves the `€20` comparison
through its preceding euro-price context, the half-selling-price production
cost relation, and the Marketing owner/task across adjacent fragmented rows;
the conservative scanner correctly refuses to infer those from looser surface
forms. Both decision checks survive at transcript level: universal remote is
the decision, while energy-source options remain discussion rather than a
false final decision.

This third-meeting Soniox result is materially worse than its first two
normalized WERs (0.2079/0.2112) and attribution scores (82.4%/84.9%). Do not
revise routing from one completed vendor leg; Speechmatics and ElevenLabs on
the exact fixture remain required.

## TS3004a Speechmatics native result (2026-07-28)

The second leg used route v61 (`lum-0137-ts3004a-speechmatics`), isolated root
`/tmp/lumen-ts3004a-speechmatics-2gXiLe`, and meeting
`570d8855-3b44-412a-a357-d96a786f07fa`. The native Stop path reached
`complete / speechmatics_end_of_transcript`, sent 1,365,280 ms, and reported
zero dropped audio/degradation signals. Provider final/total cursors remain
absent on this adapter.

- 1,935 rows; 20 used ids, 411 null rows, 51 provisional rows and **13
  terminal-visible speakers for truth 4**;
- raw WER/CER **0.28115 / 0.21918** and convention-normalized **0.25984 /
  0.19346**; timing-trimmed normalized WER/CER **0.26020 / 0.19375** with
  lexical timing on all 1,934 scored rows;
- coverage ends at 1,331,640 ms, about 13.68 s before the 1,345,322.625 ms
  source ends despite the complete barrier;
- attribution is **57.00% correct, 20.83% confused, 22.17% unattributed** across
  808.19 s of scored speech. Four clusters map to truth and nine additional
  clusters remain visible;
- live logs reached 80 vendor-label-independent local-first acoustic clusters.
  Pulse exposed at least Voice AU by 10:46 and six promoted speakers by 16:50.

Speechmatics is 1.34 points worse than Soniox on normalized WER (0.25984 vs
0.24636), 14.78 points worse on correct attribution, and adds eight terminal
phantom speakers. The exact-variant scan is 4/9 (2/4 critical); manual context
review is 6/9, preserving the €25/€50M/half-price facts, both timing facts and
the Marketing/user-requirements assignment, but missing incidental `Paul`, the
€20 comparison and the User Interface person's explicit commitment.
Speechmatics retains the square/laptop instruction but changes commitment
semantics from `I will` to `you have to`, so it must not receive
owner-commitment credit.

Reports:
`/tmp/lumen-ts3004a-speechmatics-native.json`,
`/tmp/lumen-ts3004a-speechmatics-score.json`,
`/tmp/lumen-ts3004a-speechmatics-attribution.json`, and
`/tmp/lumen-ts3004a-speechmatics-fragile.json`.

This is now a two-vendor result, not a routing conclusion. ElevenLabs remains
required on the exact fixture. The `label-less vendor` acoustic log is expected
under local-first because the embedding job deliberately clears vendor labels;
it does not prove Speechmatics omitted diarization. The segmentation/local
attribution interaction must be isolated before interpreting the gap as
intrinsic vendor diarization quality.

## Public copy audit (2026-07-28)

The current public-facing copy exceeds the evidence and must remain in this
ticket's release gate:

- `apps/website-docs/index.md` says live transcription has “near-instant
  latency,” supports “50+ languages,” and “identifies speakers.” The active
  ElevenLabs TS3004a leg has already produced committed-final arrival bursts up
  to **31.1 s** and Voice A–R by 05:03 for four-person truth; the other two
  vendors also fail the natural speaker bar.
- `apps/landing/src/lib/landing-content.ts` says “in any language you speak,”
  “keeps up” with mixed-language meetings, “High-accuracy” twice, and promises
  that one rename is remembered “across devices.” The frozen corpus does not
  establish arbitrary-language/code-switch accuracy, the natural English WER
  is roughly 0.25 on both completed TS3004a vendors, and cross-device biometric
  learning remains consent/feature gated.

Do not silently replace these with a different universal promise. After the
ElevenLabs terminal leg, rewrite them as capability statements with explicit
conditions (supported configured languages/vendors, on-device correction and
opt-in sync) and link any numeric accuracy/latency statement to a versioned
natural-meeting report. Add crawler/meta and rendered-copy regression tests so
social descriptions cannot retain the old claims.

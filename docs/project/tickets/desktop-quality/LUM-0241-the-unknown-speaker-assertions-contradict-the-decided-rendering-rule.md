# LUM-0241 — The "Unknown speaker" assertions contradict the decided rendering rule

**Status:** Todo
**Track:** desktop-quality
**Priority:** P2
**Type:** quality
**Owner:** Unassigned
**Created:** 2026-08-22
**Updated:** 2026-08-26
**Issue:** #303
**Related:** LUM-0230, LUM-0192, LUM-0240, LUM-0242

## The mismatch

Three assertions in `apps/desktop/src/lib/meetingCaptionQuality.test.ts` require that **no** row
reads `Unknown speaker`:

- `does not leave a row reading "Unknown speaker"`
- `does not leave a row with no speaker at all reading "Unknown speaker"`
- `leaves no row reading "Unknown speaker" once the meeting has ended`

On 2026-08-22 the owner delegated, and the orchestrator decided and recorded (LUM-0230), the
rendering rule for simultaneous speech: **when Lumen genuinely cannot tell who spoke, the row stays
its own unattributed row reading `Unknown speaker`** rather than borrowing a neighbour's name. That
decision was researched against shipping products and captioning standards and confirms the owner's
own earlier preference that an unattributed row beats a wrong name.

So these three assertions now demand the opposite of the decided policy for exactly the population
the policy is about.

## Why this is visible now and was not before

On the repaired capture lane (LUM-0240) the unattributed rows across three vendors fell from 51 to
11, and **ten of the eleven are genuine simultaneous speech**; one is solo. Before the lane was
honest, the assertions were red for a real reason and the mismatch was hidden underneath it. Now
the residue is almost entirely the case the policy explicitly blesses.

## Scope

Make each assertion measure the defect the owner reported rather than the policy's own correct
output, on the same pattern already applied and independently reviewed twice in this repo (the
mislabel tie-break floor and the named-only header count):

- **Fail** on a row left unattributed that the engine had evidence to name — that is the reported
  symptom.
- **Report, always printed and never hidden**, the count of rows left unattributed because the span
  is genuinely multi-speaker, with their spans, so the residue stays visible and a regression in it
  is still obvious.
- Leave the third assertion's end-of-meeting framing intact; it is now meaningful, because the lane
  finally runs the end-of-meeting repair.

## Out of scope

- The "folds every unattributed fragment into the turn it belongs to" assertions. They are red on
  purpose (naming versus membership) and that decision stands.
- Any engine change. This ticket is about what the instrument measures.

## Acceptance

- A row the engine could have named and did not still fails, provably: red-proof against a capture
  that contains one.
- A genuine overlap row does not fail, and its count is printed on every run.
- The before/after count per assertion per vendor is recorded.

## Why it is not filed as "make the suite green"

Weakening a gate to make a number look better is the failure mode this repository has reverted more
than once, and there is a standing memory that row-purity metrics are purchasable. This change must
be reviewed independently, must be red-proofed in both directions, and must not be made by whoever
is trying to close the sitting. That is why it is a tracked ticket rather than a last-minute edit.

## 2026-08-26 — corrected by independent diagnosis: this ticket was wrong about two of its three assertions

An independent multi-agent classification of all 16 remaining red assertions read the captures row
by row and **contradicts this ticket on the part that matters**. Recording it here in full, because
acting on the original scope as written would have hidden five real defects across all three
vendors.

Alignment was established first, so every number below rests on a checked reading: adding 720 s to a
row's `start_ms` is the correct truth offset — 0 of 267 speechmatics, 0 of 54 soniox and 0 of 60
elevenlabs terminal rows sit over no truth word, against 124/16/19 at offset 0 and 88/10/14 at 360.

### Wrong: the two dwell assertions are not policy residue. Keep them red.

This ticket names three assertions and buckets them together. Two of them —
`does not leave a row reading "Unknown speaker"` and `does not leave a row with no speaker at all
reading "Unknown speaker"` — are **not** a ban on Unknown rows. They are a **5 000 ms dwell budget**
(`MIN_CONFIRMED_LOCAL_SPEECH_MS`). This ticket's phrasing of them as "require that **no** row reads
`Unknown speaker`" is a misreading, and the scope built on it is unsafe.

Row by row, **five of the seven stuck rows are rows the engine eventually named**, which is proof
the evidence existed and the engine merely took 7.2 s to 43.2 s to use it:

| vendor | row | dwell | outcome |
| --- | --- | --- | --- |
| speechmatics | "Simplification of symbols. You could think of." | 43 200 ms | named (wrongly) at frame 335 |
| speechmatics | "TV remote videos and things, but basically on of" | 13 440 ms | named |
| soniox | "Yeah." | 8 400 ms | named at frame 419 |
| soniox | "From TV videos and things, but basically on/off" | 7 200 ms | named |
| elevenlabs | "what you're" | 8 160 ms | named at frame 335 by `finalize_adjacent` |

That is exactly the defect LUM-0230 wrote down: *a row that ends up correct after two minutes of
`Unknown speaker` passes the first test and fails the reader.* Only the two never-named elevenlabs
rows (84 000 ms and 12 960 ms, both genuine overlaps) are policy residue, and **removing them
changes nothing** — all six failures stay red on the latency rows alone. Re-scoping these two
assertions would have bought a green over five real latency defects.

Do not raise the 5 000 ms budget either: the file already records that an earlier ten-second version
passed while the defect was happening.

The only change worth making to these two is **reporting-only**: print the two populations
separately — attribution latency (rows eventually named) versus never-named residue — so that when
the latency defects are fixed, nobody re-scopes the whole gate to clear the residue.

Related, and also not a gap: the soniox terminal Unknown row at 110.16–110.34 s ("Right.") does not
appear in the dwell failures because it first renders at frame 485 of 502, so its dwell is about
4 080 ms — inside the budget. Do not "fix" its absence.

### Right: the end-of-meeting assertion is genuine policy residue.

`leaves no row reading "Unknown speaker" once the meeting has ended` fails on exactly **three
rendered rows**, and all three are genuine simultaneous speech with no nameable interjector:

- soniox 110.16–110.34 s "Right." — truth B, C and D all speaking across the span
- elevenlabs 31.30–32.80 s "like that. Yeah." — D 1.50 s / B 0.67 s
- elevenlabs 97.80–98.40 s "my granddad can" — A 0.60 s / B 0.60 s, an even split with no majority

This is the population LUM-0230 blesses, and this ticket's scope for it stands.

### Wrong: the "folds" assertions are in scope, not out of it.

This ticket's "Out of scope" says the folds assertions are red on purpose. That rests on the
2026-08-21 note, which **predates** the 2026-08-22 LUM-0230 decision. Measured today, the two
`folds every unattributed fragment into the turn it belongs to` failures are the **same three rows**
as the end-of-meeting failures, counted a second time — once by speaker id (line 541) and once by
resolved label (line 595). On this capture no terminal cluster is unpromoted, so the two predicates
are provably the same test. Keeping one and re-scoping the other makes the suite say two different
things about three identical rows. **Treat both assertions in one change.**

### The red-proof this ticket under-specifies

Acceptance here demands a red-proof that a nameable-but-unnamed row still fails. **Today's captures
contain no such rendered row** — all three survivors are genuine overlaps — so the capture cannot
supply the forward proof, and the re-scoped gate would ship green with nothing behind it.

Red-proof it **off-capture**, in both directions, on the pattern already blessed in this repo for
`MAX_DIRECT_CONTINUATION_GAP_MS` in `speakerContinuation.test.ts`: a synthetic pair, one
unattributed row over a single-speaker truth span (must FAIL) and one over a two-speaker span (must
PASS), plus the archived `speechmatics-meeting-e0efb17e9c734f1b8000a5876d598996-*.json` capture used
the way DECISION 1 used it. Record before/after counts per assertion per vendor (folds 0/1/2,
end-of-meeting 0/1/2 today).

One honest caveat to write down rather than lean on: at the **raw-final** level speechmatics does
hold exactly one solo unattributed fragment — 31.92–32.12 s "don't", 199 ms, truth D alone, inside
`turn-6557b42c6f674` — but it never reaches the screen as Unknown because it is absorbed into a
named row, which is LUM-0242's defect. At 199 ms it is below the embedder's floor and too thin to
serve as this gate's red-proof.

### Two traps for whoever implements this

1. The "genuinely multi-speaker" predicate must **not** be "any truth overlap at all". A 0.13 s
   brush from a second speaker would excuse a row that is 88 % one person's. Require a real
   second-speaker contribution (at least `MIN_MINORITY_WORDS` by the same midpoint machinery), or
   the gate is purchasable.
2. Once this gate stops failing on never-named rows, the two dwell assertions become the only thing
   standing between the product and "leave everything Unknown forever". This change and those
   assertions have to be reasoned about together, and the re-scoped gate is what closes that escape
   hatch.

`meetingCaptionQuality.test.ts` has no truth loader, so either import the truth words or put the
asserting half in `meetingRowTruth.test.ts`, which already computes `unnamedRows` (speechmatics 0,
soniox 1, elevenlabs 2) and prints it without asserting on it.

### Standing warning, unchanged

Before reading any of these numbers as acceptance, **confirm `.qa-fixtures/live-sequence` exists**.
With it renamed away, `meetingCaptionQuality.test.ts` reports 94 passed, 24 skipped, zero failures —
a fully green run over no evidence at all.

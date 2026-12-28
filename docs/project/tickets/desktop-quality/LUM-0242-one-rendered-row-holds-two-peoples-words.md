# LUM-0242 — One rendered row holds two people's words

**Status:** Todo
**Track:** desktop-quality
**Priority:** P2
**Type:** bug
**Owner:** Unassigned
**Created:** 2026-08-26
**Updated:** 2026-08-26
**Issue:** #304
**Related:** LUM-0207, LUM-0223, LUM-0230, LUM-0232, LUM-0241

## What happens

Three Speechmatics rows render one speaker's header over a span that contains a second speaker's
sentence. This is the owner's reported problem 3 ("naming one speaker to another") in its
row-membership form, and problem 2's other half — the paragraph reads as one person saying
something they did not say.

`meetingRowTruth.test.ts > never renders a row mixing finals attributed to two different people`
fails on speechmatics for these rows, on the newest speechmatics generation in
`.qa-fixtures/live-sequence/`:

| row span | majority owner | minority | minority words |
| --- | --- | --- | --- |
| 15.4–35.1 s | B | D | 13 |
| 38.2–62.9 s | B | D | 12 |
| 99.0–110.6 s | B | D, plus a third cluster on the last 200 ms | 12 |

Soniox and ElevenLabs have **zero** such rows, so this is one vendor's shape, not a general one.

## The mechanism, measured

Across the whole capture there are exactly **three** turn keys holding more than one non-null
cluster, and they are exactly these three rows. A rendered row is one backend turn key, so the
question is why one key stayed open across a speaker change.

Two facts decide it, both read directly from the capture rather than inferred:

1. **Every final in all three rows carries the same provider token, `p0001`.** Speechmatics never
   signalled a speaker change anywhere in 15.4–35.1 s, 38.2–62.9 s or 99.0–110.6 s.
2. **Every boundary final commits with `speaker_id: null`.** Not one of them had a cluster when it
   was appended. The cluster arrives later, from a `local_first_window` or `finalize_local_timeline`
   heal, and by then `late_owner_healing_never_changes_turn_membership` correctly forbids the heal
   from moving the row.

So the final lands in `reserve`'s `(None, Some(current))` arm
(`live_transcript_buffer.rs:2263`). That arm is already written to handle this exact case and its
comment already names it:

> Soniox and Speechmatics had the opposite failure: their token routinely does NOT change across a
> short handoff, so a matching token filed the incoming speaker's first thin final under the
> outgoing speaker's name.

Its rule is right: if the sole voice heard in the span is the membership's owner, reuse; if it is
somebody else, split; if **nobody** was heard, fall back to the provider token. At every one of
these boundaries `sole_voice_heard` is `None` — the embedding has not landed yet — so it falls back
to the token, and the token never changes. The turn stays open, and the row is frozen before the
evidence exists.

## Refuted: this cannot be fixed at commit time

A proposed fix — "close a backend turn when a final resolves to a different cluster than the turn's
current owner, at commit time" — was checked against the capture and is a **no-op**. That rule
already exists (`acoustic_compatible`'s `(Some(incoming), Some(current)) => incoming == current`)
and it never fires here, because at commit time the boundary final resolves to *nothing*.

A time bound on the bridge was checked too, and it does not separate the populations. Measuring
membership age at each bridge point:

- benign bridges that **must** keep reusing (unattributed runs that later heal to the same cluster):
  600 ms, 1 160 ms, 1 840 ms, 5 040 ms, 6 040 ms, 9 000 ms, 10 040 ms, 12 840 ms, 13 800 ms,
  18 200 ms
- the three bad bridges: 4 400 ms, 8 040 ms, 15 840 ms, 21 840 ms

They overlap almost completely. Any bound that catches the bad ones destroys most of the good ones.

This is not a tuning problem. At the instant a boundary final commits, the engine holds **identical**
information in the benign and the defective case: same provider token, no acoustic opinion, no
cluster. The distinguishing evidence arrives 1–4 s later from the embedder.

## Scope

Given the above, only two directions can work, and picking between them is design work, not a patch:

1. **Get the acoustic evidence sooner**, so `sole_voice_heard` is populated at the boundary and the
   existing arm splits correctly with no new rule at all. This is the same axis as the owner's
   problem 4 and this run already moved first-speaker evidence from 4.08 s to about 2.2 s. If the
   embedder can answer within the handoff, this defect disappears without a policy change.
2. **Allow a bounded, reader-safe correction after the fact.** This collides head-on with
   `late_owner_healing_never_changes_turn_membership`, which exists to stop settled rows moving
   under a reader — the owner's problem 2. Any proposal here must say why it is not reflow.

## Out of scope

- **Refusing the heal** so the disagreeing finals stay unattributed. That turns the row's second
  speaker into unnamed text inside the first speaker's paragraph. The assertion would go green while
  the reader still sees B's sentence in D's row: a bought green, and it destroys correct
  information.
- **Splitting rows on `speaker_id` in `transcript.ts`.** `opensMembershipRow` (lines 84–95) decides
  membership purely from `turn_key` whenever a key is present and consults `speaker_id` only in the
  no-key fallback. Splitting downstream breaks that invariant and the healing invariant both.

## Acceptance

- Turn keys holding more than one non-null cluster: **3 / 0 / 0** today
  (speechmatics / soniox / elevenlabs) must reach **0 / 0 / 0**, measured by an always-printed
  count so the mechanism is measured rather than inferred from the row metric.
- `never renders a row mixing finals attributed to two different people` goes from 4 failing rows to
  1 on speechmatics — the remaining one (62.9–74.6 s) is a scorer artifact tracked separately and
  must **not** move as a side effect of this change. A jump straight to 0 means something other than
  this change moved it.
- `prints one speaker header per continuous same-speaker turn` stays at **zero** failures on all
  three vendors. Opening extra rows is exactly the LUM-0223 regression shape; trading LUM-0207's
  defect for LUM-0223's is not a fix.
- `totalHeaders` and `rowsPerSpan` on speechmatics (11 spans, max 5 rows/span today) re-measured —
  a ledger change that starts minting extra turns is the `a37e0f8` regression shape those numbers
  exist to catch.
- Verified on the free replay lane (`scripts/build-meeting-evidence-capture.sh` with
  `LUMEN_CAPTURE_DIR`). No vendor spend is needed for this.

## Note on the fourth failing row

The same assertion also fails on speechmatics 62.9–74.6 s (minority A:4). That row is **not** this
defect and must not be fixed here: it holds 27 finals under one cluster throughout, with no
attribution change anywhere inside it, and its four A credits come from finals whose truth word
counts are exactly {A:1, D:1} — a 1:1 tie the scorer breaks alphabetically. Speaker A contributes
five backchannel words interleaved word-by-word inside D's continuous stream (784.99, 787.08,
787.47, 792.89, 793.41 s); no row boundary can separate them. That is a scorer tie-break question,
tracked with LUM-0241's family of measurement fixes.

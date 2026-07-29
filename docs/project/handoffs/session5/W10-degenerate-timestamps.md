
---

# W10 — degenerate vendor timestamps (LUM-0103 / LUM-0130): the specified remedy is a no-op, measured (session 5)

Agent: `realtime-audio-engineer`. Owner DB **never opened** (not even read-only —
the transcript documents were already dumped to the session scratchpad by a peer
agent). No git state-changing command run. No vendor credential printed, logged
or written.

## HEADLINE — W8 §8's remedy cannot work, and this is measured, not argued

W8 §8 specified: *"a final whose span is ≤ ~250 ms while carrying ≥1 word is not
a physically plausible utterance. LUM-0130 already persists per-word timings; use
them to widen the row's span to its own words' extent."*

**The row's span already IS its own words' extent — exactly, on every row of both
of the owner's meetings.**

| meeting | segments | rows where `[start_ms,end_ms]` == `[min(word.start), max(word.end)]` | mismatches |
|---|---:|---:|---:|
| `a6ee2513` | 1002 | **1002 (100%)** | **0** |
| `0e2e0bee` | 459 | **459 (100%)** | **0** |

And therefore, on the degenerate population specifically:

| meeting | degenerate rows (≤250 ms) | of which NULL speaker | **rows the widening gains ≥1 ms** | rows whose own words exceed 250 ms |
|---|---:|---:|---:|---:|
| `a6ee2513` | 213 | 70 | **0** | **0** |
| `0e2e0bee` | 188 | 74 | **0** | **0** |

Widening gain `p10 / p50 / p90 / max = 0 / 0 / 0 / **0** ms` on both meetings.
**The proposed fix moves zero rows and would recover zero "Unknown speaker"
lines.** It is not a small win; it is exactly nothing.

This is not a surprise once the derivation is read. `soniox.rs::flush_segment`
takes `start_ms` from `SegmentAccum.start_ms`, which is set once from the first
final token's `start_ms` (`soniox.rs:1188-1190`), and `end_ms` from the last
final token's `end_ms` (`:1191-1193`) — the *same* fields
`lexical_evidence_from_final_token` (`soniox.rs:957-975`) persists as the word
timings. Row span and word extent are the same quantity by construction. There
was never a row-level derivation bug to fix.

## 1. WHERE THE BAD STAMP COMES FROM — the vendor, and the word timings are equally degenerate

The brief asked this first and it is the load-bearing question. Answer: **Soniox
emits the degenerate stamp itself, and LUM-0130's per-word timings inherit it.**
The mechanism is visible in the raw tokens (owner's real meeting, tier 1):

```
ROW 28860 28920 "Uh, let me—"
  " U"[28860,28920]  "h,"[28920,28920]  " let"[28920,28920]  " me"[28920,28920]  "—"[28920,28920]

ROW 2139180 2139240 "Visitor management."
  " Vis"[2139180,2139240] "itor"[2139240,2139240] " man"[2139240,2139240] "agement"[2139240,2139240] "."[2139240,2139240]
```

versus a normal row from the same meeting:

```
ROW 19920 24360 "guys, like, on the same thing? Or, like, what are you—what i…"
  " g"[19920,19980] " uy"[20040,20100] "s,"[20160,20220] " lik"[20280,20340] "e,"[20400,20460] …
```

Soniox stamps on a **60 ms decoder-frame grid**. A normal utterance advances one
frame per token. A degenerate row is a **decoder burst**: the first token gets a
real 60 ms frame and *every subsequent token is zero-length, pinned to that
frame's boundary*. The whole utterance — up to 8 sub-word tokens — collapses onto
one 60 ms cell.

Zero-length token rate over all persisted tokens:

| meeting | tokens | zero-length | exactly 60 ms | p50 |
|---|---:|---:|---:|---:|
| `a6ee2513` | 11 295 | **735 (6.5%)** | 10 560 (93.5%) | 60 ms |
| `0e2e0bee` | 4 918 | **641 (13.0%)** | 4 277 (87.0%) | 60 ms |

The stamps are physically impossible as speech, and quantifiably so — implied
speech rate over the degenerate rows, `p10 / p50 / p90` characters per second:

| meeting | implied cps | human speech |
|---|---|---|
| `a6ee2513` | 67 / **83** / 150 | ~12–16 |
| `0e2e0bee` | 50 / **83** / 117 | ~12–16 |

`"Visitor management."` — 19 characters — is stamped as 60 ms, i.e. 317 cps.

**Consequence for LUM-0130.** `TranscriptLexicalEvidenceJson.start_ms/end_ms` are
documented as retained "for local calibration and claim-span verification"
(`db/transcript_document.rs:223-226`). They are **decoder emission frames, not
acoustic word alignment**, and 6.5–13% of them are zero-width. Any consumer that
treats them as word alignment — claim-span verification included — is reading a
quantity that does not mean what the field name implies. This is a ticket-changing
finding, not a side note.


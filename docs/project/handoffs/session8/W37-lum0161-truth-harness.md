# W37 — LUM-0161 human-listening truth harness (built, staged, NOT run)

Agent: W37. Read-only git. **No source file edited. Nothing committed. No ticket status changed.**
Owner data never written — all reads from an isolated read-only snapshot; all artifacts live in
the session scratchpad at 0600.

**LUM-0161 is not fixed by this work and was not attempted.** This builds the instrument that
produces the one measurement the ticket is missing, and stops.

---

## THE RUNBOOK

**What you run** — two commands, from the harness directory:

```
cd <private-scratchpad>/harness
./start.sh 8861
```

Then open **http://127.0.0.1:8861**.

> ⚠ **CORRECTED 2026-07-29 (session 11).** This runbook originally said `./start.sh` and
> `http://127.0.0.1:8787`, and `start.sh:10` defaulted to `PORT="${1:-8787}"` with
> `serve.mjs:18` matching. **8787 is the owner's live Lumen API** (verified listening,
> PID 62249) — an agent seizing it once made every real recording fail with
> `session token http 404`. `set -euo pipefail` means the harness would have died on
> `EADDRINUSE` rather than stealing the port, but the "open 8787" instruction pointed at
> the wrong server either way. Both defaults are now **8861**, and the QA range is
> **8850–8899 only**. Passing the port explicitly is belt-and-braces.

If the scratchpad has been cleared (`/private/tmp` is wiped on reboot), run `./rebuild.sh` first.
It regenerates the **identical** 88 items in the **identical** order — the sample is seeded
(`SEED = 20260729`) and reproducibility was verified by rebuilding and diffing. The
fresh-scratchpad path was exercised end to end, not just assumed: it reproduces
`D total = 234`, `C = 329` and the same 88 items from a clean snapshot.

**What you see.** One clip at a time: the row's text in quotes, a waveform with the target
utterance highlighted, and a "Play it" button that plays *only* the target. A second button plays
the surrounding audio if you need context. Then a list of the meeting's real participants
(4 in `a6ee2513`, 3 in `0e2e0bee`) plus four first-class answers:

- **Someone else** — a person not in the list
- **More than one voice speaking here**
- **Can't tell**
- **No speech here / not a real word**

Those four are answers, not missing data. Do **not** force a choice — a guess manufactures truth
and is worse than an abstention. Keyboard: `space` replay, `a` context, `1`–`4` speaker,
`s`/`m`/`c`/`n` other, `←` back.

**How long.** 88 clips, 13.0 minutes of audio total. Median answering time measured at ~16 s per
item on a dry run, so **roughly 35–45 minutes**. Answers autosave after every single click; you
can close the tab and resume where you left off.

**What comes out.** `data/public/labels.json`. Then:

```
node score.mjs data
```

which prints the fraction-correct with confidence intervals under **five** different conventions
side by side, the stratum-weighted estimate, the control contrast, and the instrument checks.

**You will not see the engine's guess at any point.** That is enforced by the filesystem, not by
the page being polite — see *Blinding* below.

---

## 1. The population, stated exactly

Reproduced from the isolated snapshot, and **every published denominator in LUM-0161 came back
exact** before anything else was computed:

| | `a6ee2513` | `0e2e0bee` | both |
| --- | ---: | ---: | ---: |
| rows in meeting | 1002 | 459 | 1461 |
| `local_first_window`, ≤250 ms, `speaker_id` NOT NULL — **stratum D** | **129** | **105** | **234** |
| …of those, pointing at a named `voice_library` identity | 95 | 66 | **161** |
| …pointing at `provisional` (renders *Unknown speaker*) | 31 | 38 | 69 |
| …pointing at unnamed `unknown` (renders *Speaker N*) | 3 | 1 | 4 |
| `local_first_window`, ≤250 ms, `speaker_id` NULL (P1/LUM-0146) | 14 | 19 | 33 |
| `local_first_window`, ≥2000 ms, attributed — **stratum C (control)** | — | — | **329** |

**Stratum D (N=234) is LUM-0161's population.** Sub-stratified by the ticket's own floor-holder
sandwich test (nearest ≥1200 ms attributed row within 1.5 s each side). My independent
implementation reproduces the ticket's published table **exactly**:

| sub-stratum | `a6ee2513` | `0e2e0bee` | N | sampled n |
| --- | ---: | ---: | ---: | ---: |
| `D_same` — both neighbours the same long speaker (rule plausibly RIGHT) | 37 | 23 | 60 | 15 |
| `D_boundary` — two different long speakers (likely interjection) | 17 | 5 | 22 | 6 |
| `D_one` — only one long neighbour | 59 | 49 | 108 | 28 |
| `D_isolated` — no long neighbour | 16 | 28 | 44 | 11 |

**Stratum C (control, n=20) is not decoration — it is the instrument check.** Without it, a low
degenerate score is uninterpretable: we could not distinguish "the rule is bad" from "the owner
cannot identify voices on this audio". If the control comes back low, the scorer says so loudly
and refuses to let the degenerate number stand as a rule-accuracy measurement.

Allocation within D is **proportional**, so the simple unweighted mean stays unbiased and a later
census combines with it trivially. Plus **8 repeated items** (drawn from the first half of the
sequence, re-presented in the last third) to measure intra-rater consistency — i.e. how much of
any observed error is just label noise. Total **88 items**.

### What this design deliberately does NOT estimate

**The overall attribution rate across the two meetings.** Of 1293 attributed
`local_first_window` rows, this samples the ≤250 ms band (234) and the ≥2000 ms band (329) and
leaves the **730 rows between 250 ms and 2000 ms entirely unsampled.** That is intentional:
LUM-0161 is not about them, and sampling them would spend the owner's time without informing the
decision. If an overall figure is ever wanted it needs its own duration-stratified design at
n≈296 for ±5 points — a different, larger pass. **Do not compute an "overall accuracy" from these
labels.**

---

## 2. Is n=60 enough? Partly — and here is exactly where it isn't

Wilson 95% half-widths in percentage points, with and without the finite-population correction
(legitimate here: N=234 is finite, enumerable and fully observed). Both are reported because the
choice is a convention — FPC applies if the estimand is *these 234 rows*, not if it is the rule's
accuracy in general.

| n | p=0.20 raw | +FPC | p=0.50 raw | +FPC |
| ---: | ---: | ---: | ---: | ---: |
| 40 | 12.1 | 11.1 | 14.8 | 13.5 |
| 50 | 10.9 | 9.7 | 13.4 | 11.9 |
| **60** | **10.0** | **8.6** | **12.3** | **10.6** |
| 107 | 7.5 | 5.6 | 9.3 | 6.9 |
| 146 | 6.5 | 4.0 | 8.0 | 4.9 |
| 234 (census) | 5.1 | **0.0** | 6.4 | **0.0** |

**n=60 comfortably answers the question the ticket poses.** The ticket contrasts 13–23% against
86–91%. At p̂=0.20 the FPC-corrected interval is **[11.4, 28.6]** — it excludes the control band
entirely and clears the 50% decision boundary with room to spare. Even n=30 would separate those
two hypotheses.

**n=60 fails only in one specific case: a mid-range answer.** The abstention trade-off turns on
roughly 50% (arguably higher, since the product ruling holds a wrong name to be worse than an
Unknown). At p̂=0.45 the interval is **[34.5, 55.5]** — it straddles 50% and decides nothing.
The boundary is crossed at about p̂ ∈ (0.36, 0.64).

**So: pre-register the stopping rule before looking at the labels.**

> **Phase 1** — the 88-item pass. If the FPC-corrected Wilson interval (exclude-undecidable
> convention) **excludes 0.50**, stop. The pass is decisive; decide abstention on it.
>
> **Phase 2** — only if the interval straddles 0.50: label the remaining 174 degenerate rows for
> a **census**. That is ~50–60 more minutes and drives sampling error to **zero**. Because phase 1
> is a proportionally-allocated random subset, phase 2 is literally "label the rest" and the two
> combine without reweighting.

Intermediate targets, if a census is unattractive: **±7 points needs n=107**, **±5 points needs
n=146** (both FPC-corrected on N=234). Beyond ~n=150 the census is the better buy.

Note the effective n will be slightly below 60 wherever "can't tell" / "no speech" are excluded;
at n=50 decidable, p̂=0.20 gives [10.3, 29.7] — still decisive.

---

## 3. The clips

- Cut from the owner's **real meeting audio**, decrypted read-only into the scratchpad.
- **4 s lead-in + 4 s lead-out** around each row; a focus window of `[start − 300 ms,
  max(end, start + 1200 ms) + 300 ms]` marks the target. The 300 ms pre-roll exists because the
  ticket documents the stamp **leading** the audio by 80–115 ms median (p90 ≈ +300 ms), and the
  1200 ms floor because the true acoustic extent of these rows was measured at 250–1200 ms, not
  ≤250 ms. A clip cut naively to the ≤250 ms stamp would frequently contain none of the utterance.
- Exact offsets recorded per item (`clip_start_ms`, `clip_end_ms`, `focus_offset_ms`,
  `focus_end_offset_ms`) in `data/items.json`.
- 24 kHz mono 16-bit WAV, 36 MB total, all 0600.

### Clock alignment was verified, not assumed

A silent constant offset between `start_ms` and the WAV would have pointed every clip at the
wrong audio and produced labels that *looked* like data. I cross-correlated a 10 ms-framed speech
occupancy signal against the audio log-RMS envelope over ±3000 ms:

| meeting | best lag | r at peak | max r at \|lag\| ≥ 2000 ms |
| --- | ---: | ---: | ---: |
| `a6ee2513` | **+10 ms** | 0.257 | 0.067 |
| `0e2e0bee` | **0 ms** | 0.547 | 0.147 |

Both peak at zero, ~4× the far-lag floor. **The two clocks agree.** (This rules out a *global*
offset only; the per-row stamp lead is a separate effect, covered by the padding above.)

### Clip QC

Focus-window RMS vs the clip's own flanks, all 88 clips:

- **Near-silent focus windows: 0 / 88.** Every clip has something audible at the target.
- Degenerate focus RMS median **0.081**; control **0.090** — the target rows are not
  systematically quieter, so the task is not rigged harder for the population under test.
- 37/88 have a focus quieter than their surroundings, which is expected for backchannels.

---

## 4. Blinding — enforced structurally

The engine's guess lives **only** in `data/items.json`. The server serves `data/public/` and
nothing above it, so the truth file is not reachable over HTTP at all. Verified with raw
un-normalised socket requests (curl rewrites `..` client-side and silently passes a broken test):

```
/../items.json  /..%2fitems.json  /%2e%2e%2fitems.json
/....//items.json  /clips/../../items.json  //items.json     -> all 404 or public file, TRUTH_LEAK=no
```

`verify-blinding.mjs` additionally asserts, per item, that the payload carries none of the
engine's `speaker_id`, name, label, match source, its `stratum`, or `repeat_of`; that clips exist
and are non-trivial; that focus windows lie inside their clips; that repeats are ≥10 positions
from their originals; and that degenerate items are not clustered by position (measured: 52% in
the first half). `start.sh` **refuses to serve if this fails.**

Two real blinding defects were caught and fixed during the build: `item_id` was assigned
pre-shuffle and therefore correlated with stratum (clips are now named by presentation order),
and `repeat_of` was leaking into the public payload, which would have defeated the consistency
check.

The pass is **out of band by construction** — it never touches the product UI. That matters
beyond the DB-write prohibition: per W27 the UI's affordances all operate on *clusters or grouped
lines*, so a listening pass driven through the app would reproduce the exact granularity error
that made the `manual_*` corpus worthless. It also sidesteps four separate confidence tells the
product renders per row (avatar vs voice-tag, avatar initials, a `Match: Auto/Manual/Unknown`
tooltip, and the auto-heal marker).

---

## 5. The scorer, and every convention reported side by side

`score.mjs` prints the fraction-correct under **five** conventions for **four** populations, each
with raw and FPC-corrected Wilson intervals. Nothing is computed and dropped — this project has
had a table fail review for exactly that.

Conventions varied: `can't tell` / `more than one voice` / `no speech` / `someone else when the
engine named nobody` each treated as **excluded**, **counted wrong**, or **counted right**; plus
two mixed conventions isolating overlap.

Populations reported separately: **all 234**; the **161 that put a real human name on screen**;
the **174 "exposed"** subset excluding same-speaker sandwiches; and the **control**.

It also emits the stratum-weighted estimate with FPC, the control−degenerate contrast with a CI
(the ticket's claim is a *contrast*, so that is the quantity to quote), intra-rater consistency
on the repeats, per-item timing, and a standing "what this does not establish" block so the
number cannot travel without its caveats.

**Dry-run validation.** Scored against synthetic labels generated at a *known* 20% degenerate /
90% control agreement, the scorer recovered **20.0%** and **94.1%**, and the stratum-weighted
estimate (19.8%) agreed with the pooled one as proportional allocation predicts. The
low-self-consistency warning correctly fired on synthetic repeats, which are uncorrelated by
construction. Fixture kept at `data/labels.SYNTHETIC-DRYRUN.json` — the name is deliberately
unmistakable; it is **not** a result.

---

## 6. Corrections to the record

**`provisional` DOES persist to disk.** A specialist pass concluded that `provisional` is
live-only, never written, and that the 69 provisional rows "will not reproduce against the DB".
That is **empirically false**: `select match_source, count(*) from speaker` returns **95
provisional rows** in both my isolated snapshot *and* the owner's live DB. The 234 split is
161 `voice_library` / 69 `provisional` / 4 unnamed `unknown` — read directly from disk, summing
exactly. Anything downstream reasoning from "provisional never persists" needs re-checking.

**Wrong-*name* exposure is 161 rows, not 234.** Per the naming policy
(`apps/desktop/src/hooks/useSpeakers.ts:72-97`, `apps/desktop/src/lib/speakerDisplay.ts:115-125`),
a `provisional` speaker renders as **Unknown speaker** and its name is discarded; unnamed
`unknown` renders **Speaker N**. So only the 161 `voice_library` rows put a real human name in
front of the user. The scorer reports that population separately, and it — not 234 — is the
number that belongs in any "wrong name" framing.

**A hazard for whoever scores this later.**
`backfill_speaker_names_from_voice_profiles` (`apps/desktop/src-tauri/src/db/mod.rs:7975-8003`)
**writes to the DB** and runs on every `speakers_list` call
(`apps/desktop/src-tauri/src/ipc/pipeline.rs:1805`). Merely opening these sessions in the app can
promote rows from the 69 into the 161. The harness already pins `(speaker_id, match_source, name)`
into `data/items.json` at build time; **score against that pin, never re-query the live DB.**

**Unrelated latent bug, flagged not asserted:** `export.rs` has no provisional guard and falls
back to `sp.label`, so exports print raw acoustic cluster ids (`A27`) for unnamed rows, and a
`provisional` speaker that ever acquired a name would leak it into exports even though the UI
hides it. Safe today only because no writer sets both at once. Not in LUM-0161's scope.

---

## 7. Files

All under `<private-scratchpad>/`:

| path | what |
| --- | --- |
| `harness/start.sh` | entry point — verifies blinding, then serves |
| `harness/rebuild.sh` | regenerate everything from scratch (seeded, identical output) |
| `harness/build-sample.mjs` | population, stratification, seeded draw |
| `harness/cut-clips.mjs` | clip cutting + waveform peaks + redacted public payload |
| `harness/verify-blinding.mjs` | the blinding authority; `start.sh` gates on it |
| `harness/serve.mjs` | static server + label autosave, 127.0.0.1 only |
| `harness/score.mjs` | the scorer |
| `harness/check-alignment.mjs` | clock cross-correlation |
| `harness/clip-qc.mjs` | focus-window audio QC |
| `harness/decrypt-to.mjs` | decrypt to an explicit path; **refuses** to write under `~/.lumen` |
| `harness/data/items.json` | truth manifest — **never served** |
| `harness/data/public/` | index.html, redacted items.json, 88 clips |
| `audio/*.wav` | decrypted meeting audio (312 MB, 0600) |
| `iso-root/lumen.db` | isolated read-only DB snapshot |

---

## Safety ledger

- **Nothing written under `~/.lumen`.** Verified: `find ~/.lumen/recordings -name '*.wav' -not
  -name '*.enc'` returns empty. The shipped `scripts/decrypt-recording.mjs` writes plaintext WAVs
  **next to the `.enc` files, inside `~/.lumen/recordings/`** — so I did not use it. I used its
  crypto recipe in a replacement that takes an output path and hard-refuses any destination under
  the owner's data root. (Plaintext WAVs *do* exist in `~/.lumen/tmp/` and `~/.lumen/eval-cache/`,
  but all of them predate this session — Jul 25–28 — and none are mine.)
- DB read via an isolated `.backup` snapshot taken with `-readonly` + `mode=ro`; the owner's
  `lumen.db` was only ever opened read-only.
- **An honest note on the md5 check.** The owner's Lumen app was running throughout
  (`target/debug/lumen`, PID 69298) and is actively writing `lumen.db`, its WAL, `config.json`
  and `cloud_platform_cache.json`. A naive session-long before/after md5 of `lumen.db` therefore
  shows drift that is **not** mine, and I will not claim otherwise. The controlled test is the one
  that isolates my operation: md5 immediately before and immediately after my read-only `.backup`
  was **identical** (`9afa20a4a8d7964198dd70db2c8b65c7` both sides). The concurrent `apps/`
  modifications in `git status` are likewise the owner's / other agents' in-progress work — I made
  zero edits under `apps/`.
- **No git state-changing commands.** No `stash`/`checkout`/`reset`/`commit`/`clean`/`push`.
- **No source file edited.** The only repo writes are this handoff and the `agent-findings` append.
- No ticket moved to In Review or Done. LUM-0161 stays In Progress.
- All scratchpad files 0600, all directories 0700 — audited, zero exceptions.
- No audio copied into the repo.
- **No correctness figure is reported anywhere in this document**, because no human has labelled
  anything yet. Nothing was scored against a pyannote-derived reference.

## What I did not do

- Did not attempt the LUM-0161 fix. It is blocked and remains blocked.
- Did not run `cargo test` — no Rust source was edited, so there is no `test result:` line to read.
- Did not run the listening pass myself. I am not a participant in those meetings and could not
  identify the voices; a labeller who was not there would produce exactly the confidently-wrong
  number this whole effort exists to avoid.
- Did not refute the block. I checked the premise and it holds: the `manual_*` corpus is
  cluster-scoped, and no independent row-level source of speaker truth for the owner's audio
  exists on this machine. The listening pass is still the only valid path.

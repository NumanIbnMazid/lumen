# Speaker and transcript verification — 2026-09-03

Evidence for the reported symptoms: transcription sentences broken across
multiple lines, one speaker's words attributed to another, and a speaker named
as someone else.

Read `docs/guides/11-LIVE-DESKTOP-TESTING.md` first. **This record makes no
desktop-lane claim.** The runbook's four evidence lanes are not interchangeable,
and none of them was exercised here — see *Not exercised* below.

---

## Lane: offline speaker-engine gate

`bash scripts/speaker-harness.sh <leg>` — the real segmenter, embedder and
speaker engine over registered labelled fixtures, no vendor and no network
beyond the registered model/corpus endpoints. It proves the engine's clustering
and identification. It does not prove native IPC, macOS capture, vendor quality,
recording UI, or persistence.

- Commit/build: the branch that opened issue #381, ahead of `main` by the
  export re-flow only — no speaker-engine change.
- Date/platform: 2026-09-03, macOS arm64, debug.
- Repetition: one scored pass per leg; the full Rust suite twice (see *Flake*).

### Results

| Leg | Fixture | Gate | Result |
| --- | --- | --- | --- |
| `nspk` | 20 committed CC BY 4.0 LibriSpeech excerpts, exact synthetic truth | DER ≤ 0.20, time-weighted B3-F1 ≥ 0.945, no over-split | **PASS** — shipped-threshold DER 17.94%, B3-F1<sub>tw</sub> 0.957, 15 clusters ≤ 20 truth |
| `meeting` | four pinned readers, long explanations plus one-second interjections | DER ≤ 0.18, B3-F1<sub>tw</sub> ≥ 0.98, no over-split | **PASS** — DER 14.87%, B3-F1<sub>tw</sub> **1.000**, purity 1.000, 4 clusters = 4 truth |
| `ami` | the deterministic 720-840 s window of AMI ES2004a, natural overlapping speech, truth from the official manual words layer | DER ≤ 0.38, B3-F1<sub>tw</sub> ≥ 0.960, no over-split | **PASS** — DER 22.74%, B3-F1<sub>tw</sub> 0.967, 4 clusters = 4 truth |
| `conference` | the meeting fixture rendered as one clean local mic plus a band-limited 8 kbit/s Opus far end, summed as the mixer sums it | degraded-condition gate | **PASS** — 30 rows: 18 correct (60.0%), **0 wrong**, 12 unnamed (40.0%); 4/4 readers covered |
| `single-turn` | a participant who speaks exactly once | single-turn gate | **PASS** — 31 rows: 26 correct (83.9%), 2 wrong (6.5%), 3 unnamed (9.7%); 5/5 readers covered |
| `library` | 20 enrolled readers, second half of each held out, scored below the 1200 ms embedding floor | identification gate | **PASS** — named correctly 138 (98.6%), **named wrong 0 (0.0%)** |
| `live` | the live row-binding path on the meeting fixture, no vendor | live-path gate | **PASS** — 30 rows: 22 correct (73.3%), 1 wrong (3.3%), 7 unnamed; 4/4 readers; all four clusters named from the library at cos 0.92-0.96 against runner-ups 0.17-0.36 |
| `live-paced` | the same path plus the second relabel writer | paced live-path gate | **PASS** — 30 rows: 26 correct (86.7%), 3 wrong (10.0%), 1 unnamed; 4/4 readers |

### What the numbers say about each reported symptom

**"One speaker's transcription falls into another speaker."** Not reproduced on
labelled data. Confusion is zero on the clean four-speaker meeting shape
(B3-F1 1.000, purity 1.000) and zero on the degraded conference shape (0 wrong
of 30 rows). The `single-turn` leg is the only one that misattributes at all,
2 rows of 31.

**"It names one speaker as another."** Above the 1200 ms embedding floor the
identification path named 138 turns and got **none** wrong. Below the floor the
engine refuses rather than guesses.

Below the floor with a neighbour's voice inside the analysis window, the
diagnostic picture is worse and already understood: at 600 ms of speech padded
with 600 ms of a neighbour, nearest-library scoring puts the true speaker top-1
in 38 cases and somebody else top-1 in 42, with the two score distributions
overlapping almost completely (true: cos median 0.496, z median 4.05; wrong:
cos median 0.468, z median 3.52). That is why the shipped guard refuses the
half-borrowed window outright instead of thresholding it —
`no_score_threshold_can_separate_a_half_borrowed_window` pins the finding. With
the guard on, every 600 ms turn is refused and none is misnamed.

**The trade is visible directly.** `live` leaves 7 rows unnamed and gets 1
wrong; `live-paced`, which adds the second relabel writer, leaves 1 unnamed and
gets 3 wrong. Same audio, same truth. Naming more rows costs wrong names, which
is worth knowing before anyone tunes toward "no unknowns".

**Residual accuracy gap.** The largest one is refusal, not error: 40% of rows on
the degraded conference leg stay unnamed, and that leg also yields 6 distinct
transcript owners for 4 truth speakers. Naming more of them is the open work;
nothing measured here names them *wrongly*.

---

## Lane: none — transcript fragmentation

Measured structurally over one session's stored rows through the shipped export
code path (line counts and sentence-break counts only; no content was read into
the record):

| projection | lines | adjacent pairs splitting a sentence |
| --- | ---: | ---: |
| stored rows, as exported before | 73 | 28 (**38%**) |
| readable projection, after #382 | 43 | 1 (**2%**) |

2% is what the in-app display already achieved. The remaining break is a stretch
the recogniser never punctuated, which the rule leaves whole rather than cut
mid-clause. Tracked as LUM-0278 / #381.

---

## Lane: headless native core — real vendors

`cargo test --config 'env.LUMEN_LIVE_VENDOR_LEGS="1"' … -- --ignored` over
`live_vendor_session` and `live_vendor_conditions`. The real `TranscriptionHandle`,
a real ring, a real acoustic tap and embedding worker, and a real vendor
endpoint. Owner authorised the spend for baseline and condition legs.

It proves the production live pipeline below the Record button. It does not
prove first-row latency, pointer navigation, OS permission prompts, or native
WebView behaviour.

### Natural meeting, 120 s of AMI, four speakers

| vendor | rows | characters | chars/row | unattributed | durable speakers |
| --- | ---: | ---: | ---: | ---: | --- |
| ElevenLabs | 60 | 1931 | 32 | 5 (8.3%) | **4/4** |
| Soniox | 68 | 2082 | 31 | 1 (1.5%) | **4/4** |
| Speechmatics | **266** | 1875 | **7.0** | 15 (5.6%) | **4/4** |

Every vendor keeps all four participants durable on natural overlapping speech.

### Degenerate audio — nine legs, all passed

Clipped audio holds **4/4 durable on all three vendors**. Near-silence yields
zero rows everywhere, which is the correct refusal. Quiet audio drives the
embedder to zero clusters, so rows arrive unattributed rather than misattributed
— degradation, not error.

### Two things the numbers say

**Speechmatics fragments roughly 4.5x harder than the other two**, and it is
consistent rather than a one-off: 7.0 characters per row on the AMI meeting and
6.5 on the reader fixture, against ~31 for Soniox and ~32 for ElevenLabs. A row
that short almost never carries terminal punctuation — 3 of 61 rows did on the
reader fixture. This is what the reported "one sentence broken into multiple
lines" looks like at source, and LUM-0278 is what makes it read as prose.

**Fragmentation and attribution are the same defect, and the identity is exact.**
Scored on each vendor's terminal rows — the state a reader actually keeps, after
both stop-time repairs — before and after LUM-0278's rule:

| vendor | rows | chars/row | rows ending in punctuation | owner changes landing mid-sentence | mid-sentence breaks before | after LUM-0278 |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| ElevenLabs | 60 | 32.2 | 15 | **10** | 45/59 (76%) | **10**/24 (42%) |
| Soniox | 68 | 30.6 | 24 | **0** | 42/67 (63%) | **0**/23 (**0%**) |
| Speechmatics | 266 | 7.0 | 26 | **19** | 225/265 (85%) | **19**/49 (39%) |

The last two columns are the finding. After the rule, the number of remaining
mid-sentence breaks **equals the number of mid-sentence owner changes** — 10 and
10, 19 and 19, 0 and 0. A merge may never cross an owner change, so each one
forces exactly one break and nothing else does.

Two consequences. LUM-0278 removes every mid-sentence break that attribution
does not cause; there is no further gain available in the line rule. And Soniox,
with no mid-sentence owner change on this fixture, already reaches **0%** — so
0% is not a target, it is a state one vendor reaches today. What stands between
the other two and it is speaker attribution changing in the middle of a
sentence.

### A gate that cannot fail on the reported symptom

Every gate in these legs is deliberately one-sided in the direction where
undercounting helps — `durable_speakers <= truth` among them. A run that loses
a participant therefore passes. "Cannot assign a name to a speaker" and "two
people merged into one" are exactly undercounts, so the vendor legs cannot fail
on the symptom that prompted this work. Worth a gate that is two-sided on a
fixture whose truth count is known.

---

## Not exercised

Stated plainly, because a release claim needs the lanes its ticket requires and
none of these ran:

- **Native interactive**, including the background replay variant
  (`LUMEN_TEST_BACKGROUND=1`). Brought up, then blocked before Record.

  What was established: the replay bearer was rejected 401 by the running API,
  whose replay mapping is built at start, so a dedicated second instance was
  started on its own port per the runbook — never through `dev-cloud.sh`, which
  would have rewritten the owner's env files. That instance returns 200 with an
  active plan and quota, which is the runbook's acceptance bar. The desktop then
  launched with the guard line `background replay: activation policy Accessory,
  main window parked without focus`, on a fresh disposable root. Preflight was
  clean: a single-instance proof showed only the debug build running, `lsof`
  showed the process holding only the disposable root's `lumen.db` and never the
  normal one, and that database held zero meetings and zero segments.

  Blocked at input. This lane drives Start/Stop by pid-scoped `AXPress`, which
  needs Accessibility for the automation host, and the host is not AX-trusted.
  The runbook requires that permission be granted beforehand through System
  Settings and never prompted mid-run, and the safety boundary treats an
  unavailable permission as a result rather than something to evade. So the
  fixture was never recorded and nothing is claimed from this lane.
- **Direct protocol probe.** Not run, so nothing here speaks to vendor
  partial/final timing or normalized WER/CER.
- **Browser design QA.**

Consequently nothing here speaks to first-row latency, macOS capture, vendor
transcription quality, recording UI, or persistence.

## Flake

`speaker_engine::embedding_worker::worker_tests::paused_boundary_planner_releases_session_and_exits_after_teardown`
alternates pass and fail across full-suite runs on an unchanged tree, and passes
every time in isolation — a timing dependency under parallel load. It will
redden CI at random. Filed separately; untouched here.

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
| `conference` | the meeting fixture rendered as one clean local mic plus a band-limited 8 kbit/s Opus far end, summed as the mixer sums it | degraded-condition gate | **PASS** — 30 rows: 18 correct (60.0%), **0 wrong**, 12 unnamed (40.0%); 4/4 readers covered |
| `single-turn` | a participant who speaks exactly once | single-turn gate | **PASS** — 31 rows: 26 correct (83.9%), 2 wrong (6.5%), 3 unnamed (9.7%); 5/5 readers covered |
| `library` | 20 enrolled readers, second half of each held out, scored below the 1200 ms embedding floor | identification gate | **PASS** — named correctly 138 (98.6%), **named wrong 0 (0.0%)** |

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

## Not exercised

Stated plainly, because a release claim needs the lanes its ticket requires and
none of these ran:

- **Native interactive**, including the background replay variant
  (`LUMEN_TEST_BACKGROUND=1`). Blocked: the replay tuple
  (`LUMEN_TEST_API_TOKEN`, `LUMEN_TEST_API_USER_ID`) is absent from the
  environment, and the runbook requires it come from the approved local secret
  environment. No cloud stack was running on the usual dev ports. Fabricating or
  working around the account tuple would bypass authentication, which the safety
  boundary forbids, so the lane is recorded as blocked rather than attempted.
- **Headless native core** (`live_vendor_session`, `live_vendor_conditions`).
  Not run: every leg spends real vendor money and the runbook makes that opt-in
  through `LUMEN_LIVE_VENDOR_LEGS=1`. Spend needs the owner's authorization.
- **Direct protocol probe.** Same reason.
- **Browser design QA.**

Consequently nothing here speaks to first-row latency, macOS capture, vendor
transcription quality, recording UI, or persistence.

## Flake

`speaker_engine::embedding_worker::worker_tests::paused_boundary_planner_releases_session_and_exits_after_teardown`
alternates pass and fail across full-suite runs on an unchanged tree, and passes
every time in isolation — a timing dependency under parallel load. It will
redden CI at random. Filed separately; untouched here.

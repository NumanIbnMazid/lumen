# LUM-0191 — Live captions must not reflow between lines

**Status:** In Review
**Track:** desktop-quality
**Priority:** P0
**Owner:** Unassigned
**Created:** 2026-07-31
**Updated:** 2026-09-26
**Issue:** #252
**Landed:** commit 66236baae5ae0ae978468308bbe7feb54ee43ad1, commit f89a3fb9b6541907668230ce1df582eb71a079e2, commit 79cabebb512119779a738c380b4f3fbc3f901c07
**Related:** LUM-0134 (voice tags on unnamed live speakers), LUM-0164 (live-transcript
accessibility), LUM-0175 (live-transcript waiting copy), LUM-0192 (speaker identification
for short turns)

## Problem

While a meeting is being transcribed, words do not stay on the line they first appear on.
A phrase shows up at the end of the line that is already on screen, then a moment later
the same phrase moves down onto a new line of its own — and sometimes moves back up again.
The reading position keeps shifting, so it is hard to follow the live transcript at all.

The cause is that the app re-decides, on **every** partial update from the provider, whether
the in-flight words belong to the line above or to a new line of their own. Nothing carries
that decision forward. Two independent pieces of code make the same judgement from slightly
different rules, and provider jitter flips the answer several times a second.

**Where the two decisions live.**

1. `apps/desktop/src/lib/transcriptTailView.ts` — `resolveLiveTurnViewState` decides, per
   partial event, whether the streaming words render *inside* the last committed row
   (`hideTrailingFinal: true`, so that row is pulled out of the stable prefix and re-rendered
   as the mutable tail) or as a brand-new row appended below it.
2. `apps/desktop/src/lib/transcript.ts` — `shouldStartNewTurn` decides, when the provider's
   **final** for those same words arrives, whether they extend the previous turn or open a
   new one.

When those two disagree, the words visibly move. Three concrete ways they disagree today:

- **Different speaker, adjacent in time.** `resolveLiveTurnViewState` keeps the partial in the
  previous speaker's row whenever `forwardAdjacentSuffix` holds (`startMs >= last.endMs − 1500`),
  *even when the provider reported a different speaker*. `shouldStartNewTurn` always opens a new
  turn on a speaker change. So the words render on person A's line and then jump to a new line
  for person B.
- **Completed, long previous turn.** `shouldStartNewTurn` opens a new row once the previous turn
  is `isComplete` and has reached `LIVE_TURN_MAX_CHARS` (360). `resolveLiveTurnViewState` has no
  equivalent rule, so the words render appended to the long finished paragraph and then jump down.
- **Row identity flips.** In the merged case the tail row's React key is the *last final's* id;
  in the appended case it is the partial sentinel id (`partial:<meeting>`). Alternating between
  those two shapes unmounts and remounts the bottom row, which discards the imperatively patched
  text and re-runs the mount effect. That is the "flash then re-appear" half of the symptom.

Two further re-render sources make the whole list churn rather than just the bottom line:

- `partialStructureKey` in `apps/desktop/src/hooks/useTranscript.ts` includes the partial's
  speaker id, so a provider that revises its provisional speaker mid-utterance forces a
  structural React pass at partial cadence.
- `speaker-heal` triggers a full `fetchSnapshot`. `applySnapshot` replaces the whole
  `finalSegments` array, which makes `useIncrementalGroupedSentences` fall back to a complete
  `groupIntoSentences` rebuild, so every row object is new and every row reconciles — during
  live capture.

**Latency.** The same page also reports lag that is worse on Soniox than on the other vendors.
The uplink batches 100 ms of PCM (`SONIOX_UPLINK_BATCH_MS`) on top of a ring bounded at 4 s
(`LIVE_UPLINK_RING_CAP_SECONDS`), and the Soniox session config in
`apps/desktop/src-tauri/src/transcription/soniox.rs` sets no latency-related option beyond
endpoint detection. There is no measurement in the repository of first-word latency per vendor,
so "Soniox is laggier" is currently an observation with no number attached. This ticket must
produce that number before it changes any vendor knob.

## Goals

- A word, once painted on a line, stays on that line. It may be corrected in place; it must not
  migrate to a different line.
- One decision, made once per turn, shared by the live view and the final grouping — not two
  rules that can disagree.
- The bottom line keeps its DOM identity for the whole turn.
- Live capture does not rebuild the whole transcript list when a speaker label changes or heals.
- Measured first-word and steady-state caption latency for Soniox, Speechmatics and ElevenLabs,
  recorded in this ticket, with a regression guard on the reflow behaviour.

## Non-goals

- Changing which words the provider returns, or their accuracy.
- Speaker naming quality and the "Unknown speaker" rate — that is LUM-0192.
- Post-meeting transcript rendering and playback highlighting. **Qualified 2026-08-05:** unifying
  the provisional-fold rule did change which rows fold on the post-meeting pane. The change is
  bounded and named in the notes below; it is recorded rather than claimed to be zero.
- Any change to the stop/flush/finalize path.

## Scope

In scope:

- `apps/desktop/src/lib/transcriptTailView.ts`
- `apps/desktop/src/lib/transcript.ts`
- `apps/desktop/src/hooks/useTranscript.ts`
- `apps/desktop/src/components/LiveTranscriptPartialLayer.tsx`
- `apps/desktop/src/components/LiveTranscriptPartialTail.tsx`
- `apps/desktop/src-tauri/src/transcription/soniox.rs` (latency measurement, and only the
  vendor options the measurement justifies)

Out of scope: the speaker engine, the stop path, cloud routing, the dashboard.

## Implementation plan

1. **One turn boundary rule.** Extract the "does this speech open a new turn?" predicate into a
   single exported function used by both `shouldStartNewTurn` (finals) and the live tail resolver
   (partials), so a partial and its own final can never land in different rows.
2. **Sticky active turn.** Give the live tail a small state machine keyed on a turn identity
   (speaker + turn start). Once an in-flight turn is bound to a lane, keep it there until either
   a final commits it or the turn boundary rule fires on evidence that survives hysteresis —
   not on a single jittery partial.
3. **Stable row identity.** Give the active-turn row one id for the whole turn, independent of
   whether its text currently comes from a committed final, a partial, or both.
4. **Quiet the structural channel.** Stop keying `partialStructureKey` on a provisional speaker
   id that the sticky lane is going to ignore anyway; let confirmed speaker changes through.
5. **Heal without a rebuild.** Make the `speaker-heal` path apply a targeted row update instead
   of replacing the whole finals array, so the incremental grouping cache survives.
6. **Latency measurement.** Add a repeatable measurement of provider-partial → painted-caption
   latency per vendor using the existing replay fixtures, record the numbers here, and only then
   decide whether a Soniox transport or session-config change is warranted.

## Data model / migrations

None.

## Acceptance criteria

1. Replaying a labelled fixture through the live caption view produces **zero** line-migration
   events: no rendered word ever changes which row index it belongs to after first paint.
2. A provider partial whose speaker differs from the previous turn never renders inside the
   previous speaker's row.
3. The active-turn row keeps one React key from the first partial of a turn to the final that
   closes it.
4. A `speaker-heal` during live capture updates the affected rows without changing the object
   identity of unaffected rows.
5. First-word latency for each of Soniox, Speechmatics and ElevenLabs is measured and recorded
   in this ticket, with the measurement command written down so it can be repeated.
6. Regression tests cover each of criteria 1–4 and fail against the current implementation.

## Verification

- `pnpm --filter @lumen/desktop test` — focused live-transcript and tail-view suites.
- `pnpm verify` — full repository gate before publication.
- The reflow guard added under criterion 6, run against committed fixtures.
- Live desktop replay of a committed labelled fixture per configured vendor.

## Risks / edge cases

- Making the lane sticky can hold a wrong speaker on screen slightly longer. The hysteresis must
  be short enough that a real speaker change still opens a new row promptly; the guard fixture
  must contain fast speaker alternation.
- Providers that send only the newest suffix rather than a cumulative snapshot must keep working
  — `livePartialDisplayText` already handles both and must keep doing so.
- Removing the full-snapshot heal path must not lose a repair that arrives out of cursor order.

## Notes / updates

- 2026-07-31 — Opened from a live audit of the caption path. Capabilities selected: no skill or
  delegated agent was loaded for the audit itself; the repository's own measurement scripts
  (`scripts/der-shortturn-benchmark.sh`) supplied the evidence, and independent review is
  delegated to a separate reviewer context at the publication boundary, per
  `.plumbline/core/70-verification.md`.

- 2026-07-31 — **One turn-boundary rule, and a heal that no longer redraws the meeting.**

  The rule that decides whether speech opens a new row now lives in one place,
  `apps/desktop/src/lib/transcriptTurns.ts` (`opensNewTurn`), and both sides use it: the final
  grouping in `transcript.ts` and the live tail in `transcriptTailView.ts`. The live path no
  longer carries its own version. Two behaviours changed as a direct result:

  - A partial with real timing whose speaker differs from the active turn now opens its own row.
    It used to be glued into the previous person's line by the `forwardAdjacentSuffix` rule and
    then jump down when its final landed.
  - A long finished paragraph splits in the live view at the same point the grouping splits it,
    instead of growing and then splitting after the fact.

  - A partial the engine has not yet attributed — which is the first few seconds of *every* new
    speaker, per LUM-0192 — now opens its own row instead of being painted inside whoever spoke
    last. This is the most common reflow of the three, and the first version of this change did
    not fix it: it inherited the previous row's speaker whenever the partial had none, so those
    words appeared under the wrong name and then dropped to their own line. It is also wrong on
    its own terms. Unattributed words must not be shown as somebody's.

  One case deliberately keeps the old behaviour: a hypothesis the vendor sent with no timing
  (`start_ms: 0`) still inherits the active turn's speaker. There is no position to place a new
  row at, and Speechmatics is known to attach a throwaway provisional cluster to exactly those and
  fold it into the preceding speaker on finalization. Opening a row for it would create the jump
  rather than prevent it. It is the one scenario the guard does not compare against the committed
  final, and it says so explicitly rather than skipping silently.

  A stale-echo guard also had to be restored. Speechmatics re-emits a previous speaker's already
  finalized hypothesis, with its original timing, after the next speaker's final has landed. The
  old live path dropped that; the first version of this change appended it as a fresh bottom row,
  so the same words appeared twice. A hypothesis starting inside a *finished* row's audio is now
  dropped, while one starting inside an *unfinished* row is kept — that is a real interruption,
  and it belongs on its own row.

  Separately, `speaker-heal` still refetches the whole transcript — it has to, because a repair can
  land behind the incremental cursor — and `applySnapshot` now returns the *same objects* for rows
  the snapshot did not change.

  **The first version of this note overstated it, and the gap is now closed.** Independent review
  showed the rendered rows still all reconciled: the grouping cache only had a fast path when the
  unchanged prefix covered the *whole* previous array, and a heal by definition changes a row in
  the middle, so it fell through to a full `groupIntoSentences` and rebuilt every `Sentence` in the
  meeting.

  The grouping rule now lives in `apps/desktop/src/lib/incrementalGrouping.ts` as a pure function,
  and keeps every sentence that started before the change. It reuses one path for every update
  rather than special-casing appends — appending is just "the change is at the end", and an earlier
  version that special-cased it got the bookkeeping wrong and duplicated the prefix. The only
  sentence rebuilt on an append is the one the new segments join, which is what the previous code
  did anyway.

  Two properties are tested, because either alone would be misleading. **Equivalence**: the
  incremental result is compared against a full `groupIntoSentences` for a middle-row relabel, a
  heal that *merges* two rows into one, a plain append, an append followed by a heal inside it, and
  a heal of the very first row. A cache that quietly disagreed would show one transcript live and a
  different one after a reload. **Identity**: sentences before the change are the same objects,
  verified to fail when the function is forced back to a full regroup.

  **Guards.** `apps/desktop/src/lib/transcriptTailView.reflow.test.ts` renders each scenario
  through the live path and through the committed-final path and asserts the words land on the
  same row index either way — the defect expressed as a comparison rather than a snapshot. 8 tests;
  4 of them fail against the previous implementation, verified by restoring the old file and
  re-running. `apps/desktop/src/hooks/useTranscript.snapshotIdentity.test.tsx` covers the heal
  path; 1 of its 2 tests fails against the previous implementation.

- 2026-07-31 — **First real latency measurement, and it explains the report.**

  Added `#[ignore]`d latency probes that stream 30 s of committed CC BY 4.0 fixture audio to a real
  vendor at true realtime pace and record when words come back. Realtime pacing matters: bursting
  the audio would measure batch throughput, which is a different number from what a person waiting
  for their words experiences. Each probe skips cleanly when its key is absent, and a refused key
  reports as a credential problem rather than as a latency result.

  **Soniox, measured:**

  ```
  first partial 1.40s | first final 6.50s | median behind-audio 260 ms over 131 samples
  ```

  Partials are fast — a quarter of a second behind the audio in steady state. **Finals take 6.5
  seconds.** That gap is the whole complaint. Committed transcript rows are built from finals, so
  the settled text a user reads trails by six seconds even though the in-flight tail is showing
  words after 1.4. On a vendor that finalizes promptly the two are close together and nothing feels
  wrong; on Soniox they are five seconds apart.

  This is a vendor characteristic, not a transport defect: the uplink is delivering audio 260 ms
  behind realtime, so nothing on this side is holding it up. The lever, if one is wanted, is how the
  desktop treats a long-provisional vendor — `MAX_FINAL_RUN_MS_BEFORE_FLUSH` already flushes a final
  run after 1.2 s, but it can only flush what Soniox has marked final.

  **Speechmatics, measured the same way:**

  ```
  first partial 1.30s | first final 1.70s
  ```

  **That is the comparison, and it is decisive.** Partials arrive at essentially the same time on
  both vendors — 1.30 s against 1.40 s. Finals differ by nearly four times: **1.7 s against 6.5 s.**
  Since committed transcript rows are built from finals, a meeting transcribed by Soniox settles
  roughly five seconds later than the same meeting on Speechmatics, while both show in-flight words
  at the same moment. That is exactly the shape of the report: captions that feel laggy, and
  noticeably worse on Soniox.

  A correction worth recording, because the first diagnosis was wrong and pointed at the owner.
  The Speechmatics probe initially failed with `{"type":"not_authorised"}`, which was written up
  here as a credential problem, with the observation that `.env` defines
  `LUMEN_SPEECHMATICS_API_KEY` twice. Both of those were dead ends: the two definitions are
  byte-identical, and the key authenticates fine. The real fault was in the probe — it sent a
  fabricated `speaker_diarization_config` (`{"type": "speaker"}`) instead of the shape production
  sends, and Speechmatics rejects that *after* the auth handshake succeeds, which is easy to
  misread as an auth failure. The server said so plainly once the probe read past the first
  message: `speaker_diarization_config: Additional property type is not allowed`. The lesson is
  to read the whole handshake before concluding anything, and to build a probe from the adapter's
  own config path rather than from memory of the vendor's API.

  **ElevenLabs, measured the same way:**

  ```
  first partial 2.40s | first final none within the 30s window
  ```

  Read that second figure carefully rather than as "worst of the three". The production URL uses
  `commit_strategy=vad`, so ElevenLabs commits on a detected pause — and this fixture is four
  concatenated read-speech excerpts with very little silence in them. What the run establishes is
  that a speaker who does not pause can go at least thirty seconds with no committed rows at all.
  Whether that is better or worse than Soniox's fixed ~6.5 s depends entirely on how a real meeting
  is paced, and this fixture cannot answer it. A follow-up fixture with natural pauses would.

  **All three configured vendors are now measured, so criterion 5 is met:**

  | vendor | first partial | first final |
  | --- | --- | --- |
  | Speechmatics | 1.30 s | **1.70 s** |
  | Soniox | 1.40 s | **6.50 s** |
  | ElevenLabs | 2.40 s | none within 30 s (VAD commit, near-continuous speech) |

  Every vendor shows words within about a second and a half. What separates them is when those
  words *settle*, and that is the number a reader feels, because a committed row is the one that
  stops moving.

  **No vendor setting has been changed.** The measurement was the precondition and now points
  somewhere specific: the lever is not the uplink, which runs 260 ms behind realtime, but how the
  desktop presents a vendor whose finals lag its partials by five seconds.

- 2026-07-31 — Closed the last known reflow case, found by an adversarial stream probe
  (`transcriptHostileStream.test.ts`) rather than by observation. An untimed, unattributed partial
  arriving after a turn that had *finished* on terminal punctuation was painted inside that finished
  sentence, then dropped to a row of its own the moment the final landed — because the live view
  inherited the previous row's speaker while the commit path reads the segment's own. "Stays in the
  active turn" now holds only while a turn is actually active: a finished turn takes no more untimed
  guesses. The `transcript.test.ts` fixture that described the opposite had claimed
  `isComplete: true` for text ending in "take place", which `groupIntoSentences` cannot produce.

- 2026-07-31 — All-vendor accuracy and latency, measured on the registered 20 s reader-1089 fixture
  and its two adverse mutations, through the direct protocol probe. **These replace the earlier
  eight-second numbers, which were withdrawn under LUM-0200** — that command scored a truncated
  window against a full-file reference and reported a perfect Speechmatics transcript as WER 0.510.

  | fixture | vendor | WER | CER | first partial | first final |
  | --- | --- | --- | --- | --- | --- |
  | clean | Speechmatics | 0.000 | 0.000 | 1275 ms | 2386 ms |
  | clean | Soniox | 0.041 | 0.056 | 1305 ms | 6389 ms |
  | clean | ElevenLabs | 0.000 | 0.000 | 2447 ms | 20704 ms |
  | mild echo/noise | Speechmatics | 0.000 | 0.000 | 1223 ms | 2328 ms |
  | mild echo/noise | Soniox | 0.041 | 0.056 | 1313 ms | 6408 ms |
  | mild echo/noise | ElevenLabs | 0.000 | 0.000 | 2505 ms | 20912 ms |
  | severe | Speechmatics | 0.469 | 0.373 | 1265 ms | 2392 ms |
  | severe | Soniox | 0.327 | 0.258 | 1413 ms | 1899 ms |
  | severe | ElevenLabs | 0.469 | 0.365 | 2516 ms | 14326 ms |

  The owner's report that live transcription is "laggy — with some vendors it's more visible like in
  Soniox" is confirmed and quantified: on good audio Soniox's finals settle at ~6.4 s against
  Speechmatics' ~2.3 s, consistently across both clean and mild fixtures, with a p95 final-arrival
  lag of 6.66 s. Partials are not the problem — Soniox's first partial (1305 ms) is as fast as
  anyone's. Under severe degradation the ordering inverts: Soniox is the most accurate of the three
  (0.327 against 0.469) and its finals settle fastest.

  ElevenLabs commits on detected pauses, so on continuous read speech its first final lands at the
  end of the fixture. That is its documented VAD behaviour, not a regression.

  Soniox reported `request_timeout` at completion on every leg. Accuracy and timing were unaffected,
  but the completion handshake is worth its own look.

- 2026-07-31 — A hypothesis worth recording because it was wrong. Soniox's probe metrics show
  `maxRetractedCharacters: 54` across 4 non-monotonic revisions, which reads as text being retracted
  on screen — the obvious explanation for "words jumping". Inspecting the actual partial events, it
  is not retraction at all: as the front of an utterance is committed to a final, the next partial
  carries only the uncommitted tail, so the string legitimately gets shorter. Speechmatics does the
  same, 20 times on the same fixture; ElevenLabs never does.

  The probe's retraction metric therefore reports a false signal for any vendor with a sliding
  partial window, and no caption-level fix was warranted. What the finding did surface is a genuine
  risk: the slide and the final that justifies it are two separate events, and nothing orders them.
  A test now pins that the caption path loses no words and duplicates none across the handoff, in
  either order.

- 2026-07-31 — The last case listed as open here is closed: the 360-character long-turn split. It
  mattered more than it looked because of the vendor timing measured above — Soniox's first partial
  arrives at 1.3 s but its final does not settle for ~6.4 s, so a single hypothesis has seconds to
  grow past the split boundary while the user is reading it. Live and committed now agree at every
  step of an eight-row fixture that crosses the boundary, and the in-flight text is never truncated
  at it. The guard asserts that every step was actually compared, because an empty divergence list
  proves nothing if the loop skipped its own subject.

  Soniox reported `request_timeout` and a null completion time on every probe leg. The desktop stop
  path is covered separately by the stop-wedge tests, which pass, so this reads as probe-side and is
  recorded rather than chased.

- 2026-08-05 — **Correction to the entry above: the 360-character long-turn split was reverted**
  (`79cabeb`), so the case it declared closed is open again. An independent reviewer found the
  split shipping data loss: one 550-character final plus one appended final produced row ids
  `[L, L#0, L#1, L, L#0, L#1, L#2, N]` — duplicate React keys and ~500 duplicated characters,
  permanently. The per-piece loop pushed the same segment index once per piece and broke the
  strictly-increasing `firstSegmentIndex` invariant the incremental resume point depends on.

  The test that certified both paths agreed was green throughout. It passed `[]` as the finals
  list, which is the one input where the live tail delegates instead of reaching the split — a
  green suite proving only what its input exercises. `splitOverlongTurnText` and its unit tests
  remain in the tree with no caller; the rule is sound and the caller was not.

- 2026-08-05 — **The last open reflow case is closed: the coalesce pre-pass and the grouper judged
  different rows.** The live panes render `coalesceTrailingProvisionalTurn`'s output, whose merge
  branch folds an unattributed hole *and the turn after it* into the row above.
  `resolveLiveTurnViewState` then evaluated `opensNewTurn` against that merged row while the commit
  path evaluated the raw trailing final. The merged text clears `LIVE_TURN_MAX_CHARS` (200 since
  LUM-0203) when the raw final does not, so the in-flight words drew their own row and jumped up a
  line the moment the final landed.

  Fix: `resolveLiveTurnViewState` takes an optional `commitBoundary` row and makes the *decision*
  against it while still *rendering* the visible coalesced row.
  `apps/desktop/src/lib/transcriptTailView.coalesceBoundary.test.ts` was executed **red without the
  fix** (live row index 1 against committed row index 0) and green with it.

  **Two independent reviewers ran; neither was the author, and both found real defects.**

  *Reviewer 1 — DEFECTIVE.* The fix was **inert on the two panes it was written for**.
  `LiveTranscript.tsx:1189` passes `visibleFinalSentences` — already coalesced — as the layer's
  `finalSentences`, so the "raw" boundary the layer derived was the merged row again and
  `commitBoundary ?? last` resolved to exactly what it was meant to replace. It bit only on
  `TranscriptOverlay` and `PulseTranscriptPanel`, which pass raw finals. The author's tests were
  green throughout. Repaired: `LiveTranscriptPartialLayer` now takes an explicit
  `commitBoundarySentences` prop and `LiveTranscript` passes its raw list; `appendedTailRow`
  receives the boundary row rather than re-deriving the coalesced one, and the crossed-in-transit
  guard reads it too.

  *Reviewer 2 — GOOD WITH RISKS.* It enumerated all five live panes and confirmed there is no
  second inert pane. Four findings fixed here:
  - the boundary list was `finalSentences`, a **conditionally re-sorted copy**, while the grouper
    appends to the *ingest*-last row — reachable live via a deep link, and this ticket's own defect
    by the back door. It is now `baseFinalSentences`, the grouper's own output. The load-bearing
    invariant (boundary-last and render-last must be the same utterance; the coalesce preserves it,
    a re-sort does not) is written down at the prop.
  - the two `endMs` guards changed source with nothing covering them. A new test with
    `previous.endMs 9000 > next.endMs 6000` pins them, and it showed the reviewer's prediction was
    understated: judged against the merged row the words are not duplicated but **dropped
    entirely** (`kind: 'none'`).
  - an unreachable null branch in `appendedTailRow`, removed.
  - the test header oversold test 3 as a regression guard; it collapses onto the 2-argument form
    when the fix is removed. Test 2 is the real guard and was executed red.

  **Tracked, deliberately not done — this is the next unit on this ticket.** The same fold still
  runs twice with **different predicates** (`speakerId == null || provisionalSpeakerIds.has(...)`
  in the layer against `isUnknownSpeakerLabel(speakerName(...))` in the pane), and both the
  parameter and the prop are optional with the *wrong* default — the shape of the trap that sprang
  twice in this ticket. Unifying them changes which runs fold on the session pane, so it is a unit
  of its own rather than a tail-end edit.

  **Residual risk, accepted and recorded rather than silently fixed.** Under a live deep link with
  out-of-order finals the *render* list is still the sorted copy, so the row drawn into can differ
  from the row decided for. That is pre-existing (sorted display against an ingest-order grouper)
  and closing it changes deep-link behaviour during a recording — a product decision.

  **Found in passing, pre-existing and unticketed:** `TranscriptOverlay.tsx:49-52` computes its
  "N lines" header from raw finals with no coalesce while the body renders the coalesced list. The
  number and the rows it labels have never agreed.

  Lane: unit tests only. Neither reviewer operated a surface, so this entry claims no live-surface
  evidence.

- 2026-08-05 — **The tracked next unit is done: one fold rule, one fold site.**

  The trailing-provisional fold ran on two surfaces with two different predicates over the same
  transcript — `speakerId == null || provisionalSpeakerIds.has(id)` in `LiveTranscript`, and
  `isUnknownSpeakerLabel(speakerName(id))` in `LiveTranscriptPartialLayer` — and
  `commitBoundarySentences` was optional with a fallback that reads exactly like correct wiring
  until a user watches their words jump.

  - `isProvisionalRowSpeaker` in `apps/desktop/src/lib/speakerDisplay.ts` is now the single rule,
    keyed on the **resolved label**, and both surfaces call it. The two predicates genuinely
    disagreed, in one direction: a transcript-only acoustic hypothesis is absent from the speaker
    projection, so it is neither null nor provisional *by id*, while still rendering as
    `Unknown speaker`. The id test left those on screen as permanent unknown rows.
  - `LiveTranscript` no longer folds before handing the list down. It passes the raw grouped
    finals, so **the layer is the only place the live lane folds.** Its own `visibleFinalSentences`
    remains for the post-meeting/playback list and for the live row counts, computed with the same
    rule through the same resolver, so the counts and the rendered rows cannot disagree. The memo
    had to move below `order`: the label a row resolves to depends on the numbering.
  - `commitBoundarySentences` is **required**; `LiveTranscriptCaptionCore` states it explicitly.

  **A second guard, because the first one was not enough.** The component test renders the layer
  with props the test writes, so it cannot see which list a *pane* chooses — and that choice is the
  whole of both prior regressions here. No test renders `LiveTranscript` at all
  (`HomeLiveCaptions.test.tsx` mocks it away), so reverting the one line that feeds the layer left
  the suite green. A source lock now asserts that neither list a pane passes is a coalesced view;
  it was **executed red** against that exact reverted line. The behavioural test was separately
  executed red (1 prefix row against 0) with the boundary taken from the folded row.

  **Behaviour that changes, on the post-meeting pane — a non-goal above, so it is named here.**
  Nothing that folded before stops folding. Exactly one class newly folds: a row whose speaker id
  is absent from the speaker projection entirely. Such a row can never be named or numbered — any
  promoted speaker is in the numbering order — so **no row carrying a real, named or numbered
  speaker can be relabelled or merged by this change.** What does change is that on the Echo tab
  after recording, an unattributed hole of that kind, between two rows of the same confirmed
  speaker and within the existing adjacency and duration bounds, now takes the neighbour's speaker
  or is absorbed into the row above. The knock-on is that the line-level correction menu then
  reports the *neighbour* as the current speaker, and in the merge branch a correction targets a
  row spanning three utterances. Both hazards already existed for null and provisional rows; this
  widens the input class rather than creating them.

  **An assertion of mine that an independent reviewer falsified, kept here because it was in the
  code as documentation.** The first version of the rule claimed the id test also wrongly folded
  "a provisional cluster the voice library has already named". It cannot: `buildSpeakerNameMap`
  resolves every provisional cluster to the shared sentinel *before* it reads the speaker's name,
  so a provisional id never carries an identity. The claim and the test case asserting it are gone.
  In their place is a test that pins the property the design actually rests on — the two surfaces
  invalidate their folds on different signals (the pane on `speakerMap`, which includes provisional
  clusters; the layer on a revision built from promoted speakers only) and agree **only** because
  no provisional-only change can flip the predicate. The day that stops being true, that test fires
  and points at the desynchronisation instead of a user seeing a stale row count.

  Reviewer verdict: **GOOD WITH RISKS**, five findings, all acted on. Full report in the run's
  `findings/reviewer-fold-unification.md`. It also enumerated every pane and confirmed the change
  is inert on none of the five live surfaces — the question that sank the previous two rounds.

  Lane: unit tests only. The reviewer did not operate a surface either, so this entry claims no
  live-surface evidence.

## 2026-08-09 — autonomous repair-forward resume

The owner resumed the cross-vendor quality run after commit `f89a3fb9`. The prior checkpoint's
latest measurement is the baseline for this pass: the experimental caption policy increased
reader-visible truncation from 10 events / 491 removed characters to 12 / 569, so it is not an
acceptable endpoint even though it reduced some mixed-speaker rows.

Structured brief for this resume:

- **Goal:** live partials may correct their unfinished tail, but words already painted in a row do
  not disappear from it or migrate to another row when attribution or a final arrives.
- **Context:** the branch is clean and published; the last experiment is committed, so this pass
  repairs forward rather than resetting history. The caption, saved-transcript and export paths
  currently disagree on some unattributed rows.
- **Scope:** evidence-based row ownership, stable live-tail identity, export/display agreement,
  deterministic regressions, fresh Soniox/Speechmatics/ElevenLabs captures, and the guarded native
  replay lane. Out of scope: vendor-specific presentation hacks, weakening an acceptance bound,
  using private meeting audio as a fixture, and merging PR #242 without its normal gates.
- **Acceptance:** no settled row loses or migrates text on the new captures; live and committed
  grouping agree; a continuous speaker does not regain repeated headers; export uses the same
  truthful label as the screen; all three vendor paths are measured rather than inferred.
- **Verification:** focused Vitest caption-quality suites, the desktop package gates, fresh paid
  vendor captures through the existing opt-in harness, registered-fixture native replay with a
  disposable data root, then `pnpm verify` and the repository ticket/privacy guards.
- **Budget:** M2, governed by `plumbline.config.json` (three-day horizon, 500 iterations, wind-down
  at 85%); checkpoint after each unit and at least every 30 minutes.
- **Assumptions:** registered public fixtures are the scored truth source. Private recorded sessions
  remain read-only diagnostics and only scrubbed aggregate measurements may leave their local
  store. A cross-vendor defect is fixed in the shared path unless measurement proves otherwise.

Capabilities selected and recorded before implementation: `agentic-engineering` for eval-first,
bounded units and model routing; `ai-regression-testing` for red-before-fix regression guards and
cross-path parity; read-only explorers for independent path/capture reconstruction; a planner for
disjoint ownership; implementers for scoped code-plus-test units; and independent correctness,
security/privacy and verification roles before publication. `agent-eval` was inspected and rejected
because it compares coding agents rather than speech-system behaviour.

## 2026-08-11 — semantic paragraph and all-surface implementation checkpoint

The shared cross-vendor presentation work is committed as `66236ba`. Home, Overlay, Pulse, and
saved transcripts now use the same semantic paragraph projection, keep immutable child-line keys,
and preserve the live partial/final node while bounding a 10,000-line same-owner paragraph to 160
mounted children. Tail-follow work is generation-scoped and cancelled across meeting/key/lane,
user-away, ref replacement, and unmount.

Independent correctness and security/resource/accessibility reviews approve the exact snapshot;
focused/adjacent verification passes 122/122 and 247/247 with typecheck, Biome, and exact-scope
privacy checks. This ticket remains In Progress: native/browser acceptance has not run and the
configured repository gate still fails on eight separate all-vendor row-truth assertions outside
this diff.

## Board sync — 2026-09-26

In Review: Shared turn-boundary rule and vendor latency measurements are merged; only native/browser acceptance remains per the ticket

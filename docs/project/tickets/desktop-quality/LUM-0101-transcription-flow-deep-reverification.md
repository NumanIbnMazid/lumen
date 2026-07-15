# LUM-0101 — Transcription flow: deep reverification (epic)

**Status:** In Progress — offline multilingual DER reverified; live-vendor + concurrency BLOCKERS escalated
**Track:** desktop-quality
**Priority:** P1
**Owner:** Unassigned
**Created:** 2026-07-13
**Related:** LUM-0091 (turn-boundary latency), LUM-0056/0068 (DER + segmentation), LUM-0098 (`__lumenLiveSim`),
LUM-0088/0090 (live vendor harness — owner-gated), `NEEDS_OWNER.md`

> Owner ask (2026-07-13): deep-dive reverify the WHOLE transcription flow — live testing by clicking the
> real desktop record button, monitor every UI/UX detail (Pulse, record window, audio, transcript, recap),
> speaker correctness + latency, renaming/assigning speakers + learning from corrections, switch vendors +
> configs from the dashboard and re-run; find flaws / gaps / improvements / optimizations; document + update
> tickets; continue until PERFECT. Tool changes allowed.

## Native dashboard → desktop A/B (2026-07-14)

The real Record/Stop flow was exercised with public, expert-labelled VoxConverse audio streamed as
the desktop microphone at realtime pace. Dashboard vendor routing was changed from Soniox v16 to
Speechmatics v17 and the identical 4-speaker `cqfmj.wav` was replayed, then the original Soniox
route was restored as v18 because one stress clip is not enough evidence for a production switch.
Soniox committed 40 coarse
rows (mean/max commit delay 4.15/5.39 s); Speechmatics committed 225 word rows (2.73/4.17 s). Both
settled at **2/4 speakers**, missing two brief interjection identities. The smaller `fuzfh.wav`
(English + Spanish, 3 speakers) initially reproduced 5/3 phantom speakers and now settles at the
correct **3/3** after rolling local acoustic backfill. Full evidence and remaining count-recall work
are tracked in LUM-0090 and LUM-0103. This is meaningful progress, not a perfection claim.

The dashboard-to-desktop Speechmatics mode path was also re-audited after the owner observed
“enhanced” jobs despite a signed `standard` setting. The local cache and runtime selection are
standard. The WebSocket handshake now uses the current `model` field rather than deprecated
`operating_point`, with an exact payload regression so the selected dashboard model is
unambiguous in Speechmatics job metadata. Soniox is already on
`stt-rt-v5` with endpoint detection disabled for meeting-quality diarization.

The rebuilt native A/B then replayed the identical expert-labelled 26.048 s
English/Spanish fixture through real Start/Stop. Soniox settled at 3/3 with zero
unresolved fragments (15 finals, 6.06/7.30 s mean/max final arrival); Speechmatics
settled at 3/3 (40 word finals, 2.84/4.23 s). Speechmatics exposed one final 520 ms
tail word that arrived after the acoustic worker drained. Stop-time reconciliation
now attaches only a temporally contiguous orphan to its resolved neighbour and
preserves ambiguity between different speakers. The dashboard route was restored
to Speechmatics primary / Soniox fallback at policy v35.

Final rebuilt acceptance session `5bac26fa-9239-4f65-b5f2-1391b8f6e2c7`
repeated the Speechmatics path after the stop-tail review fix: the live Pulse
showed exactly three stable Speaker 1/2/3 turns, and persistence contained 42
word finals, **3/3 speakers, zero unresolved**, with 2.67/4.11 s mean/max final
arrival. No `invalid_model` or `invalid_config` response was logged.

## What's VERIFIED (offline, reproducible here)
- **Multilingual diarization (seg=pyannote, on-device, `scripts/diarization-benchmark.sh`):** English-7
  **7=7 ✓**; Bengali-3 **3=3 ✓** (full window; a 120s cut under-counts by truncation); English-6 short-turn
  role-play **+1 over-split** (known clip artifact, LUM-0095 → folded into LUM-0091).
- **Fresh re-benchmark (iter 53–56, post all iter40+ engine changes) confirms NO regression:** English-7
  **7=7 ✓** (900s full window), Bengali-3 **3=3 ✓** (full 271s; a threshold sweep 0.45→0.70 held 3=3 at every
  floor → the shipping 0.45 does NOT under-merge the 3 Bengali speakers), English-6 over-split (known
  LUM-0095 artifact), silence + sub-turn edge cases **graceful ✓** (no panic). My iter46/47 `speaker-heal`
  work is emit-only, so it can't move DER — confirmed empirically.
- **⚠️ Harness bug FOUND + FIXED (iter 54–56, `scripts/diarization-benchmark.sh`):** the per-clip wav cache
  keyed only on the folder name (`$OUT/<name>.wav`, `$OUT=/tmp/lumen-eval` = a STABLE dir), ignoring the
  `$SECS` window. So a wav cut at one window was silently reused by a run at a different window: a stale
  **120s** Bengali wav made the healthy 3-speaker clip mis-report as **2** (truncation drops the late 3rd
  speaker), and a stale long English-7 wav masked that a 300s cut of that "Long" file only sees **5** of 7.
  This silently corrupted every re-benchmark. Fixed by keying the cache filename on `$SECS`
  (`<name>-${SECS}s.wav`) so each window is its own entry; re-run with a cleared cache reproduced the correct
  numbers. LESSON: a benchmark that caches derived inputs must key the cache on every parameter that changes
  them — a stale cache is worse than no cache (silently-wrong > obviously-absent). **Same class hardened in
  `der-nspeaker-benchmark.sh` (iter 57):** its `resolve_source` cached remote clips at `$CACHE/<label>.<ext>`
  keyed on the manifest LABEL only, so repointing a label at a different source URL would silently reuse the
  stale download (wrong audio → wrong DER); now keyed on a URL hash (`<label>-<sha10>.<ext>`). `der-real-benchmark.sh`
  is fine (single hardcoded URL↔fixed cache name). Per-segment cuts were already fresh (`-y`, no `[ -f ]` guard).
- **12-speaker real-human exact DER** (`der-nspeaker-benchmark.sh`): clean B3-F1 **1.000**, full pipeline
  **0.969**, **purity 1.000 across the whole sweep** → engine never confuses two speakers at scale offline.
- **Engine latency is INHERENT** to the interjection-vs-takeover hysteresis (acoustic-orthogonality
  immediate-fork tried + reverted iter39 — an interjection is also near-orthogonal; only persistence
  distinguishes). DO NOT retry orthogonality immediate-fork.

## Findings / gaps (this epic collects them)
- **G1 — live speaker-heal timing: FIXED (iter 46–47).** Root cause: the `speaker-updated` → delta re-poll
  is deliberately SUPPRESSED while live (`useTranscript.ts` `activeRefcount > 0`, anti-flicker for caption
  lag) — but that same throttle also swallowed the RARE "two clusters actually merged" case, so a mislabeled
  already-rendered row stayed wrong until the recording stopped (the owner's #1 complaint: wrong speaker,
  heals only later). Fix = a second, DISTINCT `speaker-heal` event the engine fires ONLY on an actual merge
  (`emit_speaker_heal` in `embedding_worker.rs`, gated on `rec.merged.is_some()` / `consolidate_speaker_clusters()`
  — a handful of times per session, so no flicker cost); the frontend ALWAYS polls delta on it, live or not.
  End-to-end verified by trace: merge → `apply_merge_effect`/`reassign_all_segments_from_speaker` bumps
  `speaker_updated_at`; `snapshot_segments_since` returns the healed old row via `speaker_updated_at > cursor`
  (not just `created_at`); `mergeTranscriptDelta` updates the row in place by id → heals LIVE. +3 unit tests
  (`useTranscript.speakerHeal.test.tsx`: routine `speaker-updated` still no-polls live; `speaker-heal` polls
  live; cross-meeting ignored). `__lumenLiveSim.heal()` models the full round-trip. Rust `cargo check` +
  buffer/cursor tests + tsc + 553 desktop green. Real-Tauri-app confirmation is B1 (owner).
- **G2 — finalized-row heal UX: FIXED (iter 48).** Now that a mislabeled row heals live (G1), the swap was
  still SILENT. Added a subtle "✓ corrected" marker in the row header, shown only when the speaker change came
  from an AUTOMATIC engine heal — a pure allowlist predicate `isAutoHealedSentence()` matching the four engine
  reasons (`acoustic_relabel_heal`, `voice_library_wire_redirect`, `voice_library_overlap_redirect`,
  `print_overlap_consolidation`) and DELIBERATELY excluding every `manual_*`/`assign*` reason (a correction the
  user made themselves is no surprise to reveal). The marker mounts only when the row heals, so its CSS
  entrance animation (`lumen-transcript-corrected-in`, `prefers-reduced-motion` respected) plays exactly ONCE
  with no timing state / replay logic — unlike the reverted iter40 partial-tentative pre-render. Memo
  comparator now includes `speakerUpdatedAt`/`speakerUpdateReason` so the row re-renders on heal. +3 unit tests
  on the predicate (auto reasons flag, manual reasons don't, un-corrected doesn't); tsc + 556 desktop green.
  Verified visually: the marker markup+CSS render correctly (injected-demo screenshot = indigo "✓ CORRECTED"
  pill); the mock's `__lumenLiveSim.heal()` now stamps `acoustic_relabel_heal` faithfully and the delta poll
  returns the healed row with that reason. (Live heal→marker in the running web overlay was flaky — the shared
  dev server predates iter47's G1 listener + sim/overlay timing — so end-to-end live is B1/owner; the marker
  rendering itself is proven by the unit tests + the render screenshot.)
- **Speaker-correction UI bug-hunt (iter 43, subagent):**
  - **SC1 [Med-High] FIXED (`4`-todo commit):** `SpeakerQuickPicker` `applyTarget`/`submitDraft` had no
    synchronous in-flight latch — only `disabled={busy}`, which lands after React commits — so a hard
    double-click / Enter-repeat fired the correction IPC twice; a doubled line `new_name` correction can
    create/attach a duplicate speaker. Added an `inFlightRef` guard (reset in `finish`).
  - **SC3 [Med] FIXED:** `useVoiceLibraryProfiles` reloaded the whole library on EVERY `speaker-updated`,
    undebounced + new-array-each-time → IPC + render churn during live diarization bursts. Now debounced
    (80 ms, coalescing bursts) + reference-stable (`profilesEqual`), mirroring `useSpeakers`. +2 hook tests.
  - **SC2 [Med] FIXED (iter 44):** renaming a speaker to an EXISTING name silently merged voice identities
    (`speaker_rename` → `upsert_voice_profile_by_name` returns the existing profile) with no UI signal — the
    owner's primary flow. Added a pure `findSpeakerNameCollision()` (case/space-insensitive; ignores the
    speaker's own name) and an inline **merge-confirm** at BOTH rename entry points: `SpeakerQuickPicker`
    (unidentified-speaker assign) and `SpeakerInlineChip` (named-speaker strip rename — with a blur guard so
    the confirm survives, since it commits on blur). "'Alice' already exists — merge?" → [Merge]/[Cancel].
    +3 helper unit tests. Verified: helper logic unit-tested, tsc + 547 desktop green; the confirm-UI
    click-through couldn't be driven by the browser tool (empty a11y tree on this portal view — a tooling
    limit), wiring verified by review.
  - Error handling is otherwise SOUND (all corrections route through `invokeWithFeedback`; `finish(false)`
    resets busy; no optimistic-then-revert; listener-cleanup races handled).
- **Recap-tab bug-hunt (iter 45):**
  - **SC4 [Med — cost] FIXED:** `SessionRecapTab.regenerate` guarded re-entrancy only with `regenBusy`
    (async React state) + `disabled` — both land after the re-render, so a hard double-click / Enter-repeat
    fires the second handler first and calls `generate_summary` TWICE. Each `generate_summary` is a billed
    LLM call → double billing plus two racing `summary-complete` events. Added a synchronous single-flight
    latch (`lib/singleFlight.ts`, generalising SC1's raw-ref latch): `claim()` after the sync
    precondition/validation returns and before the invoke; `release()` on both the error and job-started
    exits (the button then stays disabled via `phase==='summarizing'`). +3 unit tests on the latch mechanism
    (the actual re-entrancy guarantee, DOM-free). tsc + 550 desktop green. A double-click race is invisible
    to a manual browser click, so the mechanism is unit-proven rather than click-driven (as with SC1/SC2).
  - The rest of the recap toolbar is sound: language/template/length changes are local-state only (applied on
    Regenerate), progress/error events are meeting-id-filtered, a 185s watchdog unblocks a lost progress
    event, and two error boundaries isolate render/TipTap failures with graceful fallbacks.

- **Pulse-window sweep (iter 49):** the owner-named Pulse floating recorder is otherwise ROBUST — event
  listeners all have cancelled-guards + unlisten cleanup, meeting-id has a poll fallback + `pulse-set-meeting-id`
  recovery, the resize chain is serialized, and a 100ms `recording-state` heartbeat re-syncs muted/paused/level
  from the real recorder. The `hidden flex` jump-pill class is NOT a bug (verified in-browser: `hidden` wins →
  `display:none`, toggled correctly). **One hardening FIXED:** `toggleMute` was optimistic with no revert — a
  failed `mute_audio` IPC left the privacy control reading "muted" while audio was still captured. The
  heartbeat self-heals this during recording, but NOT in the start/stop gaps where it isn't ticking; added a
  guarded revert-on-failure (`setMuted((cur) => cur === next ? !next : cur)` — won't clobber a newer heartbeat/
  toggle). `setCaptureSystemAudio` uses the same optimistic pattern but is BY DESIGN (persist the preference for
  future sessions + best-effort live apply) — left as-is. tsc + 556 desktop green; Pulse renders clean
  (`?pulse`, no console errors).

- **Vendor/config-switch logic review (iter 50):** traced dashboard→grant→streamer dispatch
  (`ipc/transcription.rs`). Managed mode is correctly server-driven: a `LiveGrant::Relay` streams the
  proxied vendor (Soniox etc.) through Lumen's relay with a ticket (no client key); `LiveGrant::Direct`
  carries a short-lived token (Speechmatics/ElevenLabs). The relay is vendor-AGNOSTIC (vendor is only a tag).
  BYO mode is settings-driven with `eq_ignore_ascii_case`. **One robustness gap FIXED:** the managed
  ElevenLabs arm matched the grant vendor with a RAW exact `vendor == "elevenlabs"`, while every other
  vendor/backend comparison in the tree normalizes first (BYO `eq_ignore_ascii_case`; batch + settings
  `trim().to_ascii_lowercase()`). A dashboard vendor switch that sent `"ElevenLabs"`/`"elevenlabs "` would
  silently fall through to the Speechmatics arm — a wrong-vendor session with an ElevenLabs token. Added a
  `vendor_matches()` helper (trim + case-insensitive) mirroring the rest of the tree, applied at the dispatch
  guard. +2 Rust unit tests (case/whitespace variants match; other vendors don't). `cargo test` green.
  (The live dashboard round-trip that would exercise this end-to-end is B1/owner.)
- **Managed speaker-config across vendors (iter 51): investigated → NOT a bug (by design).** The iter-50 lead
  (managed `speaker_threshold`/`max_speakers` passed only to `start_speechmatics`, not relay/elevenlabs) is
  correct: `speaker_threshold` (0.6–0.95) is explicitly a **Speechmatics vendor-diarization knob** (`types.rs`
  doc; consumed at `speechmatics.rs:471`) and `max_speakers` is likewise a Speechmatics diarization hint. The
  VENDOR-INDEPENDENT speaker identity (`speaker_identity_source="local"` + `acoustic_match_threshold`) is
  applied to the `SpeakerEngine` in `audio/mod.rs` at buffer creation (recording start), BEFORE and
  independent of which vendor streamer is dispatched — so a managed Soniox/ElevenLabs user gets the same
  acoustic threshold as Speechmatics. No gap. **Hardening shipped:** extracted the acoustic-threshold
  precedence chain (env override > managed config > compiled default) into a pure
  `resolve_acoustic_match_threshold()` + 4 unit tests. This is the EXACT chain that silently regressed on
  2026-07-11 (LUM-0071: server served a stale 0.70; the env override is the on-device escape hatch),
  previously untested inline — now precedence + malformed-env tolerance are regression-locked. `cargo test` green.
- **Record-start flow sweep (iter 52):** the owner-named "record window" start path is ROBUST — no bug.
  Frontend `useRecording.start` has a synchronous `startingInFlight`/`stoppingInFlight` re-entrancy latch
  (set before any await, so a Record double-click can't fire two `start_recording`/`open_pulse_window`),
  cleans up on failure (stops the recording it started; `open_pulse_window` failure → stop + idle), and
  recovers from "already recording" by re-syncing to the live meeting. Rust `start_recording` guards with
  `AudioError::AlreadyRecording`. The dual kickoff paths (Rust `start_recording` kickoff + the idempotent
  `start_transcription` fallback) are both gated by the atomic `try_begin_kickoff` latch
  (`active_backend().is_some() || kickoff_in_flight` swap) → no duplicate live session / WS handshake.
  **Regression-lock shipped:** that concurrency-critical latch was UNTESTED; added 3 unit tests (first caller
  wins while in-flight; `end_kickoff` re-arms when no backend came up = the retry path; a live backend still
  blocks a second kickoff after `end_kickoff`). `cargo test` green.

## BLOCKED — needs the owner (mirror in NEEDS_OWNER.md)
- **B1 — real live session:** clicking the actual desktop record button with real mic/system audio + real
  Soniox/Speechmatics streaming, and switching vendors via a live dashboard round-trip, cannot run headless
  here — needs the owner's machine + vendor credentials in the dev stack (LUM-0088/0090). This gates the
  bulk of "live testing + latency + vendor-switch + correction-learning end-to-end."
- **B2 — concurrent session on the shared tree:** another lane is actively editing this working tree
  (`turso.rs`, `status-board.md`, `LUM-0100.md` seen uncommitted; a `reviveIntervalMinutes:30` watchdog is
  configured). Per-file commit hygiene (never `git add -A`; stage only own files) makes parallel commits
  safe, but the owner should confirm intended parallel-lane setup (ideally isolated git worktrees) to avoid
  the past interleaved-commit incident.

## Real-DER audio sources (research, iter 40+)
- **English:** VoxConverse (CC BY, RTTM, no login, curl-able zips) — real conversational DER. AMI via HF
  `diarizers-community/ami`. CALLHOME CH109 (free RTTM refs; LDC audio).
- **Bengali:** Kaggle *DL-Sprint-4.0 Bengali Speaker Diarization* (free login; manual speaker-turn CSVs — the
  only real Bangla diarization ground truth). Fully-open fallback: concatenate distinct-speaker clips from
  **OpenSLR SLR53** or **Common Voice Bengali** into exact-boundary files (same method as the English
  public-domain harness). NOTE: both real-DER downloads are large / login-gated → not fetched headless here.

## Plan (loopdriver iterations)
1. Live-UI QA sweep via `__lumenLiveSim` (Pulse/record/transcript/recap + rename/assign/learn) → catalogue
   gaps here; fix the clearest per iteration (own-lane files only). Extend the mock to support the
   rename/assign/correction IPC first (stateful, like the settings mock).
2. Build VoxConverse + Bengali-concatenation DER harnesses when an env with the bandwidth/login is available
   (or the owner runs them); measure per-language latency + accuracy.
3. G2 finalized-row heal UX (verify surface first).
4. Vendor/config-switch logic review (dashboard→entitlement→engine) — logic paths are testable; the live
   round-trip is B1.

## Acceptance
- [ ] Every surface QA'd + gaps catalogued; top gaps fixed with tests.
- [ ] Real per-language DER (English + Bengali) measured with true ground truth.
- [ ] Owner live-vendor pass (B1) once credentials provided.

## Verification update — 2026-07-14 (reproducible quality pass)

No paid vendor traffic was used for this pass. The current local-first pipeline was re-tested against
labelled, real-human audio and the focused live-path suites:

- Exact 2-speaker public-domain audio: full shipped pipeline B-cubed F1 **1.000** (9 embedded turns,
  2 reference speakers).
- Exact 12-speaker public-domain audio: full shipped pipeline B-cubed F1 **0.969** (45 embedded turns,
  12 reference speakers). This is strong evidence against a general phantom-speaker / wrong-person merge
  in the acoustic engine.
- Exact alternating 2-second turns: full pipeline B-cubed F1 **0.800** (6 embedded turns from 10
  reference turns). This remains the measurable short-turn limitation behind the opening-words
  misattribution report; it must not be represented as solved until the live UX shows provisional
  attribution or a segmentation change improves this score without regressing normal-turn DER.
- `cargo test transcription::soniox::tests` (2), `cargo test speaker_engine::tests` (79),
  `cargo test live_transcript_buffer::tests` (18), `cargo check`, desktop typecheck, API relay tests,
  API typecheck, and API lint all passed.

The fixture bakeoff catalog contains 12 recordings but currently has no committed transcript/turn ground
truth, so the fake vendor pass correctly reports **0 scored clips**. Do not change the dashboard's
production vendor routing from that report. The next paid test is deliberately small: run the same
short labelled clip through managed Soniox and Speechmatics, capture the arrival/peak-lag diagnostics,
then score WER/DER/latency against an attached reference before selecting a default.

## B1 UNBLOCKED — owner-machine live pass (2026-07-15, Cowork agent on the owner's Mac)

The real desktop Record button was driven on the owner's machine with the owner's labelled
multispeaker test audio (`test-data/`, streamed via the debug file-as-mic at realtime pace),
managed Soniox (routing policy v38), local dev relay. Owner-reported symptoms — progressive live
lag, slow speaker identification, and words landing on the wrong speaker's line around
corrections — were reproduced with telemetry, root-caused, and fixed FRESH (owner chose "fresh
fix, no restore" over re-landing the discarded backup branch).

### Baseline session (8273a8b7, English 6-spk clip, HEAD ac28852)
- Arrival lag 7.5–24.7s inside the first 2.5 min; relay app queue PINNED at its 2s cap
  (`[relay-progress] queue 2.3–2.4s`); **2.3s of audio dropped at cold start** (permanent holes:
  six 3–10s coverage gaps); stall at t≈2min stranded ~11s invisibly in the 30s TLS allowance
  (`sent` frozen 13s, app queue 0). Then the vendor upstream died, the desktop retried with its
  single-use BURNED ticket → deterministic **401 → live captions dead for the rest of the
  recording** (transcript ends at 129s of a 450s stream).
- caption lag == arrival lag exactly → the on-device engine added ~0 (no ORT change needed on
  this evidence).

### Fixes shipped (all suites green: API 273/273 + tsc + biome; Rust 596/596 single-threaded;
### desktop TS 581/581 + tsc)
1. **Relay drain/buffering** (`apps/api/src/relay/live-relay.ts`): socket-buffer allowance
   30s → 3s (backlog stays app-owned/observable); app queue 2s → 8s incl. cold connect (a stall
   parks audio recoverably instead of deleting it — NEVER drop audio, Soniox clocks by position);
   `sonioxPumpPolicy` cadence now adaptive (100/80/60/40ms ⇒ 1.2x/1.5x/2x/3x sustained drain) —
   the flat 1.2x ceiling could never repay a backlog under timer jitter.
2. **Mid-session reconnect** (`transcription/relay.rs`, `ipc/transcription.rs`,
   `transcription/mod.rs`): every reconnect now mints a FRESH relay grant via a `RelayGrantRefresh`
   hook (`mint_session_token`; the API refreshes the same meeting's slot per LUM-0065); an
   unexpected server close mid-session reconnects instead of silently ending captions; retry
   budget re-arms after 60s-healthy connections; the restarted vendor clock is re-anchored onto
   the meeting timeline with consumed-audio ms (else post-reconnect finals would land at t≈0).
3. **Speaker label-bleed** (`live-relay.ts` `SonioxSegmentAssembler` + `soniox.rs` mirror, both
   unit-tested): segments were cut only when consecutive final tokens BOTH carried labels, but
   Soniox emits a new turn's first words UNLABELED → they stuck to the previous speaker's row and
   the late label re-stamped the whole mixed row (the owner's bidirectional bleed, baked into row
   boundaries no heal can fix). Unlabeled tokens now buffer once a speaker is known: same-speaker
   labels absorb the tail; a different label splits it at the largest ≥400ms silence gap (no gap →
   the tail follows the NEW speaker); tail bounded at 3s; cadence flushes commit only the labeled
   run.
4. **Uplink loss observability + headroom** (`relay.rs`, `soniox.rs`, `ipc/settings.rs`): the ring
   trim now WARNs when it deletes audio (was silent); default `max_ring_seconds` 2.0 → 8.0 (the
   owner's device config was also migrated 2.0 → 8.0).
5. **Vendor-stall watchdog** (`live-relay.ts`): fixed-relay re-run isolated a NEW dominant cause —
   with queue 0.0s/dropped 0.0s, **Soniox's own processing clock fell behind at ~0.63x realtime
   sustained** (12.5s behind at t=90s → 76.6s at t=262s). Watchdog: ≥20s behind + still growing
   after a 10s confirmation window (or zero vendor progress after 30s of accepted audio) → recycle
   the session (error frame + upstream close → desktop reconnects with a fresh grant at the LIVE
   edge). Bounded hole instead of unbounded lag. **This vendor behavior is the residual lag driver
   and a routing-decision input (Speechmatics measured 2.7–4.2s commit delays on the same A/B).**
6. **Overlay honesty** (`LiveTranscriptPartialTail.tsx`, iter-76 finding): the live partial tail
   no longer titles its speaker "Confirmed speaker" — attribution on the in-flight line is
   explicitly provisional.

### Fixed-relay re-run (c032f16e, same clip, pre-watchdog)
Queue 0.0–0.1s the whole session, dropped 0.0s, **zero coverage gaps** (baseline had six), finer
rows (max 4.6s vs 8.0s) — relay-side lag/holes eliminated; remaining growth 8.5→76s is the vendor
stall above (watchdog written after this run; next live pass exercises it).

### Post-fix live verification (2026-07-15, owner signed back in)
- **English-6 full clip (857s), managed Soniox, all fixes live (session ce9f198a):** 437 segments
  covering the FULL 849.6s (baseline: 32 segments, dead at 129s); telemetry lag flat 4.9–5.5s the
  entire 14 min (≈ the 4.1s Soniox finalization floor); DB commit-lag mean 7.42s / max 10.28s
  (baseline mean 12.6s rising to total stall); **zero coverage gaps, zero dropped audio**
  (baseline: six 3–10s holes + 2.3s dropped); queue 0.0–0.1s throughout (baseline pinned at cap);
  vendor kept pace (0.2s) this run so the stall watchdog stayed armed-but-idle. Row durations
  median 1.7s / max 4.2s (baseline max 8.0s) — assembler cuts are finer.
- **Bengali-3 full clip (271s), managed Soniox (session aebab2dc):** full 270.7s coverage, zero
  gaps, mean commit lag 6.33s; transcript is correct Bengali with `bn` language tags — the relay's
  hint-less multilingual config auto-detects. TWO new findings: (1) live local-first diarization
  collapsed 3 speakers into ONE cluster on this TV-compressed talk-show audio while the offline
  benchmark scores 3/3 on the same file — the live acoustic path under-segments compressed
  broadcast audio (LUM-0091/LUM-0103 family; needs its own investigation); (2) the 1.2s cadence
  flush can cut Bengali script MID-WORD ('স'+'িটে' across rows) — flush should prefer a
  whitespace/word boundary token (cosmetic, worth a small follow-up).
- **Two-instance foot-gun found during testing:** a stale `target/debug/bundle/macos/Lumen.app`
  (relaunched by macOS login-item restore after reboot) shares the bundle id + ~/.lumen with the
  tauri-dev binary — recordings silently land in whichever instance owns the click, without the
  dev env harness. Worth a guard (refuse second instance on the same data dir, or a visible DEV
  badge).
- **English-7 LONG session (2560s / 42.7 min, managed Soniox, session 326aa4d0):** 1213 segments
  covering the FULL clip; commit-lag mean 9.92s / max 15.53s with **zero growth across 42 minutes**
  (telemetry lag 4.9–6.1s the whole run) — the owner's "gets laggier over time" symptom is gone at
  the architecture level. Zero drops; the 9 small 3–7.6s inter-segment gaps align with natural
  conversational pauses. Vendor kept pace end-to-end (watchdog armed, 0 recycles). Speaker engine
  matched **6 of 7 enrolled voice-library profiles by name live** ('Gitlab Host' 1132s, 'Old Lady',
  'Girl', 'Nerd', 'Smart Boy', 'Takla') + 2 unnamed over-split slivers (A16/A22) — over-split, not
  confused (purity holds; consistent with the offline 12-speaker purity 1.000).
- **Owner-visible outcome vs baseline (same clips, same vendor):** session death at 2:09 → full
  42:40 sessions; lag 12.6s-and-climbing → ~5s flat; 2.3s+ audio deleted → 0; six coverage holes →
  0; 8s mixed-speaker coarse rows → 4.2s max with boundary-safe cuts.

## Vendor check — 2026-07-14 (public labelled audio; paid, minimal)

The exact 40-second, two-speaker public-domain fixture was submitted once to each configured vendor.
Soniox (`stt-async-v5`) returned 11 diarized turns across **3** speakers in **8.214 s**; Speechmatics
(`enhanced`) returned 4 turns across the correct **2** speakers in **6.034 s**. This is a controlled
reproduction of extra vendor speakers, not a basis for a production default flip: batch turnaround is
not streaming latency, and no word-level reference transcript was committed for WER. It does establish
the safety rule for the next live run: Soniox labels must remain input evidence only; the local acoustic
engine must consolidate them before the UI presents a final count.

The vendor timestamp outputs were then fed into the wired LUM-0074 gate over the same ground truth.
Local-first scored **1.000** B-cubed F1/purity against both comparisons; Soniox scored **0.826/1.000**
and Speechmatics **1.000/1.000**. Both assertions passed. LUM-0075 therefore promotes local-first to
the compiled/managed default with an explicit vendor rollback. This is a speaker-authority decision,
not a live-STT routing decision; streaming latency still requires the instrumented native A/B.

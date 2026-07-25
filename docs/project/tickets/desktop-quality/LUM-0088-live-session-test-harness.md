# LUM-0088 — Live-session + vendor-switching test harness

**Status:** In Progress
**Area:** desktop-quality
**Priority:** P1

## Problem

Live meeting sessions (vendor STT + live diarization) cannot be exercised
headlessly today: audio capture is `cpal`-only (no file input) and managed-mode
live needs sign-in + a paid entitlement. So the vendor half of the owner's
"run → switch vendor → benchmark" flow can only be tested by a human speaking into
a mic on a subscribed account. The **local** diarization half already runs headless
(`scripts/diarization-benchmark.sh`); this ticket is the **vendor-STT** half.

## Design

Full grounded design (seams, options, cost discipline):
`docs/project/design/live-session-test-harness-2026-07-12.md`. Summary:

1. **File-as-mic source** (dev-gated) — `LUMEN_TEST_REPLAY=1` and a WAV feed the shared `Mixer` (the single
   producer for the transcription ring + WAV writer) at real-time pace instead of
   `cpal`. Gate on `cfg!(debug_assertions)` + `LUMEN_TEST_AUDIO_FILE` so it never
   ships. Exercises the real pipeline with the mic swapped for a file. *(Touches
   `audio/mic.rs`/`mod.rs` — owner's audio lane; land behind the gate, tests green.)*
2. **Run against the local managed API without borrowing a human session** — a
   debug-build-only, process-local `LUMEN_TEST_API_TOKEN` plus
   `LUMEN_TEST_API_USER_ID` may seed a local-dev session. The API maps the
   non-admin token only when its separate server-only
   `LUMEN_DEV_LIVE_TEST_USER_ID` names an existing UUID-backed local user.
   `LUMEN_TEST_DATA_DIR` keeps the replay's SQLite DB, recordings, settings,
   entitlement cache, and usage outbox separate. Its matching
   `LUMEN_TEST_API_URL` wins over a checkout's desktop `.env` address only when
   all replay guards are present. It is neither a vendor credential nor an
   entitlement override: the API still mints the short-lived vendor ticket,
   enforces the user's real routing and quota, and keeps master vendor keys
   server-side. The hook must not compile into release, persist, read, delete,
   or log any human credential.
3. **Vendor A/B benchmark** — set vendor → run clip → capture transcript + diarization
   → switch vendor → re-run → compare WER/DER/latency/cost. Add a vendor-STT stage to
   the benchmark. Short clips only (billing).

## 🔒 Owner-gated decision

The debug **entitlement override** (design Enabler 2, option 2) bypasses the signed
`SignedEntitlement` verify — a security-boundary change. Needs owner approval, and
must be impossible in release. BYOK (option 1) avoids this and is preferred.

## Acceptance

- [x] **Enabler 1 — dev-gated file-as-mic source** (commit pending, iter 27). `mic::start_file_stream`
      reads a WAV → mono f32 → `StreamResampler` → `Mixer::push_mic` at real-time pace (10 ms ticks,
      absolute-time pacing), parks on stop after the clip. Wired at `audio/mod.rs` behind
      `cfg(debug_assertions)` **AND** `LUMEN_TEST_REPLAY=1` **AND** `LUMEN_TEST_AUDIO_FILE` (belt + braces; the fn is
      `#[cfg(debug_assertions)]` so it does not compile into release). Decode path (`read_wav_mono_f32`)
      unit-tested headlessly against a committed `.qa-fixtures` clip. **Usage:**
      `LUMEN_TEST_REPLAY=1 LUMEN_TEST_AUDIO_FILE=.qa-fixtures/audio/<clip>.wav` on a debug build → the session runs from the
      file instead of the mic.
- [x] **Enabler 2 — debug-only local API session.** A process-local token and
      explicit UUID-backed test user seed an in-memory debug session. A debug
      replay bypasses all persisted-auth/keychain reads, writes, and deletes,
      and `LUMEN_TEST_DATA_DIR` separates replay data from the human profile.
      The API regression claims a normal trial and verifies a usable
      entitlement; the hook never persists/logs credentials and does not
      compile into release.
- [x] All implemented live vendors exercised with real credentials on the
      sample-clock probe. Prior labelled native desktop replays rendered and
      persisted transcript + diarization through Speechmatics and Soniox; the
      new Speechmatics/Soniox/ElevenLabs protocol lane verifies partials,
      stable finals, tail completion, and each vendor's real speaker contract.
- [ ] `scripts/diarization-benchmark.sh` (or a sibling) can A/B two vendors on a clip.
- [ ] **Tier-2 (relay)** repro for LUM-0089/0090: file-as-mic → BYOK Soniox via the relay + a
      reconnect/stall injector (see Scope correction above).

## Scope correction (2026-07-12 iteration 26) — file-as-mic alone does NOT repro LUM-0089

The /investigate root-cause pass on LUM-0089 (see that ticket) showed the cross-vendor identity bug
lives in the **Soniox relay hop**: the relay can desync Soniox's segment clock from the local tap,
starving the vendor-agnostic acoustic engine. A file-as-mic source feeds the local tap + local
diarization (so it DOES reproduce LUM-0091 turn-boundary behavior headlessly), but it drives the tap
directly — it cannot reproduce a **relay-side** reconnect/backpressure drop. To repro LUM-0089/0090
this harness must also **exercise the relay path** (real or faked Soniox relay) and be able to inject a
relay reconnect / uplink stall. Split the harness accordingly:
- **Tier 1 (headless, no vendor):** file-as-mic → local acoustic engine + `der_eval` → LUM-0091 +
  local identity. Buildable + verifiable now.
- **Tier 2 (relay):** file-as-mic → BYOK Soniox **via the relay**, with a reconnect/stall injector →
  LUM-0089 + LUM-0090. Needs a live/fake relay; the caption-lag gauge (shipped, see LUM-0089/0090) is
  the measurement surface.

## Notes / updates

- 2026-07-25 — Owner requested an explicit all-vendor re-verification after
  the Soniox-specific latency audit. The acceptance matrix now covers every
  implemented live adapter (Speechmatics, Soniox, ElevenLabs) through the
  normalized event seam and a credentialed labelled file-as-mic run where a
  usable key/token is present. AssemblyAI is tracked explicitly as recap/batch
  infrastructure rather than falsely counted as a live-caption adapter.

- 2026-07-25 — Added `apps/api/scripts/live-stt-probe.mjs`
  (`pnpm --filter @lumen/api live:probe`). It mints scoped credentials, validates
  PCM16 mono 16 kHz WAVs, replays on an absolute sample clock, records raw
  partial/final/completion timing, and supports explicit chunk/stop lanes. WER
  is accepted only from a caller-asserted exact selected-waveform reference;
  the clipped reader fixture is deliberately not scored against full source
  sentences. Credentialed same-audio results passed all three live adapters:
  the complete 20.055 s LibriSpeech utterance scored Speechmatics 0.00% WER,
  Soniox 4.08%, and ElevenLabs 0.00%; the separate 24 s three-reader lane
  returned exactly three vendor labels from Speechmatics and Soniox and none
  from ElevenLabs, matching its no-realtime-diarization contract. Remaining
  work is the native scripted A/B wrapper, repetitions/fault injection, and the
  frozen multi-meeting acceptance suite.

- 2026-07-25 — Hardened the ElevenLabs normalization seam for the no-vendor-
  diarization case. A timestamped commit spanning several people is split at
  local acoustic-speaker changes before persistence; otherwise a single
  max-overlap lookup could assign the full commit to one person. Focused tests
  cover a two-speaker commit and exact word/timestamp boundaries.

- 2026-07-17 — A debug-harness teardown regression left the complete
  `LUMEN_TEST_*` replay tuple in `~/.lumen/.env`. The normal desktop then
  launched as the synthetic `local-live-test` account and correctly disabled
  Turso library sync, but the UI misreported it as a missing bearer. The
  harness now needs an additional explicit replay opt-in so stale fixture
  values cannot redirect a normal debug app, and the sync diagnostic must say
  that the isolation is intentional. This is a P0 usability repair: benchmark
  data must never sync, while a user’s normal app must never remain trapped in
  benchmark mode.

- 2026-07-17 — Implemented and rebuilt the guard. Debug replay now requires
  `LUMEN_TEST_REPLAY=1` as well as the complete test tuple; its data root,
  synthetic session, local API endpoint, file-as-mic source, and Turso
  isolation all use that same gate. Focused replay-auth, runtime-root,
  API-routing, and Turso-isolation tests plus `cargo check` pass. A native
  restart with the stale tuple but no opt-in opened the normal data root and
  showed the expected normal sign-in state rather than `local-live-test`.

- 2026-07-18 — Rejected a vendor rerun before scoring after runtime logs
  showed a fixture voice matched a prior enrolled profile in the replay root.
  Isolation prevents remote contamination but cannot make a reused temporary
  database clean. The harness preflight is therefore tightened: create a new
  root per run and assert zero meetings, voice profiles, and identifiers before
  pressing Record.

- 2026-07-14 — Added `scripts/stop-local.sh` (`pnpm stop:local`) for reliable
  teardown between live-vendor replay runs. It covers API, dashboard, landing,
  Vite fallback ports, and this checkout's debug/packaged desktop executable;
  it verifies a listener's working directory before terminating it so an
  unrelated local service is not stopped.

- 2026-07-17 — Completed the debug-auth and real-vendor half of the harness.
  The 15/20-reader official labelled fixtures ran through the exact native
  desktop bundle, dashboard-controlled route changes, local managed API, and
  both vendor paths. The fixture registry records results and costs are kept
  bounded by short replays. Remaining harness work is a repeatable scripted
  two-vendor score comparison and a fault-injection relay repro; neither is
  needed to validate the live route itself.

- 2026-07-17 — Corrected two fresh-preflight harness defects. The old dashboard
  `tok-admin` identity is deliberately non-persistable, so it cannot create
  Postgres-backed trial/session rows and produced a safe 500 rather than a
  caption. The dedicated replay token now requires an operator-selected
  existing UUID user and follows the normal entitlement/foreign-key path; API
  tests prove a trial claim yields a usable entitlement. The desktop now also
  prevents the shared macOS keychain from restoring, overwriting, or deleting a
  human session during a replay and isolates its local state under an explicit
  debug-only data root. A fresh native Speechmatics replay subsequently opened
  with zero local meetings and voice profiles before recording, then completed
  without importing human voices. It is valid diagnostic evidence, not yet a
  passing speaker-recall score.

- 2026-07-17 — A native high-cardinality replay found an additional isolation
  breach before accepting its score: the temporary local database could still
  run normal cloud-library sync and import enrolled voices. That contaminates
  an anonymous labelled fixture and can change acoustic consolidation. Explicit
  debug replays now keep real control-plane entitlement, quota, routing, vendor
  provisioning, and usage paths while disabling only cloud-library pull/push.
  Every scored replay must also use a fresh `LUMEN_TEST_DATA_DIR`.

- 2026-07-14 — Added an official-source fixture registry at
  `docs/project/testing/labelled-audio-fixture-registry.md`. The first
  high-cardinality real desktop replay used an inaudible dev-only file-as-mic
  source with system-audio capture disabled, so it did not interfere with a
  concurrent user meeting. Speechmatics 20-speaker replay is intentionally
  recorded as a failed live speaker-recall/voice-library-precision result;
  retain it as a regression case rather than discarding the negative evidence.

- 2026-07-12 — Ticket + design doc created (autopilot). Blockers traced: no file-input
  path, no auth bypass. `scripts/diarization-benchmark.sh` covers the local half now.
- 2026-07-12 iteration 26 — Scope corrected (above): LUM-0089 is a relay-hop bug; Tier-1 file-as-mic
  won't catch it. Shipped the caption-lag gauge as the Tier-2 measurement surface ahead of the harness.

- 2026-07-19 — Re-ran the native desktop harness after repairing signed-config
  preservation and Soniox relay endpoint-policy validation. The fresh 15-reader
  replay produced exact 15/15 speaker persistence for Speechmatics and Soniox;
  the source, routing procedure, session ids, latency probe, and UI inspection
  are recorded in `docs/project/testing/live-transcription-verification-2026-07-17.md`.
  Remaining harness work is a scripted A/B scorer, long-stall/reconnect injector,
  multilingual native rerun, and Windows/Linux native smoke.

- 2026-07-26 — **Reconnect injector landed** (`transcription/reconnect_injector.rs`): in-process
  loopback mock Soniox WSS (abrupt mid-stream socket kill, then a second serving connection that
  acks the `<fin>` finalize) + loopback mock `/session/token`, driving the REAL
  `stream_with_reconnect` under a Tauri mock runtime (soniox chain genericized over `Runtime`;
  a `cfg(test)`-only loopback allowance in the WSS pin — absent from shipping builds). Asserts:
  one drop ⇒ exactly one re-grant ⇒ second connection authenticates with the re-minted token ⇒
  captions resume ⇒ clean stop. Runs in 0.7 s in the normal suite — the long-stall/reconnect
  class is no longer invisible to CI. Closes LUM-0121's socket-drop AC. Remaining here:
  scripted A/B scorer, multilingual native rerun, Windows/Linux native smoke.
- 2026-07-26 — **Scripted A/B scorer landed** (`apps/api/scripts/live-stt-score.mjs`,
  `npm run live:score -- <report.json>…`): purely offline — consumes `live:probe --out` report
  JSONs (any mix of vendors/runs) and emits a side-by-side WER + first-partial/first-final/
  completion + lag-p50/p90 table with independent accuracy/latency verdict lines; failed runs
  never win a verdict. 5 tests; exercised end-to-end on sample reports. Credentialed probe runs
  remain owner-triggered. Remaining here (machine/owner-gated): multilingual native rerun,
  Windows/Linux native smoke.

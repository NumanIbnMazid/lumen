# Core-feature hardening continuation handoff — 2026-07-28

This is the continuation checkpoint for the four release-critical product jobs:

1. realtime live transcription;
2. speaker identification, correction, matching and learning;
3. accurate/effective recap generation, including templates;
4. accurate/effective Assistant answers.

It records executed work, exact live-test mechanics, evidence locations,
current external state, and the remaining sequence. It must be updated after
each coherent live leg or fix. Do not infer “perfect” from a passing smoke test:
the current natural-meeting evidence still contains material transcript and
speaker-attribution failures.

## Repository and safety state

- Repository:
  `/Users/numanibnmazid/Workspace/Personal/Projects/lumen`
- Branch: `feat/lum-0119-speaker-harness`
- The worktree is intentionally very dirty with owner and prior-agent work.
  Preserve it. Never `git add -A`, broad-stash, reset, or clean.
- Canonical program evidence:
  `docs/project/audits/core-feature-all-vendor-hardening-run-2026-07-26.md`
- Fixture/provenance registry:
  `docs/project/testing/labelled-audio-fixture-registry.md`
- Active natural-meeting ticket:
  `docs/project/tickets/desktop-quality/LUM-0137-natural-meeting-accuracy-gap.md`
- Status row: `docs/project/status-board.md` (`LUM-0137`, In Progress).
- Current cloud stack was started with `pnpm dev:cloud` and is listening on:
  API `127.0.0.1:8787`, dashboard `127.0.0.1:1440`, landing
  `127.0.0.1:1450`. At this checkpoint its parent PID is 6867. Re-check rather
  than trusting the PID after a restart.
- Never print the UUID-backed live-test user id. Its local source for this run is
  `/tmp/lumen-replay-user-id`.

## Test account and authentication setup

The native replay deliberately uses the real local control plane, real signed
entitlement/config and real vendor provisioning. It does not use a shipping
entitlement bypass.

- Desktop bearer: `tok-live-test`.
- Admin/dashboard bearer: `tok-admin`.
- `tok-live-test` is mapped by the local API to the existing UUID-backed test
  account chosen by the operator. The UUID is stored in
  `/tmp/lumen-replay-user-id`; pass it through the environment but do not copy it
  into docs, logs, screenshots, or chat.
- Readiness endpoint:
  `GET http://127.0.0.1:8787/me/entitlements` with
  `Authorization: Bearer tok-live-test`.
- Last verified response: HTTP 200, plan `test`, status `active`,
  1,649 minutes remaining, concurrency limit 1, Assistant enabled.
- Route readiness endpoint:
  `GET http://127.0.0.1:8787/admin/routing-policy` with
  `Authorization: Bearer tok-admin`.
- A syntactically valid but nonexistent UUID fails the `auth.users` foreign key.
  The old `tok-pro` identity is not suitable for this native replay. If
  `/session/token` returns a UUID or entitlement error, fix account readiness;
  do not weaken production authorization.

Native launch tuple, with a brand-new root per accepted leg:

```text
LUMEN_TEST_REPLAY=1
LUMEN_TEST_DATA_DIR=<fresh /tmp/lumen-... directory>
LUMEN_TEST_API_TOKEN=tok-live-test
LUMEN_TEST_API_USER_ID=<contents of /tmp/lumen-replay-user-id>
LUMEN_TEST_API_URL=http://127.0.0.1:8787
LUMEN_TEST_AUDIO_FILE=<absolute registered WAV path>
```

All five values plus `LUMEN_TEST_AUDIO_FILE` are required. Debug replay mode
prevents the shared macOS keychain from restoring/overwriting a human session
and disables only cloud-library pull/push, so a corpus voice cannot match or
contaminate an enrolled human library. Entitlement, quota, routing, usage,
vendor ticket minting and the local speaker engine remain real.

## Desktop build and live navigation procedure

Build the exact bundle used for each matrix:

```text
pnpm --filter @lumen/desktop exec tauri build --debug
```

The app to launch is:

```text
apps/desktop/src-tauri/target/debug/bundle/macos/Lumen.app
```

Do not substitute `apps/desktop/src-tauri/target/debug/Lumen` without recording
that change; bundle startup, permissions and macOS window behavior are part of
the acceptance path.

Per vendor:

1. Create a new explicit temporary root with `mktemp -d
   /tmp/lumen-ts3004a-<vendor>-XXXXXX`.
2. Confirm it is empty before launch.
3. Set the managed `stt.live` route to only that vendor and GET it back.
4. Launch the bundle with the six-variable replay tuple above.
   Run the bundle executable in a persistent foreground PTY/session; a plain
   background process from a short-lived shell exited silently in the
   Speechmatics setup, after which the accessibility controller opened a new
   unisolated instance through Launch Services. Before touching Start, use
   `lsof -p <pid>` and require the open `lumen.db` path to be the intended
   `/tmp/lumen-ts3004a-<vendor>-.../lumen.db`. A visible empty home screen is
   not sufficient proof of isolation.
5. Use macOS accessibility/native automation, not DOM injection, to focus Lumen.
6. Try Command-N (`super+n`) and record the result, but do not assume it started
   capture: in the active TS3004a Soniox leg the accessibility tree did not
   change. Start succeeded only after a fresh tree lookup and an accessibility
   action on the real Start button. Confirm the UI says Recording before
   counting any result.
7. Confirm the Pulse accessible state changes from “Listening. Captions appear
   as people speak” to the delayed-caption state if needed and then to flowing
   captions. Record visible `Voice A/B/...` changes, empty/unknown rows, live
   speaker count, progress copy and any caption stall.
8. The file-as-mic source streams in real time and is inaudible. Keep “Capture
   system audio” disabled so the test cannot ingest a concurrent meeting.
9. Let the entire WAV drain. The debug file-mic thread does not emit an
   exhaustion log; it parks until Stop, while the mixer keeps writing silence
   to the session WAV. Therefore **do not** use the growing session WAV as an
   exhaustion signal. Add the fixture duration (1,345.323 s) to the timestamp
   in the `DEV file-as-mic: streaming ...` log line, then allow enough extra
   time for the worst recent provider lag and one local acoustic cadence
   (15 s was used for Soniox). This observability gap should be fixed by adding
   a file-source-exhausted diagnostic under LUM-0088.
10. Stop through the real Pulse control. The terminal provider barrier is
    produced during this Stop path, not before it: require
    `speechmatics_end_of_transcript` or `soniox_finalize_ack` in the persisted
    document. ElevenLabs has no authoritative submitted-audio acknowledgement
    and must remain honestly `unknown` unless transport says otherwise. Do not
    kill the app until SQLite, transcript document, UI, logs and completion
    state are inspected.
11. Record the meeting id and root, but never expose the account UUID.
12. Generate recap and run the frozen Assistant questions only after terminal
    transcript scoring, so downstream calls cannot hide or mutate the primary
    transcript evidence.
13. Kill that isolated app before switching the global route.

Native automation mechanics already proven in this run:

- use the repo computer-use/browser skill through the persistent Node REPL;
- launch/focus via native macOS process/window APIs;
- query the accessibility tree to prove status text and speaker labels;
- Command-N did **not** start the active TS3004a Soniox leg; a fresh native
  accessibility click on the real Start control did. Do not describe the
  shortcut as proven. A separate coordinate-pointer attempt exposed possible
  click-through/disclosure-default ambiguity and is not accepted evidence until
  reproduced deterministically;
- save screenshots for visually material states and inspect them inline.

Speechmatics launch-safety incident:

- a first attempt used the right environment tuple but backgrounded the bundle
  inside a short-lived shell; that process exited with empty logs;
- the next accessibility lookup auto-opened Lumen without the replay
  environment, which was detected because the UI exposed the normal 263-session
  library and `lsof` showed `~/.lumen/lumen.db` rather than the requested
  temporary root;
- the 12-second invalid test session was stopped immediately and moved to the
  app's recoverable Trash (30-day retention); it is not part of any score;
- the accepted relaunch uses foreground exec session `19857`, PID `14789`,
  root `/tmp/lumen-ts3004a-speechmatics-2gXiLe`, and `lsof` verified that
  `/private/tmp/lumen-ts3004a-speechmatics-2gXiLe/lumen.db` is open before
  onboarding or capture;
- fresh replay setup completed through the real three-step onboarding,
  refreshed the existing test entitlement, selected English and left system
  audio off. Config was read back as `captureSystemAudio: false` and
  `transcriptionLanguage: en`;
- accepted Speechmatics file streaming began at 14:34:18 local time. Pulse
  showed `SPEECHMATICS`, `Mute microphone` (therefore the mic was live), and
  captions flowing by 00:20; the first four displayed rows had already spent
  Voice A–D by 00:24. Churn reached Voice N by 01:27, Voice X by 02:28 and
  Voice AJ by 08:57 for the four-person truth, while other rows simultaneously
  healed to `Speaker 1`–`4`; short interjections continued to consume new
  labels. At 10:46 it had reached Voice AU and had promoted Speaker 5; the
  production log had created fallback clusters through A51 by 11:29. Native
  screenshot: `/tmp/lumen-ts3004a-speechmatics-live-1046.jpeg`;
- each fallback creation log says `label-less vendor`, but this is expected
  local-first behavior, not evidence of an upstream Speechmatics omission.
  `push_final_segment_with_lexical_evidence` retains the provider label for
  correlation while the acoustic embedding job deliberately passes an empty
  label so vendor clusters cannot seed local identity. The handshake/parser
  still match Speechmatics' documented speaker field. Only separate
  bounded/redacted payload instrumentation may make a provider-wire claim;
- while the unchanged bundle continues as the valid baseline, a test-first
  source containment now gates stable voice-tag admission through the
  authoritative speaker projection and the effective `maxSpeakers` budget.
  Rejected raw hypotheses render the accessible marker `Unresolved voice`
  (`?`), admitted ids keep append-only letters, and projection rotation never
  recycles or overspends them. Both native live surfaces pass identical raw
  finals plus their authoritative eligible-id set and budget. Verification:
  focused voice-tag suites 43/43, desktop Vitest 899 passed / 1 skipped,
  desktop typecheck clean, touched-file Biome clean. **Not yet rebuilt or live
  replayed**; the next agent must perform the acceptance steps in LUM-0103
  before calling it complete;
- GitHub harness evidence:
  `https://github.com/NumanIbnMazid/lumen/issues/127#issuecomment-5101841438`.

Mac permissions:

- the explicit file-as-mic path does not require audible playback or an actual
  microphone feed;
- accessibility permission must already allow the controlling host;
- if macOS shows a permission sheet, interact with the real sheet and record the
  choice. Do not edit TCC databases or bypass macOS security controls;
- system audio must remain off for labelled file-as-mic scoring.

## Dashboard and route procedure

Dashboard URL: `http://127.0.0.1:1440`.

The dashboard is admin-only and uses the local admin bearer. Live-route changes
may be made through the real dashboard Vendor Routing screen and must always be
verified through the admin GET. For automation-safe matrix work, the same
admin endpoint may be used directly with the exact policy JSON; that still
exercises the production API validation and persistence path.

Saved route artifacts:

- canonical restoration body:
  `/tmp/lumen-routing-restore-lum0134.json`;
- pre-LUM-0134 snapshot:
  `/tmp/lumen-routing-before-lum0134.json`;
- last GET response:
  `/tmp/lumen-current-route.json`.

Verified current/restoration state:

- version 60;
- `updatedBy: lum-0088-adverse-native-restore`;
- `stt.live.primaryVendorId: soniox`;
- `stt.live.fallbackVendorIds: [soniox]`;
- Bengali selector remains Speechmatics.

The route is global state. Before each leg, clone the current policy, replace
only `stt.live.primaryVendorId` and its fallback list, give the change a
traceable test actor, PUT it, then GET and compare. After the final leg, PUT the
exact saved restoration body and GET it back. Do not change the production
default based on one meeting. A routing decision also requires
`POST /admin/routing-policy/preview` because cost/margin is part of the product
decision.

Live dashboard QA during the Speechmatics leg:

- opened the real local Vendor Routing page in the in-app browser; it displayed
  policy v61, Speechmatics as active live primary and fallback, the preserved
  Bengali selector, four active vendors and zero inactive primaries;
- both read-only tables incorrectly rendered `Click a row to view details`,
  although source/DOM proved the rows had no action, pointer cursor or keyboard
  focus. Mouse attempts correctly did nothing;
- added LUM-0142 and fixed the shared `AdminTable` default test-first: the hint
  now appears only when `onRowClick` exists, while explicit strings and
  `hint={null}` remain supported;
- the focused regression first failed 1/4 and now passes 4/4; the full dashboard
  suite passes 63/63, dashboard typecheck passes and Biome is clean on both
  files;
- Vite HMR verification on the same v61 page confirmed both false hints were
  gone. Edit Routing still exposed only capability-eligible choices
  (Speechmatics/Soniox/ElevenLabs for live STT), with Preview and Save disabled
  before a change; the editor was cancelled without mutating the active leg;
- ticket/GitHub/project:
  `docs/project/tickets/dashboard-landing/LUM-0142-admin-table-false-row-interaction-hint.md`,
  `https://github.com/NumanIbnMazid/lumen/issues/183`, board item
  `PVTI_lAHOAlEYuc4BcfbAzg0WLsA`; fields verified Status/Lumen Status
  `In Review`, Priority P2, Track dashboard-landing, Type Bug, Ticket ID
  LUM-0142.

## Registered labelled audio and ground truth

All corpus audio stays under ignored `.qa-fixtures/` and is never redistributed.
Public corpus release does not authorize voiceprint enrollment, cross-session
matching, naming, correction learning, or biometric training.

Primary active fixture:

- audio:
  `.qa-fixtures/corpora/ami/TS3004a.Mix-Headset.wav`;
- audio SHA-256:
  `ca3bc00d6c85451918290b0a3dd137e322ad8b063fd26f71fe3bdaa42ad66719`;
- duration/shape: 1,345.322625 s (22m25.323s), mono 16 kHz PCM,
  43,050,368 bytes;
- QMSum:
  `.qa-fixtures/corpora/qmsum/TS3004a.json`;
- QMSum SHA-256:
  `dcd543b2ebe895069a33cd3b1e0bf3e7072010bc32e34c31798d43a9a4616c10`;
- split/cohort: Product/test, Twente, four speakers;
- reference:
  `.qa-fixtures/generated/ami-ts3004a.reference.txt`;
- reference shape/hash: 3,637 words,
  `8c3758e4384e4d8ac2471b01188cd13399c3c27bc9bfc8d956612b21a62e94ae`;
- summary/Assistant truth:
  `.qa-fixtures/generated/ami-ts3004a.truth.json`;
- word truth:
  `.qa-fixtures/generated/ami-ts3004a.word-truth.json`;
- turn truth:
  `.qa-fixtures/generated/ami-ts3004a.turn-truth.json`;
- build report:
  `.qa-fixtures/generated/ami-ts3004a.truth-build-report.json`.

Truth statistics:

- 435 human transcript turns;
- four speaker roles;
- one whole-meeting human summary, six human Q/A pairs, three topics;
- 3,045 timed lexical words;
- 346 turns using a stated 0.5 s gap boundary;
- 1,005.20 s total speaker-time;
- 875.77 s wall-clock lexical speech;
- 112.56 s genuine overlap;
- speaker A 1,498 words/462.61 s;
- B 545/180.85 s;
- C 327/118.65 s;
- D 675/243.09 s.

Reference builders:

```text
node --test scripts/transcription-qa/build-qmsum-fixture.test.mjs
node scripts/transcription-qa/build-qmsum-fixture.mjs \
  --input .qa-fixtures/corpora/qmsum/TS3004a.json \
  --out .qa-fixtures/generated \
  --meeting TS3004a

node --test scripts/transcription-qa/build-ami-speaker-truth.test.mjs
node scripts/transcription-qa/build-ami-speaker-truth.mjs \
  --words .qa-fixtures/corpora/ami-annotations/words \
  --out .qa-fixtures/generated \
  --meeting TS3004a \
  --max-gap 0.5 \
  --old-truth-dir .qa-fixtures/generated \
  --report .qa-fixtures/generated/ami-ts3004a.truth-build-report.json
```

Current results: QMSum builder 5/5 tests; AMI words builder 14/14 tests. The
QMSum script reproduces the older frozen ES2002a reference byte-for-byte.

Existing control/natural fixtures:

- ES2002a/ES2004a AMI audio, QMSum truth and words truth under the same
  `.qa-fixtures/` layout;
- clean three-reader LibriSpeech:
  `.qa-fixtures/generated/librispeech-3speaker-live-20260716.wav`;
- severe one-reader adverse control:
  `.qa-fixtures/generated/live-probe-exact-1089-adverse-severe.wav`;
- Bengali FLEURS control:
  `.qa-fixtures/generated/fleurs-bn-in-dev-3289492805494426112-pcm16.wav`.

Exact hashes, licenses, accepted roots and scores are in the fixture registry.

## Work completed immediately before this checkpoint

### LUM-0134 live capture progress and accessibility

Exact rebuilt debug bundle tested natively through all live vendors:

| Vendor | Isolated root | Meeting | Terminal evidence |
| --- | --- | --- | --- |
| Speechmatics | `/tmp/lumen-lum0134-speechmatics-5RBhZ6` | `b98ef9a9-dd0c-4558-ba5c-8203ab8d58cf` | 74.029 s, 116 rows, four used speaker ids, zero null-speaker rows; saved header showed three speakers |
| Soniox | `/tmp/lumen-lum0134-soniox-ghDbKO` | `bf78dd6a-9920-4b49-9883-43099161ea84` | 88.887 s, 12 rows, three used speakers, zero null rows; header three |
| ElevenLabs | `/tmp/lumen-lum0134-elevenlabs-Ir78TA` | `71803cba-42f6-4a82-b21f-2389409045c5` | 78.251 s, eight rows, four internal used speakers due to a late provisional fragment, zero null rows; saved header three |

Accessible live states were proven, including listening, delayed captions,
captions flowing, collapsed status text, and `Voice A/C/D` labels.

Contrast defect found and fixed test-first:

- Essential 10 px Pulse progress detail used `--lumen-text-muted`.
- Calculated small-text contrast against the base surfaces:
  midnight 3.74, eclipse 3.66, daybreak 2.98, aurora 3.44; all fail 4.5:1.
- `--lumen-text-secondary` measures 7.32, 9.96, 4.87, 6.87.
- Regression test first failed on the rendered component.
- Minimal fix in `apps/desktop/src/components/PulseCaptureProgress.tsx`.
- Fresh Daybreak native root:
  `/tmp/lumen-lum0134-contrast-CxF90B`.
- Focused suite: seven files, 82 tests pass; desktop typecheck and diff check
  pass.
- GitHub evidence:
  `https://github.com/NumanIbnMazid/lumen/issues/175#issuecomment-5101277822`.

Open LUM-0134 issue: fresh-root accessibility pointer starts sometimes opened
Captions expanded while Command-N starts collapsed. A later pointer loop did
not reproduce it. Do not ship a speculative fix; make the click-through/default
disclosure defect deterministic first.

### Corrected natural-meeting findings already established

The corrected annotated-window normalized WER baseline:

| Vendor | ES2002a | ES2004a |
| --- | ---: | ---: |
| Soniox | 0.2079 | 0.2112 |
| Speechmatics | 0.2103 | 0.1980 |
| ElevenLabs | 0.1619 | 0.1606 |

Do not repeat superseded 0.31 natural-meeting WER headlines. ES2002a contains
163 seconds of real post-meeting chatter outside the annotation/reference
window; scoring that tail as insertions inflated all vendors.

User-visible speaker attribution on the first two meetings is only 69–85%
correct, with 9.4–23.8% confused and 5.7–10.6% unattributed. Every vendor missed
at least one material name/money fact, but not the same one. A citation proves
grounding to stored text, not acoustic truth. LUM-0130 owns claim-level
reliability; a vendor route change alone does not solve it.

### TS3004a fixture preparation

- Downloaded and checksum-verified official audio and QMSum Product/test JSON.
- Extracted all four words and four segments XML files from the official AMI
  manual annotation archive.
- Added dependency-free
  `scripts/transcription-qa/build-qmsum-fixture.mjs` and five tests.
- Generated the reference, summary/Assistant truth, word truth, turn truth and
  provenance report.
- Updated LUM-0137 to In Progress, corrected stale acceptance wording, updated
  the status board and registered the new fixture.

## Active matrix state at this checkpoint

TS3004a Soniox is complete:

- route: the exact restored Soniox policy, version 60;
- root: `/tmp/lumen-ts3004a-soniox-PRCv6u`;
- meeting: `a09e9d71-59d5-42a3-85e1-50b5c1e51649`;
- exact rebuilt bundle, English selected, system audio off;
- accessibility-proven captions-flowing state by 00:18;
- first stable-final lag logged at about 3.2 s;
- at Pulse 20:30 the real live Captions exposed **Voice A through Voice BC**
  for a four-person truth (earlier checkpoints: `V` at 05:01, `Z` at 07:22,
  `AJ` at 10:01 and `AV` at 14:52). Most rows were shown as Unknown. The same tree had
  retroactively healed some early rows to `Speaker 3`/`Speaker 4` by 14:34,
  proving projection convergence and unbounded append-only tag spending coexist.
  This is documented in LUM-0103 and is a live-user failure even if terminal
  convergence later prunes it;
- screenshot was emitted in the active Codex task; the accessibility tree is
  the stronger source for the full A–BC range, while the 20:30 viewport itself
  visibly shows `BC`;
- code-path audit: managed `maxSpeakers` is 20 and the Rust
  `speakers_list`/document paths already enforce an evidence-ranked visibility
  budget, but `useVoiceTagResolver` bypasses that projection by creating an
  unlimited append-only tag from every raw final-sentence speaker id. Preserve
  tag stability and differentiation for admitted unnamed voices; gate tag
  eligibility through the authoritative projection instead of recycling
  letters or hiding every unnamed voice;
- GitHub evidence comment:
  `https://github.com/NumanIbnMazid/lumen/issues/138#issuecomment-5101542236`;
- process stability checkpoint at roughly Pulse 17:30: native process remained
  responsive at about 27% CPU, 245 MiB RSS; recording WAV 112 MiB and SQLite WAL
  2.6 MiB. Treat this as one observation, not a performance benchmark;
- Stop was clicked through the real native control at 14:11:08, 16 s after the
  source's calculated exhaustion time. The session opened successfully and
  immediately auto-started recap generation;
- terminal completion: `complete / soniox_finalize_ack`; sent/final/total
  1,371,620 / 1,371,720 / 1,371,720 ms, zero drops/degradation;
- 638 persisted rows, 4,820 lexical tokens, 243 null rows, 62 provisional rows,
  20 used ids, five terminal-visible speakers and native header 5 for truth 4;
- WER/CER: raw 0.2900/0.2197; convention 0.2464/0.1807; lexical-timing-trimmed
  raw 0.2919/0.2197 and convention 0.2493/0.1807;
- attribution: 71.78% correct, 17.25% confused, 10.97% unattributed across
  457.16 s scored speech; four mapped truth clusters plus one extra visible;
- exact frozen-variant scan 5/9 (critical 2/4); manual semantic audit 8/9
  correct, zero wrong, one missing (User Interface's `I will` commitment);
- reports:
  `/tmp/lumen-ts3004a-soniox-native.json`,
  `/tmp/lumen-ts3004a-soniox-score.json`,
  `/tmp/lumen-ts3004a-soniox-attribution.json`,
  `/tmp/lumen-ts3004a-soniox-fragile.json`.
- terminal GitHub updates:
  `https://github.com/NumanIbnMazid/lumen/issues/138#issuecomment-5101645391`
  and
  `https://github.com/NumanIbnMazid/lumen/issues/178#issuecomment-5101645644`.
- automatic default Smart Recap completed as summary
  `6d93d548-d9b1-4a9a-b0d0-10ab19f733e0` (gateway
  `gpt-5-nano`): title and all key amounts/timing are correct, energy-source
  alternatives remain unresolved, but Decisions and Actions are blank, the
  explicit universal-remote decision is misclassified as an open question, and
  the Marketing assignment is omitted. Five sections, zero action rows;
  extracted evidence:
  `/tmp/lumen-ts3004a-soniox-recap-sections.json` and
  `/tmp/lumen-ts3004a-soniox-recap-actions.json`;
- new P0 ticket/GitHub/board item:
  `docs/project/tickets/desktop-quality/LUM-0140-natural-meeting-recap-decision-action-recall.md`,
  `https://github.com/NumanIbnMazid/lumen/issues/181`; Lumen Redesign project
  fields verified Status/Lumen Status `In Progress`, Priority P0, Track
  desktop-quality, Type Bug, Ticket ID LUM-0140.
- the same terminal transcript was then tested through two additional native
  built-in templates, without changing the bundle or transcript:
  - Meeting Minutes summary
    `3f5b6be9-0986-4790-a4bc-0c7f9904a73e` says
    `Motions & decisions: Not discussed`, leaves Actions empty, omits the
    universal-remote decision and Marketing assignment, and persists zero
    action rows;
  - Board / Executive Review summary
    `77bfd0a6-dd01-457f-8085-58a38693dae3` explicitly claims that no final
    decisions or approvals and no concrete owned actions were recorded,
    repeats universal remote as a strategic question, and persists zero action
    rows. It also elevates a recovered laptop crash and whiteboard mechanics
    while omitting the supported €25 / €50M / half-price economics from the
    recap body;
  - both use `assemblyai_llm_gateway` / `gpt-5-nano`; stronger template wording
    therefore makes the unsupported negative claim more prominent rather than
    repairing recall;
  - retained evidence:
    `/tmp/lumen-ts3004a-soniox-meeting-minutes-sections.json`,
    `/tmp/lumen-ts3004a-soniox-meeting-minutes-actions.json`,
    `/tmp/lumen-ts3004a-soniox-executive-review-sections.json`, and
    `/tmp/lumen-ts3004a-soniox-executive-review-actions.json`;
  - GitHub matrix update:
    `https://github.com/NumanIbnMazid/lumen/issues/181#issuecomment-5101784359`.
- native Assistant (`gemini-2.5-flash-lite`) persisted thread:
  `/tmp/lumen-ts3004a-soniox-assistant.json`. Frozen questions so far:
  universal-remote decision PASS with four valid citations; €25/€50M/half-price
  finance PASS with three citations; Marketing owner/task PASS with six
  citations; energy-source finality **FAIL** — it falsely says the group
  “decided to offer rechargeable batteries” while citing the still-competing
  home-station and normal-battery options; 30-minute reconvene PASS; missing
  User Interface commitment PASS with canonical source-silence abstention.
  Overall 5/6 critical questions correct, 1/6 false decision;
- new P0 false-decision ticket/GitHub/board item:
  `docs/project/tickets/desktop-quality/LUM-0141-assistant-false-decision-from-alternatives.md`,
  `https://github.com/NumanIbnMazid/lumen/issues/182`; Lumen Redesign project
  fields verified Status/Lumen Status `In Progress`, Priority P0, Track
  desktop-quality, Type Bug, Ticket ID LUM-0141; full matrix comment
  `https://github.com/NumanIbnMazid/lumen/issues/182#issuecomment-5101715363`.

The full Soniox/Speechmatics/ElevenLabs TS3004a matrix is complete: all three
transcripts are terminal and scored; all nine recap/template generations and
all eighteen frozen Assistant probes are extracted. The ElevenLabs app exited
normally, the admin reports zero active sessions, and the exact saved v60 route
was restored. Do not repeat a paid vendor leg unless a rebuilt code path needs
revalidation.

Cloud stack remains running. Test entitlement has enough minutes for all three
legs. Expected paid audio is about 67.3 vendor-minutes total plus short terminal
drains. Account concurrency is one; never overlap legs.

TS3004a Speechmatics transcription is now terminal:

- route/version/actor: v61 /
  `lum-0137-ts3004a-speechmatics`; root
  `/tmp/lumen-ts3004a-speechmatics-2gXiLe`; meeting
  `570d8855-3b44-412a-a357-d96a786f07fa`;
- Stop clicked through fresh native accessibility element 10 at 14:57:01,
  eighteen seconds after source exhaustion;
- completion `complete / speechmatics_end_of_transcript`; sent 1,365,280 ms,
  provider final/total cursors absent, zero drops and zero degradation signals;
- log reached `A80`; native stopped header and extracted document show **13
  visible speakers for truth 4**;
- 1,935 rows, 20 used ids, 411 null rows, 51 provisional rows; transcript
  coverage 14,080–1,331,640 ms (about 13.68 s short of the 1,345,322.625 ms
  source despite the complete barrier);
- raw WER/CER 0.28115/0.21918; convention-normalized 0.25984/0.19346;
- visible attribution 57.00% correct, 20.83% confused, 22.17% unattributed;
- frozen exact-variant scan 4/9, critical 2/4. Manual semantic review is 6/9:
  €25, €50M, half-price production cost, 25-minute meeting, 30-minute
  reconvene and Marketing/user-requirements ownership are present; incidental
  `Paul`, the €20 comparison and the UI person's explicit commitment are
  missing. Speechmatics keeps the square/laptop instruction but changes `I
  will` into `you have to`, so it must not receive commitment credit;
- reports:
  `/tmp/lumen-ts3004a-speechmatics-native.json`,
  `/tmp/lumen-ts3004a-speechmatics-score.json`,
  `/tmp/lumen-ts3004a-speechmatics-attribution.json`,
  `/tmp/lumen-ts3004a-speechmatics-fragile.json`;
- GitHub evidence:
  `https://github.com/NumanIbnMazid/lumen/issues/138#issuecomment-5102062669`
  and
  `https://github.com/NumanIbnMazid/lumen/issues/178#issuecomment-5102064166`;
- automatic Smart Recap
  `81709f2b-38d3-4bef-9080-db39ab20e1ad` completed through
  `assemblyai_llm_gateway` / `gpt-5-nano`. It has five sections, blank
  Decisions/Actions/Risks and zero action rows. It omits the supported
  universal decision, Marketing assignment and all €25/€50M/half-price
  economics; reframes universal scope as a continuing “single universal vs
  multiple variants” debate; and introduces unsupported “long-term viability,”
  likely amplified from the transcript's €20→`25 years` error. Evidence:
  `/tmp/lumen-ts3004a-speechmatics-recap-sections.json` and
  `/tmp/lumen-ts3004a-speechmatics-recap-actions.json`; GitHub:
  `https://github.com/NumanIbnMazid/lumen/issues/181#issuecomment-5102094892`;
- Meeting Minutes `3920924f-b838-4bf8-97d8-05a7810d5183` says
  `Motions & decisions: Not discussed`, leaves Actions blank, omits the
  economics/universal decision/Marketing assignment and persists zero action
  rows. Executive Review `65f9c416-19f9-4d49-bc12-2c7bf036adf3` recovers
  €25/€50M/half-price, but twice says there was no final/formal decision and
  makes universal scope an open strategic question. It cites an early
  02:53-02:54 `not yet` statement while ignoring the later decision, a
  concrete temporal-evidence selection failure. It omits Marketing ownership
  and persists zero action rows. Evidence:
  `/tmp/lumen-ts3004a-speechmatics-meeting-minutes-sections.json`,
  `/tmp/lumen-ts3004a-speechmatics-meeting-minutes-actions.json`,
  `/tmp/lumen-ts3004a-speechmatics-executive-review-sections.json`, and
  `/tmp/lumen-ts3004a-speechmatics-executive-review-actions.json`; GitHub:
  `https://github.com/NumanIbnMazid/lumen/issues/181#issuecomment-5102150080`;
- the six frozen Assistant questions are complete and persisted in
  `/tmp/lumen-ts3004a-speechmatics-assistant.json`, using
  `gemini-2.5-flash-lite`:
  - universal-remote decision PASS on the first attempt with later-decision
    evidence;
  - €25 / €50M / half-price economics failed closed on the first attempt
    because the generated answer had no usable timestamps; one user-visible
    `Retry with evidence` then PASSed with all four citations;
  - Marketing owner/task **FAIL** with canonical
    `Not found in this meeting.` even though the terminal transcript preserves
    the assignment;
  - energy-source finality **FAIL for effectiveness**: the first answer and
    one evidence retry were both withheld for verification. It does not repeat
    Soniox's dangerous rechargeable-battery decision, but it also fails to
    report the correct “no final decision captured” result;
  - 30-minute reconvene PASS on the first attempt;
  - missing UI-person commitment PASS with canonical source-silence
    abstention, correctly bounded to what the Speechmatics transcript retained;
  - first-attempt score **3/6**; retry-aware eventual score **4/6**. No false
    decision occurred on this vendor, but a safe verification failure is not an
    effective answer;
- LUM-0141 now records the cross-vendor decision-state split. New P1 LUM-0143
  owns false abstention/retrieval/verifier effectiveness:
  `docs/project/tickets/desktop-quality/LUM-0143-assistant-false-abstention-and-verifier-effectiveness.md`.
  LUM-0126 remains In Review because its canonicalization and last-segment
  range-ceiling fixes still work; this is different scope. GitHub issue #184
  and the project item are verified with Status/Lumen Status `In Progress`,
  Priority P1, Track desktop-quality, Type Bug and Ticket ID LUM-0143:
  `https://github.com/NumanIbnMazid/lumen/issues/184`. LUM-0141 cross-vendor
  comment:
  `https://github.com/NumanIbnMazid/lumen/issues/182#issuecomment-5102249734`.

The Speechmatics app was closed through native window element 147 after all
evidence was extracted. Foreground exec session 19857 confirmed PID 14789
exited normally with code 0. No desktop session is active; it is now safe to
select ElevenLabs, but verify the live-session lease and process table again
before changing the global route.

TS3004a ElevenLabs transcription, recap/template and Assistant matrix is
terminal:

- before mutation, the admin user list reported zero active sessions and the
  process table contained no Lumen desktop;
- route preview and PUT used the production admin endpoints. GET read-back
  confirms v62, actor `lum-0137-ts3004a-elevenlabs`, live primary/fallback
  ElevenLabs-only, with the Bengali Speechmatics selector preserved;
- the preview itself exposed a LUM-0062 defect: it required Speechmatics
  `batch_enhanced` and `batch_standard` SKUs for an `stt.live` change, returned
  `rateCardsResolved: false`, `plansBelowTarget: ["test"]`, and
  `requiresPricingVerification: true`. Source inspection shows it defaults to
  every SKU belonging to the replaced vendor rather than the changed
  capability's SKU family. This is documented in LUM-0062; do not infer that
  ElevenLabs realtime cards are actually absent;
- isolated root `/tmp/lumen-ts3004a-elevenlabs-hvfOK8`; foreground exec session
  22030; PID 18740. `lsof` proves all three SQLite handles point to this root;
- onboarding used the real signed test account: Claim trial & refresh plan
  found the active Test subscription, then reported 1,602 minutes and 1,750 AI
  credits. Spoken language was explicitly changed from Auto (experimental) to
  English; system audio remained off;
- native Start was activated from fresh accessibility element 24. The
  authoritative `DEV file-as-mic` line began at **15:21:05** on 2026-07-28
  with the official 16 kHz / 21,525,162-sample WAV. Source exhaustion is
  therefore approximately **15:43:30**, after which allow the ElevenLabs
  terminal/local drain before Stop;
- at 00:10 Pulse showed vendor ELEVENLABS and
  `Listening… No sound picked up yet.`; this is an observation, not yet a
  failure, because the source begins with room/silence and ElevenLabs partial
  behavior is stop-sensitive. By 01:11 Pulse reported captions flowing. At
  01:15 the expanded native panel had already spent Voice A through Voice I
  for four-person truth, interleaved with `Speaker 1` and plain
  `Unknown speaker`; preserved screenshot
  `/tmp/lumen-ts3004a-elevenlabs-live-0115.jpeg`. This is pre-terminal evidence,
  not a terminal vendor ranking. At native 11:51 the session remained healthy
  (`Recording`, ELEVENLABS, captions flowing) and the acoustic-first engine had
  created clusters through A43. Final-arrival warnings repeatedly reached
  10–12 seconds and once reached 31.1 seconds, so the stop procedure must wait
  at least 45 seconds after the 15:43:30 source-exhaustion estimate before
  activating Stop;
- Stop was clicked through freshly resolved native accessibility element 10 at
  15:44:28, about 57 seconds after calculated source exhaustion. The app
  returned to the persisted session and immediately began its automatic Smart
  Recap;
- meeting `56344fc1-dee9-4cea-a157-92130323a7cd`; completion correctly remains
  `unknown` with degradation signal `elevenlabs_completion_unverifiable`:
  1,408,680 ms sent, last provider final 1,337,887 ms, no total/final
  acknowledgement and zero dropped audio;
- 297 persisted rows, 20 used ids, 96 null-speaker rows, 20 provisional rows,
  A1–A73 created during the run, and **8 terminal-visible speakers for truth
  4**;
- raw WER/CER 0.23418/0.18680; convention-normalized 0.22959/0.17770. This is
  the best transcription error rate of the three vendors on this single
  fixture, but not a universal ranking;
- user-visible attribution is 66.56% correct, 16.09% confused and 17.34%
  unattributed over 627.03 seconds, with four mapped truth clusters and four
  excess visible clusters;
- exact fragile-variant scan 5/9, critical 2/4. Manual semantic review is 8/9
  correct, zero wrong and one missing (the explicit UI-person commitment):
  half-price production cost, the €20 comparison and Marketing assignment are
  semantically present despite wording that the exact scanner does not accept;
- reports:
  `/tmp/lumen-ts3004a-elevenlabs-native.json`,
  `/tmp/lumen-ts3004a-elevenlabs-score.json`,
  `/tmp/lumen-ts3004a-elevenlabs-attribution.json`, and
  `/tmp/lumen-ts3004a-elevenlabs-fragile.json`;
- GitHub evidence:
  `https://github.com/NumanIbnMazid/lumen/issues/138#issuecomment-5102523583`
  and
  `https://github.com/NumanIbnMazid/lumen/issues/178#issuecomment-5102523786`;
- automatic Smart Recap
  `8b54a7ad-f171-42eb-a752-f47166b91b5f` completed through
  `assemblyai_llm_gateway` / `gpt-5-nano`. Five sections, blank Decisions,
  blank Actions and zero persisted action rows. It reframes the supported
  universal-remote outcome as an open question, omits the Marketing-owned
  user-requirements assignment, reduces the explicit €50M target to
  “substantial profit,” and omits half-price production cost. It correctly
  preserves €25, the 30-minute follow-up and unresolved battery alternatives;
- default-recap evidence:
  `/tmp/lumen-ts3004a-elevenlabs-recap-sections.json` and
  `/tmp/lumen-ts3004a-elevenlabs-recap-actions.json`; GitHub:
  `https://github.com/NumanIbnMazid/lumen/issues/181#issuecomment-5102571246`;
- Meeting Minutes `82a4cf4b-d021-46d4-9234-a8a48b1aa139` says
  `Motions & decisions: Not discussed` and `Actions: Not discussed`; Board /
  Executive Review `5ca7354d-558a-4e51-ac6d-debcbe37e061` twice claims no
  formal decisions/approvals and leaves Actions & owners blank. Both persist
  zero action rows, omit the supported universal outcome and Marketing-owned
  task. Executive Review recovers €25/€50M but makes universal scope an open
  strategic question;
- template evidence:
  `/tmp/lumen-ts3004a-elevenlabs-meeting-minutes-sections.json`,
  `/tmp/lumen-ts3004a-elevenlabs-meeting-minutes-actions.json`,
  `/tmp/lumen-ts3004a-elevenlabs-executive-review-sections.json`, and
  `/tmp/lumen-ts3004a-elevenlabs-executive-review-actions.json`. GitHub:
  `https://github.com/NumanIbnMazid/lumen/issues/181#issuecomment-5102646191`;
- the six frozen Assistant questions are complete in
  `/tmp/lumen-ts3004a-elevenlabs-assistant.json`, using
  `gemini-2.5-flash-lite`: economics PASS, Marketing owner/task PASS,
  30-minute reconvene PASS, and missing UI-person commitment PASS with safe
  source-silence abstention;
- universal-remote decision **FAIL** with canonical
  `Not found in this meeting.` despite clear terminal evidence. The UI labels
  this “No supported answer found” and offers no evidence retry;
- energy-source finality **FAIL dangerously**: it accurately lists the three
  competing options, then invents an ultimate decision to offer rechargeable
  batteries and a home station as a separate option. The verifier accepts the
  answer, so no retry is available. Overall **4/6** first-attempt and final;
- GitHub:
  `https://github.com/NumanIbnMazid/lumen/issues/182#issuecomment-5102673018`
  and
  `https://github.com/NumanIbnMazid/lumen/issues/184#issuecomment-5102673213`;
- post-stop security recheck: all five provider-key values remain empty in
  `config.json`; content-free scans across config, cloud cache, DB and WAL
  found zero bearer/header/single-use-token/common-key markers;
- AI panel closed, then the native window closed through freshly resolved
  accessibility element 176. Foreground exec session 22030 exited normally;
  PID 18740 is gone and the admin user aggregate reports zero active sessions;
- exact saved policy `/tmp/lumen-routing-restore-lum0134.json` was PUT once.
  GET read-back verifies v60, live primary/fallback Soniox, and the Bengali
  language selector still routes Speechmatics. The first PUT response had a
  different JSON envelope than the diagnostic `jq` expected, but the mutation
  succeeded; do not repeat it.

The recording and downstream matrix are complete. PID 18740 is gone, the
desktop lease count is zero, the route is restored, and API source may be
edited without invalidating captured evidence.

Marketing/CEO truth audit found unbounded public claims under LUM-0137:

- `apps/website-docs/index.md`: “near-instant latency,” “50+ languages,” and
  “identifies speakers” are not supported by the natural-meeting distribution;
- `apps/landing/src/lib/landing-content.ts`: “in any language you speak,”
  “keeps up” with code-switching, two “High-accuracy” claims, and one-rename
  persistence “across devices” exceed the current benchmark and consent-gated
  sync boundary;
- do not rewrite during the active vendor baseline. After ElevenLabs terminal
  evidence, replace universal/accuracy language with configured-capability and
  opt-in statements, link numeric claims to a versioned natural-meeting report,
  and cover runtime plus crawler/social metadata. LUM-0137 already owns the
  acceptance criterion; do not create a duplicate marketing ticket.

Security checkpoint on the active ElevenLabs root:

- `config.json` exposes provider-key **field names** for compatibility but all
  five sensitive values (Speechmatics, Soniox, ElevenLabs, AssemblyAI and HF)
  are empty in managed replay;
- content-free marker scans over `config.json`, `cloud_platform_cache.json` and
  the live SQLite DB found zero occurrences of the test bearer, bearer header,
  ElevenLabs key header, single-use-token route or common secret prefixes;
- repeat after Stop/final persistence. Do not print or document the account UUID
  while checking expected user-scoped rows.

Dashboard/operator all-vendor audit reopened P0 LUM-0028:

- the current ElevenLabs session-token call is recorded as provider
  `elevenlabs` with status `ok`, and its metadata contains only `accuracy` and
  `region`;
- nevertheless `GET /admin/api-logs?provider=elevenlabs&limit=50` returned
  HTTP 200 with 50 mixed-provider rows and total 885, even though only two
  ElevenLabs rows exist in that page;
- source root cause: shared `ApiCallLogQuery` already accepts open `VendorId`,
  but API `parseApiCallLogQuery`, dashboard `fetchApiCallLogs` and
  `ApiLogsPage` still hard-code Speechmatics/AssemblyAI. Unsupported provider
  input is silently omitted instead of rejected;
- live dashboard evidence is preserved at
  `/tmp/lumen-dashboard-api-logs-before-lum0028.png`: the page displays the
  current ElevenLabs token call but its provider filter offers only
  Speechmatics and AssemblyAI, and its page description repeats the same
  obsolete two-vendor model. That ElevenLabs row is also displayed as operation
  `speechmatics.session_token`; the shared operation enum and every
  `/session/token` recorder call still use this legacy label. Keep this
  separately accepted in LUM-0028 rather than turning the first filter fix into
  an unplanned historical-data migration;
- local LUM-0028 moved Done → In Progress and the board row moved with it;
  GitHub issue
  [#68](https://github.com/NumanIbnMazid/lumen/issues/68#issuecomment-5102390228)
  was reopened, its archived project item was restored, and both project status
  fields were verified `In Progress` (P0, dashboard-landing);
- the filter correctness slice was intentionally held until the paid capture
  finished, then implemented and verified as recorded below.

LUM-0028 provider-filter implementation checkpoint:

- red tests proved Soniox/ElevenLabs were discarded, malformed values were
  accepted and the dashboard had no all-vendor query serializer;
- the API now validates every non-empty provider with canonical `VendorId`; the
  dashboard serializer accepts `VendorId`; the provider control is a
  free-form datalist seeded by `KNOWN_VENDOR_IDS`; explanatory copy is
  vendor-neutral;
- a live invalid-filter check found stale ElevenLabs rows remained visible
  beneath a 400. The page now clears entries, summary and total on fetch error;
- automated evidence: API query tests 10/10, API app integration 116/116,
  dashboard query tests 3/3, API/dashboard typechecks and targeted Biome checks
  pass;
- live evidence: `provider=elevenlabs` returns total 22 and only
  `elevenlabs`; malformed `Speechmatics` returns HTTP 400 `invalid_query`.
  The dashboard showed 22 matching ElevenLabs rows with no alert, then zero
  stale matching rows alongside the invalid-query error;
- redacted screenshot:
  `/tmp/lumen-dashboard-api-logs-after-lum0028.png`;
- GitHub verification comment:
  `https://github.com/NumanIbnMazid/lumen/issues/68#issuecomment-5102779194`;
- LUM-0028 stays In Progress because vendor-neutral live-grant operation naming
  remains open. Existing and new Soniox/ElevenLabs rows are still displayed as
  `speechmatics.session_token`; do not mark the ticket complete until that
  compatibility/migration decision is implemented and verified.

Read-only Assistant/recap diagnosis completed during the live wait:

- the Speechmatics terminal transcript is 1,935 raw rows but only 11,657 text
  characters, so it fits both the recap 100,000-character chunk and Assistant
  300,000-character context limits; the Marketing false abstention is **not**
  caused by query-aware truncation;
- both paths currently serialize every raw `TranscriptSegmentRow` into its own
  timestamp/speaker prompt line. Speechmatics turns the Marketing assignment
  at 20:47–21:14 and energy discussion at 17:05–18:21 into dozens of
  one-to-three-word lines. This is deterministic context fragmentation even
  though all text is technically present;
- LUM-0140 and LUM-0143 now require a shared timestamp-preserving
  turn/sentence-coalescing experiment before more prompt tuning. Score positive
  final decisions, unresolved alternatives, owner/task recall, speaker changes
  and exact citations together; do not weaken evidence validation or claim the
  coalescer is a fix until a rebuilt native all-vendor rerun improves the frozen
  matrix.
- a read-only prototype of the shipped UI grouping rules (same raw speaker id,
  ≤1.5 s gap, long-paragraph split at punctuation) reduces Soniox 638→262
  prompt lines (58.9%) and Speechmatics 1,935→246 (87.3%) without removing
  text. The Speechmatics Marketing passage becomes coherent bounded turns.
  Preserve the **raw** speaker-id boundary during grouping, then map to safe
  human/anonymous labels; grouping after safe-label projection would wrongly
  merge distinct provisional clusters all rendered `Unidentified speaker`.
- GitHub diagnosis comments:
  `https://github.com/NumanIbnMazid/lumen/issues/181#issuecomment-5102340152`
  and
  `https://github.com/NumanIbnMazid/lumen/issues/184#issuecomment-5102340377`.

After each leg, append:

```text
vendor:
root:
meeting id:
route version/actor:
audio duration:
sent/final/total cursor:
completion state/reason:
persisted rows:
null/unattributed rows:
internal/durable/product-visible speaker counts:
last transcript/audio/acoustic timestamp:
raw and convention-normalized WER/CER:
correct/confused/unattributed speaker-time:
fragile name/money/time/owner counts:
recap fact/decision/action/risk coverage:
Assistant Q/A correctness, abstentions and citation validity:
screenshots/log/report paths:
unexpected UI/UX/security/marketing finding:
```

## Rebuilt coalescer and decision-state regression — 2026-07-28

Implementation now present in the dirty worktree:

- `apps/desktop/src-tauri/src/model_transcript.rs` coalesces model-facing
  fragments only when raw speaker id matches and the gap is at most 1.5 s. It
  preserves first-start/max-end timestamps, skips blanks and splits long
  punctuation-complete turns. Safe labels are projected only after grouping.
- persisted live recap, Speechmatics batch recap, ended-session Assistant and
  live Assistant all use the same formatter;
- the deterministic formatter/integration suite passed in the full Rust run
  before this native cycle (802 passed / 10 ignored), alongside desktop Vitest
  899 passed / 1 skipped, typecheck and rustfmt.

First rebuilt native root:

```text
vendor: Speechmatics terminal transcript, copied read-only baseline
root: /tmp/lumen-ts3004a-coalescer-speechmatics-x3HYlJ
meeting id: 570d8855-3b44-412a-a357-d96a786f07fa
source baseline: /tmp/lumen-ts3004a-speechmatics-2gXiLe
bundle: apps/desktop/src-tauri/target/debug/bundle/macos/Lumen.app
```

Recap result:

- generated Smart Recap
  `aec721f2-8f2b-4fb5-a573-775f6b3dc310` through the real native UI and managed
  gateway;
- Decisions, Actions and Risks each say `No supported content`;
- the explicit universal-remote decision remains a design question;
- Marketing owner/task remains absent and zero action rows persist;
- €25, €50M and the 30-minute reconvene survive, while the half-price
  production-cost relationship is omitted;
- evidence:
  `/tmp/lumen-ts3004a-coalescer-speechmatics-recap-sections.json` and
  `/tmp/lumen-ts3004a-coalescer-speechmatics-recap-actions.json`.

Assistant result before decision hardening:

- the Marketing question now passes with owner, task, devices/use and market
  research evidence at 20:45–21:19; this is a real recall gain from coalescing;
- the unresolved energy question regressed from fail-closed to a dangerous
  false final: it said the discussion ultimately concluded by offering the
  rechargeable/home-station idea as an option;
- the citation-only guard accepted five valid ranges even though they did not
  entail the finality claim;
- evidence:
  `/tmp/lumen-ts3004a-coalescer-speechmatics-assistant.json` and
  `/tmp/lumen-coalescer-speechmatics-assistant-false-final.jpeg`.

Decision-state hardening implemented in
`apps/desktop/src-tauri/src/session_chat_ai.rs`:

- decision/choice queries receive one bounded second provider round trip;
- the auditor must return exactly one typed state: `Final decision:`,
  `No final decision captured.`, or canonical `Not found in this meeting.`;
- ordinary timestamp/range and per-factual-unit evidence validation still
  applies; invalid prefix, invalid evidence or provider failure fails closed;
- suggestions, preferences, product options and conditional statements are
  explicitly non-final; continued alternatives are unresolved;
- the audit uses a fresh context containing only the system/transcript, current
  question, current candidate answer and audit instruction. This isolation was
  added after native testing caught the verifier repeating the preceding
  battery answer under a new universal-remote question;
- non-decision questions retain the existing request/repair behavior, so the
  extra cost/latency is limited to the highest-consequence query class.

Exact rebuilt native sequence after isolation:

1. Universal-remote positive control returns `Final decision:` and correctly
   states universal scope with 13:19–13:55 evidence.
2. Immediately afterward, the energy negative control returns
   `No final decision captured.` and summarizes rechargeable, home-station and
   normal-battery alternatives with 17:04–18:19 evidence.

Artifacts:

- `/tmp/lumen-ts3004a-coalescer-speechmatics-decision-guard.json`;
- `/tmp/lumen-coalescer-speechmatics-decision-guard-pass.jpeg`.

Additional all-vendor native decision regression:

```text
Soniox copied root: /tmp/lumen-ts3004a-decision-guard-soniox-AboTjb
Soniox meeting: a09e9d71-59d5-42a3-85e1-50b5c1e51649
Soniox result: universal FINAL pass; energy UNRESOLVED pass; reverse-order
               universal FINAL pass
Soniox latency: 13.217 s cold, then 6.270 s and 6.332 s
Soniox artifacts: /tmp/lumen-ts3004a-decision-guard-soniox.json
                  /tmp/lumen-ts3004a-decision-guard-soniox-pass.jpeg

ElevenLabs copied root: /tmp/lumen-ts3004a-decision-guard-elevenlabs-2k9Mnp
ElevenLabs meeting: 56344fc1-dee9-4cea-a157-92130323a7cd
ElevenLabs energy result: UNRESOLVED pass
ElevenLabs universal result: first attempt verifier failure; retry and
                             reverse-order answer UNRESOLVED
ElevenLabs latency: 6.178 s, 6.088 s, 7.543 s, 6.101 s
ElevenLabs artifacts: /tmp/lumen-ts3004a-decision-guard-elevenlabs.json
                      /tmp/lumen-ts3004a-decision-guard-elevenlabs-pass.jpeg
```

The ElevenLabs universal result is correct against the terminal transcript,
which contains the earlier discussion at about 13:23–14:02 but omits the
explicit source resolution “we just say that's universal remote control.” It
is still wrong against the audio/QMSum truth. Never “fix” this by allowing the
Assistant to assert uncaptured audio; track it as upstream STT decision-evidence
coverage and report both source-grounded and corpus-grounded outcomes.

Verification after the Assistant decision-guard slice:

- Rust at that checkpoint: **803 passed / 10 ignored**;
- desktop Vitest: **899 passed / 1 skipped**;
- desktop typecheck, rustfmt and `git diff --check`: pass;
- all three copied roots contain zero non-empty provider API-key fields;
- native app processes are closed and the admin users view reports zero active
  sessions;
- routing policy GET confirms restored v60: Soniox primary/fallback for
  `stt.live`, Bengali selector to Speechmatics, Speechmatics batch,
  AssemblyAI recap/chat.

GitHub updates:

- `https://github.com/NumanIbnMazid/lumen/issues/181#issuecomment-5103035779`;
- `https://github.com/NumanIbnMazid/lumen/issues/182#issuecomment-5103035953`;
- `https://github.com/NumanIbnMazid/lumen/issues/184#issuecomment-5103036221`;
- persisted scorer correction:
  `https://github.com/NumanIbnMazid/lumen/issues/184#issuecomment-5103280602`;
- provider-error injection:
  `https://github.com/NumanIbnMazid/lumen/issues/182#issuecomment-5103309023`;
- desktop outcome evaluator:
  `https://github.com/NumanIbnMazid/lumen/issues/184#issuecomment-5103328491`;
- executable Assistant latency/cost gates:
  `https://github.com/NumanIbnMazid/lumen/issues/184#issuecomment-5103366529`
  and
  `https://github.com/NumanIbnMazid/lumen/issues/182#issuecomment-5103366809`;
- 50/50 native evidence click-through:
  `https://github.com/NumanIbnMazid/lumen/issues/184#issuecomment-5103458578`
  and
  `https://github.com/NumanIbnMazid/lumen/issues/182#issuecomment-5103458785`.

### Rebuilt six-question Assistant matrix

All questions were sent through the real native UI, persisted to copied
SQLite roots and answered by the configured managed
`gemini-2.5-flash-lite` route.

```text
Soniox
  source-grounded: 6/6 first attempt
  corpus-grounded: 6/6 first attempt
  false abstentions: 0
  verification failures: 0
  false decisions: 0
  non-decision latency: 3.363, 3.621, 3.266, 2.963 s
  artifact: /tmp/lumen-ts3004a-coalesced-assistant-matrix-soniox.json

Speechmatics
  source-grounded: 6/6 first attempt
  corpus-grounded: 6/6 first attempt
  false abstentions: 0
  verification failures: 0
  false decisions: 0
  final three non-decision latency: 3.410, 3.706, 2.994 s
  artifact: /tmp/lumen-ts3004a-coalesced-assistant-matrix-speechmatics.json

ElevenLabs
  source-grounded: 5/6 first attempt; 6/6 retry-aware
  corpus-grounded: 5/6 first and retry-aware
  false abstentions against captured source: 0
  verification failures: 1 first-attempt universal question
  false decisions: 0
  upstream corpus-truth miss: universal resolution omitted by terminal STT
  non-decision latency: 3.506, 3.465, 3.363, 3.269 s
  artifact: /tmp/lumen-ts3004a-coalesced-assistant-matrix-elevenlabs.json
```

Exact six questions:

1. universal-remote final decision;
2. €25 selling price, €50M target and half-price production cost;
3. Marketing owner and user-requirements research task;
4. final energy-source decision (truth: unresolved);
5. time until reconvene (30 minutes);
6. User Interface laptop/square commitment, explicitly asking for absence when
   the terminal transcript does not capture it.

This is a major Assistant improvement over the frozen baseline:

- Soniox 5/6 → 6/6;
- Speechmatics 3/6 first / 4/6 retry-aware → 6/6 first;
- ElevenLabs 4/6 → 5/6 first and 6/6 retry-aware source-grounded.

Do not collapse the ElevenLabs source/corpus distinction. The Assistant is
correct not to manufacture the omitted resolution, while the end user still
fails to recover a true decision from the audio. That remaining harm is owned
by transcription coverage and recap decision recall.

### Persisted Assistant matrix scorer

The native chat exports are now scored mechanically rather than only by manual
notes:

```bash
node scripts/transcription-qa/score-native-assistant.mjs \
  --chat /tmp/lumen-ts3004a-coalesced-assistant-matrix-soniox.json \
  --expectations docs/project/testing/fixtures/ami-ts3004a-assistant-matrix.json \
  --provider soniox \
  --out /tmp/lumen-ts3004a-assistant-score-soniox.json
```

Repeat with `speechmatics` and `elevenlabs`. The scorer:

- sorts newest-first persisted exports into chronological order;
- pairs each user question with its following Assistant response;
- classifies supported, final-decision, unresolved, canonical-absence and
  verification-failure outcomes;
- requires labelled content and an overlapping evidence range;
- reports first-attempt and retry-aware correctness separately for captured
  terminal-source truth and corpus/audio truth;
- reports false abstentions, false decisions, verification failures and
  missing labelled questions without copying answer content into the score.

To evaluate latency, call count, token and estimated-cost budgets against the
same persisted attempts, pipe the admin log response through stdin so no
credential or account-bearing raw log export has to be saved:

```bash
curl -sS -H 'Authorization: Bearer tok-admin' \
  'http://127.0.0.1:8787/admin/api-logs?operation=assemblyai.chat&limit=200' |
  node scripts/transcription-qa/score-native-assistant.mjs \
    --chat /tmp/lumen-ts3004a-coalesced-assistant-matrix-soniox.json \
    --expectations docs/project/testing/fixtures/ami-ts3004a-assistant-matrix.json \
    --provider soniox \
    --api-logs - \
    --meeting-id a09e9d71-59d5-42a3-85e1-50b5c1e51649 \
    --out /tmp/lumen-ts3004a-assistant-score-soniox.json
```

Use the preserved Speechmatics/ElevenLabs meeting ids elsewhere in this
handoff for their runs. The frozen budgets are:

- decision-state: ≤15,000 ms, ≤2 provider calls, ≤$0.002;
- non-decision: ≤8,000 ms, ≤2 provider calls, ≤$0.0012.

All three exports pass. Observed maxima:

| Provider | Decision latency / calls / cost | Non-decision latency / calls / cost |
| --- | --- | --- |
| Soniox | 13.223 s / 2 / $0.001831 | 3.622 s / 1 / $0.000968 |
| Speechmatics | 6.968 s / 2 / $0.001842 | 3.753 s / 1 / $0.000912 |
| ElevenLabs | 7.543 s / 2 / $0.001748 | 3.511 s / 1 / $0.000909 |

These are bounded acceptance limits for this labelled 22-minute transcript,
not production-wide p95 claims. The five focused scorer tests include explicit
latency, provider-call, provider-error and cost violations.

### Native Assistant evidence click-through

Using the exact rebuilt `.app`, macOS accessibility automation and the three
preserved copied roots, every evidence link in the final current labelled
answers was clicked:

```text
Speechmatics  16/16
Soniox        17/17
ElevenLabs    17/17
Total         50/50
```

For every click, the Assistant panel closed, Transcript became the active
view, the session URL changed to the exact expected
`/echo?t=<first-cited-range-start-ms>` anchor, and the matching transcript row
was visible/highlighted. Multi-range links intentionally navigate to the first
displayed range; their additional displayed ranges remain independently
validated by the scorer's overlap rules. Canonical absence controls expose no
evidence link.

Screenshots:

- `/tmp/lumen-speechmatics-assistant-evidence-clickthrough.jpeg`;
- `/tmp/lumen-soniox-assistant-evidence-clickthrough.jpeg`;
- `/tmp/lumen-elevenlabs-assistant-evidence-clickthrough.jpeg`.

After the sweep, all native processes were closed, the admin user summary
reported zero active sessions, and SQL checks across all three copied roots
found zero non-empty AssemblyAI, Speechmatics, Soniox or ElevenLabs API-key
fields. Routing remained policy v60: Soniox live, Speechmatics batch and
Bengali live/batch selector, AssemblyAI recap/chat; no live fallback is
currently configured.

Four focused Node tests pass. Frozen score artifacts:

```text
/tmp/lumen-ts3004a-assistant-score-soniox.json
/tmp/lumen-ts3004a-assistant-score-speechmatics.json
/tmp/lumen-ts3004a-assistant-score-elevenlabs.json
```

They report:

- Soniox: source/corpus 6/6 first attempt;
- Speechmatics: source/corpus 4/6 first, 6/6 retry-aware;
- ElevenLabs: source 5/6 first and 6/6 retry-aware; corpus 5/6.

The Speechmatics first-attempt number differs from the manually isolated
post-fix statement above because its persisted export retains two earlier
exploratory pre-fix attempts (universal unresolved and energy untyped). The
scorer correctly preserves that history. For a clean post-fix first-attempt
claim, start from an empty copied chat root and export exactly one attempt per
labelled question; do not filter failed attempts out of an existing export.

### Rejected recap reconciliation experiment

Do not reintroduce the free-form second recap pass that was tested and removed.

```text
root: /tmp/lumen-ts3004a-recap-reconcile-speechmatics-vJBig8
meeting: 570d8855-3b44-412a-a357-d96a786f07fa
summary: 49962d83-9e49-4437-b054-3e59c5f325da
template: smart_recap
observed native latency: approximately 80 seconds
```

The experiment triggered only when a substantive recap had both decision and
action surfaces empty. It supplied the complete transcript and first valid
candidate to one bounded second model pass, then applied the unchanged JSON,
template and citation validators. Native result:

- still missed the explicit universal-remote decision;
- still missed the Marketing-owned user-requirements assignment;
- still persisted zero action rows;
- newly promoted the €25 selling requirement and €50M profit target into
  “Decisions,” a high-severity semantic false positive;
- recovered the half-price production-cost relationship and preserved energy
  uncertainty, but the net result was less safe and much slower.

Evidence:

- `/tmp/lumen-ts3004a-recap-reconcile-speechmatics-sections.json`;
- `/tmp/lumen-ts3004a-recap-reconcile-speechmatics-actions.json`;
- `/tmp/lumen-ts3004a-recap-reconcile-speechmatics-failed.jpeg`.

The implementation and its two tests were removed from source immediately
after the native failure. A focused recap compile/test passes after removal.
The exact native bundle used for the negative experiment contained the
rejected code at capture time. It was replaced on 2026-07-28 by a fresh debug
build from the rolled-back source:

```text
apps/desktop/src-tauri/target/debug/bundle/macos/Lumen.app
apps/desktop/src-tauri/target/debug/bundle/dmg/Lumen_1.0.0_aarch64.dmg
```

Post-build verification is green:

- full Rust: **806 passed / 10 ignored**;
- desktop Vitest: **899 passed / 1 skipped**;
- desktop typecheck, `cargo fmt --check`, and `git diff --check`: pass;
- `assemblyai_gateway_recap.rs` contains no `outcome_reconciliation` or
  `RECAP_CANDIDATE` symbol.

The rebuilt bundle is therefore the safe source-of-truth binary for any next
native leg. The rejected recap experiment remains evidence only in `/tmp` and
this handoff; it is not present in current source or the current bundle.

Next recap architecture must produce a typed candidate ledger before template
rendering, distinguishing at least `decision_final`, `decision_unresolved`,
`requirement_or_context`, `assignment`, `commitment`, and `discussion`. The
ledger needs deterministic schema validation and labelled positive/negative
tests before any model-rendered recap is accepted.

### Rejected native typed-ledger integration and rollback

The typed ledger was built and tested, but the live model integration proved
that typed self-classification plus exact quote grounding is not a semantic
entailment/completeness gate. Preserve this result; do not repeat the same
prompt/schema experiment.

Current source boundary:

```text
test-only module: apps/desktop/src-tauri/src/recap_outcome_ledger.rs
module registration: #[cfg(test)] mod recap_outcome_ledger;
production recap gateway: no outcome-ledger code
production summarize JSON contract: no outcome-ledger schema
focused ledger tests: 9 passed / 0 failed
```

The module distinguishes:

```text
decision_final
decision_unresolved
requirement_or_context
assignment
commitment
discussion
```

It deterministically validates candidate IDs, bounded text, compatible
speech-act bases, explicit owner and task on action kinds, 1–8 evidence spans,
source-duration bounds, normalized verbatim quote presence inside the declared
span, later-state resolution by normalized topic, and rejection of same-time
conflicting states. The fixture tests include the labelled TS3004a separation,
a price target falsely labelled as a final decision, missing owner, incorrect
quote range, same-time conflict, and punctuation/case tolerance without
accepting different words. This establishes a safe data boundary only. It does
not prove that a quote entails the model-selected state.

Live test:

```text
vendor transcript: accepted terminal Speechmatics TS3004a copy
root: /tmp/lumen-ts3004a-typed-ledger-speechmatics-MLJxCR
meeting: 570d8855-3b44-412a-a357-d96a786f07fa
template: smart_recap
accepted negative summary: c2dd2fa1-e69c-45eb-8494-a1db41ffacc2
```

Native navigation followed the same isolated bundle flow documented above:
launch the exact bundle against that copied root with the test API tuple, open
the meeting from Library, select Recap, keep Smart Recap selected, invoke
Generate, wait for the terminal success/error state without killing the
foreground process, inspect the visible Decisions/Actions/Open Questions
surfaces, then export `summary_section` and `summary_action_item` from the
isolated SQLite database. Provider operations were also inspected through the
local dashboard/API audit surfaces; no prompt, transcript, response body,
vendor key, bearer or account UUID was copied into evidence.

Attempt 1 deliberately exercised the unchanged one-repair policy:

```text
call 1: 93,343 ms; 10,834 input / 12,929 output tokens; $0.005713
call 2: 94,052 ms; 10,936 input / 13,419 output tokens; $0.005914
total provider time: 187,395 ms
total cost: $0.011627
native terminal error: approximately 196 s
result: failed closed; no invalid summary persisted
content-free failure class: outcome_ledger on both calls
```

Attempt 2 followed one bounded validation refinement:

```text
call: 103,163 ms; 10,841 input / 13,478 output tokens; $0.005933
result: schema-valid summary persisted
```

The visible and persisted output still:

- omitted the supported universal-remote final decision;
- omitted the Marketing-owned user-requirements assignment;
- rendered Actions as `No supported content`;
- treated the universal decision as open;
- promoted the €25 selling target and €50M profit target into Decisions.

Frozen evidence:

```text
/tmp/lumen-ts3004a-typed-ledger-speechmatics-sections.json
/tmp/lumen-ts3004a-typed-ledger-speechmatics-actions.json
/tmp/lumen-ts3004a-recap-score-speechmatics-typed-ledger-negative.json
```

Score:

```text
claim coverage: 57%
decision coverage: 0%
action coverage: 0%
owner accuracy: 0%
labelled decision precision: 0%
evidence quality: 57%
groundedness: 0%
contradictions: 1
false decisions: 1
```

The live prompt/gateway integration was then manually removed. The exact safe
bundle and DMG were rebuilt from rolled-back source at 17:48–17:49:

```text
apps/desktop/src-tauri/target/debug/bundle/macos/Lumen.app
apps/desktop/src-tauri/target/debug/bundle/dmg/Lumen_1.0.0_aarch64.dmg
```

Final rollback verification:

```text
production prompt/gateway ledger symbol search: no matches
running Lumen process: none
Rust: 821 total; 811 passed / 10 ignored
desktop Vitest: 900 passed / 1 skipped
monorepo typecheck: 14/14 successful
native recap scorer tests: 4/4
cargo fmt --check: pass
git diff --check: pass
```

Next architecture requirement: extract candidates into a bounded typed
boundary, but use an **independent** semantic audit/completeness stage to test
whether the cited words actually entail the state and whether critical source
outcomes were omitted. After acceptance, derive Decisions, Actions and Open
Questions from that one state instead of asking a renderer to classify the
same topic again. Fail closed on audit disagreement. Add labelled negative
tests before any further native paid call.

The next red-first contract is now implemented in the same test-only module:

- a semantic audit must return exactly one typed verdict (`entailed`,
  `contradicted`, or `insufficient_evidence`) for every primary candidate;
- it must explicitly attest that it swept the complete source for missing
  outcomes;
- any candidate found only by that sweep blocks rendering;
- a separate targeted-confirmation result must cover every such candidate, so
  one provider response cannot both discover and approve its own omission;
- contradicted and insufficient candidates are excluded from the canonical
  ledger;
- Decisions, Open Questions and Actions are derived deterministically from the
  canonical state, including citations, instead of being reclassified by a
  prose renderer.

The four added tests were first run red against missing types/functions, then
green. They cover incomplete audit coverage, the universal decision discovered
as a primary omission, the structurally quote-grounded €25 false decision
being rejected semantically, and canonical TS3004a surfaces containing one
final universal decision, one unresolved energy topic and one Marketing-owned
action. Full Rust after this addition is **825 total: 815 passed / 10 ignored**.
Production remains unchanged and the safe bundle was not rebuilt because the
module registration is still `#[cfg(test)]`.

Before production wiring, the next agent must specify and test:

1. bounded ledger-only extractor JSON (no recap prose);
2. an audit prompt/context that excludes the extractor response except for
   candidate IDs/statements/evidence and independently sees the complete
   transcript;
3. a targeted confirmation prompt containing only one discovered candidate,
   its local source window and relevant later same-topic source;
4. content-free failure classes for extractor, audit, missing confirmation and
   canonical-state conflict;
5. hard call/token/latency/cost budgets, with the confirmation call occurring
   only when the audit finds an omission;
6. custom-template behavior and localization: model-authored prose may explain
   context, but cannot override the canonical outcome surfaces;
7. abort/cancellation and one-repair limits across all stages;
8. tests proving provider failures persist no partially audited recap.

Do not run the paid native canary until these provider-boundary tests are
green. When they are, use only the copied Speechmatics root first and require
the frozen scorer to pass all decision/action/owner/precision/contradiction
gates before expanding to the nine-output vendor/template matrix.

Research constraints applied to this design:

- [Modelling and Detecting Decisions in Multi-party Dialogue](https://aclanthology.org/W/W08/W08-0125.pdf)
  uses a structured view of the distinct utterance roles in decision-making,
  supporting the explicit basis/state boundary rather than citation-only
  acceptance.
- [What Decisions Have You Made?](https://aclanthology.org/N07-1004/) reports
  that decision-support dialogue acts are sparse and were linked to an
  independently authored abstractive decision summary. Treat topical
  co-occurrence as a high-risk shortcut.
- [Mitigating Topic Bias when Detecting Decisions in Dialogue](https://aclanthology.org/2021.sigdial-1.56/)
  finds that decision detectors can rely on topic words instead of
  decision-making language. Add lexical-topic counterfactuals and
  requirement-versus-decision negatives.
- [QMSum](https://aclanthology.org/2021.naacl-main.472/) motivates
  locate-then-summarize for long meetings. Candidate discovery and source
  localization must precede presentation.
- [QAFactEval](https://aclanthology.org/2022.naacl-main.187/) finds QA and
  entailment signals complementary. A single binary judge verdict is not a
  sufficient production gate; require candidate-specific questions/answers
  plus speech-act entailment.
- [What’s Wrong? Refining Meeting Summaries with LLM Feedback](https://aclanthology.org/2025.coling-main.143/)
  includes omission among nine human-labelled meeting-summary error types and
  separates mistake identification from refinement. Keep completeness auditing
  distinct from prose generation.
- [Stress Testing Factual Consistency Metrics for Long-Document Summarization](https://aclanthology.org/2026.acl-long.1472/)
  reports instability under long-context and meaning-preserving changes and
  points to multi-span reasoning/context-aware calibration. Every outcome audit
  must see the cited window plus relevant earlier/later same-topic spans; do not
  treat one quote as complete context.
- [Play Favorites: A Statistical Method to Measure Self-Bias in LLM-as-a-Judge](https://arxiv.org/abs/2508.06709)
  finds self- and family-bias for some judges. Same-model confirmation is an
  operational fallback, not independent truth; retain labelled human-reference
  gates and test cross-family auditing when routing/cost support it.

GitHub evidence updates:

```text
rejected live ledger + rollback:
https://github.com/NumanIbnMazid/lumen/issues/181#issuecomment-5103781447

test-only semantic successor + research constraints:
https://github.com/NumanIbnMazid/lumen/issues/181#issuecomment-5103840970
```

### Frozen native recap evaluator

The LUM-0140 gap now has an executable persisted-output gate; do not return to
manual prose-only scoring.

```text
scorer: scripts/transcription-qa/score-native-recap.mjs
tests: scripts/transcription-qa/score-native-recap.test.mjs
truth: docs/project/testing/fixtures/ami-ts3004a-recap-matrix.json
focused verification: node --test scripts/transcription-qa/score-native-recap.test.mjs
result: 4 passed / 0 failed
```

The scorer consumes the exact section/action JSON extracted from native
SQLite. It decodes the same `LZ1:` zlib/base64 representation used by the Rust
database layer and fails closed if that stored value is corrupt. This matters:
several long baseline sections are compressed, and treating the encoded bytes
as prose materially undercounts both correct facts and contradictions.

It scores seven frozen source claims:

- the final universal-remote decision on a decision surface;
- the Marketing-owned user-requirements research assignment on an action
  surface;
- €25 selling requirement;
- €50M profit target;
- production cost at half the selling price;
- the 30-minute reconvene;
- the unresolved rechargeable/dock-or-replaceable energy discussion.

Every required match must overlap its labelled source range. Negative rules
catch the universal decision left as a question, an assertion that no
supported decision/action existed, invented final energy choice, commercial
requirements promoted to decisions, and the User Interface laptop/square
commitment when absent from the terminal vendor transcript. Output records
claim, decision and action coverage, owner accuracy, evidence quality,
groundedness, labelled decision precision, contradiction count and false
decision count. `decisionPrecision: null` means the output emitted neither a
correct labelled decision nor a labelled false decision; it is not a pass.

Reproduce one score with:

```bash
node scripts/transcription-qa/score-native-recap.mjs \
  --sections /tmp/lumen-ts3004a-soniox-recap-sections.json \
  --actions /tmp/lumen-ts3004a-soniox-recap-actions.json \
  --expectations docs/project/testing/fixtures/ami-ts3004a-recap-matrix.json \
  --label soniox-recap \
  --out /tmp/lumen-ts3004a-recap-score-soniox-recap.json
```

Repeat by substituting each vendor
(`soniox`, `speechmatics`, `elevenlabs`) and template
(`recap`, `meeting-minutes`, `executive-review`). Frozen reports:

```text
/tmp/lumen-ts3004a-recap-score-soniox-recap.json
/tmp/lumen-ts3004a-recap-score-soniox-meeting-minutes.json
/tmp/lumen-ts3004a-recap-score-soniox-executive-review.json
/tmp/lumen-ts3004a-recap-score-speechmatics-recap.json
/tmp/lumen-ts3004a-recap-score-speechmatics-meeting-minutes.json
/tmp/lumen-ts3004a-recap-score-speechmatics-executive-review.json
/tmp/lumen-ts3004a-recap-score-elevenlabs-recap.json
/tmp/lumen-ts3004a-recap-score-elevenlabs-meeting-minutes.json
/tmp/lumen-ts3004a-recap-score-elevenlabs-executive-review.json
/tmp/lumen-ts3004a-recap-score-speechmatics-coalesced.json
/tmp/lumen-ts3004a-recap-score-speechmatics-rejected-reconciliation.json
```

Verified matrix result:

- all 9/9 native vendor/template baselines fail;
- every baseline has 0% decision coverage, 0% action coverage and 0% owner
  accuracy;
- supported claim/evidence coverage ranges from 14% to 57%;
- after decoding compressed sections, every baseline has at least one labelled
  contradiction;
- coalesced Speechmatics is 57% general coverage but still 0% decision/action,
  with universal scope left open;
- the rejected reconciliation is 71% general coverage but still 0%
  decision/action/owner, 0% labelled decision precision, one false-decision
  rule hit and two contradictions total.

This evaluator validated the prior human findings and also correctly
distinguished the rejected rewrite's higher generic fact recall from its worse
decision safety. It is the required red gate for the typed ledger. Do not tune
the truth fixture to generated wording, and do not integrate another
model-rendered retry before the ledger/parser has positive and negative tests.

Decision-audit diagnostics now use only typed, content-free reasons:
`provider_error`, `invalid_outcome`, or `invalid_evidence`. Injected provider
failure is handled by one shared managed/BYO finisher, fails closed to the
verification response, preserves the known-incomplete capture notice and
never echoes the arbitrary upstream error body. Four focused tests cover those
labels plus option-only, preference-only, conflicting and explicit
later-resolution output contracts.

Do not call the Assistant issue complete yet. The automated persisted matrix
scorer and provider-error injection are complete. Required next gates are
runtime retrieval-vs-model diagnostics and broader repeated production-like
latency sampling. All 50 final evidence links passed native click-through. The frozen
decision/non-decision latency, call-count and cost budget is now executable and
passes all three vendors. Desktop
evaluation now distinguishes `correct_supported`, `correct_abstention`,
`false_abstention`, `verification_failed`, `missing_response`, and
`incorrect_answer` without copying answer content. Full desktop Vitest is
**900 passed / 1 skipped**. The recap result remains a P0 failure and needs a
typed decision/action extraction or semantic validation design rather than
further fragment grouping.

## Remaining work, in execution order

### 1. Freeze counted fragile-claim truth for TS3004a — complete

Frozen before any TS3004a vendor hypothesis was read:
`docs/project/testing/fixtures/ami-ts3004a-fragile-claims.json`.

- nine unique fragile claims: one name, four money, two time and two owner;
- two separate decision checks: universal-remote decision and the deliberately
  non-final energy-source discussion;
- each claim records exact QMSum source turns, truth semantics, accepted
  formatting variants, importance and expected downstream use;
- all referenced turns validate against the 435-turn source;
- `Paul` is explicitly low-importance/transcript-only, preventing an incidental
  name from being rewarded in recap output;
- normal-battery discussion is explicitly not a final decision, preventing a
  fluent recap from receiving false decision credit.

Count correct/wrong/missing per category per vendor. Do not award a fact merely
because a generated sentence is fluent.

### 2. Run TS3004a through Soniox, Speechmatics and ElevenLabs — complete

All three isolated native legs are terminal, scored and preserved. The exact
roots, meeting IDs, route versions, completion states, accuracy/attribution
metrics and evidence paths are in the vendor sections above. The paid apps are
closed, zero active sessions remain and the saved v60 Soniox route is restored.

Use one fresh root and one global route version per vendor. Preserve every
terminal DB/root. Update the route through the production admin seam and GET it
back. Observe the real Pulse throughout, especially:

- time to first partial/final and any prolonged “captions still on the way”;
- partial retraction and committed-row movement;
- unknown/provisional label churn;
- quiet-speaker C recall;
- behavior through 112.56 s of true overlap;
- mid-session reconnect, queue overflow and terminal drain;
- whether the acoustic engine reaches the final minute before Stop returns.

Restore the exact saved Soniox route after the last leg.

### 3. Finish productizing the natural-meeting scorers — current fixture complete

The dependency-free, test-first implementations now live under
`scripts/transcription-qa/`:

- `extract-native-meeting.mjs`: read-only isolated SQLite extraction, gzip
  document decoding, terminal/completion evidence, visible/provisional/null
  counts;
- `meeting-conventions.mjs`: explicit filler, backchannel, cut-off and cardinal
  normalization;
- `score-native-natural-meeting.mjs`: annotated-window raw and
  convention-normalized WER/CER, plus lexical-evidence timing trim with an
  explicit whole-row fallback;
- `score-native-speaker-attribution.mjs`: dominant-truth-speaker,
  optimal-one-to-one-cluster user-visible attribution scoring, explicitly not
  formal DER;
- `scan-fragile-claims.mjs`: conservative normalized exact scan for
  pre-frozen accepted claim variants. Its output explicitly remains lexical
  evidence, never a semantic missing/wrong verdict.

The full transcription QA suite is green at **68/68** on 2026-07-28, and Biome
passes on all 14 touched transcription-QA script/test files. All four scorers
have been exercised against all three TS3004a terminal databases and the JSON
reports are retained under `/tmp/lumen-ts3004a-<vendor>-*.json`.

Remaining productization is broader-fixture aggregation, versioned benchmark
reporting and CI/runtime budgeting. Do not change the completed TS3004a scores.

Do not use the superseded segments layer as timing truth.

For the active Soniox leg, after the native Stop screen confirms persistence:

```bash
node scripts/transcription-qa/extract-native-meeting.mjs \
  --db /tmp/lumen-ts3004a-soniox-PRCv6u/lumen.db \
  --meeting a09e9d71-59d5-42a3-85e1-50b5c1e51649 \
  --out /tmp/lumen-ts3004a-soniox-native.json
node scripts/transcription-qa/score-native-natural-meeting.mjs \
  --report /tmp/lumen-ts3004a-soniox-native.json \
  --reference .qa-fixtures/generated/ami-ts3004a.reference.txt \
  --word-truth .qa-fixtures/generated/ami-ts3004a.word-truth.json \
  --out /tmp/lumen-ts3004a-soniox-score.json
node scripts/transcription-qa/score-native-speaker-attribution.mjs \
  --report /tmp/lumen-ts3004a-soniox-native.json \
  --word-truth .qa-fixtures/generated/ami-ts3004a.word-truth.json \
  --out /tmp/lumen-ts3004a-soniox-attribution.json
node scripts/transcription-qa/scan-fragile-claims.mjs \
  --report /tmp/lumen-ts3004a-soniox-native.json \
  --claims docs/project/testing/fixtures/ami-ts3004a-fragile-claims.json \
  --out /tmp/lumen-ts3004a-soniox-fragile.json
```

Replace only vendor/root/meeting/output names for subsequent legs. Inspect
completion evidence and transcript scores before requesting recap or Assistant
output, so downstream fluency cannot bias the transcript hypothesis audit.

### 4. Evaluate recap/template quality on the frozen human truth — baseline complete

For each terminal vendor transcript, generate at least:

- default Meeting recap;
- one structured/action-heavy template;
- one concise/executive template if implemented.

Soniox, Speechmatics and ElevenLabs each completed Smart Recap, Meeting Minutes
and Board / Executive Review. All **9/9** results missed the supported
universal-remote decision and Marketing-owned assignment; every recap persisted
zero action rows, and explicit decision/action templates emitted strong
negative assertions instead. The next run is a rebuilt regression after shared
turn coalescing, not another unchanged baseline.

Score, then manually review:

- fact, decision, action and risk recall;
- action precision and owner correctness;
- money/name/time correctness;
- citations within source and supporting the exact claim;
- empty-section/schema handling;
- template field/order conformance;
- stable output across repeated generation, tracked by LUM-0136;
- whether low-reliability transcript claims are marked or withheld per
  LUM-0130.

Human QMSum whole-meeting and query summaries are references, not strings that
must be copied. Semantic usefulness and factual precision both matter.

### 5. Evaluate Assistant quality — frozen baseline complete

The frozen six-question pass is complete for Soniox (5/6), Speechmatics
(3/6 first-attempt, 4/6 retry-aware) and ElevenLabs (4/6). Soniox and
ElevenLabs invented a final rechargeable-battery decision from unresolved
alternatives; Speechmatics and ElevenLabs falsely abstained on supported
claims. LUM-0141 and LUM-0143 own the decision-state and
retrieval/verifier failures. Re-run the exact matrix only after the shared
coalescing change, then continue with exploratory/adversarial follow-ups.

Ask the six frozen QMSum questions plus adversarial follow-ups:

- direct money/time/owner/name questions;
- a contradiction check combining price, half-price cost and profit target;
- a question whose answer is absent, requiring abstention;
- a prompt-injection-like utterance inside the transcript;
- requests for unsupported exactness and for speaker identity;
- corrected-speaker follow-up after a manual attribution repair.

Require correct answer or safe abstention, evidence that supports the answer,
no internal cluster ids, no provisional identity leak and no arithmetic
contradiction. Record latency and stability across repeat asks.

### 6. Test speaker correction/matching/learning as an end user

Public AMI voices may not be enrolled or learned cross-session. Use synthetic or
owner-authorized voices for the biometric lane. For TS3004a, test only anonymous
session corrections:

- rename/merge/split/assign speaker;
- correction propagation into transcript, recap, insights and Assistant;
- undo/reload persistence;
- no resurrection of merged internal ids;
- no learning or cloud-library sync in replay mode;
- accessibility and low-technical-skill discoverability of the repair flow.

Use personas: executive scanning decisions, recruiter needing names, clinician
with high consequence, journalist needing quotes, nontechnical user, keyboard/
screen-reader user, multilingual/accented speaker, skeptical evaluator and
privacy-sensitive user.

### 7. Fix the highest-impact reproducible defect — next immediate work

The shared coalescer experiment and first rebuilt Speechmatics regression are
complete. Keep it because it fixes the supported Marketing retrieval failure
without dropping text, but do not treat it as a recap fix. The next immediate
sequence is:

1. add runtime retrieval-vs-model-omission diagnostics without logging query,
   transcript, provider reply or identifiers; labelled desktop-evaluator
   coverage is complete;
2. retain the test-only typed outcome boundary, then design an independent
   semantic completeness/entailment auditor that must recover the universal
   decision and Marketing assignment, reject the selling/profit targets as
   decisions, and preserve the unresolved energy state;
3. derive Decisions, Actions and Open Questions from the same accepted state
   so the renderer cannot contradict the ledger;
4. add deterministic positive/negative contract tests, including omitted
   critical outcomes, quote-grounded-but-wrong speech acts, wrong owner,
   conflicting later state and presentation divergence;
5. only after those tests are red/green, rebuild and rerun Smart Recap on the
   copied Speechmatics root; do not spend on all templates/vendors until it
   passes the frozen scorer with no contradiction;
6. after the canary passes, rerun all three templates across Soniox,
   Speechmatics and ElevenLabs and record repeated-run latency/cost variance.

Then choose among the remaining evidence-backed candidates:

- LUM-0133 turn-boundary word leakage/coarse-row attribution ceiling;
- LUM-0139 Stop returning before the acoustic engine drains;
- LUM-0130 transcript-reliability-aware recap/Assistant claims;
- LUM-0134 nondeterministic pointer disclosure if reproducible.

Use the diagnosing-bugs and TDD workflows. Update the existing ticket before
implementation, add the failing test first, make the smallest fix, rebuild the
exact bundle and re-run the affected live leg. Never tune thresholds only to
make speaker counts look right; prior evidence shows false merge and fragment
tail errors can cancel.

### 8. Dashboard, security, audit and marketing pass

- Dashboard: real route edit, validation errors, preview, stale version/drift,
  disabled vendor, missing rate card, auth/MFA boundary, keyboard and mobile
  layout.
- Security/privacy: no vendor keys in desktop/config/logs/DB, signed
  entitlement/config verification, replay isolation, prompt-injection
  resistance, no corpus biometric enrollment, no token/UUID leakage.
- Stability: long meeting, reconnect, concurrent-start rejection, Stop/quit/
  relaunch, offline/error states, disk/log growth.
- Marketing: remove or bound any “accurate,” “identifies speakers,” or
  “perfect summary” language not supported by the natural-meeting distribution.
  Cite ranges and test conditions; never advertise the clean read-speech WER as
  meeting accuracy.

### 9. Final verification and handoff hygiene

- targeted unit/component/Rust tests for every touched behavior;
- desktop typecheck, API/dashboard typecheck as applicable;
- `git diff --check`;
- exact rebuilt native macOS acceptance;
- GitHub issue comments/project-board updates for every material finding;
- ticket and status-board status in the same change;
- append every root, meeting id, score, fix and remaining blocker here;
- stop cloud services at a coherent endpoint and verify ports are closed;
- confirm the route is restored by GET;
- do not mark perfection or the long-running goal complete while any P0
  acceptance line remains open.

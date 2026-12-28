# Core-feature hardening continuation guide

This is the safe, durable handoff for Lumen's core-quality program. It contains
no credentials, application session IDs, private meeting content, participant
identity, or owner-machine path.

## Current state

- Active containment ticket: LUM-0186 / issue #246.
- Hosted-verification follow-up: LUM-0187 / issue #247.
- Active product tickets after containment: LUM-0157 for all-vendor live
  liveness, LUM-0119 for labelled speaker-harness runnability, and LUM-0140 for
  recap/Assistant quality.
- Canonical clean replacement branch: `feat/phase1-app-hardening`, based on
  `origin/main`; `feat/core-hardening-clean` is a synchronized recovery branch.
  Draft PR #242 is the only canonical replacement PR. Its exact head SHA is
  recorded in the PR and issue evidence rather than self-referenced in this
  file, because editing this file necessarily changes that SHA.
- PRs #161, #240, and #248 are closed without merge as unsafe or superseded.
  PR #242 remains draft and is not merge-ready while fresh successor reviews
  and hosted verification are open.
- No PR was merged during the 2026-07-30 audit.
- Hosted GitHub Actions is blocked before job execution by an account billing
  or spending-limit condition. Treat this as infrastructure evidence, not a
  product test result.
- Independent privacy, process, and quality reviews rejected the first clean
  candidate. Their findings were treated as blockers and fixed; a fresh review
  is still required against the final immutable SHA.
- The replacement removes private-derived fixtures, local-database evaluation
  harnesses, raw handoffs, private runtime evidence, and prohibited
  attribution. It adds a synthetic speaker-display regression fixture,
  repository privacy guard, safe labelled-data registry, this continuation
  guide, and the core hardening implementation snapshot.

The primary resumable checkpoint is the Plumbline run:
`.plumbline/runs/20260730-core-feature-perfection/checkpoint.md` in the original
workspace. Resume implementation by fetching and switching to
`feat/phase1-app-hardening`; never depend on an ephemeral machine-local
worktree path. The older
`reports/agent-runs/20260730-privacy-recovery/checkpoint.md` is retained only as
legacy recovery context. Both runtime directories are ignored; copy only
scrubbed durable conclusions into tracked tickets and this handoff.

### Current LUM-0188/LUM-0189 successor

The current publication unit is the dashboard storage/accessibility and
fail-closed live-routing slice:

- LUM-0188 / issue #249: truthful authenticated `postgres`, `memory`, or
  `unknown` storage status; capability-specific primary-vendor control names;
  visible, associated routing errors; polite preview status.
- LUM-0189 / issue #250: structural route validation, atomic fallback
  promotion, persisted-policy validation, exact grant/vendor attribution,
  ordered pre-stream provisioning, reconnect vendor pinning, stable errors,
  and safe slot rollback.
- LUM-0190 / issue #251: the separately scoped responsive/form-system debt
  discovered at 375 px. It remains Todo.

The first frozen-tree review correctly rejected the successor. A later privacy
review also proved that merely trusting a reconnect's client-asserted vendor
was insufficient. The repaired tree now distinguishes a newly opened session
from a refreshed one and binds the first successful processor server-side
before returning its grant. A subsequent quality review found a close/reopen
ABA race in that binding boundary, so the current successor gives every
session lifecycle an opaque generation. Initial and reconnect grants are
returned only after an atomic active-generation finalization; rollback is
generation-scoped as well. A stale request therefore cannot bind, close, or
return a grant for a newer reuse of the same session identifier. Only a new
desktop request opts into fallback before streaming. Reconnect requests may
echo their current vendor, but the server uses its stored binding, rejects any
mismatch or fresh-session claim, preserves the existing slot on failure, and
does not emit a duplicate open event.
Unknown, inactive, capability-mismatched, or mismatched-grant vendors,
including canaries, fail closed. A malformed dashboard draft always renders the
error referenced by its invalid control.

Focused post-generation-repair evidence:

- API session/provisioning/store: 4 files, 157 tests;
- real PostgreSQL lifecycle integration: 4 tests against a random disposable
  schema, including concurrent stale/current finalization and refreshed
  close/reopen races, heartbeat-expiry rejection, and finalization-based lease
  renewal; the schema is dropped after the run;
- AI-provider routing validation: 5 files, 71 tests;
- dashboard: 20 files, 72 tests;
- API and dashboard typechecks;
- Rust cloud-client tests 6/6 plus all-target/all-feature Clippy;
- live PostgreSQL policy readback: v61, Speechmatics primary, Soniox fallback,
  no canary, no duplicate route;
- the live dashboard identified `PostgreSQL store`, exposed four uniquely
  named primary selects, and atomically previewed Soniox promotion with
  Speechmatics as fallback; the edit was cancelled and never saved.
- the earlier server-binding successor passed a complete gate at 30/30 agent
  contracts, Biome over 710 files, 14/14 typechecks, 1,816 Vitest tests plus
  one intentional skip, Rust format/Clippy, and the complete native suite.
  Those counts predate the generation repair.
- the first complete generation-repair gate now passes: 30/30 agent contracts,
  Biome over 711 files, 14/14 typechecks, 1,820 Vitest tests plus three
  intentional skips (the provider evaluation and the two environment-gated
  PostgreSQL cases that passed separately), Rust format/Clippy, and the
  complete native suite. Because documenting it changes the tracked tree, run
  one final documentation-inclusive gate before freezing the diff.

Migration `supabase/migrations/0018_live_session_vendor_binding.sql` adds the
nullable server-owned vendor binding and lifecycle generation. An active null
generation or binding means the row is initializing or predates the migration
and fails closed. Closing and reopening the same session identifier creates a
new generation and resets the binding. Every initial and reconnect grant is
finalized only against the still-active matching generation. Successful
finalization resets the heartbeat lease so slow provisioning cannot return a
grant that becomes inactive before the desktop's first heartbeat.

Before publication, run the final complete repository gate and repository
guards, obtain fresh privacy/security, core-quality, and process verdicts on
the exact tree, commit with sole owner authorship, run immutable privacy and
detached parity, and push normally to `feat/phase1-app-hardening`. Refresh
issues #249/#250 and PR #242 with the exact commit. Do not merge PR #242 while
required hosted jobs remain zero-step blocked unless the repository's complete
recorded exception protocol is satisfied.

To rerun the real PostgreSQL lifecycle proof, provision a dedicated,
non-production test database and expose it only as
`LUMEN_TEST_DATABASE_URL`. Set `LUMEN_RUN_POSTGRES_INTEGRATION=1` for the
single test command and run only
`apps/api/src/db/postgres-live-session.integration.test.ts`. Do not load or
reuse the ordinary application `DATABASE_URL`/`LUMEN_DATABASE_URL`; the suite
refuses to run if the dedicated URL matches either. The test creates a
randomly named schema containing only an isolated `live_session` table, points
the production store at that schema, exercises the races and expiry boundary,
and drops the schema in teardown. Do not paste environment values or database
errors containing a host into public evidence.

## Work completed in the current checkpoint

### Privacy, security, and process containment

- Restored the repository changesets, nextest retry policy, and a minimal
  `SECURITY.md`.
- Removed native/private meeting extraction, recap, Assistant, speaker-profile,
  latency, and local-database harnesses. Public labelled or deterministic
  synthetic fixtures are the only permitted replacements.
- Rewrote private-derived ADRs, audits, testing notes, and affected ticket
  bodies. Historical live-vendor and recap/Assistant notes now retain only a
  sanitized reproducible procedure; their old results are not acceptance
  evidence.
- Expanded `scripts/check-repository-privacy.mjs` to detect owner paths,
  application identifiers, private runtime provenance and measurements,
  local-database harnesses, known private fixture/title/participant markers,
  raw handoffs, and prohibited attribution. It can scan the working tree or an
  immutable `--commit <sha>` and its focused suite is 20 tests, including an
  explicit rejection for ephemeral machine-local worktree paths and a
  managed-governance policy-context boundary.
- Added LUM-0187 / issue #247 so hosted verification is rerun after the current
  billing/spending block is restored.

### Live transcription and all-vendor stability

- Speechmatics and ElevenLabs now use the shared bounded uplink policy even when
  explicit skip-to-live is disabled.
- Every live adapter is constrained by a 4-second recovery cap and producer-side
  10-second hard ceiling; shed, drained-but-unflushed, and terminally retained
  audio are recorded with typed loss instead of disappearing silently.
- Speechmatics, ElevenLabs, Soniox, and relay connect/config/write/finalization
  awaits are bounded and stop-aware. A receive-first cancellation cannot erase
  already-drained PCM because the pending counter lives outside the send future.
- Speechmatics Stop drains tail audio, sends `EndOfStream`, and then waits a
  bounded interval for `EndOfTranscript`; sender errors cancel silent receivers
  immediately.
- Relay Stop before upstream `ready` is prompt and typed. A post-connect failure
  never retries the consumed single-use ticket.
- Managed Soniox and ElevenLabs credential re-grant can release the streamer on
  Stop without waiting for the cloud client's full request timeout.
- Soniox real-socket harnesses were rebuilt around the production 10-second
  ceiling. They verify faster-than-realtime catch-up, distinguish runtime
  starvation from returned socket backpressure, and prove a peer that wedges
  before Stop releases the streamer slot inside the declared bound.
- API session-token call logging now uses `stt.live_session` and attributes the
  routed vendor channel instead of labelling every live session as
  Speechmatics.

### Speaker identity and biometric privacy

- Speechmatics speaker identifiers are sent only for the explicitly consented
  self-profile returned by `voiceprint_egress_scope`; no scope fails closed and
  third-party profiles are excluded.
- Public embedding and segmentation models are checksum-pinned on both cached
  and download/extract paths.
- Broken mutable JFK fixture references were replaced with committed
  hash-verified LibriSpeech excerpts.
- The machine speaker gate passes on the 20-reader LibriSpeech fixture and the
  authoritative AMI ES2004a 720–840 s window.

### Transcript privacy

- Legacy transcript-body cloud sync is fail-closed because its gzip payload is
  not end-to-end sealed. Pull is disabled; queued body pushes are acknowledged
  locally as `suppressed_sensitive` so the rest of sync cannot wedge.
- This is containment, not completion. LUM-0160 stays In Progress until sealed
  cross-device format, key distribution, migration, conflict handling, and
  erasure are implemented and verified.

## Verification checkpoint: 2026-07-30

The clean replacement was checked from a fresh worktree, not from the
contaminated feature branch.

- `pnpm verify`: passed end to end.
  - agent-run contract: 30/30;
  - Biome: 708 files, no failures or warnings;
  - workspace TypeScript: 14/14 tasks;
  - Vitest: 211 files passed, one evaluation file explicitly skipped;
    1,782 tests passed and one skipped;
  - Rust format and Clippy with `-D warnings`: passed;
  - Rust nextest: 958/958 executed tests passed, 9 tests intentionally skipped;
    the longest adverse-uplink replay completed in about 25 seconds.
- `pnpm privacy:check && pnpm privacy:check:test`: guard clean, 20/20 tests.
- `pnpm tickets:issues`: all 185 tickets have issue linkage.
- `pnpm tickets:check`: no new unbacked status claims; 81 historical
  violations remain baselined.
- `pnpm rules:check`: all 25 rule entrypoints valid.
- `git diff --check`: clean.
- The synthetic speaker-display regression suite passed 6/6 during
  containment verification.
- `bash scripts/speaker-harness.sh`: passed.
  - generated 20-speaker LibriSpeech: pipeline B3-F1 0.980; zero-collar,
    overlap-aware DER 15.95% against the 20% maximum;
  - public AMI ES2004a 720–840 s: pipeline B3-F1 0.934; zero-collar,
    overlap-aware DER 32.78% against the 38% maximum.

Failures found and fixed during verification:

1. A mechanical Clippy rewrite made a valid recap `Assignment` fall through to
   the non-action validation arm. The validator now expresses the action-kind
   branch directly; all recap-outcome-ledger tests and the complete Rust suite
   pass.
2. The plaintext-permission observer could be stopped before its sampling
   thread received a scheduler slice, yielding a false empty observation. It
   now rendezvouses with the thread and samples the durable end state before
   stopping. All eight plaintext-exposure tests and the complete Rust suite
   pass.
3. The fail-closed transcript queue retained an immutable vector declaration
   for the disabled compatibility path. The binding is correctly mutable and a
   compile-time assertion pins body sync to disabled.
4. Three Soniox replay tests assumed an impossible 30–300 second ring after the
   10-second ceiling landed. The tests were repaired without bypassing the
   production bound; loopback socket windows and teardown are deterministic.
5. Fresh independent quality review found cancellation and terminal-accounting
   gaps after the first candidate. The successor adds real-loopback coverage:
   9/9 handle-level stop-wedge tests, four vendor zero-window send tests, a
   healthy Speechmatics finalization test, all-vendor no-upgrade cancellation,
   relay pre-ready Stop, and one-accept-only relay ticket handling. Focused
   vendor suites and the complete 957-test Rust run pass. Commit-scoped
   privacy, speaker, parity, and independent-review gates remain required on
   the successor immutable SHA.
6. Full verification then caught three new Clippy findings in receiver-drain
   conditions and two oversized send-loop signatures. The conditions were
   simplified, vendor send state was grouped into explicit context structs,
   and stricter all-target/all-feature Clippy plus the complete repository gate
   passed.
7. Exact-SHA privacy review found that this handoff still named its ephemeral
   implementation worktree. The path was replaced with branch-relative resume
   instructions and the privacy guard now rejects that path class.
8. Exact-SHA core review found that ElevenLabs could send all tail audio and
   then fail its final commit/flush without durably marking the transcript
   incomplete. Both failure points and the Stop error seam now emit stable
   incomplete-stream signals; a synthetic sink regression proves tail audio
   succeeds before final commit rejection.
9. Exact-SHA privacy review found that the first Plumbline compatibility fix
   exempted whole managed-governance directories from one provenance rule.
   The scanner now removes only the exact benign background-service sentence;
   negative assertions prove private-meeting provenance still fails in the
   workflow, Plumbline core and command files, and Cursor commands.

No real-vendor desktop/dashboard run was performed after constructing the
clean branch. Automated direct/relay/vendor-contract and fault-injection tests
are evidence, but they are not a substitute for the live all-vendor matrix
below. Do not claim Speechmatics, Soniox, or ElevenLabs live acceptance until
the same fixture versions have been run through each route and the evidence is
attached to the owning ticket.

## Test account and secrets

- Use the existing normal Lumen test account through the product's sign-in UI.
- Do not document the email address, user UUID, access token, refresh token,
  vendor key, or admin token.
- Keep credentials in the approved local secret store or ignored environment
  files.
- If authentication has expired, sign in through the UI. Do not add test-only
  authentication bypasses.
- The dashboard and desktop must use the same managed account when validating
  routing and entitlements.

## Start the dashboard and API

From the repository root:

```bash
pnpm dev:cloud
```

The command prints the actual local API and dashboard URLs. It also explains
whether Supabase authentication and real vendor credentials are available. Do
not edit or stop an owner process that is already running; first inspect the
terminal/process state and reuse it when safe.

Dashboard navigation:

1. Start the isolated development cloud stack and use its printed URLs. The
   2026-07-30 live leg used the repository's seeded local admin bearer through
   the normal local-dev dashboard session; no credential was added to source
   or this handoff. If that seed is unavailable, sign in through the normal
   product flow.
2. Open **Vendor routing**.
3. First verify the sidebar storage line matches the authenticated overview:
   `PostgreSQL store`, `Temporary in-memory store`, or an explicit unavailable
   state. Authentication identity must be shown separately.
4. Verify the four primary controls have distinct accessible names for Batch
   transcription, Live transcription, Recap, and Chat. Inspect the accessible
   tree, not only visible text.
5. Verify Speechmatics, Soniox, and ElevenLabs are active and advertise the
   capability being tested.
6. For an edit rehearsal, select an existing live fallback as primary. Confirm
   the former primary moves into that exact fallback position, preview the
   draft, then cancel. Read the policy back and prove cancellation made no
   write.
7. For a real test leg, select one vendor, preview, save, reload, and read the
   policy back. Record only vendor slug and policy version.
8. Craft negative requests through the local API test seam: duplicate
   capability, primary duplicated in fallback, repeated fallback, unknown
   canary, inactive vendor, capability mismatch, and stale version. Confirm
   409/422 behavior and byte-for-byte preservation of the prior policy.
9. At 375 px and 200% zoom, record the known LUM-0190 sidebar/content-width
   defect rather than treating the focused LUM-0188 control repair as a full
   responsive pass.
10. Open **API logs** and **Vendor ops** after the run to confirm the expected
   route and typed usage/degradation events without copying credentials or user
   identifiers.

## Start the desktop app

Use the debug desktop bundle:

```bash
pnpm --filter @lumen/desktop dev
```

If a desktop process is already running, do not kill or reconfigure it. Inspect
which build and data root it uses before deciding whether an isolated second
instance is safe.

Desktop navigation:

1. Sign in through the normal sign-in page.
2. Open **Settings → Transcription**.
3. For managed routing, confirm the next recording will use the dashboard
   vendor. For BYOK, enter the key only through the secret input.
4. Confirm **Capture system audio** is off for fixture replay.
5. Start a recording and confirm the recording window displays the intended
   vendor.
6. Observe live captions and speaker states in the Pulse/recording window.
7. Stop the session and wait for bounded finalization.
8. Open the saved session:
   - **Transcript** for text, speakers, corrections, and playback alignment;
   - **Recap** for template, decisions, actions, evidence, and empty states;
   - **Assistant** for grounded questions, safe abstention, and citations;
   - **Insights/Speakers** for terminal speaker-count consistency.

## Deterministic debug file-as-microphone replay

Do not play labelled audio through speakers or depend on a virtual macOS audio
device. The debug build has a production-pipeline replay seam in
`audio/mod.rs` and `audio/mic.rs`: it replaces only the microphone source with
a WAV paced in 10 ms real-time ticks, while preserving the real mixer, ring,
vendor route, transcript persistence, speaker engine, recap, and Assistant.
The seam cannot compile into a release build and activates only when all
isolation guards are present.

1. Start `pnpm dev:cloud` and use the API/dashboard URLs it prints.
2. The API process must have its server-only
   `LUMEN_DEV_LIVE_TEST_USER_ID` mapped to the existing local UUID-backed test
   account. Keep the value in the approved ignored secret environment.
3. Obtain the short-lived non-admin test bearer and matching test-user UUID
   through the existing local test-account setup. Never copy either value into
   a command history, ticket, screenshot, or this handoff.
4. Create a new disposable data root for each leg with `mktemp -d`; never reuse
   the normal Lumen data directory.
5. Launch the debug desktop from the same shell environment:

```bash
replay_data_root=$(mktemp -d /tmp/lumen-live-replay.XXXXXX)
LUMEN_TEST_REPLAY=1 \
LUMEN_TEST_DATA_DIR="$replay_data_root" \
LUMEN_TEST_API_TOKEN="<approved-local-secret>" \
LUMEN_TEST_API_USER_ID="<local-test-user-uuid>" \
LUMEN_TEST_API_URL="<dev-cloud-printed-api-url>" \
LUMEN_TEST_AUDIO_FILE="$PWD/fixtures/audio/librispeech/1089.wav" \
pnpm --filter @lumen/desktop dev
```

6. Keep **Capture system audio** off. Start recording normally; the Pulse
   window must show the route selected in the dashboard or BYOK setting.
7. Let the fixture finish, then Stop. Inspect only the disposable data root and
   product UI. Score against the registered truth; do not publish application
   meeting IDs.
8. Quit that debug instance before changing its replay environment. Use a new
   root for every vendor/route/fixture leg. Remove disposable roots only after
   scrubbed metrics and ticket evidence are durable.

On this Mac, AVFoundation currently exposes the built-in microphone and a USB
camera microphone but no virtual loopback input. That does not block this
procedure because the guarded file source bypasses `cpal` while still driving
the real downstream pipeline.

## Labelled audio locations

The canonical registry is
`docs/project/testing/labelled-audio-fixture-registry.md`.

Primary data:

- committed LibriSpeech speaker excerpts:
  `fixtures/audio/librispeech/`;
- authoritative AMI ES2004a audio and manual truth:
  fetched and checksum-verified into the evaluation cache by
  `scripts/speaker-harness.sh`;
- local generated LibriSpeech, FLEURS, AMI, and QMSum data:
  `.qa-fixtures/` (Git ignored);
- fetched evaluation cache:
  `${XDG_CACHE_HOME:-~/.cache}/lumen/eval/`;
- public model cache: `~/.lumen/models/`.

Never use private application recordings or databases as fixtures.

## Required vendor matrix

Run the same fixture version and scoring boundary through:

1. Speechmatics
2. Soniox
3. ElevenLabs

Exercise both managed routing and BYOK/direct routing where the ticket requires
both. Distinguish direct and relay evidence; do not claim one proves the other.

Minimum live-STT matrix:

- clean exact transcript;
- mild echo/noise;
- severe noise/dropout;
- Bengali Unicode;
- long natural meeting;
- reconnect during audio;
- Stop during/after backlog;
- empty/silent input;
- malformed or unavailable entitlement/vendor response.

## Speaker matrix

- one anonymous reader;
- three alternating readers;
- high-cardinality sequential readers;
- natural overlap/crosstalk;
- short backchannels;
- provisional-to-durable convergence;
- manual line correction;
- rename/merge correction;
- correction persistence after reload;
- no automatic demotion of manual or recognised identity;
- no public-corpus voice enrollment or cross-session matching.

Run the machine speaker gate:

```bash
bash scripts/speaker-harness.sh
```

## Recap and template matrix

For each eligible AMI/QMSum transcript and each supported recap template:

- required decision recall;
- action recall and owner correctness;
- unresolved alternatives remain unresolved;
- money, time, and named-entity fidelity;
- evidence timestamps land on source content;
- no transcript-unsupported section;
- no duplicate evidence or internal prompt hints;
- empty sections are omitted or honestly explained;
- truncation and provider errors remain typed and recoverable;
- repeat generation enough times to measure variance.

LUM-0140 owns the deterministic decision/action ledger and should resume only
after the clean branch baseline is established.

## Assistant matrix

- direct factual answer with valid citation;
- missing-evidence abstention;
- decision versus proposal;
- action owner and deadline;
- money/time/name spelling;
- topic absent from the transcript;
- off-topic redirect;
- identity/product-help question;
- prompt injection embedded in transcript text;
- long-meeting locate-then-answer;
- repeated asks and cleared-history behavior;
- truncated provider response;
- no internal diarization IDs or unsupported participant identities.

Record false answers and false refusals separately.

## Stability and UI/UX checks

- first-audio acknowledgement and first-caption latency;
- honest waiting copy after the expected caption window;
- no duplicate recording starts;
- reconnect resumes without consuming a second concurrency slot;
- Stop and app quit release the stream;
- empty sessions never show a false success state;
- recovery action is reachable and reports known failure reasons;
- keyboard, focus, VoiceOver, contrast, zoom, reduced motion, and narrow-window
  behavior;
- transcript rows remain readable without relying on colour alone;
- dashboard tables do not imply row clickability without a real action.

## Automated gates

During implementation:

```bash
pnpm --filter @lumen/desktop test
pnpm --filter @lumen/desktop typecheck
pnpm transcription:qa:test
pnpm tickets:issues
pnpm tickets:check
pnpm rules:check
git diff --check
```

Before a blocked-CI merge candidate:

```bash
pnpm ci:parity --commit <immutable-candidate-sha>
bash scripts/speaker-harness.sh
```

Local parity is not hosted CI. Paste its report, declared coverage gaps, the
speaker-harness result, independent review, owner authorization link, and the
hosted-rerun follow-up ticket into the PR if the repository's six-condition
fallback protocol is used.

## 2026-07-30 policy-integrity continuation (LUM-0189)

This continuation began from published commit
`62fd3f63818dc3694410d1c2bfe7cda51f8c46a0` on
`feat/phase1-app-hardening`. It implements the second routing-policy integrity
boundary without claiming the still-open circuit-breaker or all-vendor live
matrix.

### What changed

- Routing policy storage now has a server-owned scalar revision beside the raw
  JSON. Migration `0019_routing_policy_cas.sql` safely backfills integral legacy
  versions, bounds them to JavaScript's safe integer range, and adds the range
  constraint.
- Memory and PostgreSQL stores expose snapshot, initialize-if-absent, and
  atomic apply operations. PostgreSQL locks the singleton row, compares the
  expected revision, writes the policy and exact audit row in one transaction,
  and rolls both back if either write fails.
- The API validates every stored policy through one service. A malformed,
  registry-invalid, or revision-mismatched stored policy is authoritative but
  inactive: live transcription, batch transcription, recap, and Assistant
  execution fail closed instead of silently activating a fallback.
- Admin reads return a safe `valid`/`invalid` union. Invalid raw JSON is never
  echoed; the response contains bounded problems and a validated default
  replacement tied to the current revision.
- Preview and PUT require `{expectedVersion, mode, policy}`. The server owns the
  next version, timestamp, and actor. Stale writes return RFC 9457-style
  `application/problem+json` with stable code
  `routing_policy_version_conflict` and safe expected/current revisions.
- Normal updates cannot replace an invalid policy. Repair is an explicit,
  validated, version-bound, separately audited operation. Repair cannot be
  used when the current policy is valid.
- Preview, response, and audit now share the same complete semantic diff:
  route add/remove, primary, ordered fallbacks, ordered selectors, canary,
  enabled state, and failure threshold. Pricing side effects remain a separate
  vendor-move projection.
- Duplicate selectors are rejected after case-normalizing their match.
- The dashboard preserves the exact stale draft, clears stale preview, disables
  every editor control while a request is in flight, deliberately moves focus
  to the first conflict-recovery action, and exposes explicit `Reapply draft`
  and `Reload current—discard draft` actions. Reapply carries only intended
  primary destinations onto a fresh valid policy; a repair reapply preserves
  the full candidate and remains previewable when its difference is not a
  primary swap.
- Invalid policy is visibly labelled “invalid and inactive”; the operator must
  review, preview, and save the safe repair. Action groups wrap and a mounted
  polite live region reports editing, preview, conflict, reapply, reload, and
  save state.

### Automated verification for this unit

Focused checks passed before the repository-wide gate. A later independent
review found additional runtime and operator gaps; after repairing them, the
latest focused evidence is:

- API app, memory CAS, fake PostgreSQL, seeder, and guarded PostgreSQL
  integration files: 171 passed; four dedicated real-PostgreSQL cases skipped
  because this shell had neither `LUMEN_RUN_POSTGRES_INTEGRATION=1` nor a
  dedicated `LUMEN_TEST_DATABASE_URL`.
- Dashboard routing helper, SSR accessibility, and mounted interaction tests:
  24 passed. They cover request-time locking, exact-draft preview identity,
  real-browser-compatible conflict focus, update-draft reapply, both directions
  of valid/invalid state races, editable safe-repair rows, non-primary full
  repair-draft preservation, and focus restoration.
- AI-provider routing/registry tests: 47 passed.
- Shared-contracts, AI-provider, API, and dashboard typechecks passed.
- Touched-file Biome and `git diff --check` passed.

The post-review repairs also:

- make `/session/batch-token` obey the authoritative batch route and mint only
  for Speechmatics;
- reject disabled, invalid, or adapter-unavailable batch routes before either
  the batch adapter or language detector receives audio;
- reject every primary, fallback, selector, and canary vendor at preview/PUT
  when this API has no exact deployed adapter, even if the vendor product
  advertises the capability;
- remove AssemblyAI from the default Batch fallback until an exact Batch
  adapter exists, so every displayed failover is executable;
- reject selector kinds an execution path cannot evaluate, pass the selected
  desktop language to live token minting, and supply authenticated plan,
  language, region, and stable canary context wherever each accepted selector
  is resolved;
- omit the optional language field instead of serializing JSON `null` for
  auto-language initial grants and reconnects; byte-exact Rust tests cover
  auto, manual Bengali, and reconnect request bodies;
- resolve live and AI selectors/canaries with the authenticated user, plan,
  configured region, and stable user canary key;
- fail closed instead of invoking the AssemblyAI gateway for an alternate LLM
  vendor;
- pre-clone the entire in-memory CAS write before mutation and regression-test
  clone failure;
- stamp configured/default policy metadata with the server-owned empty-store
  revision;
- serialize first-install revision-column and range-constraint DDL across API
  replicas with transaction-scoped advisory locks, backfill legacy PostgreSQL
  revisions only when the scalar column is first installed, and retain a
  startup SQL-shape regression; and
- render invalid policy reasons and an honest “Inactive / repair required”
  status instead of “all healthy.”

The final documentation-inclusive repository gate passes: 30/30
agent-contract tests, Biome over 715 files, all 14 typecheck tasks, 1,869
Vitest tests with nine intentional skips, Rust format/Clippy, and 966/966
executed native tests with nine intentional skips. Dashboard production build
passes over 273 modules. Privacy and its 20 guard tests, 188-ticket issue/status
checks, all 25 rule entrypoints, and diff check pass. Plumbline reports zero
errors and one owner-config warning: `plumbline.config.json` does not declare
mechanical gates, so the repository-native gates above remain authoritative.

The guarded real-PostgreSQL file must be run only with a disposable database:

```bash
LUMEN_RUN_POSTGRES_INTEGRATION=1 \
LUMEN_TEST_DATABASE_URL='<dedicated-test-database>' \
pnpm --filter @lumen/api test -- --run \
  src/db/postgres-routing-policy.integration.test.ts
```

It refuses to run when the test URL equals `DATABASE_URL` or
`LUMEN_DATABASE_URL`, creates a random schema, verifies concurrent one-winner
CAS, stale JSON/audit preservation, audit-failure rollback, and initialization
races, then drops the schema.

### Live dashboard procedure and result

The owner's existing `pnpm dev:cloud` processes were reused and never killed or
reconfigured:

- dashboard: `http://127.0.0.1:1440/vendor-routing`;
- API: `http://127.0.0.1:8787`;
- local admin session: the dashboard's existing `tok-admin` development
  account;
- backing store: PostgreSQL, read from the visible dashboard status and API
  response.

Procedure:

1. Open two independent Chromium pages at `/vendor-routing`.
2. In both, activate `Edit routing`; both loaded policy v61.
3. In editor A, change Batch transcription from Speechmatics to AssemblyAI.
   In editor B, change it from Speechmatics to Soniox.
4. Preview A. The rendered preview reported two operational changes (primary
   and ordered fallback) plus the separate pricing warning.
5. Save A. The server committed v62.
6. Preview B. It received v61→v62 conflict, preserved the Soniox draft, removed
   any stale preview, and rendered both explicit recovery actions.
7. Activate `Reapply draft`. The select remained Soniox while the editor moved
   to the fresh base; the polite status required another preview.
8. Preview and save. The server committed v63.
9. Restore the original historical policy. The primary-only UI first returned
   Batch to Speechmatics; a version-bound API preview/save then restored the
   former AssemblyAI fallback. This non-primary-only change previewed as an
   ordered-fallback semantic diff and committed as v65.
10. The later exact-adapter review correctly made v65 inactive because its
    displayed AssemblyAI Batch fallback was not executable. Using the explicit
    repair contract, preview the safe adapter-ready replacement and save v66.
11. Headless real Chrome reloaded the live dashboard with no page errors:
    policy v66 was valid, `Edit routing` was available, Batch primary was
    Speechmatics with no displayed fallback, and Cancel restored focus to the
    edit-entry action. API readback matched: valid v66, no problems.

No malformed policy was written to the live development database. Invalid-policy
repair was exercised in isolated in-memory API tests; its real-PostgreSQL test
remains guarded pending a dedicated database. At 375 px, the pre-existing fixed
240 px dashboard navigation still leaves only about 135 px for main content;
LUM-0190 remains the responsive-shell owner and this slice does not claim that
defect is fixed.

The AssemblyAI/Soniox batch-primary saves above were diagnostic live exercises
performed before deployed-adapter readiness validation was added. The current
preview/PUT path rejects any unsupported Batch primary, fallback, selector, or
canary with a descriptive 422. The v66 repair removed the non-executable
AssemblyAI fallback rather than presenting a failover the runtime cannot honor.
Runtime still fails closed if an older or out-of-band policy names an
unsupported vendor anywhere in an enabled route.

### Exact runtime/data navigation for the next agent

- Start/reuse cloud runtime: `pnpm dev:cloud`; do not kill owner processes.
- Dashboard login in local development is already the `tok-admin` session.
  Confirm “PostgreSQL store” before any persistence exercise.
- Open Vendor ops → Vendor routing, or navigate directly to the URL above.
- The primary controls are labelled “Primary vendor for Batch transcription”,
  “Primary vendor for Live transcription”, “Primary vendor for Recap (LLM)”,
  and “Primary vendor for Chat (LLM)”.
- Public labelled audio remains under `fixtures/audio/`, `.qa-fixtures/`, and
  `${XDG_CACHE_HOME:-~/.cache}/lumen/eval/` as documented earlier in this file.
  This policy unit used no audio and no private meeting data.
- The next live-audio run must use the same fixture hashes across every vendor
  and distinguish managed relay from direct/BYOK evidence.

## Remaining ordered work

1. Publish the current LUM-0188/LUM-0189 successor:
   - run the final documentation-inclusive `pnpm verify`;
   - run privacy, ticket issue/status, rule, build, and diff guards;
   - obtain fresh frozen-tree privacy/security, core-quality, and process
     verdicts;
   - commit and run commit-scoped privacy plus detached CI parity;
   - push normally to `feat/phase1-app-hardening`, synchronize the retained
     recovery branch, and update PR #242 plus issues #249/#250;
   - do not claim hosted zero-step workflows passed and do not merge without
     the complete exception protocol.
2. Finish LUM-0189 after the now-implemented policy-integrity slice:
   - run the guarded CAS integration suite against a dedicated real PostgreSQL
     database and retain its disposable-schema evidence;
   - implement and test the advertised error threshold/circuit behavior;
   - complete positive, configuration-missing, provider-failure, returned-grant
     mismatch, Stop, reconnect, and attribution coverage for Speechmatics,
     Soniox, ElevenLabs, and relay, including real loopback order/no-egress
     evidence.
3. Implement LUM-0190:
   - replace the fixed narrow sidebar with a collapsible/overlay navigation
     model;
   - associate every shared label/help/error with its native control;
   - verify keyboard order, focus visibility, VoiceOver, reduced motion, 200%
     zoom, 320/375/768 px widths, long localized labels, loading/error states,
     and PostgreSQL/memory truth.
4. Finish the clean replacement review and publication:
   - commit each successor repair conventionally with sole owner authorship;
   - rerun `pnpm privacy:check`, ticket/rule guards, and `git diff --check`;
   - run independent privacy/security, core-quality, and process reviews
     against the exact immutable successor;
   - run `bash scripts/speaker-harness.sh`;
   - run `node scripts/ci-parity.mjs --commit <immutable-candidate-sha>`;
   - fast-forward both clean branches and update existing draft PR #242.
5. Confirm the final ticket and Project readback after publication. Issues
   #151, #186, #201, #246, and #247 must render their canonical branch tickets
   and Project statuses. #151 currently reads authoritative AMI / In Progress;
   re-render every ticket changed by the successor.
6. Keep unsafe and obsolete PRs #161, #240, and #248 closed without merge.
   Retain their supersession links to canonical PR #242 and LUM-0186.
7. Treat the exposed Git history as a separate incident:
   - do not assume branch deletion or force-push purges cached commits and PR
     refs;
   - prepare the exact affected refs and request GitHub Support sensitive-data
     removal using GitHub's documented process;
   - do not copy private strings into the support request or public issue.
8. Restore hosted Actions billing/spending capacity and rerun the replacement
   PR. If hosted CI still cannot start, follow every condition in
   `.rules/blocked-verification.mdc`: immutable local parity, independent
   review, explicit owner authorization in the PR/ticket discussion, declared
   coverage gaps, and a hosted-rerun follow-up ticket. Chat authorization by
   itself is not the recorded merge authorization that rule requires.
9. Land the clean baseline only after the preceding merge gates are satisfied.
10. Complete LUM-0160 before re-enabling transcript-body sync: versioned sealed
   envelope, cross-device key distribution and recovery, migration/conflict
   rules, remote erasure, honest Settings copy, and isolated canary tests.
11. Resume LUM-0140 and run the deterministic recap decision/action ledger
   against the eligible AMI/QMSum fixtures and every supported template.
12. Run the same-version live vendor matrix in this exact order:
   Speechmatics managed, Speechmatics direct, Soniox managed, Soniox direct,
   ElevenLabs managed, ElevenLabs direct. For every leg record fixture ID and
   hash, route/policy version, app build SHA, latency, WER/CER where labelled,
   speaker metrics where labelled, stop/reconnect outcome, recap result, and
   Assistant result. Store no credential, user identifier, or transcript text
   from non-public data.
13. For every vendor, repeat clean, mild-noise, severe-noise/dropout, Bengali,
   long-meeting, silence, reconnect, and stop-under-backlog cases. Compare
   direct and relay separately and open one ticket per independently shippable
   defect.
14. Complete speaker acceptance across one-, three-, and high-cardinality
    speakers; overlap; short backchannels; correction/rename/merge; reload;
    recognised-identity preservation; and cross-session privacy constraints.
15. Expand Assistant evaluation with supported-answer precision, false refusal,
    missing-evidence abstention, decision/proposal distinction, action
    owner/deadline, entity fidelity, prompt injection, long-context retrieval,
    truncation, and citation validity.
16. Run the desktop and dashboard as each documented persona: nontechnical
    first-time user, executive, recruiter, sales lead, engineer, accessibility
    user, multilingual user, privacy-sensitive user, and administrator. Record
    time-to-success, confusion, trust breaks, keyboard/VoiceOver/zoom behavior,
    recovery discoverability, and whether system state is honestly explained.
17. Keep every finding in its ticket, issue, Project item, and this scrubbed
    handoff. Never restore raw agent dumps or private application data to the
    repository.

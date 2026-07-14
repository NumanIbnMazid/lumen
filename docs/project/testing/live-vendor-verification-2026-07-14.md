# Live transcription and speaker verification — 2026-07-14

This runbook records how the production desktop flow was tested with labelled
audio, how vendor routing was changed, what passed, and what remains below the
release bar. It is deliberately reproducible and does not claim perfection
where the measured result failed.

## Test material

- **Primary native fixture:** VoxConverse `cqfmj.wav`, 114.944 s, 16 kHz mono,
  four expert-labelled speakers, with reference RTTM at
  `.loopdriver/fixtures/voxconverse/cqfmj.rttm`.
- **Secondary native fixture:** VoxConverse `fuzfh.wav`, 26.048 s, three
  speakers, English plus Spanish speech. It previously reproduced 5/3 phantom
  speakers and now settles at 3/3 after rolling acoustic backfill.
- **High-cardinality fixture:** the locally generated 20-reader LibriSpeech
  replay described in `labelled-audio-fixture-registry.md`. This is a sequential
  cardinality stress test, not a natural 20-person meeting.
- **Multilingual offline gates:** Bengali-3 and English-7 remain exact at 3/3
  and 7/7. The native vendor A/B below uses `cqfmj` so both vendors receive the
  exact same hard overlap/brief-speaker input.

Third-party audio remains ignored by Git. Provenance and licensing decisions
are recorded in the fixture registry and the linked research reports.

## Native procedure

1. Start the cloud stack with `pnpm dev:cloud`; verify API `:8787` and dashboard
   `:1440` are reachable.
2. In dashboard vendor routing, set `stt.live` to the vendor under test. Confirm
   the policy through `GET /admin/routing-policy`.
3. Build the debug macOS bundle:
   `cd apps/desktop && pnpm exec tauri build --debug --bundles app`.
4. Launch one app process with
   `LUMEN_TEST_AUDIO_FILE="$PWD/.loopdriver/fixtures/voxconverse/cqfmj.wav"`.
   The dev-only file-as-microphone path streams at realtime pace and produces no
   audible system output. Keep Capture system audio off.
5. Use the real desktop Start/Stop controls. Observe Pulse at speaker/final
   boundaries, especially whether committed rows move, disappear, duplicate,
   or leave blank containers.
6. After Stop, query `~/.lumen/lumen.db`: compare distinct persisted speakers
   with the RTTM truth and compute final-arrival lag as
   `(segment.created_at - meeting.created_at - segment.end_ms) / 1000`.
7. Switch the dashboard route and repeat with the same fixture and build.
8. Restore the default route after paid-vendor testing.

## Results

| Route/build | Session | Final-arrival mean / max | Confirmed speakers | UI result |
|---|---|---:|---:|---|
| Speechmatics baseline | `49d46af4-5bcf-4552-be69-439c8319ac4f` | 3.15 / 4.53 s | 2/4 | Ordered, but final latency and brief-speaker recall failed. |
| Soniox voice-agent endpoint preset | `b4bc3cac-c2df-4660-aaee-73e0f5446c8f` | 3.13 / 6.10 s | 2/4 | 15 sub-800 ms finals; permanent one-word/adjacent Identifying rows failed UX. |
| Soniox meeting policy, endpointing off | `51883568-0b73-4f0f-b3d9-3b8f6b79f254` | 6.18 / 7.03 s | 2/4 | Zero sub-800 ms finals and coherent sentences; stable-final latency worsened. |
| Soniox rebuilt append-only UI | `c9442a96-716b-4edf-a6f2-861caed4397d` | bounded near the meeting-policy run | 2/4 | Previously disappearing committed row remained; no permanent one-word churn. |
| Speechmatics rebuilt append-only UI | `35fc189e-5416-460c-9657-11e5486bb040` | 2.96 / 4.13 s | 2/4 | 167 word finals; rows stayed fixed across transitions; blank suffix tail removed. |
| Speechmatics bounded-turn UI | `2a384e23-f671-422f-b9db-431c48d18134` | 2.42 / 3.56 s | 2/4 | 226 word finals; punctuation fragments collapsed into readable speaker-turn blocks. Provisional-final and stale-echo transitions were reproduced and regression-locked. |
| Speechmatics owner-video regression | `5e7ae813-0417-4e76-96f0-d4e39b7c3726` | 3.19 / 3.87 s | 4/4 working labels | Second entrant rendered Speaker 2, no historical Identifying rows, saved view collapsed null fragments. |
| Soniox owner-video stalled baseline | `28e5bf3d-8c58-4b96-bc1e-8a4a91ced05d` | 58.68 / 110.57 s | 2/4 before cutoff | Relay sent 54.1/153.3 s and discarded 97.2 s; persisted audio stopped at 43.9 s. |
| Soniox deadline relay | `96584ecf-ef38-49b4-bf34-cc243734ebd7` | 5.92 / 7.32 s | 5 raw before final startup guard | All 134.7 s delivered; steady queue 0.02–0.10 s, only 0.62 s cold-start drop. |
| Soniox TLS-jitter full soak | `1bf3af2c-3020-4af9-8c3b-92a833b4988a` | 6.17 / 9.46 s | 4 reference voices + one 2.7 s raw warm-up split | Full 135 s replay delivered; queue 0–0.10 s, wire 0 s, startup drop fixed at 0.88 s under dashboard polling. |
| Soniox rebuilt startup-guard smoke | `54e9d897-1fa2-4773-a28c-6f7256971489` | 5.94 / 6.32 s | 1/1 through 00:40 | Live rendered one continuous Speaker 1; save persisted one person. Overlapping windows on the same startup turn no longer confirm a phantom. |
| Soniox final precision-gate replay | `e7bd1b07-dbaf-48c7-beb8-f0e8857ff47e` | 6.06 / 7.30 s | **3/3** | Same 26.048 s multilingual labelled fixture; 15 segments, zero unresolved, stable three-speaker rail. |
| Speechmatics current-model replay | `23bc2440-ff2b-42b0-9441-2248357c6656` | 2.84 / 4.23 s | **3/3** | Same fixture through real Start/Stop; 40 word finals. One contiguous 520 ms stop-tail arrived after the final acoustic window and drove the stop-time adjacency regression/fix. |
| Speechmatics final rebuilt acceptance | `5bac26fa-9239-4f65-b5f2-1391b8f6e2c7` | 2.67 / 4.11 s | **3/3** | 42 word finals, zero unresolved. Pulse rendered three stable speaker-turn rows; current `model` handshake returned no `invalid_model`/`invalid_config`. |

The final dashboard state is Speechmatics primary with Soniox fallback, routing
policy v35. Local and signed managed configuration both select `standard`.
Speechmatics StartRecognition now uses the current `model: "standard"` field
(regression-tested) instead of deprecated `operating_point`.

## Product decisions and release gates

- Final transcript history is append-only. Only one bottom tail may mutate, and
  it shows only words not already committed.
- Speechmatics word finals are a transport granularity, not a UI row model.
  Live rows are bounded speaker turns: confirmed speaker change, a real pause
  over 1.5 s, or a 360-character safety break. A trailing provisional final is
  kept in the current visual lane until attribution is confirmed.
- Native acceptance after the null-speaker-final fix: the same fixture held two
  stable confirmed rows at 00:58 (no temporary `Identifying…` line) and created
  its next row at 01:17 only for a real pause, already labelled QA Speaker Y.
- A provisional startup hypothesis displays as `Identifying…` and does not
  reserve `Speaker 1`, enter speaker counts, or invent a persistent identity.
- At Stop, a still-unassigned fragment contiguous within 750 ms of one resolved
  neighbour inherits that speaker. A fragment between two different speakers or
  across a real pause remains ambiguous; Lumen does not guess across a boundary.
- Soniox meeting mode keeps endpoint detection off because the aggressive
  voice-agent preset visibly fragments sentences and sacrifices diarization
  context. Realtime reading uses partials; stable finals remain a measured gap.
- The current four-speaker hard fixture is **not a speaker-accuracy pass** for
  either vendor: both miss two brief/overlapped speakers. Do not lower clustering
  thresholds merely to reach four; earlier experiments reintroduced phantom
  speakers. Release requires precision-gated overlap/change-point evidence that
  keeps `fuzfh` at 3/3 and brings `cqfmj` to 4/4.
- Current target gates are: no growing transport backlog; P95 partial age at or
  below 1.5 s; P95 stable-final age at or below 3 s; zero committed-row movement;
  exact supported-fixture speaker count; and preserved cross-session voice-name
  recognition independent of vendor.

Related evidence: `docs/research/live-transcription-speaker-experience-2026-07-14.md`,
`docs/project/research/realtime-stt-vendor-and-labelled-corpus-research-2026-07-14.md`,
LUM-0090, LUM-0098, LUM-0101, and LUM-0103.

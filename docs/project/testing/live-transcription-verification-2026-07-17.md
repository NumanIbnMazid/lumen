# Live transcription and speaker verification — 2026-07-17

**Status: In progress; not a release pass.** This run records reproducible,
real-time desktop-vendor evidence after the speaker-budget and worker-drain
repairs. It deliberately keeps negative results visible rather than converting
them into a product claim.

## Test method

1. Download the public CC BY 4.0 LibriSpeech `test-clean` corpus from OpenSLR
   SLR12 and retain the ignored local manifest described in
   `labelled-audio-fixture-registry.md`.
2. Generate 20 distinct reader turns, eight seconds each, into a 16 kHz mono,
   160 second WAV. The same construction supplies the first 15 turns (120 s)
   for Soniox because its real-time product limit is 15 speakers.
3. Start the debug desktop app with `LUMEN_TEST_AUDIO_FILE` set. The dev-only
   file-as-mic path feeds the normal mixer at wall-clock pace; it does not play
   audio through the speakers. Disable system-audio capture for every replay.
4. Change only the dashboard routing policy between runs, record through the
   desktop UI, inspect Pulse during the run, then inspect the saved SQLite
   transcript and acoustic telemetry after stopping.

The controlled configuration at the first replay was: local acoustic identity,
20 maximum speakers, 0.45 acoustic match threshold, `standard` Speechmatics
accuracy, `speed` transcript latency, and a 4,000 ms local-context advance.
The signed cache confirms those values; the client was not silently requesting
Speechmatics enhanced mode.

## Evidence

| Route | Fixture | Speaker result | Caption / transport observation | Verdict |
|---|---:|---:|---|---|
| Speechmatics direct | 20 readers / 160 s | 17 durable people; 8 tail fragments unassigned | initial 1.82 s uplink ring drop; first final about 2.2 s behind | Improved from the prior 8-person cap, but **fails** 20/20 recall |
| Soniox managed relay | 15 readers / 120 s | 13 durable people; 2 tail fragments (3.66 s) unassigned | steady final arrival 5.4–7.7 s; telemetry attributes roughly 4.1 s to vendor finality | **Fails** realtime and 15/15 recall |
| Soniox managed relay (short repeat, session `1987e6e3…`) | first 34 s of the same labelled 15-reader fixture | exactly 2 durable local speakers for the first two reader turns; 16 rows, no unresolved row and no excess speaker | first cold connection deliberately discarded 0.8 s; thereafter queue 0.8→0.2 s, vendor transport 0.2–0.4 s, and stable finals remained 5.6–6.8 s behind | Confirms clean short-turn precision, but **fails** no-loss startup and realtime-final acceptance |
| Speechmatics direct (threshold experiment, session `54449ee2…`) | 20 readers / 160 s | 16 durable people; 4 rows unresolved; no excess identity in Pulse | A temporary 0.60 acoustic floor was tested because offline exact-audio clustering reaches 15/15 at that value. It regressed the prior 17/20 live result, so the override was removed and the dashboard remains at 0.45. | **Rejected** — do not tune the default from offline count alone |
| Soniox managed relay (readiness handoff, session `9a12ffcc…`, routing v46) | 15 readers / 120 s | 13 durable people; 1 tiny final fragment unresolved; 60 rows through 120.18 s; no excess identity | explicit `ready` after upstream config, bounded 4 s desktop retention, 1.2× paced release, and post-stop receive drain held queue at 0.0–0.1 s with **0.0 s dropped**. Stable-final arrival remained about 4.8–6.7 s behind because Soniox retained ~4.1 s provisional finality. | **Transport pass; speaker-recall/finality still fail** |
| Speechmatics direct (fresh isolated replay) | 20 readers / 160 s | 16 durable local people; one 560 ms unattributed gap; no imported voice profiles and no phantom excess | a 2.7 s cold uplink trim preceded a broad first final covering 0–13.2 s; direct final arrival thereafter was about 2.0 s | **Fail, diagnostic accepted** — under-recall is real, and the late first final crosses the 8 s handoff |
| Harness entitlement + isolation preflight | 20-reader fixture armed, then completed by the isolated Speechmatics row above | corrected UUID-backed replay principal returned an active local test-plan entitlement; the debug bundle opened a fresh temporary replay DB | debug mode bypasses persisted-auth/keychain reads, writes, and deletes, redirects settings/recordings/cache/outbox to `LUMEN_TEST_DATA_DIR`, disables cloud-library pull/push, and requires `LUMEN_TEST_API_URL` to avoid a checkout `.env` cloud address | **Harness security pass; clean replay complete** |

### 2026-07-18 rerun note — rejected before scoring

An attempted Soniox → Speechmatics native rerun used a replay root with prior
sessions and a persisted enrolled voice profile. The local engine recognized a
fixture voice against that profile, so neither resulting speaker count is
valid labelled evidence. The visible run still reproduced unacceptable live
symptoms (Soniox began captions at 00:16 and left `Identifying…` rows; the
Speechmatics view batched 20–30 s spans), but the counts are explicitly
discarded. Every subsequent replay must create a **new empty**
`LUMEN_TEST_DATA_DIR` and prove zero meetings, voice profiles, and identifiers
before recording.

Both routes avoided a new excess-speaker cascade in these clean sequential
fixtures. That is a precision improvement, not proof that noisy overlapping
meetings are solved.

The Soniox short repeat also rules out a safe "make the initial queue larger"
shortcut. Earlier five-second cold retention caused a hidden WebSocket burst and
later runaway lag. The replacement must coordinate readiness and paced capture
at the desktop/relay boundary, with a deterministic no-loss cold-start test;
it must not trade the first 0.8 s of speech for a multi-second stale backlog.

## Cadence tuning result

The dashboard control is exposed in global and plan technical profiles with
help text, validation (2,000–8,000 ms), and a global **Use plan defaults**
reset. A controlled same-fixture A/B tested a 2,000 ms advance against the
prior 4,000 ms value. It retained **16/20** labelled Speechmatics readers,
versus **17/20** at 4,000 ms, while adding work. The default and local dashboard
value are therefore **4,000 ms**. This negative result is retained so the next
change starts from evidence rather than repeatedly retuning cadence.

This is an evidence-backed cadence change, not an acoustic threshold reduction:
reducing the 0.45 match threshold would superficially lower counts by merging
distinct people, exactly the failure this work must avoid.

## Remaining release blockers

- Repeat the labelled replay after the new audio-clock scheduler. It now sends
  4/8/12 s acoustic contexts before a late 13.2 s provider final, rather than
  letting that final be the first local observation.
- Trace and remove the remaining Soniox finality delay, while rendering stable
  partials as the immediate caption path. Do not trade diarization quality for
  endpointing without a labelled A/B result.
- Add an exact long-running stall/recovery relay regression; the present run
  measures healthy steady state only.
- Run the existing 4-speaker overlapping VoxConverse fixture and a multilingual
  labelled fixture after the cardinality gate passes.
- Run the native 20-reader replay after the scheduler change. The replay
  principal and data root are isolated and must never access a human session or
  local state.

## Safety and scope

No vendor key is placed in the desktop app, and no fixture audio is committed
to Git. The local file-as-mic hook is debug-only. The tests above ran on macOS;
the shared Rust and TypeScript paths are subject to automated cross-platform
build/test coverage, but this document does not claim physical Windows or Linux
desktop execution.

## Update 2026-07-19 — repaired configuration and current vendor acceptance

This rerun used a fresh isolated replay root and the first 15 eight-second
LibriSpeech reader turns (`nspk15.wav`, 120 s, 15 labelled speakers). The
file-as-mic source fed the real desktop mixer at wall-clock pace with Capture
system audio disabled; nothing was played through system output.

Two production defects were repaired before scoring. Desktop did not mirror
the API's signed `sonioxEndpointing` field, so re-serializing the envelope
invalidated its signature and silently retained stale acoustic controls. It
now preserves that field and refreshes verified config before creating the
recording speaker engine. Separately, Soniox rejects endpoint-tuning fields
when endpoint detection is disabled; the relay now sends them only for an
enabled endpointing session. The dashboard default is the provider's
low-latency endpointing policy (level 2, sensitivity 0.3, maximum delay 1500
ms); the disabled policy remains a tested, valid operator choice.

| Vendor route | Desktop session | Controlled result | UI and configuration result |
|---|---|---|---|
| Speechmatics direct | `682d92ec-bf19-4284-99c1-1fb39c188878` | **15/15** persisted speakers, 248 final segments through 120.44 s | Pulse showed chronological labelled turns without an extra speaker or visible identifying row. The signed config was standard accuracy, speed latency, local identity, 0.55 acoustic threshold, and 4 s local contexts. |
| Soniox managed relay | `6db8dbd0-a90c-4d1a-a349-a8f380847e94` | **15/15** persisted speakers, 32 final segments through 119.88 s, zero unattributed final segments | Pulse and saved Transcript both rendered 15 stable conversation lines and 15 chips. A five-second relay probe saw first partial at 2.17 s and first stable final at 6.31 s, with zero errors. |

The normal routing policy was restored after testing: **Speechmatics primary,
Soniox fallback**. All temporary test sessions were explicitly closed. This is
strong controlled regression evidence for clean sequential high-cardinality
speech; it is not a 100% claim for arbitrary overlapping or noisy meetings.

# W11 — live end-to-end recovery + `auto` language proof (qa-live-tester, session 6, 2026-07-29)

Continues session 5's W9 (`docs/project/handoffs/session5/W9-live-e2e.md`), which died
mid-run right after stopping its QA API to manufacture a zero-transcript session.

Three criteria to close, all in the **running Tauri app against the real Speechmatics API**:

1. **LUM-0153** — managed batch submit sent `config` as a *file part* instead of a form
   field → vendor 422/602 on every managed batch submit. Fix in
   `apps/api/src/providers/batch.ts`. Prove a real job is **accepted by Speechmatics**.
2. **LUM-0151** — a zero-transcript session recovers real text via the
   "Transcribe from saved audio" affordance.
3. **LUM-0158** — `auto` language detection reaches the vendor instead of being collapsed
   into the recap output language. Fix in `apps/api/src/app.ts`. Prove from the
   **captured outbound request** what language value the vendor actually received.

Evidence tier required: running app, driven as a user, window-id screenshots, real vendor.
Unit tests do not close any of these.

---

## 0. Baseline — taken 2026-07-29 08:09:13

| check | value at start |
|---|---|
| `~/.lumen/lumen.db` mtime / size | `Jul 28 22:33` / `66162688` (matches the mandated baseline) |
| `find ~/.lumen/tmp -type f \| wc -l` | **126** |
| listeners on 8787 / 8799 | **none** |
| listener on 8788 | `node` PID 40611 — **not mine, left alone** |
| my QA API port | **8801** (fresh) |

Binary `apps/desktop/src-tauri/target/debug/lumen`: mtime **Jul 29 05:08**, 112,137,480 bytes.
`find apps/desktop/src-tauri/src apps/desktop/src -newermt '2026-07-29 05:08:00'` → **0 files**.
No Rust source has changed since W9's build, so **no rebuild** — which also means the
QA-only `LUMEN_ENTITLEMENT_PUBLIC_KEY` baked into that debug binary by W9 is **unchanged**
(neither re-introduced nor removed by me). The owner-facing note from W9 still stands.

`apps/api/src/{app.ts,providers/batch.ts}` are TypeScript run by `tsx` at launch, so the
QA API picks up today's fixes with no build step.

## 1. Harness

Reusing W9's, port changed 8799 → 8801. Scripts live in `<scratch>/w11/`.

(appended as the run proceeds — see below)
- **QA API** `<scratch>/w11/start-api.sh` — port **8801**, `store=memory` (no `DATABASE_URL`,
  so the owner's control plane is untouched), real `LUMEN_SPEECHMATICS_API_KEY` read
  programmatically from the repo `.env` and **never printed** — only
  `speechmatics key present: yes (len 32)`. Health:
  `{"store":"ok","signing":"configured","speechmatics":"configured","assemblyai":"configured"}`.
  My PID: **93137** (validated via `lsof -nP -iTCP:8801 -sTCP:LISTEN`).
- **QA app** `<scratch>/w11/run-app.sh` — `LUMEN_TEST_DATA_DIR=<scratch>/w11/qa-root` (fresh),
  `LUMEN_TEST_AUDIO_FILE=<scratch>/w9/mic-12s.wav` (12.0 s, 16 kHz mono — batch is billed).
- **Outbound-request interceptor** `<scratch>/w11/intercept.mjs`, preloaded with
  `NODE_OPTIONS=--import`. It wraps `globalThis.fetch`, and for any
  `*.asr.api.speechmatics.com` call records the URL, each multipart part's name and whether
  it is a `FIELD` or a `FILE` part, the `config` value, the first 4 KB of the real multipart
  wire bytes, and the vendor's response status/body. It never records the Authorization
  header. Log: `<scratch>/w11/vendor-requests.jsonl`. This is what makes criterion 3
  provable from the wire rather than from a unit test.
- The Vite dev server on **1420** (PID 75613) is pre-existing and serves the debug binary's
  webview. Left running, not mine. The node on **8788** (PID 40611) was left alone.

### The LUM-0158 discriminator I chose
`post_meeting.rs:634-650` sends `language = settings.transcription_language` and
`fallbackLanguage = settings.summary_output_language`. So I seeded the QA root's
`config.json` with:

| setting | value | why |
|---|---|---|
| `transcriptionLanguage` | `auto` | the user's STT setting under test |
| `summaryOutputLanguage` | `bn` (Bengali) | becomes `fallbackLanguage` — the value LUM-0158 was wrongly substituting |
| `postMeetingBatchEnabled` | `false` | so no automatic batch pass masks the manual recovery button |

This makes the two outcomes **user-visibly different on English audio**, not just different
on the wire:
- **bug present** → vendor receives `bn`, English audio comes back as Bengali nonsense
  (and `default_language: bn` is a hard 400 for language identification).
- **fix present** → vendor receives `auto`, runs its own identification, returns correct English.

## 2. Manufacturing the zero-transcript session — DONE

W9's lever (`LUMEN_RELAY_WSS_URL` at a dead port) **does not work** and that is worth
recording: the desktop does not reach the vendor through the relay for this path. It calls
`POST /session/token` on the API and then connects to Speechmatics **directly**, so W9's
"dead relay" session still produced 26 live segments. Correct lever: **stop the QA API**,
which makes `/session/token` fail so live captions never start, while the local recorder
keeps writing audio to disk.

Sequence actually performed:
1. Validated the PID on 8801 read-only (`lsof -t` → `93137`, matched my recorded PID), then
   `kill -9 93137`. `/health` unreachable afterwards. Only ever that one exact PID.
2. Pressed **Record** in the running app. Sidebar showed `Recording · 00:06` and
   **`Vendor: Unknown`** — the live vendor never resolved. `shots/04-recording.png`.
3. The Pulse window (`shots/07-pulse.png`) showed the honest capture-progress line:
   *"Listening… Sound is coming through. Captions are still on the way."* — audio captured,
   captions never arriving. That is the LUM-0152 wording behaving correctly under a real fault.
4. Stopped from the Pulse window's stop button.

Result in the isolated DB:

| field | value |
|---|---|
| meeting | `190f9ff6-012a-4897-bbea-9b3890339abf`, title `Session-260729-0216-CERY` |
| status | `done` |
| `declared_language` | **`auto`** |
| `detected_language` | *(empty)* |
| `select count(*) from transcript_segment` | **0** |
| recording | `.../w11/qa-root/recordings/190f9ff6-…/1785291404.wav.enc`, 8,791,752 bytes |

### ⚠ Harness trap, repeat of W9's, cost me ~75 s of billed audio
The sidebar `Recording · mm:ss` pill is **not** a stop control — clicking it is a silent
no-op, exactly the failure W9 hit. The stop button lives in a **separate window**,
`name="Lumen Recording"` (id 4433, 380×168 at x=566,y=223), as the red square at PNG
(719,205) of a window-id capture. `winlist`/`winbounds` show both windows; capture and click
the Pulse window by its own name. Because of this the clip is **91.6 s**, not the ~15 s I
intended. Cost is still trivial (~1.5 min of batch), but the next agent should find the
Pulse window *before* pressing Record.

## 3. RESULT — all three criteria PASSED

One real Speechmatics batch job, submitted by the running app when a user pressed
**"Transcribe from saved audio"**. Job id `xsffs87a97`, region `eu1`, `duration: 91` s.

### Criterion 1 — LUM-0153, `config` as a form field: **PASSED**
Captured outbound submit (`<scratch>/w11/vendor-requests.jsonl`):

```
POST https://eu1.asr.api.speechmatics.com/v2/jobs
  FIELD config     = {"type":"transcription","transcription_config":{...},"language_identification_config":{...}}
  FILE  data_file    filename=session.wav mime=audio/wav bytes=8791724
```

Multipart framing actually emitted:

```
Content-Disposition: form-data; name="config"          <- NO filename= : a plain field
...
Content-Disposition: form-data; name="data_file"; filename="session.wav"
Content-Type: audio/wav
```

**Vendor response: `201 {"id":"xsffs87a97"}`** — a real job accepted by the real
Speechmatics API, not the old `422 {"code":602,"message":"config in formData is required"}`.
Screenshot `shots/18-transcript-tab.png`.

### Criterion 2 — LUM-0151, a zero-transcript session recovers text: **PASSED**
The session had **0** segments before the press. After it:
`select count(*) from transcript_segment` = **1**, containing real text:

> "And um , uh , the anti abuse stage , which only currently has one group which is called
> anti abuse . Uh , I think at some point there are plans to split anti abuse into two groups ."

Visible in the running app on the Transcript tab, attributed to `Speaker 1`, header now
showing `SPEAKERS 1` and `1 line` — `shots/18-transcript-tab.png`.
The recap then generated from it on its own (`shots/17-recovered-recap.png`).

### Criterion 3 — LUM-0158, `auto` reaches the vendor: **PASSED**
User's setting was `auto`; the recap output language (which becomes `fallbackLanguage`) was
`bn`. What the vendor actually received, from the captured outbound request:

```json
{"type":"transcription",
 "transcription_config":{"language":"auto","operating_point":"standard","diarization":"speaker"},
 "language_identification_config":{"low_confidence_action":"allow"}}
```

`language` is **`auto`**, not `bn`. No `default_language` field (which is what 400s for
Bengali). Three independent confirmations:

1. The outbound wire bytes above.
2. **Speechmatics echoed the config back** on `GET /v2/jobs/xsffs87a97`:
   `"transcription_config":{"diarization":"speaker","language":"auto","operating_point":"standard"}`
   — the vendor's own record of what it was asked for.
3. The vendor then ran its **own** identification and reported the result in the transcript
   metadata: `"language_pack_info":{"language_description":"English"}`,
   `"transcription_config":{"language":"en"}`, and per-word `"language":"en"`.

**The user-visible proof** (`shots/18-transcript-tab.png`) is the strongest single artifact of
this run: the **transcript is correct English** while the **session title and recap render in
Bengali** (`অ্যান্টি-অ্যাবিউজ স্টেজ বিভাজনের পরিকল্পনা`). Transcription language and recap
output language are now properly decoupled. Under the LUM-0158 bug the vendor would have been
handed `bn` and this English audio would have come back as Bengali.

### One-line note for the orchestrator (LUM-0152 list pill)
**Correct.** The list row rendered the amber **"No transcript"** pill, not green `Done`
(`shots/10-list-pill-crop3.png`). Launched via `<scratch>/w11/run-app.sh` against the
pre-existing Vite dev server on 1420, and I pressed **Cmd+R** to reload the webview *after*
your 08:15 edit, so this was the current bundle, not a stale one.

## 4. Isolation + owner-data verification

| check | baseline 08:09 | after the full run |
|---|---|---|
| `~/.lumen/lumen.db` mtime / size | `Jul 28 22:33` / `66162688` | **`Jul 28 22:33` / `66162688` — untouched** |
| `find ~/.lumen/tmp -type f \| wc -l` | 126 | **126** |
| newest file in `~/.lumen/tmp` | — | `04:50:27` (predates my run) |
| newest entry in `~/.lumen/recordings` | — | `Jul 28 20:45` (predates my run) |

**The decrypted plaintext went where it should.** The recovery decrypted 8,791,724 bytes to
`<scratch>/w11/qa-root/tmp/190f9ff6-…_c8f17d9c-….wav` — inside the isolated QA root, not
`~/.lumen/tmp`. The `crypto/mod.rs:731` fix holds **at runtime**, confirmed empirically, not
from the diff. My app run touched nothing of the owner's.

### ⚠ NEW FINDING — `cargo test` runs against the owner's REAL `~/.lumen`
`find ~/.lumen -newermt '08:09'` returned two entries: the **directories**
`~/.lumen/tmp` and `~/.lumen/recordings`. A directory's mtime only moves when an entry is
added or removed, so something was creating and deleting inside the owner's real data root.
It was **not my app**. Evidence:

- Both directories carried mtime `08:26:31`, then `08:27:27`, while no file inside either was
  newer than `04:50:27`. Counts stayed at 126, so whatever it is cleans up after itself.
- A Rust **test binary** `target/debug/deps/lumen-acbfdc78767fee3e` (PID 52204, another
  agent's concurrent `cargo test`) started at **08:27:26** — one second before the
  `08:27:27` stamp. A controlled re-measure (`stat`, sleep 8, `stat`, no `find` traversal)
  held steady at `08:27:27`, so the churn tracks test-binary starts, not my polling.

Mechanism, from `runtime_paths.rs:44-56`: `lumen_data_dir()` redirects **only** when the full
replay quartet is set — `LUMEN_TEST_REPLAY`, `LUMEN_TEST_DATA_DIR`, `LUMEN_TEST_API_TOKEN`,
`LUMEN_TEST_API_USER_ID`. A bare `cargo test` sets none of them, so it falls through to
`normal_lumen_data_dir()` = the owner's real `~/.lumen`. Any test exercising code that touches
`tmp/` or `recordings/` operates on the owner's real directories. Nothing was lost this time,
but this is the same hazard class as the original `decrypt_to_temp` bug, one layer over.
Worth its own ticket: make `lumen_data_dir()` fail closed under `cfg(test)`.

## 5. Product defects observed (not blocking the three criteria)

1. **A live-vendor connection failure is misreported as `no_speech_detected`.** The app knew
   the truth — `app.log`:
   `[recording] Speechmatics kick-off failed: session token request failed: error sending request for url (…/session/token)`
   — but `capture-failures.json` recorded `{"code":"no_speech_detected"}` and the Recap tab
   told the user *"Lumen processed the audio and found nothing it could transcribe. If you
   expected words here, check that the right microphone and system audio were captured."*
   Both halves are false: Lumen never processed the audio, and the microphone was fine — the
   Pulse window had been showing *"Sound is coming through"* the entire recording. It sends
   the user to debug the wrong thing. The correct wording already exists in the product and
   appeared later on the same screen (*"The transcription service could not be reached"*), so
   this is a **classifier** bug in the live path, not missing copy. `shots/09-meetings-list.png`.
2. **The capture-failure banner is not cleared after a successful recovery.** After the
   transcript existed and the recap was generating, the amber banner still read *"…this
   recording was never turned into text."* `shots/17-recovered-recap.png`. Data correct, UI
   stale — invisible to any DB check.
3. Cosmetic: Settings says *"Stored at ~/.lumen/config.json"* even when the app is running on
   a different data root. Only reachable in QA/replay mode.

## 6. Cleanup / state left behind
- QA API on 8801 and the QA app instance were mine and are stopped (exact validated PIDs only).
- 8788 (PID 40611) and Vite 1420 (PID 75613) were pre-existing and left untouched.
- No git state-changing command was run at any point.
- I did **not** rebuild the desktop binary (no Rust source changed since W9's 05:08 build), so
  W9's note stands unchanged: `target/debug/lumen` still carries the QA-only
  `LUMEN_ENTITLEMENT_PUBLIC_KEY`. I neither re-introduced nor removed it.
- **Billed vendor usage: one Speechmatics batch job, 91 s of audio** (job `xsffs87a97`). Over
  my ~15 s target because of the Pulse-window stop-button trap described above.

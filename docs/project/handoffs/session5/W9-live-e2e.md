
## W9 — live end-to-end recovery run (qa-live-tester, session 5, 2026-07-29)

Closing the one criterion LUM-0151 / LUM-0152 / LUM-0153 / LUM-0158 all still had
unchecked: **has anyone pressed "Transcribe from saved audio" against the real
Speechmatics API since the fixes landed?**

Evidence tier: the real Tauri desktop binary, driven as a user, window-id
screenshots (`screencapture -l <CGWindowID>`), against a **real** Speechmatics
key. Screenshots in
`<scratch>/w9/shots/`, app log `<scratch>/w9/app.log`, API log `<scratch>/w9/api.log`.

---

### 0. Isolation trap — CHECKED, THE FIX HOLDS ✅

The prior hazard was `crypto::decrypt_to_temp` hard-coding
`dirs::home_dir().join(".lumen/tmp")` and ignoring `LUMEN_TEST_DATA_DIR`, so QA
replays wrote fully decrypted meeting audio into the owner's real `~/.lumen/tmp`.

| check | baseline (05:05) | after a full record + post-meeting pass (05:16) |
|---|---|---|
| `find ~/.lumen/tmp -type f \| wc -l` | **126** | **126** |
| files in `~/.lumen/tmp` newer than 05:05 | — | **0** |

The decrypted copy landed where it should:
`<scratch>/w9/qa-root-1/tmp/d573d98a-…_5d11f4e5-….wav` (21,961,004 bytes),
alongside the ciphertext in `<scratch>/w9/qa-root-1/recordings/…/1785280342.wav.enc`.
`crypto/mod.rs:731` is now `crate::runtime_paths::lumen_data_dir().join("tmp")`.
**Confirmed at runtime, not by reading the diff.**

`~/.lumen/lumen.db` — untouched, mtime still `Jul 28 22:33`, size `66162688`.

---

### 1. Rebuild — done, and the binary really is today's code

`apps/desktop/src-tauri/target/debug/lumen` was **Jul 29 04:45**, i.e. older than
several of today's fixes. Rebuilt: `cargo build --bin lumen` →
`Finished dev profile … in 12.39s`, new binary **Jul 29 05:08**, 112,137,480 bytes.

Literals used to prove the new code is in the binary (`strings … | grep -cF`):

| literal | count | proves |
|---|---:|---|
| `LUM-0148 startup plaintext sweep finished in` | 1 | the new plaintext sweep (today) |
| `capture-failures.json` | 1 | LUM-0152 durable failure sidecar (today) |
| `Recovery is already running for this session.` | 1 | LUM-0151 recovery IPC (today) |
| `This session already has a transcript. Re-transcribing costs additional` | 1 | recovery/reprocess split (today) |
| `no_speech_detected` / `plan_blocked` | 1 / 2 | capture-failure classifier (today) |

(The task suggested `could be removed` — that string does **not** exist anywhere in
`apps/desktop/src-tauri/src`, so it cannot be used as a marker. I used the five above.)

The binary is also built with `LUMEN_ENTITLEMENT_PUBLIC_KEY` = the QA signing
public key (verified: the key body appears once in `strings`), which is the
documented escape for the `apps/desktop/.env` `from_path_override` trap.
**NOTE FOR THE OWNER: `target/debug/lumen` again carries a QA-only entitlement
public key. Rebuild without that env var to restore normal behaviour.**

---

### 2. Harness (reuses W3's; deltas noted)

- API: `<scratch>/w9/start-api.sh` — port **8799**, `store=memory` (no
  `LUMEN_DATABASE_URL`), real `LUMEN_SPEECHMATICS_API_KEY` read programmatically
  from the repo `.env` and **never printed** (only `present: yes (len 32)`).
  Health: `{"speechmatics":"configured"}`.
- App: `<scratch>/w9/run-app.sh` — `LUMEN_TEST_DATA_DIR=<scratch>/w9/qa-root-1`
  (fresh, never existed before), `LUMEN_TEST_AUDIO_FILE=<scratch>/w9/mic-12s.wav`
  (`.qa-fixtures/audio/1781120571.clip.wav` trimmed to **12.0 s**, 16 kHz mono —
  budget: batch is billed, so the shortest clip that exercises the path).
- Plan: `POST /trial/claim` → `trialing`, 60 min, 200 credits. On screen:
  *"Free trial · trialing — 60 minutes and 200 AI credits remaining."*
  (`shots/02-step2-claimed.png`).

#### ⚠ NEW HARNESS TRAP — screencapture shadow margin is NOT square

W3's `iclick` assumed a uniform 112 px (2×) shadow margin. Measured from the
alpha channel of the actual PNGs:

| window state | content origin in the PNG |
|---|---|
| **focused** | x = **112**, y = **76** |
| **unfocused** | x = **68**, y = **52** |

Assuming 112/112 puts every click **18 points too low**, and it also changes when
the window loses focus. Large buttons absorb it; the 36 pt Pulse stop button does
not — three stop clicks silently no-op'd and the recording ran on to 02:15 before
I measured it. `<scratch>/w9/iclick.sh` now derives the origin from the opaque
bbox of each screenshot. Reuse that, do not re-derive it.

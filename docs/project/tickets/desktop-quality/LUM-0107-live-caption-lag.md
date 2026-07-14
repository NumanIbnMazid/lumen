# LUM-0107 — Live caption lag grows to 20-40s mid-session and never recovers

**Status:** Fixed — reproduced live, root-caused, fixed, re-verified live
**Track:** desktop-quality
**Priority:** P0 (owner-reported repeatedly)
**Created:** 2026-07-14 · **Root-caused live:** 2026-07-15

## Symptom
Live transcription is fine, then mid-session the caption lag climbs to 20–48s and stays there for the rest
of the meeting. Speaker attribution looks broken too — largely a *symptom*: nothing can be attributed
correctly when captions are 30s behind the audio.

## How it was found
Driving the **real desktop app** on the owner's Mac (accessibility API → click Record), feeding a real
7-speaker meeting through system-audio loopback, against **real Soniox**, while sampling CPU. This bug is
invisible to unit tests and to log excerpts that start mid-incident.

## Root cause — a three-stage cascade
**1. The desktop's ONNX pegs the CPU.** ORT sessions took ORT's defaults: an intra-op pool sized to *every*
physical core, with `allow_spinning=1` (threads spin-wait between jobs). Measured spikes to **192%**.

**2. That starves the co-located Node relay, and its send loop freezes.** The relay runs on the same Mac
(`LUMEN_API_URL=http://127.0.0.1:8787`). `upstreamAudioSentMs` stops advancing for **3–6s at a time**:

```
00:35:55  sent 440040   +3600ms
00:35:58  sent 440040   *** FROZEN ***
00:36:01  sent 440040   *** FROZEN ***
00:36:04  sent 446160   +6120ms   <- burst
00:36:09  sent 455040   +8880ms   <- burst
```

| relay send loop | desktop CPU |
|---|---|
| **frozen** | **119.9%** avg (peak 192%) |
| sending normally | 56.8% avg |

**3. The backlog then migrates INTO Soniox, where nothing can reach it.** Soniox accepts bytes far faster
than it processes them (~1.0–1.1× live), so draining our queue upstream just relocates the backlog into the
vendor's internal queue. `vendor` (sent − `total_audio_proc_ms`) jumped **0.2s → 11.8s** and then bled off
at only **~0.1×/s** — minutes to clear. In the owner's session: **22.9s in flight → ~200s to recover.**

`buffered` (the TLS socket) stayed at **0–100ms throughout** — the socket was never the problem.

## Fixes
1. **`speaker_engine/embedder.rs`** — bound the ONNX CPU: `intra_threads=2` (env
   `LUMEN_ONNX_INTRA_THREADS`), `inter_threads=1`, **spinning off**. Free at the measured RTF of 0.02×
   (~50× headroom). Removes the trigger. **Accuracy re-verified, not assumed** (thread count can change
   float reduction order, and speaker identity is no-compromise): 12-speaker exact-truth DER gives clean
   B3-F1 **1.000** / pipeline **0.969** — identical to baseline.
2. **`relay/live-relay.ts`** — **gate the pump on Soniox's own `total_audio_proc_ms`**: never hand the vendor
   more than `MAX_VENDOR_INFLIGHT_MS` (2s) of unprocessed audio. A stall now parks the backlog in *our*
   queue, where it is observable and skip-to-live can still reach it.
3. **Queue 2s → 60s** (relay) and **2s → 60s** (desktop uplink ring, clamp ceiling 10s → 120s) so a stall is
   **held, not deleted**. All four desktop streamers now warn on deletion (only Speechmatics did before).
4. **Truthful `sent` accounting** — count bytes at the `ws.send()` *call*, not in its callback.

## ⚠️ Two traps — do not repeat
- **Never "fix" the lag by draining the backlog FASTER.** An earlier attempt raised the pump to 3×; it is
  actively **harmful** — it shovels audio into the vendor's queue sooner, which is the one buffer we cannot
  see, skip, or drain. (The owner reverted it; the live repro proved they were right.)
- **Never fix the lag by dropping audio.** Soniox timestamps by audio POSITION, so a dropped byte shifts its
  clock 1:1 forever: the lag metric *"heals"* while the transcript quietly keeps a hole, and that span is
  never embedded ⇒ **permanently lost speaker evidence**. Drop-oldest stays only as a hard last-resort bound,
  and must always be logged.

## Instrumentation bugs this exposed
- `upstreamAudioSentMs` was counted in the `ws.send` **callback** → it froze during exactly the event-loop
  stall it exists to detect, then jumped 6–9s at once. It drove the reported vendor backlog **negative**
  (`-0.6s`, `-2.6s`) — physically impossible, since the vendor cannot process audio we never sent. **This
  broken gauge is what misdirected the first diagnosis at the TLS socket buffer.**
- The desktop's `queue` figure is `relay − sent`, which silently folds in *dropped* audio — so it pointed at
  the wrong subsystem.
- **~0.8s of audio was deleted within the first 25 seconds of every session** (relay queue overflow at
  connection warm-up), and it was never surfaced anywhere.

## Verification
- Unit: +3 vendor-gate tests (null before the vendor reports its clock; measured from the vendor's own clock;
  never negative). API **269/269**, Rust **591/591** (5/5 parallel runs), tsc + clippy + biome green.
- DER: 12-speaker exact-truth **1.000 / 0.969**, unchanged by the ONNX thread cap.
- **Live re-run** on the same rig (real app, real Soniox, same 7-speaker feed) — see the run log below.

## Open / not done
- The relay still runs **on the same Mac as the app** in this setup. The thread cap makes that survivable,
  but moving `apps/api` off-box removes the contention entirely.
- Recovery is ultimately bounded by Soniox's own intake rate, which we cannot exceed. The gate prevents a
  backlog from *forming* inside the vendor; it cannot speed the vendor up once one has.

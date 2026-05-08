# Use cases & journeys (Phase 2)

Actors: **Consultant Carla**, **Manager Mike**, **Privacy Pat** (later hybrid), **Compliance Chen**.

---

## UC-01 — Configure Deepgram safely

**Pre:** Fresh install completed OS permissions for mic/system audio.

**Flow:**

1. Open Settings → **Transcription & intelligence**.
2. Paste Deepgram API key (stored OS keychain; never plain JSON).
3. Tap **Verify** → receives `projects`/`balance` surrogate ping or trivial STT sandbox call returning success.
4. Select **streaming model preset** (`nova-*` lineage per product naming).
5. Toggle intelligence bundle: Topics, Summary, Sentiment—UI lists **English-only disclaimers**.
6. Save.

**Post:** Recorder unlocks cloud path badge.

---

## UC-02 — Live recording with streaming transcript

1. Carla opens Pulse → starts recording.
2. Rust streams chunked audio upward (architecture detail hidden).
3. Partial lines appear `<1 s typical` median.
4. Diarization (if streaming-enabled on selected model): speaker badges update with stable speaker indices.
5. Pause/resume: websocket lifecycle continues without duplicate finals (state machine merges).
6. Stop: finalize meeting; queue **batch reconcile** optionally (cheap extra pass on full WAV for accuracy deltas).

---

## UC-03 — Post-meeting intelligence panel

Mike opens session summary tab after stop.

Shows:

| Panel | Deepgram-backed example |
| --- | --- |
| Executive summary | `summary.short` |
| Themes | Topics segments + clickable jump (word span → transcript time) |
| Sentiment rollup | Paragraph or segment scores aggregated into sparkline timeline |
| Intents *(if prerecord-only)* | List detections referencing transcript excerpts |
| Entities | Detected canonical strings (contacts, dollar amounts…) |

Interactions:

- Selecting a topic highlights transcript sections.
- Clicking excerpt seeks audio player (`R-7.2` alignment).

Edge: multilingual meeting → summarize disabled sections show inline warning.

---

## UC-04 — Offline attempt

Pat toggles airplane mode mid-call.

Desired behavior configurable:

| Policy | UX |
| --- | --- |
| **Strict** | Show banner “Transcription paused—recording continues”; enqueue flush |
| **Abort** | Force stop recorder (worst UX—reject unless compliance) |

Default: Strict.

---

## UC-05 — Cost-sensitive user

Chen enables only base STT toggles—intelligence off—to reduce usage.

Billing transparency card shows estimated multiplier difference (qualitative tiers, not authoritative dollar math).

---

## UC-06 — Future provider migration (forward-looking)

Changing registry entry from `deepgram` to `stub`/`assemblyai`:

- Ports remain stable.
- Stored meetings retain `vendor_request_id`; backfill replay optional—not required MVP.

---

## UC-07 — Incident / support

Diagnostics export includes masked key footprint + websocket close codes timeline + truncated raw JSON excerpts (PII scrub rules TBD).

---

## UC-08 — Sign in & cross-device continuity

1. User installs desktop app → **Sign in** (OAuth or magic link).
2. Server provisions **workspace** row; JWT cached in OS keychain.
3. Meetings created on **Device A** appear on **Device B** after sync pull (**text + intelligence only**).
4. **Opening playback on Device B** for a meeting recorded on Device A shows **“Media on original device”** unless user later opts into upload (future).
5. Usage minutes accrue into **same tenant** regardless of device (`usage_event` keyed by tenant + **`client_event_id`**).

*(Full sync protocol: **`11-CLOUD-DATABASE-SYNC-AUTH-SUBSCRIPTION.md`**.)*

---

## Journey map (compact)

```
[Sign in] → [Sync Pull] → [Verify DG Key / Entitlements]
       → [Record Live] → [Partial Stream] → [Stop]
                                          ↘ [Enqueue sync_outbox + Usage ingest]
                                                    ↘ [Prerecord Enrichment Job]
                                                              ↘ [Persist Cloud + Local Cache]
                                                                        ↘ [Insights / Search]
```

---

## Acceptance heuristics (non-blocking research)

Gather baselines soon after MVP:

| Signal | Measuring technique |
| --- | --- |
| Latency histogram | Structured logs with monotonic timestamps at capture/send/receive/display |
| Word error perception | Inline user edit rate vs legacy cohort |
| Abandon mid-session rate | Telemetry opt-in aggregate |

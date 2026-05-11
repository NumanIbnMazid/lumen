# Brief 0012 — Windows live-recording responsiveness

> **Status:** Implementation in progress
> **Owner:** Numan Ibn Mazid
> **Tracks:** PERF / DESKTOP / DB

## Problem

On **Windows**, the entire app becomes nearly unresponsive (and occasionally
hangs) while a live recording + transcription is in progress. The same
sessions on the same hardware behave fine on macOS. The freezes are most
obvious after ~10 minutes of recording, get worse as the session grows,
and affect every window simultaneously — the main window, Pulse, and the
transcript overlay all stall together.

## Diagnosis

We mapped the live recording + transcription pipeline end to end. Three
hotspots compound on Windows, where the single WebView2 host has less
headroom than macOS's per-window WKWebView:

### H1. `refresh_meeting_search_row` runs on every transcript segment insert

`apps/desktop/src-tauri/src/db/mod.rs` ~1310–1330, ~2333–2396

`insert_transcript_segment` (called on every final transcript line from
Speechmatics) immediately runs:

```sql
DELETE FROM meeting_search WHERE meeting_id = ?1;
INSERT INTO meeting_search(meeting_id, content)
SELECT m.id, lower(trim(
  COALESCE(m.title,'')
  || ' ' || group_concat(transcript_segment.text)
  || ' ' || group_concat(summary.title)
  || ' ' || group_concat(summary_section)
  || ' ' || group_concat(action_items)
  || ' ' || group_concat(speakers)
))
FROM meeting m WHERE m.id = ?1;
```

So **every segment** does an `O(N)` `group_concat` over the entire
transcript-to-date for that meeting, holding the global
`Mutex<Connection>`. Across a 60-minute meeting with ~6 segments/min,
that's ~360 insertions, each more expensive than the last —
**~O(N²) total work** across the recording, with the lock blocking
every other DB user (UI polls, speaker upserts, audio finalize).

`insert_speaker` (same file ~1399–1421) has the same FTS refresh pattern,
so every new diarized speaker label adds another full rebuild.

The FTS row is only consumed by **library-level search** on the meeting
list; nothing in the active-recording UI reads it. There is no reason
to keep it fresh during the recording.

### H2. The safety-net transcript poll reads the entire transcript every 500 ms — per window

`apps/desktop/src/hooks/useTranscript.ts` ~119, ~132–141
`apps/desktop/src-tauri/src/db/mod.rs` ~1367–1392

`useTranscript` listens to `transcript-segment` events for the real
update path, but also runs an adaptive safety-net poll (500 ms while a
recording is active) that calls `get_transcript_segments`. That command:

1. Locks the global DB mutex.
2. `SELECT … FROM transcript_segment WHERE meeting_id = ?1 ORDER BY start_ms`
   over the **entire transcript** (thousands of rows after 30 minutes).
3. Serialises the full payload back to the frontend.
4. The frontend then runs a row-by-row deep-equality check.

Pulse and the transcript overlay both mount `useTranscript({ isActive: true })`,
so during recording we can see **3 windows × 2 polls/sec = ~6 full transcript
reads/sec**, each grabbing the same `Mutex<Connection>` that H1 is fighting
over.

### H3. Speaker updates trigger a full snapshot refetch on every event

`apps/desktop/src/hooks/useTranscript.ts` ~189–198

`speaker-updated` from Rust → `refetchNow()` → full
`get_transcript_segments` again. During the initial Speechmatics speaker
warmup these events can fire every few seconds, multiplying the H2 load.

### Net effect on Windows

On a 30-minute session with active diarization and Pulse open:

- DB mutex is held for the full transcript read ~6×/sec.
- Each transcript insert holds the same mutex for an O(N) FTS rebuild.
- Speechmatics' single-threaded `current_thread` Tokio runtime cannot
  drain the audio ring while the DB write is in flight, so the ring grows,
  the WAV writer's mutex contends, and Tauri's sync command worker pool
  fills with pending DB reads.
- WebView2 receives a constant stream of large `transcript-segment` event
  payloads on a slower IPC bus than macOS's WKWebView.

## Design

Goal: restore Windows responsiveness without changing observable recording
behaviour. The approach is to drop two pieces of work that don't have to
happen during recording, and shrink the third one so it cannot starve the
DB mutex.

### F1. Defer FTS refresh during streaming inserts

- Split the FTS refresh out of `insert_transcript_segment` and
  `insert_speaker` into a public `refresh_meeting_search` helper.
- The Speechmatics streamer uses the streaming variant, which does **zero**
  FTS work per segment.
- The stop-finalize thread calls `refresh_meeting_search` exactly **once**
  after `finish_recording` / `finish_meeting`, so search stays correct
  for the now-closed meeting.
- Non-streaming callers (notes, bulk imports, post-meeting recap) keep
  the existing eager behaviour — they were never on the per-segment hot
  path.

### F2. Switch the safety-net poll to an incremental delta query

- Add a new DB method + Tauri command
  `get_transcript_segments_since(meeting_id, after_created_at_ms)` that
  returns **only segments created after `after_created_at_ms`**, plus the
  rows whose `speaker_updated_at` is newer than that cursor (so live
  diarization updates still flow through the poll).
- `useTranscript` keeps a cursor (highest `created_at` and
  `speaker_updated_at` it has merged) and uses the delta query for the
  safety-net poll. The initial fetch on mount is still a full snapshot;
  every subsequent poll returns 0–2 rows in steady state.

This cuts the per-poll DB lock hold time from O(N) to O(new rows since
last poll), and it cuts the IPC payload from "the whole transcript" to
"the delta". All three windows can keep polling at 500 ms because each
poll is now nearly free.

### F3. Speaker-updated → delta-only refetch

- Stop calling the full `get_transcript_segments` on every
  `speaker-updated`. Instead, run a delta-fetch that catches the rows
  whose `speaker_updated_at` advanced.

## Implementation plan

1. **Rust**: add `DbHandle::refresh_meeting_search` (pub), and rewrite
   `insert_transcript_segment` to skip the FTS refresh. Add
   `insert_speaker_no_search_refresh` as an internal helper; have
   `insert_speaker` delegate to it then refresh, but expose a streaming
   variant for the live path. Speechmatics uses the streaming variant.
2. **Rust**: add `DbHandle::get_transcript_segments_since` and the
   matching Tauri command in `ipc::transcription`.
3. **Rust**: stop-finalize thread calls `refresh_meeting_search` once
   after `finish_meeting` so cumulative live updates land in FTS.
4. **Frontend**: `useTranscript` keeps a cursor and uses
   `get_transcript_segments_since` for the safety-net poll and for
   `speaker-updated` events. Full snapshot is only fetched on mount /
   `meetingId` change.
5. **Tests**:
   - Rust unit: streaming insert leaves FTS row stale; `refresh_meeting_search`
     repopulates it; delta query returns only rows past the cursor.
   - TS unit: `useTranscript` cursor logic in pure functions — merging delta
     into the existing list, advancing the cursor, dedup against `seenIds`.

## Acceptance

- During a 30-minute live recording on Windows, Pulse / overlay / main
  window all remain responsive (input lag < 100 ms) instead of hanging.
- `cargo test` and `pnpm vitest run` for the changed paths pass.
- The post-meeting search index for the just-recorded meeting includes
  the live transcript rows.
- Existing transcript UI shows live segments arriving at the same cadence
  it does today (no perceptible regression).

## Risk

- **FTS staleness for the live meeting.** Mitigated by running a single
  refresh in the stop-finalize thread before `recording-finalized` fires.
  If the app crashes mid-recording the FTS row for that meeting will be
  stale until the user re-opens / reindexes; acceptable.
- **Delta-query cursor drift.** If `created_at` ever runs backwards we
  could miss rows. We use `now_ms()` from `db::mod.rs` which is monotonic
  wall-clock, but to be safe the frontend keeps `seenIds` as a secondary
  guard against duplicates and only advances the cursor from rows it
  actually accepted.
- **Speaker assignment updates** modify existing rows. We extend the
  delta query to also include rows where `speaker_updated_at > cursor`,
  and we advance a separate `speakerCursor` so an in-place edit shows up
  on the next poll.

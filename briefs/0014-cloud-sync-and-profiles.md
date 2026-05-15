# Brief 0014 — User profiles + cloud sync

> **Status:** Plan
> **Owner:** Numan Ibn Mazid
> **Tracks:** AUTH / DB / STORAGE / DESKTOP / INFRA
>
> **Supersedes (transcript path):** Per-row Turso replication of `transcript_segment` /
> `speaker` / `speaker_embedding` is retired in favour of the document model in
> [`briefs/0015-cloud-sync-document-model.md`](0015-cloud-sync-document-model.md)
> (phase 4+). This brief remains the source for profiles, devices, and the rest of sync.

Lumen is local-only today. Everything lives in `~/.lumen/lumen.db` (SQLite)
plus AES-GCM encrypted WAVs on disk. A user who installs Lumen on a second
machine starts from zero.

We want:

1. **User profiles** — first-class accounts so the same person on Mac, Windows,
   and Linux sees the same library.
2. **Cloud sync of the meeting library** — meetings, transcripts, speakers,
   summaries, notes, and voice memory replicate to the cloud and back to every
   signed-in device.
3. **Audio stays local-only**, by product decision. The encrypted WAV lives
   on the device that captured it; it is **never** uploaded. The cloud knows
   *that* a recording exists (so the row, the transcript, and the recap show
   up on every device), but only the device with the file on disk can play
   back the audio. The UI on every other device renders a clear "audio not
   on this device" state instead of a broken player.
4. **Free-tier first** — we start on the free plan of whatever we pick and
   upgrade only when real data forces it. Provider must have a clear path
   from free → paid without re-platforming.

## Non-goals (this brief)

- **Uploading audio.** Recordings stay on the capturing device, period.
  This is the headline product decision driving the rest of the design.
- Multi-user sharing of a single meeting (e.g. send Alice a transcript).
- Org / team / workspace tenancy.
- Server-side LLM (recap stays on the user's chosen provider).
- Browser / web client. Lumen stays desktop-only here.
- End-to-end encryption of transcript text. Transit (TLS) and at-rest
  (provider-side) are covered; meaningful E2E for text rows is a Phase 4
  conversation. Audio E2E is moot — audio doesn't leave the device.

## What we are syncing — data shape and size

Synced tables (one row per concept; small):

| Table                     | Per meeting          | Notes                                                                |
|---------------------------|----------------------|----------------------------------------------------------------------|
| `meeting`                 | 1 row                | ~300 B                                                               |
| `recording`               | 1 row                | ~300 B; `encrypted_path` is **device-local** (no cloud upload)       |
| `transcript_segment`      | ~720 rows / hour     | ~150 B each → **~108 KB / hr**                                       |
| `speaker`                 | 2-5 rows             | ~200 B each                                                          |
| `speaker_embedding`       | 2-5 rows (BLOB f32)  | ~2 KB each                                                           |
| `voice_profile`           | global, ~tens        | ~200 B                                                               |
| `voice_embedding`         | global, ~tens (BLOB) | ~2 KB                                                                |
| `voice_profile_identifier`| global, ~tens        | ~200 B                                                               |
| `summary` + sections      | 1 + ~5–10 + items    | ~10 KB                                                               |
| `private_note`            | ~5 rows              | ~1 KB                                                                |

**Per-meeting metadata: ~120 KB / hour of audio.**

That is **the entire cloud footprint per recording.** At 1 hr of meetings
per day every day for a year, a user's account holds ~44 MB in the cloud.
Free-tier DB caps are not a meaningful constraint for this workload.

Not synced (local-only / regenerable):

- `meeting_search` — FTS5 index. Rebuilt locally from synced rows.
- `app_meta` — local maintenance flags.

Not synced (local-only / non-regenerable — the audio decision):

- `recording.encrypted_path` and the AES-GCM ciphertext on disk. Captured
  on device A, lives on device A. Device B sees the meeting / transcript /
  recap; clicking Play on device B opens the "audio is on another device"
  state described in §E.

## Stack — recommendation

**Pick: Turso (libSQL = SQLite-in-the-cloud) for the database, Supabase Auth
standalone for identity.** Two free tiers, no object storage, no relational
mapping layer.

### Why Turso (DB)

The earlier draft recommended Supabase because of its bundled object
Storage for audio. With audio off the table, the bundled-storage advantage
disappears, and the schema-dialect mismatch becomes the dominant factor.

1. **Same SQL dialect as the local DB.** libSQL is a fork of SQLite. Every
   table, every index, every PRAGMA we shipped in `db/mod.rs` (3 300 lines)
   ports verbatim — including FTS5, JSON1, and the exact `INTEGER` / `BLOB`
   affinity rules. Going to Postgres would mean two parallel schemas
   (SQLite local, Postgres cloud), two FTS implementations
   (`FTS5 MATCH` vs `tsvector`/`pg_trgm`), and a translation layer for every
   write path.
2. **Generous free tier for our shape.** 9 GB storage (~78 000 hours of
   meetings at our 120 KB/hr rate), 1 billion row reads / month, 25 million
   writes / month, 500 databases. We will not hit any cap in any realistic
   single-user pattern; we'd literally need a decade of constant recording
   to hit the storage limit.
3. **No project pause.** Supabase free tier pauses projects after ~7 days
   of inactivity. Turso doesn't — important for an indie app where a user
   might not open Lumen for two weeks then expect sync to "just work".
4. **Embedded replicas as a first-class feature.** The `libsql` client can
   keep a local `.db` file in sync with the cloud as a built-in read
   replica. We probably don't use this in Phase 1 (our sync engine writes
   to two stores explicitly), but it's a path to "the local SQLite *is*
   the replica" simplification in Phase 3.
5. **Open source, self-hostable.** libsql-server runs in Docker. Exit ramp
   is real, not theoretical.
6. **Cleaner cost ladder.** Free → $29/mo Scaler (24 GB, 100 B reads, 100
   M writes, unlimited DBs). Predictable, no per-storage-byte invoice.

### Why Supabase Auth (identity, standalone)

We use Supabase Auth without using Supabase Postgres or Storage. This is
explicitly supported and well-documented.

1. **Best free-tier MAU cap** of the auth-as-a-service options: 50 000
   monthly active users (vs Clerk's 10 000, Auth0's 25 000 with paywalled
   social providers).
2. **JWT issuer + JWKS endpoint** that Turso can verify natively — Turso
   supports per-database JWT verification.
3. **Apple / Google / GitHub OAuth + email + magic link** in one provider,
   mandatory if we ship to the Mac App Store later.
4. **Mature TS SDK** with token persistence + refresh that works inside
   Tauri (`fetch`-based, no Node modules).

The "auth on the same project as DB" convenience we'd lose by not picking
all-of-Supabase isn't worth the two-schema duplication on the DB side. Two
vendors is OK; two-schemas-to-maintain is not.

### Combined free-tier ceiling

| Resource                       | Free cap                | Hours of recording until cap     |
|--------------------------------|-------------------------|----------------------------------|
| Turso DB storage               | 9 GB                    | ~78 000 hr (~21 yrs daily-1hr)   |
| Turso row reads / mo           | 1 000 000 000           | Effectively unlimited            |
| Turso row writes / mo          | 25 000 000              | ~34 000 hr/mo of live recording  |
| Turso databases                | 500                     | n/a (1 db per user, 500 users)   |
| Supabase Auth MAU              | 50 000                  | n/a                              |
| Supabase Auth project pause    | None for auth-only use  | n/a                              |

The natural upgrade is **Turso Scaler ($29/mo)** when row writes or
database count caps bite. Supabase Auth stays on free forever in any
realistic single-product scenario.

### Alternatives reconsidered (now that audio is local-only)

| Stack                                       | Strengths                                                                       | Why not                                                                                                                       |
|---------------------------------------------|----------------------------------------------------------------------------------|-------------------------------------------------------------------------------------------------------------------------------|
| **Supabase (Postgres + Auth)**              | One vendor, RLS in DB, mature                                                    | Schema duplication: 3 300 lines of SQLite layer must be re-expressed in Postgres dialect (FTS5 → tsvector, JSON1 → jsonb, …). 500 MB DB free, 7-day pause |
| **Firebase** (Firestore + Auth)             | Real-time SDK, offline-first                                                     | NoSQL document model is a poor fit for our 16-table relational schema; 1 MB doc cap; 50 K reads/day is tight                  |
| **Cloudflare D1 + Workers + Clerk**         | Edge-fast, zero-egress R2 if we ever change our mind on audio, 5 GB D1 free      | D1 still maturing; no bundled auth (Clerk free is 10 K MAU vs Supabase Auth 50 K); more glue code in Workers                  |
| **Neon (Postgres) + Clerk**                 | Best-in-class per layer                                                          | Same Postgres-vs-SQLite duplication problem as Supabase, fewer all-in-one ergonomics                                          |
| **AppWrite Cloud**                          | Bundled like Supabase, open source                                               | Smaller community, fewer Tauri examples, cloud product less mature; Postgres dialect mismatch                                 |
| **PocketBase (self-host)**                  | Single binary, free forever                                                      | Requires the user to run their own server                                                                                     |

## Architecture

```
 ┌────────────────────────────────┐         ┌──────────────────────────┐
 │ Lumen desktop (Tauri)          │         │ Turso (libSQL)           │
 │                                │         │                          │
 │ ┌─ React UI ──────────────┐    │         │ ┌─ Cloud .db per user ─┐ │
 │ │ Sidebar / Sessions /    │    │   HTTPS │ │ meeting / recording  │ │
 │ │ Recap / Echo / Notes    │◀───┼─────────┼▶│ transcript_segment   │ │
 │ └─────────────────────────┘    │  +JWT   │ │ summary* / speaker*  │ │
 │                                │         │ │ voice_profile*       │ │
 │ ┌─ Rust core (Tauri) ─────┐    │         │ │ private_note         │ │
 │ │ SQLite ~/.lumen/lumen.db│◀───┼─sync────┼▶│ + sync metadata      │ │
 │ │   ↳ sync_state          │────┼─push────┼▶│                      │ │
 │ │                         │    │  engine │ └──────────────────────┘ │
 │ │ audio/*.enc             │    │         │                          │
 │ │  (AES-GCM, local-only,  │    │         │ Same SQLite dialect      │
 │ │   never uploaded)       │    │         │ as the local file:       │
 │ └─────────────────────────┘    │         │   FTS5 ✓ JSON1 ✓ PRAGMAs ✓│
 │                                │         └──────────────────────────┘
 │                                │
 │                                │         ┌──────────────────────────┐
 │   Sign in /                    │         │ Supabase Auth (only)     │
 │   refresh token ◀──────────────┼─────────┼─▶ email + OAuth +        │
 │                                │         │   Apple/Google/GitHub    │
 │   JWT used to authorise        │         │   issues JWT verified    │
 │   Turso queries  ──────────────┼─────────┼─▶ by Turso via JWKS      │
 └────────────────────────────────┘         └──────────────────────────┘
```

Audio path: never crosses the dashed line. `recording.encrypted_path` is
synced as **metadata only** — the cloud row says "device X holds this WAV".
Other devices read that row and render the playback UI accordingly (§E).

## A. Auth

### A.1. Account model

- One Supabase auth user = one Lumen profile. No "guest" mode on cloud-synced
  data — anonymous users stay on the local-only code path (see §F).
- Sign-in methods, in order of priority:
  1. **Email + password** (works everywhere, including offline-first user).
  2. **Magic link** (deep-link back into the desktop app — see §A.3).
  3. **Apple Sign In** (mandatory if we ever ship to the Mac App Store).
  4. **Google OAuth**.
  5. **GitHub OAuth** (engineering-heavy user base loves it).

### A.2. Storage of the session

- `@supabase/supabase-js` (used **only** for the auth client; no DB or
  Storage calls) returns a JWT + refresh token after sign-in.
- We persist them in the OS keychain via `tauri-plugin-stronghold` (Mac:
  Keychain, Windows: Credential Manager, Linux: libsecret). **Never** in
  `~/.lumen/lumen.db`.
- On boot, Tauri reads the refresh token from the keychain, calls
  `supabase.auth.setSession()`, and the JS SDK takes over rotation.
- The current JWT is passed as the bearer token on every Turso request.
  Turso verifies the signature against Supabase's JWKS and extracts the
  user id from `sub`.

### A.3. OAuth redirect on desktop

Web OAuth flow with a custom URI scheme:

1. Open the system browser at the Supabase OAuth URL with
   `redirect_to=lumen://auth/callback`.
2. After the user authorises, Supabase 302s to `lumen://auth/callback?code=…`.
3. Tauri's `deep-link` plugin catches the URI and hands the code to
   `supabase.auth.exchangeCodeForSession(code)`.

This is the same flow Linear, Notion, and Tana use on their desktop apps.

### A.4. First-run wizard change

`FirstRunWizard.tsx` (already exists) gets a new step **before** Whisper
download:

- "Use Lumen offline" → local-only profile, no cloud account, no sync.
- "Sign in / Create account" → Supabase auth, then proceeds to model
  download.

We keep local-only as a first-class mode. Cloud sync is opt-in, never
forced.

## B. Schema changes — local SQLite

Add `user_id`, `updated_at`, and an `origin_device_id` (so other devices
can render "audio is on machine X") to every synced table. All nullable
for legacy rows; backfilled during migration to the cloud-aware build.

```
ALTER TABLE meeting              ADD COLUMN user_id          TEXT;
ALTER TABLE meeting              ADD COLUMN updated_at       INTEGER;

ALTER TABLE recording            ADD COLUMN user_id          TEXT;
ALTER TABLE recording            ADD COLUMN updated_at       INTEGER;
ALTER TABLE recording            ADD COLUMN origin_device_id TEXT;  -- which machine has the WAV
-- (NO cloud_object_key / cloud_uploaded_at — audio never uploads.)

ALTER TABLE transcript_segment   ADD COLUMN user_id          TEXT;
ALTER TABLE transcript_segment   ADD COLUMN updated_at       INTEGER;

-- and the rest of the synced tables; identical shape.
```

A new local-only `device` table identifies this install:

```
CREATE TABLE device (
    id           TEXT PRIMARY KEY,           -- UUID, generated once per install
    user_id      TEXT NOT NULL,
    label        TEXT NOT NULL,              -- "Numan's MacBook Pro" — editable in Settings
    platform     TEXT NOT NULL,              -- 'macos' | 'windows' | 'linux'
    created_at   INTEGER NOT NULL,
    last_seen_at INTEGER NOT NULL
);
```

We push this row to the cloud so other devices can resolve
`recording.origin_device_id` → a human-readable label in the "audio is on
your other Mac" UI (§E).

New per-row sync bookkeeping table (local-only):

```
CREATE TABLE sync_state (
    table_name      TEXT NOT NULL,
    row_id          TEXT NOT NULL,
    -- 'pending_push' | 'pending_delete' | 'in_flight' | 'clean'
    state           TEXT NOT NULL,
    last_error      TEXT,
    -- Server-issued row_version so we can spot 409 conflicts.
    server_version  INTEGER,
    PRIMARY KEY (table_name, row_id)
);
```

Per-user sync cursor (one row per local install for the signed-in user):

```
CREATE TABLE sync_cursor (
    user_id        TEXT PRIMARY KEY,
    -- Highest server `updated_at` we have safely pulled.
    pulled_through INTEGER NOT NULL DEFAULT 0,
    -- Local clock at last successful round-trip — for UI.
    last_synced_at INTEGER
);
```

`deleted_at` already exists on `meeting`; we extend the same soft-delete
pattern to all synced tables so deletes propagate as updates, not row
disappearances.

## C. Schema — Turso (libSQL)

Because libSQL is SQLite, **the cloud schema is the local schema** plus a
few sync-protocol columns. We literally apply our `SCHEMA` + `MIGRATIONS`
constants to the Turso database during a one-time `init-cloud-schema` job,
then layer:

```sql
-- All sync tables share these columns (already added locally in §B):
user_id          TEXT    NOT NULL,
updated_at       INTEGER NOT NULL,        -- ms since epoch
row_version      INTEGER NOT NULL DEFAULT 1,  -- bumped per write, conflict detector
deleted_at       INTEGER                  -- soft delete (already on meeting locally)
origin_device_id TEXT                     -- on `recording` only
```

We do **not** rely on Postgres-style RLS — libSQL doesn't have it. We get
the equivalent via Turso's database tokens + a strict app convention:

**Single-database, app-enforced scoping (v1).** One Turso DB holds all
users' rows. Every query in the sync engine goes through one of three
helpers in a new `cloud_db.rs` module:

```rust
pub fn select_scoped<R>(table: &str, user_id: &str, ...) -> Result<Vec<R>, _>;
pub fn upsert_scoped(table: &str, user_id: &str, row: &Row) -> Result<(), _>;
pub fn delete_scoped(table: &str, user_id: &str, row_id: &str) -> Result<(), _>;
```

The helpers compose every statement with `AND user_id = ?1`. Sync engine
code never writes raw SQL against the cloud connection. We add a Rust
integration test that signs in as user A, runs the full sync suite, and
asserts that any query missing the `user_id` clause **panics in debug**
(via a `sqlparser` check on the query string in test builds).

Cloud indexes mirror the local hot path so the first cross-device sync
pull is fast:

```sql
CREATE INDEX cloud_ts_user_meeting_start ON transcript_segment(user_id, meeting_id, start_ms);
CREATE INDEX cloud_ts_user_updated       ON transcript_segment(user_id, updated_at);
CREATE INDEX cloud_meeting_user_created  ON meeting(user_id, created_at);
-- etc — same set as RUNTIME_INDEXES locally, plus `user_id` as the first column.
```

`row_version` is bumped by the Rust sync engine on every push, since
libSQL doesn't have Postgres-style stored triggers. The version is the
conflict detector (D.3).

**Phase-4 hardening option:** move to **per-user databases** using Turso's
"multi-DB schemas" feature (one parent schema, N child DBs cloned from it,
500 free). That gives DB-level isolation — the wrong user_id can't even
*reach* another user's data because they connect to a different DB. We
stay on the single-DB pattern in v1 because the user directory + token
routing adds moving parts we don't need yet for an indie-scale product.

## D. Sync engine

Lives in Rust (`apps/desktop/src-tauri/src/sync/`), runs on its own Tokio
task, **never** blocks the audio / transcription / UI threads. The mutex
contention work in brief 0011 + perf/depth-audit already paid for the
guarantee that the SQLite connection isn't held during HTTP I/O.

### D.1. Push (local → cloud)

1. Find every row with `sync_state.state = 'pending_push'`.
2. Group by `table_name`, batch into one upsert per table (Supabase
   `POST /rest/v1/<table>?on_conflict=id`).
3. On success: update `server_version` from the response, mark
   `state = 'clean'`.
4. On 409 (row_version mismatch): pull the server row, run conflict
   resolution (D.3), re-push if needed.
5. On 401: refresh the JWT and retry once. If still 401, surface an
   "Account expired" banner via the existing error path
   (`globalErrorHandlers`).

### D.2. Pull (cloud → local)

1. `SELECT * WHERE user_id = auth.uid() AND updated_at > sync_cursor.pulled_through ORDER BY updated_at LIMIT 500` per table, in dependency order
   (parents first: `meeting` → `speaker` → `transcript_segment` → `summary`
   → `summary_section` → …).
2. Apply each row via the existing `upsert_*` helpers in `db/mod.rs` —
   they're already idempotent.
3. Advance `sync_cursor.pulled_through`.
4. Rebuild `meeting_search` FTS rows for touched meetings exactly once at
   the end (same pattern as the live-recording stop-finalize thread in
   brief 0011).

### D.3. Conflicts

Most fields are last-write-wins by `updated_at`. Exceptions encode existing
product semantics:

| Field                                   | Resolution                                                                                                  |
|-----------------------------------------|-------------------------------------------------------------------------------------------------------------|
| `summary_section.manually_edited_at`    | **Earliest non-null wins** (matches the "first divergence wins" rule already in `db::sync_summary_document`) |
| `summary_section.original_content`      | Whichever side has it set; never overwritten with NULL                                                       |
| `meeting.title_regen_after_stop`        | OR of both sides (sticky once set)                                                                          |
| `transcript_segment.speaker_id`         | `manual` source beats `auto`; `auto` beats `unknown` (already a column)                                     |
| Anything else                           | Higher `updated_at` wins                                                                                    |

### D.4. Triggers for sync

The same Rust write-side functions that already touch the DB get one extra
side-effect: mark the row as `pending_push` in `sync_state`. We thread this
through the existing `insert_transcript_segment_streaming`, `insert_summary`,
`update_summary_section`, etc. No new schema, just a one-line append.

### D.5. Cadence (event-driven, revised May 2026)

The original draft of this brief proposed a multi-timer model (foreground
push every 5 s, foreground pull every 30 s, background pull every 5 min).
The first implementation collapsed all of that into a single 120-s polling
worker, which stranded recordings whose author quit Lumen within two
minutes of finishing them. The current design is **event-driven** with the
old timers acting only as safety nets:

- **Local-change pulse.** Every write that lands in `sync_state` calls
  `sync::notifier::pulse_local_change` from inside
  `DbHandle::sync_enqueue_row_push_conn`. The background worker awaits
  `sync::notifier::notified` and runs one tick after a short debounce
  (1.5 s normally, 60 s while a meeting is recording so the live transcript
  hot path doesn't trigger a Turso round-trip every couple of seconds).
- **Cross-device pull safety net.** When no local writes happen the worker
  still wakes every **15 minutes** and runs a pull tick to pick up edits
  from another signed-in device.
- **Online safety net.** `useOnlineCloudSync` still fires
  `trigger_cloud_sync_now` on `navigator.onLine`, so coming back from
  airplane mode drains the queue immediately.
- **Shutdown flush.** `main.rs` intercepts the main window's close request
  and runs one final `push_tick::flush_with_deadline(8 s)` before
  `app.exit(0)`. A user who finishes a meeting and quits Lumen still
  uploads the session as long as the network responds within eight
  seconds.
- **Manual catch-up.** Settings → Cloud sync exposes a **Sync now** button
  that just invokes `trigger_cloud_sync_now` — useful after a long offline
  period or for sanity-checking during onboarding.

The push round count is now defaulted to **10** (still 200 rows / round =
up to 2 000 rows per kick) instead of the previous 40. With the
event-driven model the queue drains continuously instead of in large
periodic bursts, so the high cap stopped paying for itself. The env
variable `LUMEN_CLOUD_SYNC_MAX_PUSH_ROUNDS` still overrides it for
operators that need faster catch-up on large libraries.

### D.6. Realtime (Phase 3)

Once the polling sync is solid, swap the foreground pull for Supabase
Realtime channels filtered by `user_id`. Same fallback to polling on
disconnect. Not in v1; the protocol above is correct without it.

## E. Audio stays local — handling "audio not on this device"

Audio is **never** uploaded. The cloud knows which device captured it via
`recording.origin_device_id`. Every other device renders an honest UI for
the case where the audio file isn't present.

### E.1. Detection (already partly built)

`get_meeting_playback_path` in `ipc/pipeline.rs` already returns
`playback-failed` events when the encrypted file isn't on disk. We extend
its decision tree to distinguish the new case:

```
┌─ recording row exists? ───────────────────────────────────────────┐
│  no  → playback-failed { code: "recording_missing" }              │
│  yes → encrypted_path file exists on disk?                        │
│        yes → decrypt → playback-ready (current happy path)        │
│        no  → origin_device_id == this device.id?                  │
│              yes → playback-failed { code: "audio_file_lost" }    │
│                    (user had it, then nuked the file)             │
│              no  → playback-failed {                              │
│                       code: "audio_on_other_device",              │
│                       deviceLabel: <from device table>,           │
│                       devicePlatform: 'macos' | 'windows' | ...   │
│                    }                                              │
└───────────────────────────────────────────────────────────────────┘
```

The first two codes already exist (or will be added in §G integration); the
third is new and is the headline change.

### E.2. UI — `audio_on_other_device`

`SessionDetail.PlaybackTab` and `LiveTranscript`'s audio-playback wiring
already render a `PlaybackUnavailable` panel for failure codes (we built
this in brief 0011). We grow it to handle the new code:

```
┌──────────────────────────────────────────────┐
│  🖥️                                          │
│  Audio is on another device                  │
│                                              │
│  This recording was captured on              │
│  Numan's MacBook Pro (macOS).                │
│  Open Lumen on that device to listen.        │
│                                              │
│  ✓ Transcript, recap, and notes are          │
│    available on every signed-in device.      │
└──────────────────────────────────────────────┘
```

Same component, new message + glyph. No new tab, no new route — Audio
Playback continues to be a first-class tab, it just renders this card
instead of a player when the file isn't here.

### E.3. Affordances elsewhere in the app

- **Sessions list** — a small device-name chip next to each row indicates
  which machine has the audio. Click → tooltip: "Audio is on <device>".
- **Transcript / Recap tabs** — fully usable on every device. The "click
  timestamp to jump audio" button on transcript lines, and the recap
  timestamp pills (brief 0013), gracefully degrade: clicking still
  navigates to the Audio Playback tab, which then shows the
  "audio-on-other-device" card. We do **not** silently swallow the click.
- **Settings → Devices** — list every device the user has signed into,
  with last-seen and a "Remove device" affordance. Removing a device
  doesn't delete its recordings; it just stops counting that device as a
  source for them.

### E.4. Transferring audio between devices (out of scope, mentioned)

Users will ask "can I move the audio to my new laptop?" — yes, by copying
`~/.lumen/recordings/<meeting_id>/*.enc` and the local key material
manually. We don't ship a UI for this in v1 because it requires moving the
encryption key, which has real security implications. Future Phase: an
opt-in "Export this recording" → encrypted .lumen-pack file with key
included, decryptable on the other device. Not promised in this brief.

### E.5. What `recording.encrypted_path` looks like in the cloud

The string is stored as-is (e.g. `~/.lumen/recordings/<uuid>/<ts>.wav.enc`).
On another device the path is meaningless; we use it only to compare
against the *local* filesystem when this is the origin device. The other
devices only ever read `origin_device_id` and ignore `encrypted_path`
entirely.

## F. Local-only profile path

We do not break the offline-first promise. The first-run wizard's "Use
Lumen offline" choice writes `settings.cloudProfile = null` and the sync
engine never starts. Every existing local-only feature works unchanged.

Switching modes:

- **Local → cloud**: an in-app upgrade flow signs the user in, marks every
  existing local row as `pending_push`, and runs a one-time initial sync.
  Audio remains local-only unless the user opts in (E.4.b).
- **Cloud → local**: signs out, leaves the local DB untouched, stops the
  sync engine. The next sign-in re-enables sync against the same account.

## G. Security

- **Audio never leaves the device.** Strongest possible guarantee for the
  most sensitive byte stream we hold — there is no cloud surface to
  compromise.
- DB rows are not E2E-encrypted in v1. Transcripts, recaps, and notes are
  protected in transit (TLS) and at rest (Turso server-side encryption)
  but a server compromise would leak plaintext text. **Documented in the
  Privacy page in the app and in README.** Acceptable for v1; meaningful
  E2E for text rows is a Phase 3 conversation (per-user keypair stored in
  OS keychain, encrypt-then-store, server-side search becomes harder).
- Auth tokens never touch SQLite; they live in OS keychain via Stronghold.
- App-enforced user scoping is non-negotiable. We add a Rust integration
  test that runs the full sync engine as user A and asserts user B's rows
  return zero, **and** a debug-build query-shape assertion that panics
  if any cloud query lacks `user_id = ?`. See §C.

## H. Free-tier ceiling — where does it break

Working assumptions: average user does 1 meeting / day, 1 hour each.

| Resource                       | Free cap                | Hours of recording until cap     |
|--------------------------------|-------------------------|----------------------------------|
| Turso storage (metadata only)  | 9 GB                    | ~78 000 hr (~21 yrs daily 1 hr)  |
| Turso row reads / mo           | 1 000 000 000           | Effectively unlimited            |
| Turso row writes / mo          | 25 000 000              | ~34 000 hr/mo of live recording  |
| Turso databases                | 500                     | n/a (used as 1-shared in v1)     |
| Supabase Auth MAU              | 50 000                  | n/a                              |
| Project pause inactivity       | None                    | Turso doesn't pause              |

**There is no realistic free-tier ceiling for a single user.** The first
constraint a power user would plausibly hit is the **25 M writes/month**
limit, and that requires ~34 000 hours of live recording in a single month
— roughly 47 24/7 streams in parallel.

The upgrade path, when it ever bites:
- **Turso Scaler** ($29/mo) — 24 GB storage, 100 B reads, 100 M writes,
  unlimited databases.
- Supabase Auth stays free; their paid Pro tier ($25/mo) only matters if
  we ever cross 50 000 MAU.

## Phasing

### Phase 1 — Auth + library sync (the whole thing in one shot)

Because audio doesn't sync, the v1 surface is much smaller than the
original brief assumed — it's effectively one phase.

- A: Supabase Auth (email + Apple + Google), first-run wizard,
  Stronghold-backed token storage, deep-link OAuth callback.
- B: local schema migrations — `user_id` / `updated_at` /
  `origin_device_id` on every synced table, new `device` and `sync_state`
  and `sync_cursor` tables.
- C: Turso project bootstrap — apply local `SCHEMA` + `MIGRATIONS` to
  the cloud DB, layer the sync-protocol columns, build the
  `cloud_db.rs` scoped-query helpers + debug-build query-shape assertion.
- D.1–D.5: push / pull engine, conflict resolution, polling cadence.
- E: `audio_on_other_device` failure code + UI panel + device-name chips
  in Sessions list + Settings → Devices page.
- F: local-only mode stays first-class. Upgrade flow from local-only to
  cloud-synced.
- G: privacy doc updated; integration tests for user-isolation.

**Acceptance**: install Lumen on a second machine, sign in, see every
meeting, transcript, recap, and note from the original machine — and a
clear "Audio is on your other machine" panel when opening the Audio
Playback tab. Original machine still plays audio normally.

### Phase 2 — Realtime + better conflict UX

- Replace foreground pull polling with Turso's libsql-server change-stream
  subscription (or fall back to Supabase Realtime via a tiny edge function
  that watches Turso). Goal: cross-device edits show up within a second.
- "This section was edited on another device" inline badge in the recap
  editor, similar to the existing manual-edit indicator (brief 0013).

### Phase 3 — Hardening + E2E for text

- E2E encryption for transcript / recap / notes text. Per-user keypair in
  OS keychain; server stores ciphertext only. FTS rebuild happens
  client-side (we already do this locally — moving it cloud-side is the
  trade we'd be giving up).
- Per-user Turso database (multi-DB schemas) for DB-level isolation —
  Phase 3 because it changes the connection-routing model.

### Phase 4 — Power features

- Encrypted `.lumen-pack` export so a user can move audio between their
  own devices (E.4 follow-up).
- pgvector-equivalent cross-device voice search if libSQL's vector
  extension is mature by then (it's on Turso's roadmap).

## Open questions

1. **Apple Sign In on Windows / Linux?** Supabase Auth supports the web
   flow on every platform, so a Windows / Linux user can still sign in
   with Apple. Confirm the deep-link round-trip works on Windows
   WebView2 (the OAuth callback uses a custom `lumen://` URI scheme).
2. **Stronghold vs `keyring` crate?** Stronghold is heavier but is the
   Tauri-blessed path. `keyring` is simpler and uses the same OS APIs.
   Decision before Phase 1 implementation starts.
3. **Sign-out semantics for local data?** Default: keep `~/.lumen/lumen.db`
   and all encrypted recordings intact; drop only the JWT in keychain. Next
   sign-in re-attaches the same install to the account. Alternative: wipe
   local DB on sign-out for shared machines. Likely a Settings toggle.
4. **Do voice embeddings sync?** They are 2 KB BLOBs and they make
   cross-device voice memory work — strongly want to sync. They are also
   the most "biometric" data we hold, which raises the privacy bar.
   Default proposal: sync, gated behind a Settings toggle that defaults
   on.
5. **Device-removal flow.** When the user removes a device from Settings
   → Devices, do we (a) hide all recordings whose `origin_device_id`
   points at that device from the Sessions list, (b) keep them visible
   but always render the audio-on-other-device panel, or (c) keep them
   visible with no special treatment? Default proposal: (b) — the
   transcript and recap are still useful, the audio is honestly marked
   as inaccessible. The user can move audio with the future
   `.lumen-pack` export.
6. **`recording.encrypted_path` privacy.** The local filesystem path
   leaks the user's home directory layout (e.g. `/Users/Numan/.lumen/...`)
   to the cloud DB. Mitigation: store only the basename
   (`<recording_id>.wav.enc`) in the cloud copy of the row; the local
   row keeps the full path.

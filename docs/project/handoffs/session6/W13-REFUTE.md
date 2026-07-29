# W13-REFUTE — adversarial verification of W13 transcript_document egress audit

**Agent:** adversarial verifier (W13-REFUTE)
**Started:** 2026-07-29
**Status:** IN PROGRESS — appended live after every attempt, including failed ones.
**Target doc:** `docs/project/handoffs/session6/W13-transcript-document-egress.md`

**Constraints honoured:** read-only git only; live `~/.lumen/lumen.db` NOT opened
(working from `<scratch>/lumen-copy.db`); no remote Turso inspection; no names,
emails, tokens, or principal UUIDs recorded.

## Attack plan (priority order)
1. F6 "sync is ARMED and HAS RUN" — the inversion of a prior retraction. Highest value.
2. F3 "`pending_speechmatics_identifiers` is a biometric template (Art. 9)".
3. F5 "6 of 7 templates survive only in the frozen snapshot (Art. 17)".
4. F1/F2 plaintext + PII enumeration (least time; check for seal-before-bind).
5. F4 "no consent check on the transcript_document push block" (check upstream gates).

## Log

### TARGET 1 / F6 — "Sync is ARMED and HAS RUN"

**VERDICT: conclusion SURVIVES. Reasoning is WRONG on 4 of its 5 pillars.**
I could not break the conclusion — I found a *stronger* receipt than W13 had, in
data W13 itself quoted but misread. The stated *force* of each pillar is wrong.

#### R1 — pillar 2 (`cloud_sync_last_success_unix_ms`) — **REFUTED as evidence of a push**
- `apps/desktop/src-tauri/src/sync/push_tick.rs:197-198` (doc comment on the static):
  *"Wall-clock Unix ms of the most recent successful Turso ping + push tick **(any rows or
  none)**."*
- Only call site: `push_tick.rs:766`, guarded at `:765`
  `if push_ok && pull_ok && !hit_round_cap && pending_after == 0 { record_successful_sync(db); }`.
  `push_once_after_ping` returning `Ok(false)` (nothing claimed) `break`s the loop at `:732`
  leaving `push_ok == true`. An **empty queue satisfies every conjunct**.
- Net: the 2026-07-28T16:33:19Z stamp proves *ping + pull succeeded and the queue was empty*.
  It does not prove a single row was uploaded, let alone a `transcript_document`.

#### R2 — pillar 5 (`row_version` in the teens ⇒ pushed repeatedly) — **REFUTED**
- `apps/desktop/src-tauri/src/db/transcript_document.rs:892-903`, the UPDATE branch of
  `upsert_transcript_document_row`: `row_version = row_version + 1`. This is a **purely local**
  write path (every re-serialisation of the document).
- The push does **not** bump local: `sync/turso.rs:1237-1257` writes `row.row_version` (the local
  value) to the remote; `db/mod.rs:3803-3821` `sync_mark_in_flight_as_clean` only DELETEs the
  queue row. Nothing on success increments local `row_version`.
- Empirical: histogram from the read-only copy — `1×1, 2×47, 3×101, 4×7, 5×4, …, 34×1`.
  62% of rows sit at 2 or 3, i.e. "created + one or two post-meeting rewrites". That is the
  signature of local editing, not of uploads.

#### R3 — pillar 3 (`user_id` non-NULL on all 239) — **REFUTED as evidence of transmission**
`transcript_document.rs:880` resolves `user_id` locally via
`resolve_replicated_user_id_for_meeting_conn` and binds it in both the INSERT (`:927`) and the
UPDATE (`:899`) branch. Stamped **at local row write**. Proves identity association, not egress.

#### R4 — pillar 6 (`sync_state` = 0 ⇒ "fully drained" ⇒ pushed) — **WEAKENED, and mis-cited**
At least four deletion paths remove `transcript_document` queue rows **without any push**:
- `transcript_document.rs:781-791` `clear_transcript_document_push_queue_tx`, called from the
  **pull-adopt** path `:735` and from `db/mod.rs:3299` `heal_transcript_push_stale_local`;
- `transcript_document.rs:1029-1036` (empty-relational branch of
  `sync_transcript_document_snapshot`) DELETEs the queue row and the document;
- `db/mod.rs:3825-3837` `sync_purge_obsolete_queue_rows` deletes `state='clean'` rows.
  Note `transcript_document` is **not** in that function's legacy-table list.
So "empty queue ⇒ everything enqueued was pushed" is not a valid entailment.
**Citation errors:** W13 cites `db/mod.rs:3461-3479` and `:3483-3494` for these two functions.
Actual lines are **3803-3821** and **3825-3837**. `db/mod.rs:3482-3504` is transcript
*conflict-resolution* code, not the queue drain — a reader "verifying" W13 would read the wrong
function.

#### R5 — pillar 1 (`.env` opt-in) — **SURVIVES on reachability, WEAKENED on "entire opt-in"**
- Attack failed: `.env` **does** reach the desktop process. `apps/desktop/src-tauri/src/main.rs:151-189`
  `load_optional_dotenv_files()` (dotenvy, `Cargo.toml:55`) loads `~/.lumen/.env`, repo-root
  `.env`, `apps/desktop/.env`, `apps/desktop/src-tauri/.env`, called from `main.rs:234` before
  anything reads env. `push_tick.rs:288-292` reads it at runtime — not compiled out.
- But W13's *"Non-empty URL is the **entire** opt-in"* is **false**. `sync/turso.rs:40-65`
  `remote_credentials()` additionally requires a resolvable bearer **and**
  `cloud_sync_remote_actor_ready()` (`turso.rs:12-24`: a Supabase session user id, or
  `LUMEN_CLOUD_SYNC_HEADLESS=1` + env token). `push_tick.rs:607-609` returns `Paused` when
  `cloud_sync_paused` is set in settings. The URL is necessary, not sufficient.

#### R6 — pillar 4 (`sync_pull_cursor`) — W13 **quoted the wrong row and missed its own best evidence**
W13 quotes `pulled_through` 2026-06-27 / `last_synced_at` 2026-07-06 and concludes only "the
remote table is live". There are **three** principals in `sync_pull_cursor`. The row that matters
(principal hash `P:ec8f2ce3`, the one owning 204 of the 239 documents) reads:

| principal (hashed) | table | pulled_through | last_synced_at |
|---|---|---|---|
| P:4291ce91 | transcript_document | 2026-06-27T06:56:34.395Z | 2026-07-06T09:38:05.758Z |
| **P:ec8f2ce3** | transcript_document | **2026-07-28T14:47:43.666Z** | **2026-07-28T14:47:48.751Z** |
| P:4a647de7 | transcript_document | 0 | NULL |

#### R7 — **THE ACTUAL TRANSMIT RECEIPT** (stronger than anything in W13)
Mechanism, verified:
- `sync/pull_tick.rs:783-785` — `if rows.is_empty() { return Ok(()); }`. The cursor is advanced
  **only when the remote actually returned rows**.
- `pull_tick.rs:788-792` — `batch_max` = max of `transcript_document_pull_watermark(r)`;
  `sync/turso.rs:2319-2321` — that watermark **is the remote row's `updated_at`**.
- `sync/turso.rs:2362-2381` — the fetch reads the **remote** `transcript_document` table
  (`SELECT meeting_id, content, … WHERE updated_at > ?1 AND (… user_id = ?3 …)`).

Therefore `pulled_through = 1785250063666` for `P:ec8f2ce3` means the **remote Turso
`transcript_document` table held a row whose `updated_at` was exactly 1785250063666**.

Local corroboration (read-only copy):
- newest local `transcript_document`: `updated_at` = **1785250063666** (2026-07-28T14:47:43.666Z,
  the identical millisecond), `user_id` = P:ec8f2ce3, `content_size` = **1,056,305 bytes**,
  1,002 segments, `doc_schema` 3, `model = live_soniox`, `created_at` 14:45:46.132Z, `row_version` 3.
- that meeting was **recorded on this machine**: its `recording` row has an `encrypted_path`
  under this host's `~/.lumen/recordings/…/*.wav.enc`, non-null `origin_device_id`,
  `meeting.started_at` 14:08:35Z → `ended_at` 14:45:46.565Z, duration 2,215,046 ms.
- the pull that recorded the cursor finished **5.085 s after** the document's local `updated_at`.

A remote row carrying the exact millisecond of a document created on this device from a local
recording cannot be coincidence. **A ~1.0 MB gzip transcript document of this owner's meeting
was on the Turso remote on 2026-07-28.** F6's conclusion holds — on evidence W13 did not use.

#### R8 — non-egress explanations attempted and **failed**
- *"transcript_document is not enrolled in the enqueue set"* — false.
  `db/mod.rs:2495-2502` `sync_enqueue_meeting_cloud_push_scope_conn` force-enqueues
  `T::TranscriptDocument` for every meeting.
- *"there is a gate upstream of the push block"* — false. `transcript_document.rs:985-1014`
  `transcript_document_row_for_cloud_push` is a bare `SELECT … FROM transcript_document
  WHERE meeting_id = ?1` with no consent/scope/seal predicate.
- *"the queue drained purely via pull-adopt, nothing went up"* — does not save it: the pull-adopt
  path only fires when the **remote already holds the document**, which is itself egress.
- *"the last-success stamp is stale/from another config"* — survives as a possibility, but is
  now irrelevant: the receipt is the pull cursor, not the stamp.


---

### WORSE DEFECT FOUND — the LUM-0159 remediation resurrects erased biometric templates

**This outranks every target below. It is a defect in the fix W13 says it implemented,
not in W13's analysis.**

`db/mod.rs:3871-3944` `scrub_vendor_speaker_prints_from_documents`, wired to run **on every
DB open** at `db/mod.rs:2038-2046`, does two things: it strips the Speechmatics prints out of
the stored `transcript_document` blobs (correct, and it bumps `row_version` + re-enqueues so
the polluted remote copy is overwritten — also correct), **and** at `:3912-3918` it writes each
print back into the live `speaker` table:

```sql
UPDATE speaker SET pending_speechmatics_identifiers = ?1
 WHERE id = ?2
   AND (pending_speechmatics_identifiers IS NULL
        OR pending_speechmatics_identifiers IN ('', '[]'))
```

The `'[]'` state is not "never had one" — the column is `TEXT NOT NULL DEFAULT '[]'`
(`db/mod.rs:270`), so `'[]'` is **simultaneously** the default *and* the post-removal state
written by every intentional-removal path:
- `db/mod.rs:7352-7357` `take_pending_speechmatics_identifiers_for_speaker` — consumption at
  `speaker_rename`;
- `db/mod.rs:8440` speaker-merge (`take_` from the source row);
- `db/mod.rs:8711-8715`, inside the **voice-library wipe**, whose own comment reads:
  *"Clear any pending Speechmatics identifier stashes — they would otherwise re-seed the
  library on the next `speaker_rename` call"*, alongside `:8692-8694`
  *"…backfill paths cannot resurrect a profile from a stale speaker.name."*

The new backfill does exactly what that wipe was written to prevent, and cannot tell the three
cases apart.

**Measured on the owner's corpus (read-only copy):**

| | count |
|---|---|
| doc-borne Speechmatics prints | 7 (on 7 distinct speaker ids) |
| whose live `speaker` column is `'[]'` → **backfill WILL write** | **6** |
| whose live column is already populated → backfill skips | 1 |
| live `speaker` rows at `'[]'` overall | 1,753 of 1,754 |
| `voice_profile_identifier` rows | 0 |
| `voice_profile` rows | 23 |

All 7 print-bearing speaker rows are currently `name IS NULL`, `voice_profile_id IS NULL`,
`match_source = 'unknown'` — the exact post-state of `db/mod.rs:8696-8704`. (That the wipe
specifically ran is an **inference**, not verified; but it does not matter — all three clearing
paths are intentional removals and the backfill reverses all three.)

**Net:** on the next app open with this code, six GDPR Art. 9 biometric templates that local
storage had discarded are silently written back into the live relational table. Only a
`log::warn!` marks it. This converts W13's Art. 17 finding (F5 — "erasure does not reach the
snapshot") into a strictly worse one: **erasure is actively undone from the snapshot**, on a
schedule (every launch), by the privacy fix itself.

Mitigating: `speaker` is not on the sync plane (`sync/turso.rs:304-310`
`LEGACY_DROPPED_REMOTE_TABLES` includes `speaker`), so the resurrected copies are local-only.
The defect is retention/erasure, not egress.

**Not a fix, an observation** (per rules of engagement, nothing was changed): the write-back at
`:3912-3918` needs a way to distinguish "never had one" from "removed", or should simply not
run — the document-side strip alone already achieves the stated egress goal.

---

### TARGET 2 / F3 — "`pending_speechmatics_identifiers` is a biometric template, Art. 9"

**VERDICT: conclusion SURVIVES. The stated technical evidence is REFUTED and must be replaced.**

#### Independently reproduced (VERIFIED, my own extraction from the read-only copy)
7 identifiers, 7 distinct, all **1,564 base64url chars → 1,173 bytes**, common prefix exactly
**73 bytes**, body **1,100 bytes**, pairwise difference **1088/1100 = 98.91%**. Every number in
W13 reproduces exactly. Header bytes (model id `m`, two 8-byte b64 values `s` and `t`, `v=1`)
also reproduce.

#### R9 — "1,100 bytes is consistent with ~275×f32 / ~550×f16 / ~1100×int8 — i.e. a speaker
embedding vector" — **REFUTED by the bytes**
The parent's suspicion is correct; this is numerology. Measured on all 7 bodies:

| body | distinct byte values | entropy | χ² vs uniform (df=255) |
|---|---|---|---|
| 0–6 | 250–256 | **7.786 – 7.849 bits/byte** | **222 – 305** (crit ≈293 @ p=.05) |

That is statistically indistinguishable from uniform random. Numeric-structure tests on body 0:
- as float32 (either endianness): only **35 of 275** values (12.7%) land in `[1e-6, 1e3]`. A real
  embedding would be ~100%.
- as float16 LE: 96.2% "finite" but `absmax = 6.42e4` (f16 saturates at 65504) — noise, not a vector.
- as int8: mean 2.46, **std 72.6**, full −128…127 span — uniform, not a quantised embedding.

So the 98.91% difference is exactly what *any* ciphertext/compressed/random payload gives. It
carries **zero** information about whether an embedding is present. W13's inference chain here
does not hold.

#### R10 — the "carries vs. references" question, which is the whole claim — resolved **for**
W13, on evidence W13 did not cite
W13 cites only the realtime doc, which is genuinely silent: it says the identifier is generated
from the speaker's audio and replayed into a later job's `speaker_diarization_config.speakers`
(`<scratch>/speech-to-text_realtime_speaker-identification.md:9, 41-51, 55-76`). **A
server-resolved handle fits that description equally well** — W13 over-read it, and its own
"what would overturn this" test is mis-specified.

The decisive vendor text is in a different mirrored page,
`<scratch>/sm_deployments_container_speaker-identification.md:5, 18`:

> "These secrets are used to generate and validate speaker identifiers."
> "the Transcriber will continue to accept identifiers **encrypted with older secrets** while
> using the most recent secret for generating new identifiers."

Secrets are mounted read-only into the **transcriber container** via
`SM_SPEAKER_ID_SECRETS_DIR` (`:20-33`). A self-contained on-prem container that *validates* an
identifier using only a locally mounted secret cannot be dereferencing a row in a central
database — there is no central database in that deployment. Therefore the identifier is a
**self-contained payload encrypted under a Speechmatics-held secret**, not a handle. The
recognising material does travel in the blob. The uniform-random body measured above is the
ciphertext, which is why the embedding-shape test fails.

#### Corrected force
- Art. 4(14)/Art. 9 classification **stands**: derived by technical processing of a person's
  voice, used for the purpose of uniquely identifying that person. Encryption under a *third
  party's* key is an Art. 32 security measure, not a change of category (Recital 26).
- W13's sentence *"the identifying power is the 1,100 high-entropy bytes"* should read *"the
  1,100 bytes are ciphertext of vendor-held recognition material; the identifying power is
  realisable by anyone able to submit the blob to Speechmatics"*.
- Practical severity is **lower than W13 implies for the blob in isolation**: a party holding the
  Turso replica cannot extract voice features or match a voice offline. W13's own hedge (the
  blob is co-located with 183 names in the same document) is what actually carries the severity,
  and that part is sound.

**Severity: keep HIGH, but on the co-location + ungated-egress grounds, not on "raw voiceprint
in the clear".**

---

### TARGET 3 / F5 — "6 of 7 templates survive only in the frozen snapshot (Art. 17)"

**VERDICT: SURVIVES. Arithmetic and join independently reproduced.**

My own join against the read-only copy: 7 doc-borne prints on 7 distinct speaker ids; 6 map to
live `speaker` rows at `'[]'`/empty; 1 maps to a populated row (`len=1568`); 0 live-only.
`voice_profile_identifier` = 0 rows. Identical to W13's table.

The parent's proposed break — *"'present only in the document' may just be a column that is
transient by design"* — **fails**, and inspecting it makes F5 stronger, not weaker:
- `take_…_for_speaker` (`db/mod.rs:7334-7360`) does consume-and-clear at `speaker_rename`; that
  is by design.
- But the consumed value is supposed to land in `voice_profile_identifier`, and that table has
  **0 rows** — so the downstream copy does not exist either.
- And all 7 speaker rows are `name IS NULL` / `voice_profile_id IS NULL` /
  `match_source='unknown'`, i.e. every relational trace of the person is gone.
So the relational plane is fully clean and only the gzip blob retains the Art. 9 material. That
is precisely the Art. 17 failure W13 describes.

No other code path clears the document. `strip_vendor_speaker_prints`
(`transcript_document.rs:823-830`) and the on-open scrub (`db/mod.rs:3871`) are both new in this
uncommitted working tree — and see the WORSE DEFECT section above for what the scrub also does.

---

### TARGET 4 / F1 + F2 — plaintext at rest, PII enumeration

**VERDICT: SURVIVES. Reproduced end-to-end. The "sealed before binding" rescue does not exist.**

Independently measured on the read-only copy: **239 rows**, **239** begin `1F 8B 08`, **239**
decompress with a bare `gzip.decompress` and **no key material**, `sum(content_size)` =
**6,164,402** — every figure matches W13.

Codec: `apps/desktop/src-tauri/src/db/document_codec.rs:1-20` is pure `flate2`
(`GzEncoder`/`GzDecoder`), `sha2` is imported only for the semantic-equality helper. No crypto.

Transport: `sync/turso.rs:1206` `let content: Vec<u8> = row.content.to_vec();` then bound at
`:1216` (non-OCC path), `:1245` (OCC UPDATE) and `:1271` (OCC INSERT). `remote_execute`
(`turso.rs:103-110`) is a one-line `with_remote_timeout_dyn(label, conn.execute(sql, params))`
— no wrapping, no sealing, no per-column transform. **Verbatim gzip bytes reach the Turso
statement.** TLS in transit is irrelevant to the claim and does not rescue it.

---

### TARGET 5 / F4 — "the `transcript_document` push block has NO consent check"

**VERDICT: SURVIVES. I looked for the upstream gate the parent hypothesised; there is none.**

- Push block `sync/push_tick.rs:1656-1745` re-read in full: claim → `transcript_document_row_for_cloud_push`
  → `transcript_force_cloud_push_pending` (a *force* flag, not a consent gate) →
  `upsert_transcript_document_remote{,_force}`. No scope, consent, seal or third-party predicate.
- **At the reader:** `transcript_document.rs:985-1014` `transcript_document_row_for_cloud_push` is
  a bare `SELECT … FROM transcript_document WHERE meeting_id = ?1` returning `Option`. No gate.
- **At enqueue:** `db/mod.rs:2495-2502` `sync_enqueue_meeting_cloud_push_scope_conn` force-enqueues
  `T::TranscriptDocument` for **every** meeting unconditionally. No gate.
- **At claim:** `db/mod.rs:3751-3798` `sync_claim_pending_push_batch` is table-agnostic
  (`WHERE state = 'pending_push'` ordered by `SYNC_STATE_CLAIM_ORDER_BY`). No gate.

Contrast verified: the `voice_profile_identifier` path *is* gated — `push_tick.rs:1460-1470`
matches `IdentifierPushDecision::{Allowed,Suppressed,Missing}` (enum at `db/mod.rs:1163`;
`is_allowed` is `#[cfg(test)]` at `:1180/:1194`; `identifier_egress_is_sealed` at `:1152`;
producer `voice_profile_identifier_row_for_cloud_push` at `:4457`). F4's asymmetry claim is real.

---

### CITATION AUDIT — every `db/mod.rs` line reference in W13 is stale

Verified against the current working tree. `push_tick.rs:1460-1470`, `push_tick.rs:287`,
`transcript_document.rs:316`, `voiceprint_sync.rs:78` and the `turso.rs` references all resolve
correctly. **Every `db/mod.rs` reference does not:**

| W13 cites | actually at | symbol |
|---|---|---|
| 862 | **1194** | `IdentifierPushDecision::is_allowed` |
| 848-850 | **1180** | the `#[cfg(test)]` on it |
| 1074-1076 | **1142** | "Narrowing the code is the resolution taken" |
| 1084-1086 | **1152** | `identifier_egress_is_sealed` |
| 3461-3479 | **3803-3821** | `sync_mark_in_flight_as_clean` |
| 3483-3494 | **3825-3837** | `sync_purge_obsolete_queue_rows` |
| 4012-4065 | **4457** | `voice_profile_identifier_row_for_cloud_push` |
| 4038-4042 | **4487** | "print harvested from Speechmatics `SpeakersResult`" |
| 6885-6912 | **7334-7360** | `take_pending_speechmatics_identifiers_for_speaker` |
| 9721-9723 | **10142-10143** | "can never read it" |
| 9728-9729 | **10148-10149** | "your own voice only … never synced" |
| 9767 | **10187** | consent-copy SHA-256 pin |
| 15290-15294 | **15869-15872** | the pin's test |

Offsets are not uniform (+68 to +449), so this is not one insertion — the citations were taken
before the auditor's own `db/mod.rs` edits landed and were never refreshed. `db/mod.rs:3482-3504`,
which W13 points at for the queue drain, is actually **transcript conflict-resolution** code: a
reader following the citation reads the wrong function and could plausibly "confirm" the wrong
thing. **F8's two quotes are otherwise verbatim-correct** (checked against `db/mod.rs:10132-10154`).

---

### CONSTRAINT RE-VERIFICATION
Live `~/.lumen/lumen.db` re-checked at end of run: mtime **Jul 28 22:33:07**, size
**66162688** — **identical to the baseline**. Never opened; all queries ran against
`<scratch>/lumen-copy.db` via `file:…?mode=ro`. No git state-changing command was run. No
credential, token, principal UUID, email or person's name was written to any file (principals
appear only as salted-free sha256 prefixes `P:xxxxxxxx`). No remote Turso query was issued.

---

### Minor, recorded for completeness — two writers bypass the LUM-0159 serialisation strip

`upsert_transcript_document_row` (`transcript_document.rs:855-871`) is described as *"the*
*biometric egress choke point… every write path that persists a transcript document funnels*
*through here."* Two writers do not:
- `transcript_document.rs:795-808` `align_transcript_document_bytes_conn` — writes a raw blob
  (callers: `sync/conflict.rs:143,159`, `db/mod.rs:3267`, `db/mod.rs:3500`);
- `transcript_document.rs:749-778` `overwrite_transcript_document_from_remote_tx` — writes remote
  `content` verbatim (pull-adopt path).
Both carry *remote* bytes, so a pre-fix polluted document pulled from another device lands in
local `content` un-stripped and is push-eligible until the next launch. The on-open scrub
(`db/mod.rs:2033-2037`) explicitly anticipates this ("a document pulled from an older device"),
so the window is bounded by one app session rather than unbounded. Low severity; the "every
write path funnels through here" wording in the doc comment is nonetheless inaccurate.

### Re-read of the target doc before finishing
`docs/project/handoffs/session6/W13-transcript-document-egress.md` re-checked at end of run —
243 lines, unchanged from the version attacked (still ends at the `embedding_b64` NEGATIVE
result). No new sections landed. Live DB re-verified again: mtime `Jul 28 22:33:07`,
size `66162688`.

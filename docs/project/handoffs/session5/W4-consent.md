# W4 — LUM-0149 consent blockers (session 5, security-privacy-auditor)

Read-only git. Read-only copy of `~/.lumen/lumen.db` taken with
`sqlite3 "file:$HOME/.lumen/lumen.db?mode=ro" ".backup <scratch>/lumen-copy.db"`.
No credentials read, no remote Turso contacted. Verified-vs-assumed marked throughout.

---

## §0 BASELINE RE-VERIFIED (evidence tier 1 — owner's real DB, 2026-07-29)

The "nothing has left the device" state is **unchanged**:

| measure | value |
|---|---|
| `voice_profile_identifier` rows | **0** |
| `sync_state` rows (push queue) | **0** |
| `voiceprint_sync_consent` rows | **0** |
| `voice_profile` rows | 23 |
| `voice_profile` rows with ciphertext | **0** |
| `app_meta.self_voice_profile_id` | **UNSET** |
| `voiceprint_wipe_outbox` rows | 0 |
| meetings | 334 |

**Default OFF — what I can and cannot prove.** `crypto/voiceprint_key.rs:46-55`
`voiceprint_sync_enabled()` is `std::env::var("LUMEN_VOICEPRINT_SYNC") … .unwrap_or(false)`.
That is a **runtime** default, not a compile-time one — I will not repeat the stronger claim.
What I verified: `grep -rn LUMEN_VOICEPRINT_SYNC` over the whole repo (excluding
`node_modules`/`target`) returns **exactly two hits, both the definition and its doc comment**
— no build script, tauri config, CI file, shell script, or `.env` sets it, and
`apps/desktop/.env` (2 lines) contains no voiceprint/sync key. The *second* gate is
stronger and is a data gate, not a config default: even with the flag on,
`db.voiceprint_push_scope(user_id)` requires an **active consent row** — 0 rows exist.

**New qualifying evidence (does not contradict the above).** `sync_pull_cursor` shows
`voice_profile` **and** `voice_profile_identifier` with a **non-empty** `last_seen_id`
for one user id (watermark 2026-07-13 / 2026-07-27). `pull_tick.rs:advance_cursor` only
writes a non-empty `last_id` when the remote fetch actually returned a row — so the
**remote** `voice_profile_identifier` table has held at least one row for this account.
It could have originated on another device on the same account. Settling it requires
reading remote Turso with the owner's credentials: **owner-gated, not attempted.**
This is exactly why Blocker 2 (withdrawal ⇒ erasure) matters.

Re-measured **after** all code changes (the owner's DB is untouched — read-only copy only):
`voice_profile_identifier` 0, `sync_state` 0, `voiceprint_sync_consent` 0, ciphertext rows 0,
`self_voice_profile_id` UNSET. **No regression to the "nothing has left the device" state.**

---

## §1 BLOCKER 1 — the consent copy was false. FIXED.

**Still held before I touched it (re-verified, line numbers had moved):** copy at
`db/mod.rs:9538-9560` (the "can never read it" clause at `:9547-9549`);
`sync/turso.rs` `upsert_voice_profile_identifier_remote_inner` binds
`row.identifier.clone()` as plain `TEXT` on **both** the non-OCC (`INSERT OR REPLACE`)
and OCC (`VOICE_PROFILE_IDENT_OCC_UPDATE/INSERT_SQL`) paths. Server-readable. Confirmed.

**A `consent_version` mechanism already exists — I did not invent one.**
`VOICEPRINT_CONSENT_VERSION = "voiceprint-sync-v1"` (`db/mod.rs:9530`), `consent_text_sha256()`
(`:9590-9599`) pins the copy by SHA-256, stamped into every consent row along with
`app_version` and `granted_at`.

### Which resolution I chose, and why

**Narrowed the CODE to the copy, not the copy to the code.** `db/mod.rs` gains
`identifier_egress_is_sealed() -> bool` (currently `false`), ANDed into the
existing scope match in `voice_profile_identifier_row_for_cloud_push`. A consented,
in-scope, self print is now `Suppressed` — because the consent that would authorise
it was obtained under a description the code does not honour.

Reasoning, so it can be argued with rather than accepted:
- The alternative (widen the copy) **permanently weakens the product's strongest
  privacy promise** and costs a `consent_version` bump + a re-ask, to enable a path
  that ships **nothing today**: identifiers are only harvested on the vendor
  diarization path, which early-returns under `local_first()` (the compiled
  default) — measured **0 rows** in `voice_profile_identifier` on the owner's DB.
- The data category is **still unverified** — whether a Speechmatics
  `speaker_identifier` is a biometric template or an opaque handle has never been
  settled (no sample exists). Shipping an unverified-category, voice-derived value
  in plaintext under "we can never read it" is the worst of both worlds.
- **Consequence: no new `consent_version`, and nobody is owed a re-ask** — the
  pinned text is byte-identical and its hash test still passes. That is the point
  of this resolution, not an omission. The doc comment on the new predicate states
  explicitly that re-arming it *without* sealing REQUIRES the version bump + re-ask.

### Evidence — fails before, passes after (real egress function, no mock)

New test `db::voiceprint_consent_tests::a_consented_self_print_is_withheld_while_the_column_ships_as_plaintext`
exercises `DbHandle::voice_profile_identifier_row_for_cloud_push` — the function
`sync::push_tick` actually calls, and the only reader of that table for network purposes.
It asserts the consent gate itself is OPEN (`voiceprint_push_scope == Some("vp-me")`) so
the test cannot pass merely because consent is missing.

Flipping `identifier_egress_is_sealed()` to `true` reproduces the pre-fix behaviour exactly:

```
BEFORE (seal gate = true, i.e. scope-only, the shipped behaviour):
  test result: FAILED. 892 passed; 3 failed; 11 ignored
  failing:
    db::voiceprint_consent_tests::a_consented_self_print_is_withheld_while_the_column_ships_as_plaintext
    db::voiceprint_consent_tests::consent_releases_only_the_self_profiles_own_identifier
    db::overlapping_schema_migration_tests::voice_stack_row_for_cloud_push_reads_snapshots

AFTER (seal gate = false, as shipped in this change):
  test result: ok. 897 passed; 0 failed; 11 ignored
```

Two pre-existing tests that had *encoded* the false-promise behaviour were updated, not
deleted, and each now carries the reason.

**Evidence tier: 4 (unit) for the gate; tier 1 (owner's real DB) for "this path has
never shipped a row".** Not verified: behaviour against a live Turso remote.

---

## §2 BLOCKER 2 — withdrawal was not erasure. FIXED (client half).

**Still held:** `sync/turso.rs::wipe_voiceprint_remote` executed exactly two statements —
`VOICE_PROFILE_WIPE_CIPHERTEXT_SQL` and `VOICEPRINT_ESCROW_DELETE_SQL`. Nothing deleted
the plaintext vendor prints.

**A second defect found while reading it, not previously reported:** the old body was
`remote_execute(...).await?; remote_execute(...).await?;` — so a failure on the FIRST leg
meant the escrow row was **never even attempted**. One transport error silently reduced
the erasure to zero, and the only trace was a `warn!` from the caller.

### What changed (`sync/turso.rs`)

1. New `VOICE_PROFILE_IDENTIFIER_WIPE_SQL` — hard `DELETE` (not a tombstone: a tombstone
   retains the `identifier` value, which is the thing being erased). Matches
   `user_id = ?1 OR voice_profile_id IN (SELECT id FROM voice_profile WHERE user_id = ?1)`
   so rows written before the user stamp existed (`user_id` is nullable in the DDL) are
   caught — a wipe that erases only the stamped rows is not an erasure.
2. `wipe_voiceprint_remote` now runs **all three legs even when one fails**, returns the
   first error so the outbox stays pending and the tick retries, and logs at **`error!`**
   with the marker `REMOTE ERASURE INCOMPLETE ... — leg(s) [x, y] failed ... Data may
   remain on the server`, plus per-leg row counts on success.
3. User-facing half (`VoiceprintSyncSection.tsx`): the queued-wipe notice was muted grey
   "deletion is queued", which reads as routine progress. It now reads **"Deletion not
   confirmed yet — your cloud copy has not been erased"** in `--lumen-status-warn-text`.
   The user has just been told the cloud copy is deleted; until the server confirms, that
   is not true.

### Evidence

`sync::turso::occ_guard_tests::withdrawal_wipe_deletes_the_users_plaintext_vendor_prints`
executes the **production SQL constants themselves** against rusqlite — the project's
established no-drift discipline, not a hand-written mock of the statement. It is
self-evidencing: it first runs the **old two-leg wipe** and asserts both of the user's
prints **survive** (the defect, executed), then runs the third leg and asserts they are
gone, another user's print is untouched, and no print value survives.

Wiring is proven at compile time, not by inspection: `VOICE_PROFILE_IDENTIFIER_WIPE_SQL`
is a private module const — if it were referenced only from tests, the **bin** target
would emit `never used`. `cargo check --all-targets` emits no such warning.

### What I could NOT do — say this plainly

- **No end-to-end run against a throwaway local target.** `libsql` is declared
  `default-features = false, features = ["core", "remote", "tls"]` — there is **no local
  builder**, so `wipe_voiceprint_remote` cannot be executed in-process against a real
  libSQL database without adding a crate feature. I did not change `Cargo.toml`.
  Settling it needs either that feature or a live Turso credential (owner-gated).
- **The Postgres shadow plane's `/sync/named-speakers` rows are still NOT erased on
  withdrawal.** Not an oversight and not fixable client-side: `apps/api/src/app.ts:917/924`
  defines **GET and PUT only — there is no DELETE route**. Proposed diff in §5.
- **The self profile's own display name is deliberately not wiped.** After §3 only the
  self profile's name ships under consent, and that is the account holder's own name in
  their own account — ordinary personal data, removable by deleting the profile. Wiping it
  would also break the remote row's `NOT NULL`. Stated as a reasoned boundary, not an omission.

---

## §3 BLOCKER 3 — name scoping was on the wrong plane. FIXED, with an honest limit.

**Still held:** `db/mod.rs::voice_profile_row_for_cloud_push` gates only the three
ciphertext columns; `name` was read unconditionally, and `push_tick.rs` called
`upsert_voice_profile_remote` for **every** queued profile. Twenty lines below, the same
`snap.name` was wrapped in `NamedSpeakerEgressScope` for the Postgres shadow plane — which
runs only under `LUMEN_SYNC_PLANE=postgres`, default Turso (`cloud/sync.rs::parse_sync_plane`).
Two planes, same field, same function, opposite rules.

**`cloud/sync.rs:174` re-checked:** `push_named_speakers` (the raw PUT) has **no
non-test callers**. The only production caller is `push_named_speakers_lww`
(`push_tick.rs:1324`), which filters through `NamedSpeakerEgressScope` before any HTTP
call and returns `Ok(0)` on an empty set — **zero network traffic**, not an empty request.
That gate is sound; the finding was that it was on the quiet plane, and that is now fixed.

### Why not "redact the name on the wire" — this would have destroyed the voice library

`turso::fetch_voice_profiles_changed_since_remote` has **no origin-device filter**, and
`db/mod.rs::apply_voice_profile_from_remote_pull_conn_inner` applies `name = excluded.name`.
A redaction sentinel would therefore round-trip on the next pull and **overwrite the user's
real local name**. Withholding the push has no such failure mode. This is the reason the
implementation is a suppression, not a redaction; anyone re-opening this should not
"simplify" it back.

### What changed

- `db/mod.rs`: new `VoiceProfilePushDecision { Missing, Suppressed, TombstoneOnly, Allowed }`
  + `DbHandle::voice_profile_push_decision`, wrapping (not replacing) the existing reader
  so no other call site changes shape.
- `push_tick.rs`: branches on it. `Suppressed` is **ACKed**, not reverted — same reasoning
  as the identifier path: a row the gate can never release must leave the queue or the
  tick spins on it forever.
- `sync/turso.rs`: `VOICE_PROFILE_TOMBSTONE_ONLY_SQL` + `tombstone_voice_profile_remote`.
  Two properties, both load-bearing: **`name` is absent from the SET list**, and it is
  **UPDATE-only with no INSERT counterpart** — a profile the server never held must not be
  created by its own deletion. Without this, suppressing out-of-scope pushes would have
  introduced a fresh Art. 17 gap ("deleted locally, kept forever remotely").
- `db/mod.rs::set_self_voice_profile` now re-enqueues that profile for push. ACK-on-suppress
  means granting consent does not replay history; without this the user would opt in and
  **nothing would ever sync** until some unrelated edit touched the row. This is a defect I
  would have *introduced*; it is closed in the same change.

### Evidence — each fails before, passes after, self-evidencing

- `db::voiceprint_consent_tests::third_party_display_names_do_not_push_on_the_primary_plane`
  — first executes the **old** path (`voice_profile_row_for_cloud_push` with someone else's
  scope) and asserts it hands back `"Rahim"` in full (the defect, executed), then asserts
  the new decision is `Suppressed`. Also covers: self profile still `Allowed` (the feature
  works), withdrawal closes it for both, and `Missing` stays distinguishable.
- `sync::turso::occ_guard_tests::out_of_scope_tombstone_propagates_without_disclosing_the_name`
  — first runs `VOICE_PROFILE_OCC_UPDATE_SQL` (the pre-fix tombstone path) and asserts the
  display name **is written to the server**, then asserts the new statement propagates
  `deleted_at` while leaving `name` untouched, never INSERTs, and still honours OCC.
- `db::voiceprint_consent_tests::deleting_a_third_party_profile_still_propagates_the_deletion`
- `db::voiceprint_consent_tests::marking_the_self_profile_re_enqueues_it_for_push`

Variants are matched exhaustively rather than through `is_*` predicates, so a future
variant cannot silently satisfy a "nothing was sent" assertion.

### ⚠ THE LIMIT — do not write product copy claiming more than this

**This does NOT make "other people's names never leave your device" true.** Verified by
reading the schema, not assumed:

`db/transcript_document.rs:31-56` `TranscriptSpeakerJson` carries **`name: Option<String>`**
*and* **`pending_speechmatics_identifiers: Vec<String>`** — the same vendor speaker prints
§1 just closed. `transcript_document.content` is **gzipped JSON, not encrypted**
(`document_codec::gunzip_json_bytes`), and `transcript_document` **is** in `SyncPushTable`
with **no consent scoping of any kind**.

Measured on the owner's real DB (tier 1): **183 speaker rows carry a name**, and
**1 speaker row carries a non-empty `pending_speechmatics_identifiers`.** So a vendor
speaker print does exist locally and would ride the transcript to Turso — a fourth egress
path that bypasses the LUM-0149 identifier gate entirely.

`db/transcript_document.rs` is outside my ownership. Proposed diff in §5. **Until it lands,
§1's claim must be stated as "the `voice_profile_identifier` table push path is closed",
never as "vendor prints cannot leave".**

---

## §4 The inherited trap, and `is_allowed` — both settled

### (a) "Owner typed a name = confirmation" — STILL LIVE ON THE VENDOR PATH. Not fixed by me; here is precisely why, and why it is currently safe.

Re-verified (lines moved from `:6987-7006` to `db/mod.rs` ~`:7171` / `speechmatics.rs:1006-1020`):

- `transcription/speechmatics.rs::build_speechmatics_enrollments` sorts user-confirmed
  profiles first, then applies
  `if !user_confirmed && identifiers.len() < gates::MIN_STORED_PRINTS_FOR_WIRE_ONLY { continue; }`.
  **Naming a colleague still lowers the threshold at which THEIR prints ship to
  Speechmatics.** The function takes no consent argument at all.
- **`apps/desktop/src-tauri/src/transcription/**` is on my do-not-edit list.** I did not
  touch it. Exact diff in §5.

**Why it is not shipping harm today, stated as a mechanism rather than a hope:**
identifiers are only harvested on the vendor diarization path, which early-returns under
`buf.local_first()` (`speechmatics.rs:1087`, and again at `:2072`) — the compiled default.
The source table is therefore empty: **0 rows in `voice_profile_identifier`** on the
owner's DB across 334 meetings. `get_voice_profiles_with_speechmatics_identifiers()`
returns nothing, so the enrollment array is never sent. **Severity: LOW as shipped,
HIGH the moment `speaker_identity_source` is flipped to `"vendor"` — that one flag
re-arms the chain and this trap together.**

**What I DID fix, in my region:** the doc comment on
`DbHandle::voice_profile_has_user_confirmation` told the reader to use
`Self::voice_profile_vendor_enrollment_allowed` for vendor egress. `grep -rn
vendor_enrollment_allowed src/` returned **exactly one hit: the comment itself**. That
function has never existed. A comment naming a non-existent gate is worse than no comment —
it tells the next reader vendor egress is safe when it is not. The comment now states
plainly that **cloud egress is gated and vendor egress is not**, names the real call site
and the real threshold constant, and records the exact condition under which the trap arms.

### (b) `IdentifierPushDecision::is_allowed` — SETTLED. The gate IS enforcing, on every egress path. Enumerated:

| # | Egress path | Gated? | Enforcement point |
|---|---|---|---|
| 1 | Sealed embedding → Turso | **YES** | `push_tick.rs` resolves `voiceprint_egress_scope` once per tick → `voice_profile_row_for_cloud_push` nulls the 3 biometric columns for every other row; the ciphertext is written by a *separate* statement only reachable when those columns are `Some`. Egress-proof by construction. |
| 2 | `voice_profile_identifier` → Turso | **YES** | `voice_profile_identifier_row_for_cloud_push` → `IdentifierPushDecision`; `turso::upsert_voice_profile_identifier_remote` has exactly one caller, reachable only from `Allowed`. **Now also seal-gated (§1) — currently unreachable.** |
| 3 | `voice_profile.name` → Turso (primary) | **YES, as of this change (§3)** | `voice_profile_push_decision` in `push_tick.rs`. Previously **UNGATED**. |
| 4 | `/sync/named-speakers` → Postgres shadow | **YES** | `NamedSpeakerEgressScope` newtype; private field, one constructor taking the choke point's output. Off by default. |
| 5 | `transcript_document.content` → Turso | **NO — NO GATE OF ANY KIND** | Carries speaker `name` + `pending_speechmatics_identifiers` as gzipped plaintext. §3's limit. **This is the answer to "every path, or only some?"** |
| 6 | Speechmatics enrolment (vendor, not cloud) | **NO** | §4(a). Declared out of scope by LUM-0149; tracked in LUM-0145. |

**The session-4 hypothesis is confirmed refuted:** `is_allowed` being unused was *not*
evidence of an advisory gate — paths 1/2/4 enforce by matching the enum variant directly,
which is stronger than a helper. **But the conclusion "the gate is on the egress path" was
only ever true of the paths that were looked at.** Paths 3, 5 and 6 had no gate. Path 3 is
now closed; 5 and 6 are not.

**Warning hygiene:** `impl IdentifierPushDecision` is now `#[cfg(test)]` — these predicates
are used only by tests (production matches variants directly). This **removes** the
pre-existing `never used` warning rather than suppressing it, and the new
`VoiceProfilePushDecision` deliberately ships **no** such predicates for the same reason.

---

## §5 Proposed diffs for files I do NOT own — NOT APPLIED

**(A) `db/transcript_document.rs` — the largest remaining hole (§3 limit).** Two
sub-issues; the second is strictly a bypass of a gate that now exists.

```rust
// In build_json_from_db / the speaker mapping (~:321, :357, :369, :558):
// LUM-0155: `transcript_document.content` is gzipped, NOT encrypted, and pushes
// to Turso with no consent scoping. `pending_speechmatics_identifiers` is the
// SAME vendor speaker print that `voice_profile_identifier_row_for_cloud_push`
// now refuses to release — carrying it here routes around that gate entirely.
// Minimum fix: omit it from the pushed document.
pending_speechmatics_identifiers: Vec::new(),   // was: pending_ids
```
The `name` field is the harder half: it is load-bearing for cross-device transcript
display. Options are (i) accept it as user content under the same basis as the transcript
body and say so in copy, or (ii) strip it and rehydrate from the local voice library on
pull. **This is a product decision, not a bug fix — do not resolve it silently.**

**(B) `transcription/speechmatics.rs:1006-1020` — close the naming trap.**
```rust
// LUM-0155: `user_confirmed` is the OWNER labelling a third party. It is a
// labelling signal, never a legal basis, and must not lower the bar at which
// someone else's prints reach a vendor.
if identifiers.len() < gates::MIN_STORED_PRINTS_FOR_WIRE_ONLY { continue; }
```
(Sorting user-confirmed profiles first under the cap is fine — that is prioritisation
among rows already cleared, not a gate.)

**(C) `apps/api/src/app.ts` — the missing erasure route (§2).** Withdrawal cannot erase
the shadow plane's named speakers because only GET (`:917`) and PUT (`:924`) exist:
```ts
app.delete('/sync/named-speakers', async (c) => { /* soft-delete all rows for the caller */ });
```
Then call it from `sync/voiceprint_wipe.rs::process_pending_wipes` alongside the Turso wipe.

---

## §6 Verification summary

| Command | Result |
|---|---|
| `cargo check --all-targets` (`apps/desktop/src-tauri`) | compiles; **4 bin + 3 test warnings, all pre-existing** (`soniox.rs` unused `Mutex`, `flush_live_transcript_buffer`, `build_system_prompt`, `ChatMeteringOp::Session`, `complete_chat_raw`) — all in files I do not own. **No new dead-code warnings; one pre-existing one removed.** |
| `cargo test` (desktop) | `test result: ok. 897 passed; 0 failed; 11 ignored` (was 864 at end of session 4) |
| `cargo test` with the fix reverted | `test result: FAILED. 892 passed; 3 failed; 11 ignored` |
| `npx vitest run src/components/VoiceprintSyncSection.interaction.test.tsx` | `Tests 8 passed (8)` (was 7) |
| `npx biome check` (both touched frontend files) | clean, no fixes applied |
| `npx tsc --noEmit` (desktop) | clean |

Read from the `test result:` line, never from a piped exit code.

## §7 Files touched

Rust: `db/mod.rs` (consent/identifier/name-push regions only), `sync/turso.rs`,
`sync/push_tick.rs`.
Frontend: `components/VoiceprintSyncSection.tsx`, `components/VoiceprintSyncSection.interaction.test.tsx`.
Docs: this file, `docs/project/handoffs/agent-findings-2026-07-28.md` (append),
`docs/project/tickets/desktop-quality/LUM-0149-*.md`, `LUM-0155-*.md`, `docs/project/status-board.md`.
**No git state-changing command was run. Nothing committed. The owner's `~/.lumen/lumen.db`
was never opened except `mode=ro` into a scratch copy.**

## §8 OWNER-GATED — flagged, not acted on

1. **Remote Turso inspection.** `sync_pull_cursor` proves the remote
   `voice_profile_identifier` table has held ≥1 row for this account. Confirming whether it
   still does needs the owner's credentials. **Not attempted.**
2. **Speechmatics ToS §10.3** (perpetual, irrevocable ML licence on Transcripts) and the
   sign-in privacy copy at `SignInPage.tsx:34` (rendered `:342`) — **untouched, frozen
   pending the owner's contract confirmation**, as instructed.
3. **`/sync/named-speakers` DELETE route** (§5C) — an API change on the billed plane.
4. **Whether a Speechmatics `speaker_identifier` is a biometric template or an opaque
   handle** — still unverified, no sample exists. This decides whether §1's column is
   Art. 9 or mundane, and therefore how urgent sealing is.
5. **`transcript_document` speaker names** (§5A) — a product decision about what the
   transcript sync legitimately carries, with copy consequences.

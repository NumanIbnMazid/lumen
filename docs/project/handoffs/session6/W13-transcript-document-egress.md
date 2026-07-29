# W13 — `transcript_document.content` egress audit (session 6)

**Agent:** security-privacy-auditor
**Started:** 2026-07-29
**Status:** IN PROGRESS — appended live, may be truncated if the agent is killed.
**Scope:** the *sync plane* for `transcript_document.content`. On-disk permissions are LUM-0150's
scope and deliberately NOT duplicated here.

**Baseline recorded at start:** `~/.lumen/lumen.db` mtime `Jul 28 22:33:07`, size `66162688`.

## Legend
- **VERIFIED** — observed directly (file:line read, query run, byte inspected).
- **ASSUMED** — inferred, not observed. Says what would settle it.
- **NEGATIVE** — a thing checked that turned out not to be true.

---

## Log

### F1 — `content` is unencrypted gzip. VERIFIED by bytes, not by code.

Corpus: read-only copy of the owner DB (`<scratch>/lumen-copy.db`, a checkpointed copy;
the live `~/.lumen/lumen.db` was not opened).

- `transcript_document` = **239 rows**, `sum(content_size)` = **6,164,402 bytes**.
- Every row's `content` begins `1F8B08` — the gzip magic + deflate method. Sampled 8 rows,
  and all 239 decompressed successfully with a bare `gzip.decompress` and **no key material
  of any kind**. That is proof of plaintext, not an inference from reading the codec.
- Codec: `apps/desktop/src-tauri/src/db/document_codec.rs:9` `gzip_json_bytes` (level 6),
  `:15` `gunzip_json_bytes`. No encrypt/decrypt anywhere in that module.
- Doc schema mix observed: v1 × 13, v2 × 220, v3 × 6.

**Contrast (settled, not re-investigated): audio is AES-256-GCM. Transcripts are gzip. The
asymmetry is real and observable in the same database.**

### F2 — Exactly what PII the document carries (enumerated, not categorised)

Decompressed all 239 documents and enumerated every key actually present:

| Level | Keys observed | Occurrences |
|---|---|---|
| top | `schema`, `speakers`, `segments`, `metadata` | 239 each |
| speaker | `id`, `label`, `match_source`, `created_at`, `updated_at` | 1754 each |
| speaker | `aliases` | 1246 |
| speaker | **`name`** | **183** |
| speaker | **`voice_profile_id`** | **183** |
| speaker | **`pending_speechmatics_identifiers`** | **7** |
| speaker | `embedding_b64` | **0** (field exists in the struct and *is* serialised when `Some`) |
| segment | `id`, `start_ms`, `end_ms`, **`text`**, `created_at`, `speaker_updated_at` | 95,187 each |
| segment | `language` 95,182 · `speaker_id` 90,051 · `speaker_update_reason` 92,917 | |
| segment | `confidence`, `lexical_evidence` | 2,698 each |
| metadata | `source`, `asr_duration_ms`, `language`, `confidence_kind`, `lexical_evidence_score_kind`, `stream_evidence` | |

Volume: **1,435,435 characters of verbatim meeting transcript text** across 95,187 segments.

- 1,754 speaker entries, **183 carrying a non-empty `name`**, resolving to **23 distinct
  natural persons** (counted by salt-free sha256 prefix of the lowercased name; names
  themselves deliberately not recorded here). This confirms the handoff's "183 named
  speakers" figure and adds the number that actually matters legally: **23 identifiable
  people**.
- **These are third-party natural persons.** They are the owner's colleagues and meeting
  counterparties, not Lumen's user. Lumen is a controller for their personal data and they
  have never interacted with Lumen's consent UI.
- The transcript `text` itself is content-of-communications for all 23.

### F3 — `pending_speechmatics_identifiers` is a BIOMETRIC TEMPLATE, not an opaque handle. RESOLVED.

The handoff recorded this as unresolved ("table is empty, no sample"). **I obtained samples** —
they were never in `voice_profile_identifier` (0 rows), they were inside
`transcript_document.content` all along. 7 identifier strings, all distinct, all **1,564
chars** of base64url → **1,173 bytes** decoded.

Structure (constant 73-byte header shared byte-identically by all 7 samples):

```
\x00=MAP\x01\x00\x04\x00 \x01m\x00\n c2aa649821  \x01s\x00\x0c /m0memKwiTs=  \x01t\x00\x0c H1CNw7YQ/5s=  \x01v\x00\x01 1
             magic "MAP"   key m = model id     key s = ...        key t = ...       key v = version 1
```

- Header (73 bytes) = model/version metadata, **identical across all speakers**.
- Body = **1,100 bytes**, and **1,088 of 1,100 bytes (98.91%) differ between two samples**.
  High-entropy, per-speaker-unique. 1,100 bytes is consistent with ~275×f32 / ~550×f16 /
  ~1100×int8 — i.e. a speaker embedding vector.

**Primary vendor documentation** (Speechmatics, *Realtime speaker identification*, mirrored at
`<scratch>/speech-to-text_realtime_speaker-identification.md`) states the identifier is
produced by running diarization over audio of that speaker, returned via `GetSpeakers` /
`SpeakersResult`, and **replayed into a later job's `speaker_diarization_config.speakers` to
recognise that same person again**.

**Conclusion (VERIFIED):** a payload derived by technical processing of a person's voice, which
on replay uniquely re-identifies that person, is a biometric template under **GDPR Art. 4(14)**
and therefore **Art. 9 special-category data**. It is *not* an opaque server-side handle: the
recognising material travels in the blob itself. The 73-byte constant header carries only model
metadata; the identifying power is the 1,100 high-entropy bytes.

**Severity of that classification:** the 7 samples sit on speakers whose `name` is *absent*
(anonymous clusters), so the blob alone is pseudonymous — but it is co-located in the same
document with the 183 named entries and the same `speaker.id` space, so re-identification is
trivial for anyone holding the document.

**What would overturn this:** Speechmatics stating in writing that the identifier is a random
handle resolved server-side. The observed 1,100 bytes of per-speaker entropy make that
implausible, but I have not put the question to the vendor. **Owner-gated** — that is a vendor
contract conversation.

**The project already agrees with this classification.** `apps/desktop/src-tauri/src/db/mod.rs:4038-4042`
(written in session 5, LUM-0145/0155) describes the byte-identical value in the sibling
`voice_profile_identifier.identifier` column as:

> `identifier` holds a vendor speaker print harvested from Speechmatics `SpeakersResult` —
> voice-derived, stored as plaintext TEXT, and covering third parties in the meeting, not only
> the account holder.

So the classification is not a new claim from me — session 5 reached it, **fail-closed the
`voice_profile_identifier` path on the strength of it, and left the same bytes travelling
unguarded inside `transcript_document.content`.**

### F4 — LUM-0155 sealed the front door; the side door is the gzip blob. VERIFIED.

- `voice_profile_identifier` push is gated: `push_tick.rs:1460-1470` matches
  `IdentifierPushDecision::{Allowed,Suppressed,Missing}`; the decision is made at
  `db/mod.rs:4012-4065` and requires **both** a consented self-profile scope **and**
  `identifier_egress_is_sealed()`. That gate is **ENFORCING**, not advisory — the production
  deny path is the `match` itself.
- **Correction to a prior session's signal:** `IdentifierPushDecision::is_allowed` (`db/mod.rs:862`)
  is now `#[cfg(test)]` (`db/mod.rs:848-850`) precisely because its dead-code warning had been
  misread once as "the gate is advisory". It is test-only by design and the code says so.
  **The "zero callers ⇒ advisory gate" concern is resolved and should not be re-raised.**
- **The `transcript_document` push block has NO consent check of any kind.**
  `push_tick.rs:1656-1745`: claim row → `transcript_document_row_for_cloud_push` → straight to
  `upsert_transcript_document_remote`. No scope, no consent lookup, no `identifier_egress_is_sealed`,
  no third-party filter. `sync/turso.rs:1206` `let content: Vec<u8> = row.content.to_vec();`
  and `:1211/:1241/:1266` bind that gzip blob **verbatim as a BLOB parameter**. Nothing is
  stripped, redacted or encrypted between the local row and the Turso statement.

**Net: the exact material LUM-0155 fail-closed on one table rides out unguarded on another.**

### F5 — Erasure does not reach the snapshot. VERIFIED, and this one is durable.

`take_pending_speechmatics_identifiers_for_speaker` (`db/mod.rs:6885-6912`) clears
`speaker.pending_speechmatics_identifiers` to `'[]'` after consumption. But the document is a
**frozen gzip snapshot** taken earlier.

Measured on the owner corpus:

| | count |
|---|---|
| biometric templates inside `transcript_document` snapshots | **7** |
| still present in the live `speaker` column | **1** |
| **present ONLY in the frozen document (already cleared locally)** | **6** |
| present in live column but in no document | 0 |
| `voice_profile_identifier` rows | 0 |

**6 of 7 templates survive only because the gzip snapshot immortalised them.** Clearing the
live column — which is what every erasure path in the codebase actually does — leaves the
biometric template intact and syncable. That is a GDPR **Art. 17** problem independent of the
egress question, and it is invisible to anyone auditing the relational tables.

### F6 — Has anything actually left? THIS IS NOT THE VOICEPRINT CASE. Sync is ARMED and HAS RUN.

The prior retraction ("nothing had left the device") does **not** transfer. Evidence, all from
the local DB, not from reading code:

1. **`LUMEN_CLOUD_SYNC_URL` is set and non-empty in `.env`** (presence confirmed by
   `grep -c '^LUMEN_CLOUD_SYNC_URL=.'` → 1; value never read or printed).
   `LUMEN_CLOUD_SYNC_AUTH_TOKEN` is also present. Non-empty URL is the *entire* opt-in
   (`push_tick.rs:287` "Non-empty `LUMEN_CLOUD_SYNC_URL` opts into the background sync loop").
2. **`app_meta.cloud_sync_last_success_unix_ms = 1785256399931` → 2026-07-28T16:33:19Z.**
   That is the same instant as the DB's own last mtime (`Jul 28 22:33:07` local, UTC+6).
   **A cloud sync tick succeeded in the owner's most recent app session.**
3. **All 239 `transcript_document` rows carry a non-NULL `user_id`** — the cloud identity is
   stamped on every document. (`origin_device_id` is NULL on all 239.)
4. `sync_pull_cursor` has a `transcript_document` row with `pulled_through` =
   2026-06-27T06:56:34Z and `last_synced_at` = 2026-07-06T09:38:05Z — the transcript_document
   plane has been *pulled* against, so the remote table is live, not hypothetical.
5. `row_version` on local documents runs **1 … 20+** with only a single row still at v1. Under
   the OCC scheme (`turso.rs:1237-1258`) remote sits at local−1 after each successful push;
   versions in the teens are the signature of a row that has been pushed repeatedly.

**`sync_state` = 0 rows does NOT mean "never pushed".** `sync_mark_in_flight_as_clean`
(`db/mod.rs:3461-3479`) **DELETEs** the row on success, and `sync_purge_obsolete_queue_rows`
(`db/mod.rs:3483-3494`) deletes any surviving `clean` rows at every launch. An empty
`sync_state` is the signature of a **fully drained queue**, i.e. everything enqueued was
pushed. This is the precise trap the previous round fell into, inverted.

**ASSUMED, not verified:** that the remote Turso `transcript_document` table currently holds
these 239 documents. Remote inspection is **owner-gated** and I did not perform it. What would
settle it: one read-only `SELECT count(*), sum(content_size) FROM transcript_document` against
the Turso replica. Everything on the *local* side is consistent with the documents having been
uploaded, and nothing on the local side is consistent with them having been withheld.

### F7 — Severity

| | as shipped | if re-armed |
|---|---|---|
| Verbatim transcript text of 23 identifiable third parties (1.43 M chars) | **HIGH** | HIGH |
| 183 speaker `name` entries for third parties, unencrypted on the sync plane | **HIGH** | HIGH |
| 7 Speechmatics biometric templates (GDPR Art. 9) egressing ungated | **HIGH** | HIGH |
| Erasure not reaching the frozen snapshot (Art. 17) | **HIGH** | HIGH |

Unlike the voiceprint finding, **"as shipped" and "if re-armed" are the same column here**,
because the arming already happened: the URL is configured, the tick succeeded, the queue is
drained and 239 documents carry a cloud `user_id`. There is no runtime default holding this
back on the owner's machine.

### F8 — The contradicted claim, and it is the load-bearing sentence of the consent gate

`apps/desktop/src-tauri/src/db/mod.rs:9728-9729` — `VOICEPRINT_CONSENT_TEXT_V1`, rendered
VERBATIM to the user by `apps/desktop/src-tauri/src/ipc/voiceprint_sync.rs:78`:

> "- This covers **your own voice only**. Voices of other people in your meetings are
>   **never** synced to the cloud."

**This sentence is false today.** The 7 Speechmatics biometric templates in
`transcript_document.content` are precisely "voices of other people in your meetings", they
sit on anonymous (non-self) speaker clusters, and they ride the primary sync plane ungated.

The sentence is also **the entire justification for session 5's fix.** `db/mod.rs:4073-4076`
reasons: *"The pinned consent copy promises 'Voices of other people in your meetings are never
synced to the cloud'. Scoping this to the single consented self profile is what makes that
sentence true."* — It does not make it true. It made it true of one table while the same
class of value kept leaving through another.

The copy is **SHA-256 pinned** (`db/mod.rs:9767`, test at `:15290-15294`), so editing it forces
`VOICEPRINT_CONSENT_VERSION` bump + fresh consent from every user. Per this codebase's own
stated doctrine at `db/mod.rs:1074-1076` — *"Narrowing the code is the resolution taken — it
keeps the stronger promise intact and owes nobody a re-ask"* — the correct remedy is to **stop
sending the templates**, not to soften the copy. That is what I implemented.

Second claim, same constant, `db/mod.rs:9721-9723`: *"servers store only the encrypted version
and **can never read it** — we don't hold the key."* Scoped to the voiceprint it remains true
(egress is sealed off entirely by `identifier_egress_is_sealed() == false`,
`db/mod.rs:1084-1086`) — **that gate is intact and I did not disturb it.** But a user reading
the dialog reasonably generalises "Lumen encrypts the voice stuff" to the product, and the
transcript plane is plain gzip. That is a copy-comprehension risk, not a false statement.

**NEGATIVE result (checked, not a hole):** `embedding_b64` — Lumen's *own* acoustic embedding —
is hard-wired to `None` at `apps/desktop/src-tauri/src/db/transcript_document.rs:316`
(`let embed_b64_for = |_id: &str| -> Option<String> { None };`) and was observed **0 times**
across all 239 documents. Lumen's own voiceprints do **not** ride in the document. Only the
*vendor's* templates did.

---

## CORRECTIONS after adversarial verification (`W13-REFUTE.md`)

An adversarial verifier attacked this document. **F6's conclusion survives; my reasoning for it
was wrong on 4 of 5 pillars.** Recording that plainly, because a right answer reached by wrong
evidence is exactly what this project has had to retract before.

### C1 — Line citations were STALE. Use these.
`db/mod.rs` grew ~340 lines from another agent's concurrent edits between my read and my write.
- `sync_mark_in_flight_as_clean` — cited `3461-3479`, **actually `3817`**.
- `sync_purge_obsolete_queue_rows` — cited `3483-3494`, **actually `3839`**.
Re-verified after my own edits landed. `db/mod.rs:3482-3504` is transcript *conflict-resolution*
code — a reader checking my original cite would have read the wrong function.

### C2 — Four of my five "has it left?" pillars do NOT prove egress. WITHDRAWN as evidence.
- **`cloud_sync_last_success_unix_ms`** — the stamp's own doc comment (`push_tick.rs:197-198`)
  says *"ping + push tick (any rows or none)"*, and the guard at `push_tick.rs:765` is satisfied
  by an **empty queue**. Proves ping+pull succeeded. **Does not prove any row was uploaded.**
- **`row_version` in the teens** — bumped by the purely local UPDATE branch of
  `upsert_transcript_document_row`; the push never increments it. 62% of rows sit at 2–3, the
  signature of local rewrites. **No egress content.**
- **`user_id` non-NULL on all 239** — stamped at local row write by
  `resolve_replicated_user_id_for_meeting_conn`. Identity association, **not transmission**.
- **`sync_state` = 0 ⇒ "everything enqueued was pushed"** — invalid entailment. At least four
  paths delete `transcript_document` queue rows with no push
  (`clear_transcript_document_push_queue_tx` from pull-adopt and `heal_transcript_push_stale_local`;
  the empty-relational branch of `sync_transcript_document_snapshot`; the `clean` purge).
- **"Non-empty URL is the *entire* opt-in"** — false. `turso.rs:40+` `remote_credentials()` also
  needs a resolvable bearer **and** `cloud_sync_remote_actor_ready()` (`turso.rs:12-24`), and
  `push_tick.rs:607-609` pauses on a settings flag. The URL is necessary, not sufficient.
  (The `.env` **does** reach the process — `main.rs:151-189` dotenvy, called at `:234`.)

### C3 — F6 is UPGRADED, not downgraded. There is a real transmit receipt.
I had hedged: *"ASSUMED, not verified: that the remote Turso table currently holds these
documents."* **That hedge can now be discharged** — from data I had quoted and misread.

`sync_pull_cursor` holds **three** principals. I quoted the stale one. The principal owning 204
of the 239 documents has `pulled_through` = **1785250063666** (2026-07-28T14:47:43.666Z).

The mechanism makes that a receipt, not an inference:
- `pull_tick.rs:783-785` — `if rows.is_empty() { return Ok(()); }`; the cursor advances **only
  when the remote actually returned rows**.
- `pull_tick.rs:788-792` + `turso.rs:2319-2321` — the new cursor is the **remote row's
  `updated_at`**.
- `turso.rs:2362-2381` — the fetch reads the **remote** `transcript_document` table.

So the remote held a `transcript_document` whose `updated_at` was exactly 1785250063666. The
newest **local** document has `updated_at` = **1785250063666** — the identical millisecond —
`content_size` **1,056,305 bytes**, 1,002 segments, `model = live_soniox`, for a meeting
**recorded on this machine** (its `recording` row has an `encrypted_path` under this host's
`~/.lumen/recordings/`, non-null `origin_device_id`, 2,215,046 ms duration).

**A ~1.0 MB unencrypted gzip transcript document of this owner's meeting was on the Turso
remote on 2026-07-28.** Egress is VERIFIED, not assumed. F6's severity table stands unchanged;
its evidence base is now sound.

### C4 — What the verifier could NOT break
F1 (plaintext gzip), F2 (PII enumeration), F3 (biometric template), F4 (no consent check on the
push block — re-confirmed: `transcript_document_row_for_cloud_push` is a bare `SELECT` with no
consent/scope/seal predicate), F5 (erasure does not reach the snapshot). Also confirmed against
a non-egress explanation I had not tested: `db/mod.rs:2495-2502`
`sync_enqueue_meeting_cloud_push_scope_conn` **force-enqueues** `TranscriptDocument` for every
meeting, so the table is definitely enrolled in the push set.

### C5 — F3's technical evidence was WRONG. Conclusion stands on different grounds.
My *"1,100 bytes differ 98.91% between speakers ⇒ consistent with an embedding vector"* argument
is **withdrawn**. Measured entropy is 7.79–7.85 bits/byte — indistinguishable from uniform
random — and every numeric-structure test fails (as f32, only 12.7% of values are plausible; as
int8, std 72.6 over the full −128…127 span). That body is **ciphertext**; high entropy is what
*any* encrypted payload gives and proves nothing about an embedding. I also over-read the
realtime doc: a server-resolved handle fits it equally well.

The decisive evidence is the **on-prem container** page
(`<scratch>/sm_deployments_container_speaker-identification.md:5,18`): *"These secrets are used
to generate and validate speaker identifiers"*, secrets mounted read-only via
`SM_SPEAKER_ID_SECRETS_DIR`, identifiers *"encrypted with older secrets"* still accepted. A
self-contained container that **validates** an identifier from a local secret cannot be
dereferencing a central row — there is none in that deployment. So the identifier is a
**self-contained payload encrypted under a Speechmatics-held secret**, not a handle.

Art. 4(14)/Art. 9 classification **stands** (encryption under a third party's key is an Art. 32
measure, not a change of category — Recital 26). But the correct force is: *"the 1,100 bytes are
ciphertext of vendor-held recognition material; the identifying power is realisable by anyone
able to submit the blob to Speechmatics"* — **not** "a raw voiceprint in the clear". Severity
stays HIGH on **co-location with 183 names + ungated egress**, not on offline matchability.

## THE WORST THING I DID — my first fix was a P0 defect. Caught by the verifier, now fixed.

My initial `scrub_vendor_speaker_prints_from_documents` wrote each print from the blob **back
into the live `speaker` row** whenever that row's column was empty, so the change would be a
"lossless relocation". That was **worse than the bug it fixed**.

`pending_speechmatics_identifiers` is `TEXT NOT NULL DEFAULT '[]'` (`db/mod.rs:270`), so `'[]'`
means **both** "never had one" **and** "the user removed it" — it is exactly what
`take_pending_speechmatics_identifiers_for_speaker`, the speaker-merge, and the **voice-library
wipe** each leave behind. The wipe's own comment says the stashes must be cleared or they
*"would otherwise re-seed the library on the next `speaker_rename` call"*. My write-back did
precisely that, and could not tell the three cases apart.

On the owner's corpus it would have **resurrected 6 of the 7 Art. 9 templates that local storage
had already discarded, on every app launch**, announced only by a `log::warn!` — turning my own
F5 finding ("erasure never reached the snapshot") into the strictly worse "erasure is actively
undone from the snapshot". Local-only (the `speaker` table is not on the sync plane per
`turso.rs:304-310` `LEGACY_DROPPED_REMOTE_TABLES`), so retention/erasure rather than egress —
but not acceptable.

**Fixed by deleting the write-back entirely.** The scrub now only ever destroys. Distinguishing
"never had one" from "removed" would need a nullable column or a real provenance flag;
**guessing is not acceptable for biometric data**, and the document-side strip already achieves
the egress goal without any write-back. Regression test proven **RED first**:
`panicked … scrub resurrected a biometric template the user had already erased`.

## What I changed (LUM-0159) — see the ticket for full rationale

- `db/transcript_document.rs` — `strip_vendor_speaker_prints` / `doc_carries_vendor_speaker_prints`;
  the strip runs inside `upsert_transcript_document_row`, the single serialisation choke point
  every write path funnels through. Plus a `#[cfg(test)]` unscrubbed writer to reproduce legacy blobs.
- `db/materialised_view.rs` — `existing_vendor_speaker_prints` + preserve-on-rebuild, so the
  rebuild's `DELETE FROM speaker` cannot destroy local next-session enrolment state.
- `db/mod.rs` — `scrub_vendor_speaker_prints_from_documents`, wired into DB open (NOT behind a
  once-flag). Strips prints from stored blobs, bumps `row_version` and re-enqueues so the
  **server copy is overwritten**. Loud `warn!` with counts. **Destroys only — no write-back.**

**Test evidence:** `cargo test --bin lumen` → `test result: ok. 916 passed; 0 failed; 13 ignored`
(baseline 900 passed). `pnpm typecheck` → 14/14 successful. Zero TypeScript files touched.
Two earlier full-suite runs each showed one unrelated single-test failure
(`backfill_pending_identifiers_refuses_cross_cluster_profile_claim`, then
`crypto::plaintext_exposure_tests::decrypted_output_is_never_world_readable`); both pass in
isolation and are **pre-existing parallelism flakes in this shared tree**, not mine.
Dead-code warning set is **exactly** the four pre-existing ones
(`db/mod.rs` `flush_live_transcript_buffer`; `session_chat_ai.rs` `build_system_prompt`,
variant `Session`, `complete_chat_raw`) — **no new dead code**, checked with
`grep -E "is never (used|read|constructed)"`.

### Contradicted user-facing claims (full product sweep)

**FALSE and shipped — legal pages, not marketing tone:**
- `docs/legal/sub-processors.md:22-24` — *"Meeting transcripts and audio stay on the user's
  device by default … we do not persist audio or transcripts in the cloud control plane."*
  **False for transcripts** (audio half is true).
- `docs/legal/sub-processors.md:16` — Turso: *"…label graph … **not** transcripts or audio."*
  **False.**
- `docs/legal/data-retention-and-dsar.md:7-11` — *"the cloud control plane … **not** audio or
  transcripts."* **False.**
- `db/mod.rs` `VOICEPRINT_CONSENT_TEXT_V1` — *"Voices of other people in your meetings are
  **never** synced to the cloud."* False until this fix; true after it.

**Overstated:** `apps/website-docs/index.md:24` ("Stores everything locally, encrypted");
`apps/desktop/src/components/AboutPanel.tsx:39-42`; `README.md:3` and `:130`;
`apps/desktop/src/components/VoiceprintSyncSection.tsx:400` ("Only this one can ever sync");
`docs/legal/sub-processors.md:25-29` (true of Lumen's own embedding — `embedding_b64` observed
0 times — false in substance for the vendor's templates).

**TRUE, and the model to copy:** `apps/desktop/src/components/CloudSyncSettingsPanel.tsx:216-218`
— *"Audio files always stay on the device that recorded them — only transcripts, notes, and
recaps travel to the cloud."* The only surface that states the transcript plane correctly.

**FROZEN, not touched:** `SignInPage.tsx:34` "Never trained on your data" (owner-gated).

Two tests **inverted** on purpose (they pinned the bug):
`merge_then_get_survives_round_trip_through_document` asserted *"transcript_document must carry
the stash for cross-device propagation"* → renamed `document_round_trip_withholds_stash_and_keeps_it_local`;
and `flush_document_v3_keeps_v2_engine_aliases_and_prints` moved its print assertion from the
document to the local speaker row.

**Owner DB baseline re-verified at end: `Jul 28 22:33:07 2026`, `66162688` bytes, `-rw-r--r--` — unchanged.**

## STILL OPEN

- **Third-party names + transcript text still sync unencrypted.** 23 identifiable people,
  1.43 M characters, on the primary plane. **Not fixed by LUM-0159** and not fixable by
  stripping — it is the cross-device feature working as designed. Needs its own ticket, a
  lawful-basis story for non-users, and probably a sealed envelope.
- Whether the remote copy still holds the 7 templates after the scrub runs — requires an app
  launch plus a sync tick. **Owner-gated.**
- Speechmatics' written confirmation of identifier semantics; any DPA/contract move. **Owner-gated.**


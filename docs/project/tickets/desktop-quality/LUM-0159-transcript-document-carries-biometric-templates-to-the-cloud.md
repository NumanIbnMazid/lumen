# LUM-0159 — `transcript_document` carries biometric templates and third-party names to the cloud, unencrypted and ungated

**Status:** In Progress
**Track:** desktop-quality
**Priority:** P0
**Owner:** Unassigned
**Created:** 2026-07-29
**Updated:** 2026-07-29
**Issue:** #200
**Related:** LUM-0145, LUM-0149, LUM-0150, LUM-0155, decision 0002

## Problem

`transcript_document.content` is **gzip, not encrypted**, and is pushed **verbatim** to Turso —
the primary, always-on sync plane. `sync/turso.rs:1206` reads the blob and `:1211/:1241/:1266`
bind it as a BLOB parameter with nothing stripped, redacted or sealed in between. Whoever holds
the Turso replica can read every byte with `gunzip`.

Verified against the owner's real database (read-only copy, 239 documents, 6,164,402 bytes):

1. **Every blob is plaintext gzip.** All 239 begin `1F8B08` and decompress with no key material.
   Audio on the same machine is AES-256-GCM under a 0600 key; transcripts are not.
2. **1,435,435 characters of verbatim meeting transcript** across 95,187 segments.
3. **183 speaker `name` entries resolving to 23 distinct natural persons** — the owner's
   colleagues and counterparties. They are third parties who never saw Lumen's consent UI.
4. **7 Speechmatics `pending_speechmatics_identifiers`** — and these are **not opaque handles**.
   Each is 1,564 base64url chars → 1,173 bytes: a constant 73-byte header (magic `MAP`, model
   id, version) plus a 1,100-byte per-speaker body.

   The decisive evidence is Speechmatics' **on-prem container** documentation
   (`deployments/container/speaker-identification`): *"These secrets are used to generate and
   validate speaker identifiers"*, with secrets mounted read-only into the transcriber via
   `SM_SPEAKER_ID_SECRETS_DIR`, and identifiers *"encrypted with older secrets"* still
   accepted. A self-contained container that **validates** an identifier from a locally mounted
   secret cannot be dereferencing a central database row — there is none in that deployment.
   The identifier is therefore a **self-contained payload encrypted under a Speechmatics-held
   secret**; the recognising material travels in the blob. That is a **biometric template under
   GDPR Art. 4(14) → Art. 9**: derived by technical processing of a person's voice, used to
   uniquely identify them. Encryption under a *third party's* key is an Art. 32 security
   measure, not a change of category (Recital 26).

   **Correction to an earlier draft of this ticket:** the "1,100 bytes differ 98.91% between
   speakers, consistent with an embedding vector" argument was **wrong and has been withdrawn**.
   Measured entropy is 7.79–7.85 bits/byte — statistically indistinguishable from uniform
   random — and every numeric-structure test fails (as f32 only 12.7% of values are plausible;
   as int8, std 72.6 across the full −128…127 span). That body is **ciphertext**, which is
   exactly why it looks like noise. High entropy is what any encrypted payload gives and proves
   nothing about an embedding. Practical severity for the blob **in isolation** is accordingly
   lower — a party holding the Turso replica cannot match a voice offline — but the identifying
   power is realisable by anyone able to submit the blob to Speechmatics, and the blob sits in
   the same document as the 183 names. **Severity stays HIGH on co-location + ungated egress,
   not on "raw voiceprint in the clear".**

Two things make this worse than an oversight:

- **It routes around LUM-0155.** `db/mod.rs:4038-4042` already classifies the byte-identical
  value in `voice_profile_identifier.identifier` as "a vendor speaker print … voice-derived …
  covering third parties" and **fails closed on it**. The same bytes then left through the
  document. The `transcript_document` push block (`sync/push_tick.rs:1656-1745`) has **no
  consent check of any kind** — no scope, no `identifier_egress_is_sealed`, no filter.
- **It falsifies the pinned consent copy.** `VOICEPRINT_CONSENT_TEXT_V1`
  (`db/mod.rs:9728-9729`), rendered verbatim by `ipc/voiceprint_sync.rs:78`, promises:
  *"This covers your own voice only. Voices of other people in your meetings are **never**
  synced to the cloud."* That sentence is false. It is also the stated justification for
  LUM-0155's own fix (`db/mod.rs:4073-4076`) — which made it true of one table only.

**Erasure never reached the snapshot.** `take_pending_speechmatics_identifiers_for_speaker`
clears the live `speaker` column, but the document is a frozen gzip snapshot. Measured: **6 of
the 7 templates exist ONLY in documents**, having already been cleared locally. Every local
erasure path leaves the biometric intact and syncable (Art. 17).

**This is not the voiceprint case, and there is a transmit receipt.** That one retracted to
"nothing left the device". Here a document provably reached the remote.

`sync_pull_cursor.pulled_through` advances **only when the remote actually returned rows**
(`sync/pull_tick.rs:783-785` returns early on an empty batch) and is set to the **remote row's
`updated_at`** (`pull_tick.rs:788-792` + `sync/turso.rs:2319-2321`), read from the **remote**
`transcript_document` table (`turso.rs:2362-2381`). For the principal owning 204 of the 239
documents, `pulled_through` = **1785250063666** (2026-07-28T14:47:43.666Z). The newest **local**
document has `updated_at` = **1785250063666** — the identical millisecond — `content_size`
**1,056,305 bytes**, 1,002 segments, `model = live_soniox`, for a meeting **recorded on this
machine** (its `recording` row has an `encrypted_path` under this host's `~/.lumen/recordings/`,
non-null `origin_device_id`, 2,215,046 ms duration).

**A ~1.0 MB unencrypted gzip transcript document of this owner's meeting was on the Turso remote
on 2026-07-28.**

*Withdrawn as evidence* (an earlier draft leaned on these; an adversarial verifier refuted all
four and it is worth recording so nobody re-runs them): `cloud_sync_last_success_unix_ms` is
stamped for "ping + push tick (any rows or none)" and an empty queue satisfies it;
`row_version` is bumped by a purely **local** write path; `user_id` is stamped at local row
write; and `sync_state` = 0 does **not** entail "everything enqueued was pushed" — at least four
paths delete those queue rows with no push. Correct citations for the queue drain are
`db/mod.rs:3817` (`sync_mark_in_flight_as_clean`) and `:3839` (`sync_purge_obsolete_queue_rows`).

## Goals

- No biometric template can be serialised into a document, on any write path.
- Documents already written are remediated locally **and** on the server.
- Nothing local is lost: same-device next-session enrolment keeps working.
- The pinned consent sentence becomes true without a re-consent.

## Non-goals

- Encrypting `transcript_document.content` at rest (that is LUM-0150 / a sealed-envelope
  design, and would not by itself fix erasure or the ungated push).
- Stripping speaker `name` or transcript `text` from the sync payload — they are the product's
  cross-device feature. **The third-party-name exposure is NOT fixed by this ticket.**
- On-disk file permissions (LUM-0150 owns that).

## Approach

Chosen over encrypt-at-rest and over consent-scoping-the-push because it is the only option
that is both complete and reversible-by-nobody: the material simply stops being serialised.
It follows the doctrine already recorded at `db/mod.rs:1074-1076` — *narrow the code to the
copy rather than widen the copy to the code* — so `VOICEPRINT_CONSENT_TEXT_V1` stays
byte-identical and **no user is owed a re-ask**.

1. **Strip at the single serialisation choke point.** `transcript_document::upsert_transcript_document_row`
   is where every write path turns a document into bytes. It now clears
   `pending_speechmatics_identifiers` before serialising. Because the field is
   `skip_serializing_if = "Vec::is_empty"`, the key disappears from the JSON entirely.
2. **Preserve the local column across rebuilds.** The relational rebuild DELETEs every speaker
   row before re-inserting from the document, so `materialised_view::existing_vendor_speaker_prints`
   snapshots the local column first and carries it forward when the document omits it. The
   template keeps living on the **local, never-synced** `speaker` row, which is what the
   same-device enrolment path actually reads.
3. **Remediate what is already written.** `DbHandle::scrub_vendor_speaker_prints_from_documents`
   runs at every DB open: it strips the prints from the stored blob, **bumps `row_version` and
   re-enqueues the push** so the scrubbed document wins OCC and **overwrites the polluted server
   copy**. Deliberately not behind a once-flag: the invariant must hold against regressions and
   against documents pulled from older devices. Logs loudly at `warn` with counts.
   **The scrub only ever destroys** — see Decisions.

Cross-device propagation of the template is gone on purpose. Its destination table
(`voice_profile_identifier`) is already consent-suppressed by LUM-0155
(`identifier_egress_is_sealed() == false`), so the transport was carrying material that could
not legally land anyway.

## Acceptance

- [x] A snapshotted document never contains `pending_speechmatics_identifiers`.
- [x] The local `speaker` column survives snapshot and rebuild.
- [x] A legacy blob is scrubbed, `row_version` bumped, push re-queued.
- [x] Scrub is idempotent.
- [x] **Scrub never resurrects a print the user already erased** (proven red before green).
- [x] Zero new dead-code warnings.
- [ ] Verified on the owner's real database after an app launch (not run — never mutate `~/.lumen`).
- [ ] Remote Turso confirmed scrubbed after a sync tick (**owner-gated**, not performed).

## Tests

`apps/desktop/src-tauri/src/db/mod.rs`:
- `synced_document_never_carries_vendor_speaker_prints` (new)
- `rebuild_preserves_local_vendor_print_when_document_omits_it` (new)
- `scrub_strips_legacy_document_prints_and_requeues_push` (new, includes idempotency)
- `scrub_never_resurrects_a_print_the_user_already_removed` (new) — **verified RED against the
  write-back before the fix**: `panicked … scrub resurrected a biometric template the user had
  already erased`. Green after.
- `document_round_trip_withholds_stash_and_keeps_it_local` — **inverted**; previously
  `merge_then_get_survives_round_trip_through_document`, which asserted *"transcript_document
  must carry the stash for cross-device propagation"*. That assertion was the bug, pinned.
- `flush_document_v3_keeps_v2_engine_aliases_and_prints` — print assertion moved from the
  document to the local speaker row.

## Decisions

- **Strip, don't encrypt.** Encrypting `content` would need a sealed envelope, key escrow for
  the pull side, and a migration for every existing local and remote row — and would still
  leave the template in the payload for anyone holding the key. Stripping is smaller, total,
  and makes the consent sentence true today.
- **No once-flag on the scrub.** A once-flag turns an invariant into a one-time cleanup.
- **The scrub DESTROYS; it must not write anything back.** The first version of this fix wrote
  each print from the blob back into the live `speaker` row whenever that row's column was
  empty, to make the change a lossless relocation. **That was a P0 defect, worse than the bug it
  fixed**, and an adversarial verifier caught it. `pending_speechmatics_identifiers` is
  `TEXT NOT NULL DEFAULT '[]'` (`db/mod.rs:270`), so `'[]'` means *both* "never had one" *and*
  "the user removed it" — it is what `take_pending_speechmatics_identifiers_for_speaker`, the
  speaker-merge, and the **voice-library wipe** each leave behind. The wipe's own comment says
  the stashes must be cleared because they "would otherwise re-seed the library on the next
  `speaker_rename` call"; the write-back did exactly that. On the owner's corpus it would have
  resurrected **6 of 7** Art. 9 templates that local storage had already discarded, on **every
  app launch**, announced only by a `log::warn!` — converting "erasure never reached the
  snapshot" into "erasure is actively undone from the snapshot". Local-only (the `speaker` table
  is not on the sync plane), so retention/erasure rather than egress — but not acceptable.
  Distinguishing the cases would need a nullable column or a real provenance flag; **guessing is
  not acceptable for biometric data**, and the document-side strip already achieves the egress
  goal without any write-back. Removed.

## Contradicted user-facing claims (full sweep — desktop, dashboard, landing, docs, legal)

**FALSE and shipped, highest priority — these are legal-page claims, not marketing tone:**

- `docs/legal/sub-processors.md:22-24` — *"**Meeting transcripts and audio stay on the user's
  device** by default … we do not persist audio or transcripts in the cloud control plane."*
  **False for transcripts.** 239 gzip documents / 1.43 M characters are on Turso; a ~1.0 MB one
  is receipted above. Audio half is TRUE.
- `docs/legal/sub-processors.md:16` — Turso row: *"Cloud sync of the label graph (speaker
  corrections + named-speaker labels) and usage; **not** transcripts or audio."* **False.**
  Turso holds the transcript documents themselves.
- `docs/legal/data-retention-and-dsar.md:7-11` — *"the cloud control plane … holds account,
  billing, usage, and label-graph data — **not** audio or transcripts."* **False**, same reason.
  (Internal ops doc, but it is the reference the published policy is written from.)
- `apps/desktop/src-tauri/src/db/mod.rs` `VOICEPRINT_CONSENT_TEXT_V1` — *"Voices of other people
  in your meetings are **never** synced to the cloud."* **False until this fix lands**; true
  after it, which is the point of fixing the code rather than the copy.

**Overstated / misleading given the transcript plane:**

- `apps/website-docs/index.md:24` — *"Stores everything locally, encrypted, searchable, and
  exportable."* Transcripts sync, and unencrypted.
- `apps/desktop/src/components/AboutPanel.tsx:39-42` — *"Local-first … encrypted recordings …
  Local recordings stay on this device."* True of audio; silent on the transcript plane.
- `README.md:3` and `:130` — *"keeps **encrypted recordings** and **SQLite** data on your
  machine"*, *"recordings stay local"*. Same gap.
- `apps/desktop/src/components/VoiceprintSyncSection.tsx:400` — *"Which voice profile is you?
  Only this one can ever sync."* Contradicted by the vendor templates in the document, which
  belong to other people. Fixed by this ticket.
- `docs/legal/sub-processors.md:25-29` — voiceprints *"stored **locally only** by default"*,
  *"end-to-end encryption … zero-knowledge"*. True of **Lumen's own** embedding (`embedding_b64`
  is hard-wired `None` and was observed 0 times in 239 documents), false in substance for the
  **vendor's** templates, which synced.

**TRUE and worth preserving as the model of honest copy:**

- `apps/desktop/src/components/CloudSyncSettingsPanel.tsx:216-218` — *"Audio files always stay
  on the device that recorded them — only transcripts, notes, and recaps travel to the cloud."*
  This is the only surface in the product that states the transcript plane correctly.

**FROZEN — owner-gated, not touched:** `apps/dashboard/src/pages/SignInPage.tsx:34` and the
desktop `apps/desktop/src/pages/SignInPage.tsx:34` *"Never trained on your data"*, pending the
owner's answer on the Speechmatics contract.

## Open / owner-gated

- **Third-party names and transcript text still sync unencrypted.** 23 identifiable people,
  1.43 M characters. Not fixed here and needs a product decision: this is the cross-device
  feature working as designed. Needs its own ticket + a lawful-basis story for non-users.
- **Remote Turso state is unverified.** Whether the 239 documents (and the 7 templates) are on
  the server right now was not checked — remote inspection is owner-gated. All local evidence
  says yes.
- **Speechmatics identifier semantics** — vendor has not been asked to confirm in writing that
  the identifier is a biometric template. The 1,100 bytes of per-speaker entropy make the
  "opaque handle" reading implausible. Contract/DPA conversation: owner-gated.

## 2026-07-29 (orchestrator) — scope split, and what this ticket does NOT close

**This ticket closes the smaller half.** It removes the **7** Speechmatics vendor prints from
the synced document. **`LUM-0160` carries the larger half and is still open:** **183 speaker
`name` entries resolving to 23 identifiable third parties**, plus **1,435,435 characters of
verbatim transcript**, still sync **unencrypted** on the primary Turso plane. That part is
**not fixable by stripping** — cross-device transcript sync *is* the feature — so it needs a
sealed envelope plus a lawful basis for people who are not Lumen users. **Until LUM-0160 lands,
no user-facing copy may claim other people's names stay on the device.**

### Adversarial review — conclusions held, most of the reasoning did not

Full record: `docs/project/handoffs/session6/W13-REFUTE.md`.

- **A P0 was found in this ticket's own fix and has been closed.**
  `scrub_vendor_speaker_prints_from_documents` wrote each stripped print **back** into the live
  `speaker` table wherever the column was `NULL`/`''`/`'[]'`. But `'[]'` is **not** "never had
  one" — the column is `TEXT NOT NULL DEFAULT '[]'`, so `'[]'` is also the post-removal state
  written by consumption (`db/mod.rs:7352-7357`), speaker-merge (`:8440`) and the **voice-library
  wipe** (`:8711-8715`), whose own comment clears it precisely so prints cannot *"re-seed the
  library"*. Measured: **6 of 7** prints would have been written back on the owner's next
  launch, turning "erasure does not reach the snapshot" into **"erasure actively undone from
  the snapshot, every launch, by the privacy fix itself"**. Now removed and pinned by
  `scrub_never_resurrects_a_print_the_user_already_removed()`.
- **The Art. 9 classification survives, but the technical argument for it was refuted and is
  replaced.** "1,100 bytes ≈ an embedding, 98.91% of bytes differ" is **numerology**: entropy
  7.79–7.85 bits/byte and χ² 222–305 on df 255 make the payload indistinguishable from uniform
  random, i.e. **ciphertext**, and a high byte-difference proves nothing. Art. 9 holds on vendor
  documentation instead (`sm_deployments_container_speaker-identification.md:5,18`): secrets
  *"generate and validate"* identifiers and the transcriber accepts ones *"encrypted with older
  secrets"* inside a self-contained mounted container — **validation is local to the deployment,
  so it is not a server-side handle.** Severity stays HIGH on **co-location with the 183 names
  plus ungated egress**, not on "a raw voiceprint in the clear".
- **⚠ Every `db/mod.rs` line citation in the original audit is stale** (offsets +68 to +449,
  non-uniform). `:3461-3479` / `:3483-3494` are really **3803-3821** / **3825-3837**, and
  **`:3482-3504` is conflict-resolution code** — a reader "verifying" the audit lands in the
  wrong function. `W13-REFUTE.md` carries the corrected mapping and is authoritative.

# LUM-0160 — Third parties' names and verbatim transcripts sync unencrypted, with no lawful basis

**Status:** In Progress
**Track:** desktop-quality
**Priority:** P0
**Owner:** Unassigned
**Created:** 2026-07-29
**Updated:** 2026-07-29
**Issue:** #201
**Landed:**
**Related:** LUM-0159 (removes the vendor prints — **does not close this**), LUM-0155, LUM-0149, LUM-0150; `docs/project/handoffs/session6/W13-transcript-document-egress.md`, `docs/project/handoffs/session6/W13-REFUTE.md`

## Problem

`transcript_document.content` is **gzip, not encrypted**, and it is pushed to the **primary**
Turso sync plane with **no consent check of any kind**.

Proven by bytes rather than by reading the codec: all **239** rows on the owner's machine begin
`1F8B08`, and all 239 decompress with a bare `gzip.decompress` and **no key material**.
`document_codec.rs:9/:15` is pure flate2 with no encrypt/decrypt anywhere. `sync/turso.rs:1206`
copies the blob verbatim and `:1211/:1241/:1266` bind it as a BLOB parameter; `remote_execute`
(`turso.rs:103-110`) is a bare `conn.execute`. **There is no seal before binding** — this was
attacked deliberately and the "sealed in transit" rescue does not exist.

There is no gate at the reader (`transcript_document.rs:985-1014` is a bare
`SELECT … WHERE meeting_id = ?1`), at enqueue (`db/mod.rs:2495-2502` **force-enqueues**
`T::TranscriptDocument` for every meeting) or at claim (`db/mod.rs:3751-3798`).

### What is in the blob

| item | measured |
| --- | ---: |
| verbatim meeting transcript text | **1,435,435 characters** across 95,187 segments |
| speaker entries carrying a non-empty `name` | **183** |
| distinct identifiable natural persons behind those names | **23** |
| transcript documents | 239 (`sum(content_size)` 6,164,402 bytes) |

**These 23 people are third parties.** They are the owner's colleagues and meeting
counterparties, not Lumen's user. They have never interacted with Lumen's consent UI. Lumen is
a controller for their personal data, and the transcript text is content-of-communications for
all of them.

### And it has actually left the device

This is the part that separates this ticket from the retraction it superficially resembles.
The record's most-cited retraction is *"ungated biometric egress, P0 — **nothing has left the
device**"*. That was correct **for voiceprints** and does **not** transfer here.

**The receipt** (found by the adversarial verifier, in data the original audit had quoted and
misread): `sync_pull_cursor` holds **three** principals. The principal owning 204 of the 239
documents has `pulled_through = 1785250063666` = **2026-07-28T14:47:43.666Z**.
`pull_tick.rs:783-785` advances that cursor **only when the remote actually returned rows**, and
the watermark **is the remote row's `updated_at`** (`turso.rs:2319-2321`, fetch `:2362-2381`).
The newest **local** document carries the **identical millisecond**, 1,056,305 bytes, 1,002
segments, for a meeting recorded on this machine from a local `.wav.enc`.

**A ~1 MB gzip transcript of the owner's own meeting was on the Turso remote on 2026-07-28.**

⚠ **Four weaker arguments were refuted and must not be re-quoted:**
`cloud_sync_last_success_unix_ms` fires on a ping+pull tick with an **empty queue**
(`push_tick.rs:197-198` — *"any rows or none"*); `row_version` is bumped by **local**
re-serialisation (`transcript_document.rs:892-903`), never by a push; `user_id` is stamped at
**local write** (`:880/:899/:927`); and *"empty `sync_state` ⇒ drained ⇒ pushed"* is **invalid**
— at least three non-push drain paths exist, including pull-adopt
(`transcript_document.rs:735/:781-791`). That last one was the weakest load-bearing claim in the
original audit and is the same *shape* of inference as the retraction it was written to invert.

## Why LUM-0159 does not close this

LUM-0159 strips the **7 Speechmatics vendor prints** out of the document. That is worth doing
and is done. It leaves the names and the transcript text untouched, which is the larger part by
orders of magnitude — 183 name entries and 1.43 M characters against 7 blobs.

**This is not fixable by stripping.** Cross-device transcript sync *is* the feature; the
content is the product. The fix has to be a lawful basis plus confidentiality, not a filter.

## Goals

- The cloud cannot read third parties' names or the transcript body.
- A lawful basis exists for processing non-users' personal data, or the data does not leave.
- Erasure reaches the synced copy, not just the local row.

## Non-goals

- Removing cross-device sync.
- Re-litigating LUM-0159's vendor-print scrub, which is done.
- On-disk permissions (LUM-0150 / the local-DB permission work).

## User stories

- As someone recorded in another person's meeting, I want my name and my words not to be
  readable by a server I have never heard of.
- As the account holder, I want to be able to answer "where does this go?" truthfully.

## Scope

### In scope

- `sync/turso.rs`, `sync/push_tick.rs`, `db/transcript_document.rs`, `db/document_codec.rs`.
- The consent surface and any user-facing copy that describes where transcripts go.

### Out of scope

- Remote Turso inspection and any DPA/contract move — **owner-gated**.

## Implementation plan

Candidate directions, to be decided — the first is preferred:

- **Sealed envelope.** Encrypt `content` before it is bound, with a key the server does not
  hold. Audio already does exactly this (AES-256-GCM under a 0600 `~/.lumen/dev.key`), so the
  asymmetry — audio sealed, transcripts in the clear — is already visible in one database and is
  the obvious thing to remove. Requires a key-distribution story for genuine multi-device use.
- **Consent-scope the push** the way LUM-0155 scoped `voice_profile_identifier`. Weaker: it
  protects only when the user says no, and does not help the third parties at all.
- **Do not sync the body.** Sync metadata; keep the transcript local. Largest product change.

**Prefer the option that fails loudly.** A filter that silently drops a field is the failure
mode this project keeps repeating.

## Data model / migrations

Sealing `content` changes the wire format for `transcript_document`. Needs a schema/version
negotiation so an older client does not treat ciphertext as gzip — and a **forward-only** plan,
since the codebase is forward-only by design.

## Acceptance criteria

- [ ] A `transcript_document` row captured off the wire cannot be read without local key
      material — demonstrated, not asserted.
- [ ] No user-facing copy claims other people's names stay on the device unless that is true
      after this change. **Until then, treat every such claim as blocked.**
- [ ] Erasure removes or renders unreadable the **remote** copy, not just the local row.
- [ ] A test proves the push path cannot bind unsealed content — and is shown red before green.

## Verification

- [ ] `cargo test` in `apps/desktop/src-tauri`, read from the **`test result:`** line. Baseline
      to hold: `test result: ok. 914 passed; 0 failed; 13 ignored`.
- [ ] Dead-code set unchanged — exactly four pre-existing warnings, compared as a **set** using
      `grep -E "is never (used|read|constructed)"`. The `never constructed` arm matters here: a
      consent/scoping enum whose deny variant is never constructed is precisely how a gate ends
      up advisory, and that has already happened once on this feature.
- [ ] Round-trip through a real local Turso/libsql target, not a fake. **A fake that cannot fail
      the way the real backend fails is coverage of the fake.**

## Risks / edge cases

- **Pull-side compatibility.** The pull applies `name = excluded.name` with no origin-device
  filter, so a sentinel or redacted value would round-trip and **destroy the local library** —
  this was already measured and is why redaction was rejected for LUM-0155. Any change here must
  be checked against the same trap.
- **Erasure is already broken independently (Art. 17).** The document is a **frozen snapshot**:
  of the 7 vendor templates, **6 existed ONLY in the document**, already cleared from the live
  column by an intentional-removal path. Whatever ships must reach the snapshot.
- Key distribution is the hard part of the sealed-envelope option and is where a rushed design
  will fail.

## Owner-gated — do not act

- Remote Turso inspection (would settle whether the remote still holds these 239 documents).
- Any DPA, contract, or paid-tier commitment.
- Speechmatics ToS §10.3 and the sign-in privacy copy — still frozen.

## Notes / updates

- 2026-07-29 — Filed by the orchestrator after LUM-0159 closed the smaller half. The audit that
  found it had **every `db/mod.rs` line citation stale** (offsets +68 to +449, non-uniform);
  `W13-REFUTE.md` carries the corrected mapping and is authoritative where the two differ.
  Nothing committed; status stays In Progress per LUM-0147.

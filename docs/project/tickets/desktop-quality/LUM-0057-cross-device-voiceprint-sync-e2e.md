# LUM-0057 — Cross-device voiceprint sync (end-to-end encrypted, zero-knowledge)

**Status:** Todo
**Track:** desktop-quality
**Priority:** P1 (after LUM-0055 device-local matching lands)
**Owner:** Unassigned
**Created:** 2026-07-08
**Updated:** 2026-07-08
**Issue:** #97
**Related:** LUM-0055 (acoustic voiceprints), LUM-0041 (privacy/compliance), `crypto/mod.rs`; security review 2026-07-08

## Problem

Owner requirement (Q1, 2026-07-08): a user who switches devices must still get correct speaker matching — voiceprints must follow them. But voiceprints are **biometric data** (GDPR Art. 9, BIPA), so they cannot sit in plaintext on our servers. Today `sync/turso.rs` `LEGACY_DROPPED_REMOTE_TABLES` drops `speaker_embedding` from the remote schema, so nothing syncs. This ticket adds **end-to-end encrypted, zero-knowledge** voiceprint sync: the server stores only ciphertext it cannot read; matching happens on-device after decrypt.

**Sequencing (security review):** LUM-0055's device-local acoustic matching is the secure baseline and ships FIRST — it fixes the actual speaker defects. Cloud sync is a legal step-change (third-party biometric consent), so it is gated behind BOTH the encryption scheme below AND the consent flow. Cross-device is not dropped — it is sequenced after the bug fix.

## Goals

- A user's voice library works across all their devices.
- The server never holds plaintext biometric data or names (zero-knowledge).
- Switching transcription vendor still never affects the library (identity = our own embedding; LUM-0055 invariant).

## Non-goals

- Server-side speaker search/match (impossible by design — matching is on-device).
- Any server-decryptable passphrase reset (that is a backdoor; see recovery).
- Device-to-device QR transfer, social recovery (phase 3).

## Scope

### In scope — envelope encryption (wrapped-DEK)

- **Library master key (LMK):** 256-bit random (`OsRng`), generated once on first device. Encrypts each voiceprint record with **AES-256-GCM** (reuse `ring`, per `crypto/mod.rs`), **randomized nonce per record** (identical embeddings → different ciphertext, so the server cannot correlate the same person across users). LMK stored in the **OS keychain** (`keyring` crate: Keychain / DPAPI / libsecret) — **never on disk**; do NOT reuse the `dev.key`-plaintext-on-disk pattern (different threat model — here the server is the adversary).
- **Passphrase → KEK:** **Argon2id** (`m=64 MiB, t=3, p=1`, 16-byte random salt, 32-byte out). KEK wraps the LMK with AES-256-GCM. Enforce passphrase strength (zxcvbn/length) — a weak passphrase makes a server breach a cheap offline crack. **Bind KDF params + salt + key_version into the AEAD AAD** so a malicious server can't serve downgraded params.
- **Encrypt the NAME + all sensitive metadata inside the record blob**, not just the embedding (the name links named third parties to this user's meetings). **Pad the plaintext blob to a fixed bucket** (e.g. 512 B) so ciphertext length leaks neither name length nor sample count.
- **Per-record AAD binds `user_id + record_uuid + model_tag + key_version`** — prevents ciphertext swap between records/users (confused deputy).
- **Sync by opaque per-record UUID + version, NEVER by `hash(embedding)`** (content-addressing reintroduces a deterministic cross-user biometric fingerprint).
- **Server row stores only:** `user_id, record_uuid, ciphertext, model_tag, key_version, updated_at`. No name, no plaintext, no content hash. Wrapped LMK + KDF params live in control-plane **Postgres** (one row/user), not the content plane.
- **New-device unlock:** Supabase login → pull wrapped blob + params → prompt passphrase → Argon2id→KEK → AES-GCM unwrap (tag failure = wrong passphrase, verified locally, no server oracle) → store LMK in keychain → decrypt synced ciphertext.
- **Passphrase rotation** = re-derive KEK, re-wrap the same LMK, upload (no data re-encryption). **LMK rotation** (compromise) = new LMK, re-encrypt all records, bump `key_version`, versioned decrypt during migration.
- **Recovery:** honest irrecoverability (lost passphrase + no code = re-enroll voices, which is cheap here) + a **one-time 128-bit recovery code** (base32, shown once) that independently wraps the LMK. No server-decryptable reset.
- **Deletion (GDPR Art. 17):** sync **tombstones** (the current upsert-only sync would resurrect deleted voiceprints from another device) + **crypto-shred** on account delete (destroy the LMK → all ciphertext permanently unreadable).

### In scope — third-party consent (the biggest risk, BIPA)

- **Default to non-identifying labels** ("Speaker N") until the user explicitly names someone — do not auto-collect *named* biometrics. (Aligns with LUM-0055's weak-match → "unknown".)
- **ToS clause**: account holder warrants they have consent to voiceprint participants.
- **Regional gating:** do NOT GA cloud biometric sync in the EU / BIPA states (IL/TX/WA) without an explicit third-party consent-capture flow. Device-local (LUM-0055) has no such gate.
- Feed LUM-0041's DPIA; the zero-knowledge design is the strongest legal argument (we genuinely cannot read it → more tool/processor than controller).

### Out of scope (phase 3)

- Device-to-device sealed-box (X25519 QR) enrollment + per-device revocation.
- Social/multi-share recovery.
- In-product third-party consent-capture UI (must exist before EU/IL GA; can phase after crypto).

## Implementation plan

- `apps/desktop/src-tauri/src/crypto/` — envelope: LMK gen, Argon2id KEK, wrap/unwrap, AEAD with AAD binding; add `argon2` + `keyring` crates.
- `apps/desktop/src-tauri/src/sync/turso.rs` — re-add `speaker_embedding` (encrypted) to the sync schema with tombstone deletes; sync by UUID+version.
- `apps/api/src/*` + `shared-contracts` — wrapped-LMK + KDF-params endpoints (control plane); ciphertext row contract.
- Log-scrubbing guard (plaintext embedding/name in logs/Sentry/API body = P0).

## Data model / migrations

Postgres: `user_key` (`user_id, wrapped_library_key, kdf_algo, kdf_params, salt, key_version`). Sync plane: encrypted `speaker_embedding` rows (`user_id, record_uuid, ciphertext, model_tag, key_version, updated_at, deleted_at`). Additive; document rollback.

## Acceptance criteria

- [ ] A voiceprint enrolled on device A matches the same speaker on device B after passphrase unlock.
- [ ] Server DB inspection shows NO plaintext embedding, name, or content hash — only ciphertext + non-sensitive metadata.
- [ ] Wrong passphrase fails locally (no server oracle); recovery code unwraps the LMK.
- [ ] Deleting a voiceprint on one device tombstones it everywhere; account delete crypto-shreds.
- [ ] Passphrase change re-wraps only (no full re-encryption).
- [ ] Cloud sync is region-gated off where the third-party consent flow is absent.

## Verification

- [ ] `cargo test -p lumen crypto` (envelope wrap/unwrap, AAD tamper rejection, wrong-passphrase local failure).
- [ ] Manual two-device test: enroll on A, unlock + match on B.
- [ ] DB inspection confirms zero-knowledge.

## Risks / edge cases

- GCM nonce reuse across devices restoring the same LMK → catastrophic; keep nonces random (or use XChaCha20-Poly1305, 192-bit nonce). 
- Weak passphrase → offline crack of all biometrics on server breach; enforce strength + strong Argon2 params.
- Upsert-only sync resurrecting deleted voiceprints; tombstones required.
- BIPA class-action exposure if named voiceprints of non-consenting third parties sync without consent; region-gate + consent flow.

## Notes / updates

- 2026-07-08 — Created from owner Q1 (cross-device) + a security review. Scheme is envelope/wrapped-DEK, not passphrase-derived key. Gated behind LUM-0055 (device-local baseline first) + a third-party consent flow.

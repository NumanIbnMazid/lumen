# LUM-0077 — Track B/2: server schema for encrypted voiceprint + key escrow

**Status:** In Progress — Turso schema landed 2026-07-11 (commit f488d80). ARCHITECTURE CORRECTION: the data plane is a shared Turso DB scoped by user_id (not postgres), so voiceprint sync lives entirely in Turso; postgres stays control-plane. Local escrow table + push/pull wiring moved to LUM-0078 (B/3) + LUM-0079.
**Track:** cloud-platform
**Priority:** P1
**Owner:** Unassigned
**Created:** 2026-07-11
**Related:** LUM-0073b (parent), LUM-0076 (desktop ciphertext), LUM-0078 (sync), LUM-0033 (data plane)

## Summary

Add cloud storage for the per-profile encrypted voiceprint + the per-user escrow blob. The server
stores ONLY ciphertext + an opaque escrow blob — never a decryption-capable key (D2/D5).

## Problem

Cross-device sync needs the cloud (Turso replica + postgres/supabase) to hold each profile's
ciphertext, `dek_key_id`, and model tag, plus the user's escrow blob (`salt ‖ wrapped-DEK`). No
plaintext biometric column may ever exist server-side.

## User stories

- As the sync layer, I can push/pull a `voice_profile`'s `encrypted_acoustic_embedding` + `dek_key_id`
  and GET/PUT the user's escrow blob, with RLS ensuring a user only sees their own ciphertext.

## Scope

### In scope

- Supabase migration: `voice_profile` sync entity gains `encrypted_acoustic_embedding` (bytea),
  `acoustic_embedding_model` (text), `dek_key_id` (text).
- New table `voiceprint_key_escrow(user_id PK, escrow_blob bytea, created_at, rotated_at)` with RLS.
- Turso schema parity in `turso_bootstrap`.
- API endpoints to GET/PUT the escrow blob.
- Explicitly NO plaintext embedding column server-side.

### Out of scope

- Desktop seal/store (LUM-0076); sync merge logic (LUM-0078); key-rotation UX (future).

## Acceptance criteria

- Migrations apply up/down; RLS blocks cross-user reads (tested: user A cannot read user B's
  ciphertext/escrow).
- Escrow GET/PUT round-trips.
- Turso bootstrap includes the new columns; no plaintext biometric column exists server-side.

## Verification

- Migration up/down; RLS test; API integration test for escrow round-trip.

## Risks / edge cases

- RLS correctness on biometric data is P0-grade — get it right.
- GDPR erasure = delete ciphertext + escrow AND rotate DEK; wire the erasure path.
- Turso/postgres schema drift — keep parity asserted.

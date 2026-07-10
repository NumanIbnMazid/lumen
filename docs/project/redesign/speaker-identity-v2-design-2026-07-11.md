# Speaker Identity v2 — local-first diarization + cross-device recognition (LUM-0073)

**Status:** Design (eng-review lens applied); owner decisions D1–D4 pending before build.
**Branch:** redesign/phase-2
**Supersedes the approach in:** LUM-0068 (vendor-label-seeded identity). Builds on LUM-0067 (ResNet34), LUM-0071 (0.45 threshold), LUM-0072 (library seeded at session start).

## Problem

Speaker identity is currently owned by the cloud ASR vendor's diarization labels, with the
local acoustic engine patching mistakes after the fact. That inversion is the source of every
field failure: Speechmatics over-splits one voice into S1→S2→S4 mid-meeting; identity behaves
differently per vendor; switching to Soniox broke cross-session recognition entirely. The owner
wants perfection and cross-device identity (a voice named on laptop A is recognized on laptop B).

## Goal

1. **Local-first identity:** the vendor provides TEXT ONLY. The local pipeline
   (pyannote-seg → ResNet34 → clustering + voice library) is the SOLE source of *who spoke*.
   Identity becomes vendor-independent by construction.
2. **Cross-device identity:** an enrolled voice is recognized on the user's other devices.

## Architecture (target)

```
                         ┌─────────────────────────── LOCAL (owns identity) ──────────────────────────┐
  mic + system audio ──► mixer ──► STT ring ──► turn tap ──► pyannote-seg ──► single-speaker segments
        │                                          │                                   │
        │                                          │                          ResNet34 embed each
        ▼                                          ▼                                   │
  cloud vendor (ASR TEXT ONLY) ──► text finals ──► ATTRIBUTE by max time-overlap ◄── local speaker timeline
        (speaker labels ignored)                   │                          cluster + voice-library match
                                                    ▼                                   │
                                            transcript row.speaker_id  ◄────────────────┘  (LOCAL cluster id)
```

Today the "ATTRIBUTE" box reads `vendor_label`. v2 reads the **local** speaker timeline and uses
the vendor label only as a labeled fallback when the local model is unavailable.

## Scope challenge (eng-review) — the key call

**Decouple the two goals into independent tracks.** They have opposite risk profiles:

| Track | Blast radius | Reversibility | Gate |
|---|---|---|---|
| **A. Local-first identity** | Transcript attribution only; feature-flagged; falls back to today's vendor-label path | High (flip flag off) | Eng + DER |
| **B. Cross-device biometric sync** | Biometric data leaves the device to the cloud | Low (once shipped, embeddings are in the cloud; privacy/consent is one-way) | **/cso + owner (legal/privacy)** |

Track A fixes the reported bugs and is safe. Track B is a genuine privacy/legal decision that must
not be rushed to unblock A. **Ship A first; B follows as its own security-reviewed slice.** This is
the boring, reversible, blast-radius-aware path.

## Track A — local-first attribution (LUM-0073a)

Slices, each independently shippable and DER-gated:

- **A1. Local speaker timeline.** The embedding worker already segments each turn (pyannote-seg) and
  clusters it. Expose a query on `LiveTranscriptBuffer`: "for time range [t0,t1], which local
  cluster has max overlap?" Pure add, no behavior change yet.
- **A2. Attribute text by overlap.** In each vendor handler (`speechmatics.rs`, `soniox.rs`,
  `relay.rs`, `elevenlabs.rs`), replace `push_final_segment(..., vendor_label)` with the local
  overlap result. Behind a flag `identity_source = local | vendor` (managed config, default `vendor`
  until DER passes, then flip to `local`). Vendor label kept as fallback when the local model is
  absent or the overlap is empty.
- **A3. Latency reconciliation.** Local segments trail the text final (embedding is async, ~1 turn).
  Reuse the LUM-0066 late-binding machinery: attribute provisionally, re-point the row when the
  local cluster lands. This already exists for the label-less path.
- **A4. DER gate.** Extend `der_eval.rs` with a live-path fixture (recorded meeting + RTTM truth);
  assert local-first attribution purity ≥ the vendor-label baseline on the owner's failing meetings
  before flipping the default.

**Edge cases to handle explicitly:** overlapping speech (two local segments overlap one text final →
attribute to the dominant, keep the model's overlap flag); silence/music finals (no local segment →
drop, per LUM-0069); model-unavailable (fall back to vendor labels, log it); the first ~1s before any
embedding exists (provisional vendor label, re-pointed on first cluster).

## Track B — cross-device recognition (LUM-0073b) — /cso-gated

The voice profile row already syncs (`id, name, ...`); the **acoustic embedding does not**. Options:

- **B-sync (recommended): sync the embedding as an encrypted blob.** Add `acoustic_embedding`
  (ciphertext) + `acoustic_embedding_model` to the `voice_profile` sync entity. Encrypt with a
  **user-scoped** key (derived from the account, wrapped per-device), NOT the current device-local
  key — else device B cannot decrypt. Reuses the mature sync push/pull framework.
- **B-rederive (rejected): re-embed from synced audio on each device.** Requires syncing raw audio
  (heavier, more sensitive) and per-device recompute. Worse on every axis.
- **B-none (fallback): keep device-local, tell the user identity is per-device.** Zero privacy risk,
  but fails the owner's explicit requirement.

**Owner/security decisions (D1–D4) — must resolve before B builds:**

- **D1 (privacy, one-way door).** Biometric voice embeddings leaving the device to the cloud. Even
  encrypted, this is a legal/consent posture change (GDPR special-category data). Recommendation:
  proceed with explicit per-user opt-in + a clear consent string, encrypted at rest, key never on the
  server. Needs /cso + a GDPR check (ra-qm-skills:gdpr-dsgvo-expert) before code.
- **D2 (key management).** How device B decrypts device A's embedding. Recommendation: a user master
  key derived at sign-in (e.g. from the account/OAuth-derived secret), wrapped and stored per-device;
  server stores only ciphertext. This is the crux; /cso owns it.
- **D3 (conflict resolution).** Same voice enriched on two devices → two centroids. Recommendation:
  store centroid + observation count; merge by count-weighted average on pull (the engine already
  does exactly this in-session), not last-write-wins (which discards evidence).
- **D4 (model migration).** Voices enrolled under old CAM++ have no ResNet34 embedding. Already
  handled locally by the model-tag filter (LUM-0072) — they simply need re-naming once to seed a
  ResNet34 centroid. Cross-device inherits the same tag guard: never sync/match across generations.

## Track B — crypto design (from /cso investigation, 2026-07-11)

Grounded in the code: embedding is 1024 bytes (`db/mod.rs` `embedding_to_blob`); not synced today
(`VoiceProfilePushRow` carries only id/name/timestamps); crypto is ring AES-256-GCM with a
**device-local** key at `~/.lumen/dev.key`, `Aad::empty()`; auth is Supabase GoTrue (password AND
OAuth/PKCE); an OS keychain (`keyring` v3) is already wired.

- **Key derivation:** generate one random 256-bit **DEK** at opt-in. Wrap it (i) per-device with a
  device key in the OS keychain, and (ii) an **escrow** copy wrapped by
  `KEK = Argon2id(recovery_passphrase, per-user salt)`. Server stores only the opaque escrow blob.
  Reject password-derived keys — most users are OAuth (passwordless), so a password KDF strands them.
- **Encryption:** reuse ring AES-256-GCM keyed by the **DEK**; fresh 12-byte OsRng nonce;
  **AAD = `profile_id ‖ model_tag`** (not empty) so a swapped ciphertext fails the tag. Persist
  `[nonce‖ct‖tag]` in a new synced column `encrypted_acoustic_embedding` + `dek_key_id`; keep the
  plaintext embedding device-local.
- **Threat model:** server compromise leaks only ciphertext + the Argon2id-hardened escrow → no
  usable biometric, no key. New-device onboarding: sign in → fetch escrow → prompt recovery passphrase
  → Argon2id → unwrap DEK → store in that device's keychain.
- **GDPR:** consent names voice embedding as Art. 9 special-category; erasure = delete ciphertext +
  escrow AND rotate the DEK; minimization = only the 1024-byte vector, opt-in default off.

**D5 (new, owner escalation — the one real tradeoff).** Server-never-holds-the-key + OAuth means the
user is the sole key custodian: **lose the recovery code → cross-device embeddings are permanently
unrecoverable (must re-enroll), and we cannot assist by design.** The only alternative
(server-escrowed key) violates the D1 constraint. RESOLVED (owner, 2026-07-11): accept irrecoverable loss. Server holds no decryption-capable key; a lost recovery code means the user re-enrolls voices on the new device.

## Immediate, ungated companion (LUM-0073c) — SHIPPED 2026-07-11

**On-device diagnostic surface.** Expose "acoustic engine: active/inactive · N turns embedded · M
voices loaded" (Speaker Studio or a debug panel). This is cheap, ships now, and de-risks everything:
it tells us whether the pipeline is even alive on the owner's device before we invest in A or B. If a
prior test still fails, this distinguishes "logic bug" from "model never loaded."

## Test plan

- A1/A3: Rust unit tests on the overlap query + late-binding re-point (mirror existing buffer tests).
- A2: per-vendor handler test that a text final gets the local cluster id, not the vendor label, under
  the flag; and falls back when local is absent.
- A4: `der_eval` live-path fixture; CI-gated purity assertion.
- B: sync round-trip test (encrypt on A → push → pull → decrypt on B → match); conflict-merge test;
  tag-mismatch rejection test.

## Rollout / reversibility

`identity_source` managed flag defaults `vendor`; flip to `local` per-plan after DER passes, instant
rollback. Track B ships dark behind an opt-in. No big-bang; strangler-fig over the current path.

## Innovation-token check

Track A spends **zero** tokens — every model is already integrated; it re-points attribution. Track B
spends one (user-scoped crypto + biometric sync). That is the one place to be careful, which is why
it is isolated and /cso-gated.

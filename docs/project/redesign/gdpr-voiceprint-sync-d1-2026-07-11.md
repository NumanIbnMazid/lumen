# D1 — GDPR analysis: cross-device voiceprint sync (Track B / LUM-0073b, LUM-0079)

**Status:** Legal gate analysis (gdpr-dsgvo-expert, 2026-07-11). Blocks any biometric-egress code (LUM-0078/0079).
**Verdict:** **GO-WITH-CONDITIONS** — the crypto posture is strong, but one data-subject-scope condition is gating and must be resolved before egress ships.
**Scope of this doc:** the *cross-device sync* of voiceprints only. Local-only, on-device speaker ID (no egress) is out of scope here.

## 0. The one issue that dominates everything

**Whose biometric data is being synced?** A Lumen voiceprint is not (only) the account holder's — it is a voiceprint of a **speaker in a meeting**, i.e. very often a **third party** (a colleague, a customer, "GitLab Host"). The consenting person (the app user) is usually **not** the data subject whose biometric leaves the device.

Under GDPR this is the crux: a voiceprint used for speaker **recognition** is **Art. 9 special-category biometric data** (Art. 4(14) + Art. 9(1) "for the purpose of uniquely identifying a natural person"). The lawful basis (explicit consent, Art. 9(2)(a)) must come from **the data subject** — the speaker — **not** from the app user who enrolled them. The user cannot consent on a third party's behalf.

Everything else in this design is well-built. This is the gap. The verdict hinges on how it's resolved (Section 6).

## 1. Lawful basis (Art. 6 + Art. 9)

Special-category processing needs **both** an Art. 6 basis **and** an Art. 9 exception.

- **Art. 9 exception:** realistically only **9(2)(a) explicit consent**. No other 9(2) gate fits a consumer productivity tool (not employment/§26 BDSG on the controller side, not vital interests, not substantial public interest). Explicit consent = an **express affirmative statement** ("I consent to…"), a higher bar than a plain opt-in toggle — the toggle must be paired with a clear consent statement the user actively confirms.
- **Art. 6 basis:** **6(1)(a) consent** pairs with the 9(2)(a) explicit consent. (Do **not** try to lean on 6(1)(b) contract or 6(1)(f) legitimate interests for special-category data — LI is unavailable for Art. 9, and "sync my voiceprints" is not necessary to perform the core transcription contract.)
- **Consent quality (Art. 7):** freely given (the app must fully work with sync OFF — it does, default off ✓), specific (voiceprint sync only, not bundled with other consents), informed (Section 2 string), unambiguous + explicit, **withdrawable as easily as given**, and **demonstrable** (log consent version + timestamp).
- **Household exemption (Art. 2(2)(c)) does NOT save this** — Lumen is a professional meeting tool, not purely personal/household use. Lumen (the company) is a **controller** for the managed service.

**Data-subject-scope resolution (pick one before egress):**
- **(A) Self-voiceprint only [recommended, lowest-risk]:** cross-device sync is limited to the **account holder's own** enrolled voice. The consenting user IS the data subject. Clean 9(2)(a) consent. Other speakers' voiceprints stay device-local, never sync. Ships the "my identity follows me across my devices" value without third-party consent problems.
- **(B) Per-voice data-subject consent:** sync a named third party's voiceprint only after that person gives explicit consent (out-of-band, e.g. a consent link). High-friction, rarely practical for ad-hoc meeting speakers.
- **(C) Controller lawful basis + transparency:** Lumen asserts a basis and notifies participants. **Not viable for Art. 9** without a 9(2) gate — there isn't one. Reject.

→ **Condition C1 (gating): ship (A) self-voiceprint-only for v1.** Revisit B for named, consenting collaborators later.

## 2. Consent string (literal copy for the LUM-0079 opt-in)

Shown at opt-in, with an explicit confirm control (not pre-ticked). Assumes resolution (A).

> **Sync your voice across your devices**
>
> Lumen can recognise **your own voice** on your other devices, so speakers you've
> named stay named everywhere you use Lumen.
>
> To do this, Lumen creates a **voiceprint** — a mathematical model of your voice.
> A voiceprint is **biometric data** (a special category of personal data under
> GDPR). Here's exactly how it's handled:
>
> - Your voiceprint is **encrypted on this device** before it ever leaves it. Lumen's
>   servers store only the encrypted version and **can never read it** — we don't hold
>   the key.
> - The key is protected by a **recovery passphrase that only you know**. On a new
>   device, you enter that passphrase to restore recognition.
> - **If you lose the passphrase, your synced voiceprint can't be recovered** — you'll
>   simply re-enrol on the new device. We can't recover it for you, by design.
> - This covers **your own voice only**. Voices of other people in your meetings are
>   **never** synced to the cloud.
> - You can **turn this off and delete the cloud copy at any time** in Settings. Turning
>   it off is as easy as turning it on.
>
> **☐ I explicitly consent to Lumen creating and syncing an encrypted voiceprint of my
> voice as described above.**
>
> [Enable voice sync]   [Not now]

Store with the consent record: string version id, timestamp, user id, app version.

## 3. DPIA (Art. 35)

**Is a DPIA required? YES — mandatory.** Triggers met: large-scale processing of **special-category biometric data** (Art. 35(3)(b)); plus WP248 rev.01 criteria — sensitive data + innovative technology (on-device biometric embedding + client-side crypto) + data concerning vulnerable/third-party subjects. Do a full DPIA, not just this lite pass, before GA. Generate the skeleton with `scripts/dpia_generator.py`.

**Risks vs mitigations already in the design:**

| Risk | In-design mitigation | Gap / condition |
|---|---|---|
| Biometric leaks from cloud breach | Client-side AES-256-GCM; server holds no key; escrow is Argon2id-wrapped (`/cso`-reviewed, 12 tests) | ✅ strong. Confirm Argon2id params meet OWASP (m≥19MiB, t≥2) — already noted in code. |
| Ciphertext lifted onto another profile/model | AAD = `profile_id\|model_tag` binds it | ✅ |
| Server can decrypt | Key never on server; escrow opaque | ✅ — this is the design's spine. |
| **Third-party voiceprints synced without consent** | none | ❌ **C1 — resolve via self-voiceprint-only (Section 1).** |
| Device-local DEK at rest | Currently a 0600 file (`voiceprint.dek`) | ⚠️ **C2 — wrap the DEK in the OS keychain (design D2) before GA;** file-at-rest is acceptable only for the dark/dev phase. |
| Lost passphrase = data loss | Documented, user-accepted | ✅ (transparency covers it; see consent string). |
| No consent record | not yet built | ❌ **C3 — persist versioned consent record (Art. 7(1) demonstrability).** |
| Cross-border transfer (Turso region) | unknown | ⚠️ **C4 — confirm the Turso DB region + Chapter V transfer basis (SCCs/adequacy) if data leaves the EU/EEA; document in RoPA.** |

## 4. Data-subject rights mechanics (this architecture)

- **Erasure (Art. 17):** delete the `voice_profile` ciphertext row **+** the `voiceprint_key_escrow` row **+ rotate/discard the DEK**. That is **sufficient for the cloud copy** the controller holds — the controller cannot read it and, once the row + escrow are gone, no one can. **Caveat:** plaintext voiceprints on the user's **own devices** are outside the controller's reach; erasure = the cloud copy + a client action to purge local plaintext (already a local delete). State this split in the privacy notice. Soft-delete then hard-purge on the sync tombstone; don't leave orphaned ciphertext.
- **Access (Art. 15) / Portability (Art. 20):** the controller holds an **opaque ciphertext it cannot read**. Provide: the fact of processing, the encrypted blob itself, purposes, retention, recipients — and explain that plaintext is only recoverable on the user's device with their passphrase. This satisfies Art. 15; true portability of the *plaintext* is a device-side export, not a server action. Consider **Art. 11** (processing not requiring identification): the controller genuinely cannot identify the data subject *from the voiceprint*, only via the `user_id` scoping — document this to bound the obligation.
- **Withdrawal of consent (Art. 7(3)):** the Settings "off" toggle must (a) stop future sync, (b) trigger the Art. 17 cloud deletion above, (c) be as easy as enabling. No dark patterns.
- **Rectification (Art. 16):** re-enrol replaces the voiceprint; not a distinct flow.

## 5. Records of processing (Art. 30) + retention

- **RoPA entry:** purpose = cross-device speaker recognition; category = biometric (special); data subjects = **account holders (self-voiceprint only under C1)**; recipients = Turso (processor — needs an **Art. 28 DPA**); storage = encrypted, region <confirm C4>; **legal basis = Art. 9(2)(a) + 6(1)(a) explicit consent**; security = client-side AES-256-GCM + Argon2id escrow, key never server-side.
- **Processor (Art. 28):** Turso is a processor — a signed DPA + Chapter V transfer mechanism is required if EU personal data lands on non-EEA infra.
- **Retention:** tie voiceprint ciphertext lifetime to (a) consent active AND (b) account active. On consent withdrawal or account deletion → erase per Section 4. No indefinite retention. Define the number (e.g. delete N days after last-seen or immediately on withdrawal).
- **Art. 27 EU representative:** if Lumen's controller entity is outside the EU but offers the service to EU data subjects, appoint one. Confirm.

## 6. Verdict — GO-WITH-CONDITIONS

**GO** on the architecture: client-side encryption, key-never-on-server, Argon2id escrow, opt-in-default-off, and accept-irrecoverable-loss are a genuinely privacy-forward design and the right spine for Art. 9 data. Nothing here is a NO-GO on the crypto.

**Conditions that MUST be true before biometric-egress code (LUM-0078/0079) ships to real users:**

1. **C1 (gating): scope v1 sync to the account holder's OWN voiceprint only.** No third-party voiceprint leaves any device until a per-data-subject consent path (option B) exists. This is the one that turns a legal problem into a shippable feature.
2. **C2:** DEK wrapped in the OS keychain (design D2), not a plaintext 0600 file, before GA.
3. **C3:** versioned, timestamped consent record persisted (Art. 7(1) demonstrability) + the explicit consent string (Section 2) wired into LUM-0079.
4. **C4:** confirm Turso region + Chapter V transfer basis + Art. 28 DPA with Turso; add the RoPA entry.
5. **C5:** complete the full DPIA (Art. 35) and, if residual high risk remains after mitigation, prior consultation with the supervisory authority (Art. 36) — expected NOT required given the mitigations, but the DPIA must conclude that explicitly.

**Dark development (no egress) may continue now** — the current env-gated, default-off, no-network state crosses none of these lines. The gate applies at the moment ciphertext or escrow first leaves a device for the cloud.

---
*Prepared with the gdpr-dsgvo-expert skill. Not a substitute for sign-off by Lumen's DPO/counsel; it scopes the decisions and gives implementation-ready conditions. German BDSG adds nothing material here beyond the general GDPR position (no employee-data/§26 or video/§4 angle on the controller side).*

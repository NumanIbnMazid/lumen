# LUM-0145 — Shipped privacy claims are false, and voice-derived identifiers leave the device ungated

**Status:** Blocked
**Track:** desktop-quality
**Priority:** P0
**Owner:** Unassigned
**Created:** 2026-07-28
**Updated:** 2026-09-26
**Issue:** #186
**Related:** LUM-0057, LUM-0073, LUM-0076, LUM-0079, LUM-0089, LUM-0148, LUM-0149, LUM-0150, decision 0002

## Problem

Primary vendor documentation and repository code inspection found four
privacy gaps. No private session evidence is required for these findings.

### 1. Shipped user-facing claims are false

`apps/desktop/src/pages/SignInPage.tsx:34` tells every user, before they even sign
in: **"Never trained on your data."** That is not true for any current vendor:

- Speechmatics ToS §10.3 grants a *"non-exclusive, worldwide, perpetual,
  irrevocable license to use the Transcripts solely for the purpose of machine
  learning and improving the Software."* Contractual, not configurable, and no
  opt-out clause was found.
- ElevenLabs trains by default with opt-out available; Lumen has not exercised it.
- AssemblyAI's model-improvement opt-out is paid-plans-only.

No no-training DPA exists with any vendor. Other false or overstated claims:

| Claim | Location | Verdict |
| --- | --- | --- |
| "Never trained on your data" | `SignInPage.tsx:34` | FALSE |
| Voiceprints "stored locally only… pending legal sign-off before any biometric data leaves the device" | `docs/legal/sub-processors.md:25-29` | FALSE |
| "Soniox — live, via our audio relay" | `docs/legal/sub-processors.md` | FALSE by default — `authMode: 'temp-token'` gives a direct desktop→Soniox connection |
| "Stores everything locally, encrypted" | `website-docs/index.md:24` | FALSE — cloud sync ships and the DB is not encrypted |
| "Local-first SQLite, encrypted with SQLCipher" | `docs/04-DATABASE.md:3` | FALSE — no SQLCipher in the build |
| `trainsOnCustomerData: false` for Speechmatics | `vendor-seed.ts:28,137` | FALSE |
| STT vendors process audio "transiently" | `docs/legal/sub-processors.md:22-24` | True for Soniox and Speechmatics realtime; FALSE for ElevenLabs |
| "Delete your cloud account?" | `AccountProfilePage.tsx:552` | Overstated — no server-side hard-erase exists |

### 2. Voice-derived identifiers leave the device, ungated

Lumen's own ONNX embeddings are genuinely local and well-engineered — this part
is correct and should not be changed. But **Speechmatics `speaker_identifiers`
are a separate, unprotected path**:

- Sent on every Speechmatics session start
  (`apps/desktop/src-tauri/src/transcription/speechmatics.rs:523-538`), up to 50,
  harvested from prior vendor output (`:1060-1061`) and replayed across sessions.
- They cover **third parties in the meeting**, not just the account owner. The
  only gate is a precision heuristic (`:1011`) — an accuracy filter, not consent.
- They also **sync to Turso cloud in plaintext**: `voice_profile_identifier.identifier`
  is `TEXT NOT NULL` (`db/mod.rs:320-332`), a first-class sync table pushed by
  `turso.rs:586-593` with no DEK, no AEAD and no egress gate. This bypasses the
  entire LUM-0079 consent machinery.
- The codebase itself calls these biometric (`speechmatics.rs:465`, `:1164`).

Whether vendor-issued opaque identifiers meet the GDPR Art. 4(14) test is a legal
characterisation question that needs counsel. They are derived from voice for the
purpose of uniquely identifying a person, which is the test, so they should be
treated as Art. 9 data until counsel says otherwise.

### 3. Users receive no disclosure at all

The desktop app ships **no privacy policy, terms, or legal link** — `App.tsx:40-59`
has no `/legal` route. `docs/legal/sub-processors.md`, the only document naming the
four vendors, is not rendered anywhere. The shipped landing privacy policy
(`legal-content.ts:14-18`) is three sentences, references a sub-processors page
that does not exist, and is silent on retention, biometrics and audio egress.
`docs/legal/privacy-policy.md` still contains `[DATE]` placeholders. Users are
currently not told that Soniox or ElevenLabs exist.

### 4. Local encryption is weaker than claimed

Recordings are AES-256-GCM, but the key is a static 32-byte file in **plaintext at
`~/.lumen/dev.key`, in the same directory tree as the ciphertext**
(`crypto/mod.rs:83-111`); the source comment says it was to be replaced with
keychain storage in "Phase 3" and was not. `lumen.db` is plain rusqlite — no
SQLCipher, no `PRAGMA key` — so transcripts, summaries, notes, chat and the raw
`voice_profile.acoustic_embedding` blob are all plaintext. Vendor API keys sit in
`~/.lumen/config.json` with no `set_permissions` call, so they land at the umask
default. "Encrypted recordings" therefore defends only against someone who obtains
`recordings/` *without* the rest of `~/.lumen`.

## Goals

- Every shipped privacy claim is verifiably true.
- No voice-derived data leaves the device without consent.
- Users can read what the product actually does with their audio.

## Non-goals

- Removing vendor STT. Audio egress is inherent to the product.
- Re-engineering the LUM-0079 ONNX voiceprint path, which is correct.

## Scope

### In scope

- Correcting or removing false claims.
- Gating or removing the Speechmatics `speaker_identifiers` egress, and sealing or
  removing the plaintext `voice_profile_identifier` Turso sync.
- Rendering legal documents in-app; a `/legal` route.
- Moving `dev.key` to the OS keychain; chmod `config.json` to 0600.

### Out of scope

- Anything requiring a contract, paid tier or DPA — tracked as owner-gated below.

## Acceptance criteria

- [ ] No shipped surface claims "never trained on your data" while any vendor
      permits training.
- [x] Speechmatics `speaker_identifiers` are not sent for a speaker who has not
      consented. Session-start enrolment is restricted to the explicitly
      consented self-profile and fails closed without an egress scope.
- [ ] `voice_profile_identifier.identifier` is not synced in plaintext.
- [ ] The desktop app renders a privacy policy naming all four vendors.
- [ ] `dev.key` is not readable beside the ciphertext it protects.
- [ ] `vendor-seed.ts` and `docs/04-DATABASE.md` state facts.

## Verification

- [ ] Re-run the claim audit and confirm each row resolves to TRUE or is removed.
- [ ] Capture the Speechmatics session-start payload in a QA session and confirm
      no `speakers` array is present without consent.
- [ ] Inspect the Turso row for `voice_profile_identifier` and confirm ciphertext.

## Risks / edge cases

- Removing `speaker_identifiers` may reduce Speechmatics attribution accuracy.
  Measure before and after; do not trade a correctness claim for a silent
  accuracy regression, and do not assume the loss is small.
- Weakening a claim is a marketing decision as well as a legal one, but an
  overstated privacy claim is a liability, not a win.

## Notes / updates

- 2026-07-30 — **Immediate biometric-egress containment.**
  `build_speechmatics_enrollments` now requires `voiceprint_egress_scope` and
  can build an enrolment only for the explicitly consented self-profile.
  Third-party profiles are excluded and missing scope produces no payload.
  Focused tests cover self-only, third-party exclusion, and no-scope
  fail-closed behavior. The ticket remains In Progress because shipped privacy
  claims, legal surfaces, key storage, and sealed identifier sync are not all
  complete.

- 2026-07-28 — Opened after a vendor-retention and biometric-egress review.
- 2026-07-28 — Vendor findings are cited to primary documentation fetched
  2026-07-28. Soniox: no storage of realtime audio or transcripts, no training,
  zero retention as default posture rather than a paid tier; US host
  (`stt-rt.soniox.com`) — Lumen is not on the EU or JP project. Speechmatics:
  realtime not stored, batch 7 days, but ToS §10.3 licenses transcripts for ML;
  EU-pinned host. ElevenLabs: history preservation ON by default, training
  default-on with opt-out, `enable_logging=false` is enterprise-only and **the
  string does not appear anywhere in this repository**.
- 2026-07-28 — AssemblyAI is a fourth vendor not disclosed to users. It receives
  transcript **text only** — verified in `apps/api/src/providers/llm.ts:120-140`;
  no audio reaches it.
- 2026-07-28 — Two open questions that another documentation pass will not settle:
  whether vendor-issued speaker identifiers legally constitute Art. 9 data, and
  Soniox's named sub-processor list. Both need counsel or a direct vendor question.

## Adversarial re-verification, 2026-07-28 (security/privacy pass)

Every claim in §2 was re-checked against the code and against primary vendor
documentation rather than accepted. Outcome: **§2 is confirmed, and the
"whether it is Art. 9 data" hedge can be tightened.**

### CONFIRMED — `speaker_identifiers` are voice-derived, not opaque handles

The open question in the notes ("whether vendor-issued speaker identifiers
legally constitute Art. 9 data") was researched against Speechmatics' own
documentation. The opaque-random-handle reading is **untenable**:

- Speechmatics calls them "**string-encoded voice representations**" generated
  from audio samples of the target speaker (speaker-identification feature docs).
- The API schema types the field `type: string, format: bytes` — a byte payload,
  not an id — in both the realtime and batch specs.
- The on-prem container docs state the transcriber needs "**cryptographically
  strong secrets**" to "**generate and validate**" identifiers, and will "accept
  identifiers **encrypted with older secrets**". A handle resolved against a
  server-side store would need no key. **The identifier is the encrypted
  payload.**
- Identifiers are "**tied to the model**" and "must always be regenerated"
  whenever the model updates — only meaningful if they embed model-specific
  acoustic features.
- There is **no speaker enrolment/list/delete endpoint** anywhere in the API.
  Nothing exists to delete a stored speaker because nothing is stored
  server-side: **the customer is the sole custodian of the voice data**.
- A real identifier from an official Speechmatics sample repo measures **1564
  chars of unpadded base64url → 1173 bytes**, of which ~1110 bytes sit at 7.79
  bits/byte entropy behind a small `MAP`-magic header carrying a model tag. That
  is roughly the size of a few hundred float32s. It is not a UUID.

**Decisive for characterisation:** Speechmatics' own Flow app privacy policy —
same stack, same protocol — states they collect "biometric data attached to a
recording of your voice (**Voice Print**)", that it "falls within the scope of
biometric data" and is "**Special Category Data**" for GDPR, processed "only
where you give us **consent**". Their corporate policy separately says "we do
not process any special categories of data", consistent with a processor posture
where **Lumen is the controller and carries the Art. 9 obligation**.

**Caveat, stated honestly:** the docs never disclose the *plaintext* under the
encryption — embedding type, dimensionality, or whether it is raw features. A
strict "it is a voiceprint" claim cannot be sourced to primary documentation.
The defensible position is unchanged and now better evidenced: **treat
`speaker_identifiers` as Art. 9 biometric data.** Certainty requires asking
Speechmatics directly (owner-gated: a vendor/DPO contact).

### CONFIRMED — plaintext Turso sync, now fixed

`voice_profile_identifier_row_for_cloud_push` took **no egress scope**, while
its sibling `voice_profile_row_for_cloud_push` took one. Identifiers pushed for
every profile including third parties, bypassing the LUM-0078/0079 consent path.
**Fixed:** the reader is now consent-scoped and returns a three-way
`IdentifierPushDecision` (`Missing` / `Suppressed` / `Allowed`), so a withheld
row is ACKed rather than retried forever. Fail-closed tests added.

### CONFIRMED and extended — a third bypass not in the original write-up

`cloud::sync::push_named_speakers` PUT third-party speaker **display names** to
`/sync/named-speakers` with no consent scoping at all. **Fixed:**
`push_named_speakers_lww` now requires a `NamedSpeakerEgressScope` whose only
constructor takes the output of the egress choke point; an empty scope makes
**no HTTP request**.

### NEW — the labelling/consent conflation that made this worse

`voice_profile_has_user_confirmation` treats "the owner typed a name" as user
confirmation (`match_source = 'manual' OR name IS NOT NULL`), and a "confirmed"
profile is allowed to enrol with **fewer stored prints**
(`transcription/speechmatics.rs:1008-1011`). Net effect: **naming a colleague
makes that colleague's voice data more likely to be shipped to Speechmatics.**
That is the owner labelling a third party, not the data subject consenting.
Documented in code and recorded in decision 0002; the vendor-side fix is the
patch below.

### Correction to a pointer used elsewhere

The cross-device egress gate is **not** `audio/mod.rs:620`. That line is
`resolve_speaker_identity_source`, which selects local-vs-vendor **diarization
authority**. The real gate is
`crypto::voiceprint_key::voiceprint_egress_scope` → `db::voiceprint_push_scope`.

### Still open — vendor egress is NOT yet gated

The Turso path is closed; the **Speechmatics session-start path is not**.
`build_speechmatics_enrollments` still ships up to 50 identifiers, covering
third parties, gated only by a precision heuristic. Required patch
(`transcription/speechmatics.rs`, not owned by this pass):

```rust
// LUM-0145: vendor enrollment is biometric egress to a third party.
// Gate on consent, not on labelling quality. Fail closed.
let egress = crate::crypto::voiceprint_key::voiceprint_egress_scope(db, &actor)
    .unwrap_or(None);
let Some(consented_profile) = egress else {
    return Ok(Vec::new()); // no consent -> ship no enrollments at all
};
// then: keep only the consented self profile's identifiers
```

Measure attribution accuracy before/after — the ticket's own risk note is right
that this may cost recognition quality, and that cost must not be assumed small.

## Owner-gated — do not proceed without the owner's decision

- **ElevenLabs enterprise agreement** to unlock `enable_logging=false` and EU
  residency. Until then ElevenLabs is the weakest path and arguably should not be
  used for real meetings.
- **AssemblyAI BAA** for LLM Gateway zero-data-retention; a paid plan is required
  even for the model-improvement opt-out.
- **Speechmatics enterprise/negotiated terms** to displace ToS §10.3.
- **Turso Art. 28 DPA**, region and Chapter V transfer basis — already recorded as
  a GA blocker under LUM-0079 C4, and now live because of the plaintext identifier
  sync.
- **DPIA** for the biometric processing (LUM-0079 C5).

## Board sync — 2026-09-26

Blocked: Needs an owner decision: **High priority.** Real, active, P0. Only 2 of 6 boxes checked. One fix needs NO decision: `build_speechmatics_enrollments` still sends up to 50 speaker identifiers — including third parties who never consented — and the ticket names the exact patch. Separately, four vendor-agreement/DPA items are genuinely owner-gated (ElevenLabs logging/EU terms, AssemblyAI BAA, Speechmatics enterprise terms, Turso DPA + DPIA)

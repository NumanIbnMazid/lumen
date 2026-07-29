# 0002 — Cross-device voice matching is consent-gated and default OFF

**Status:** Accepted
**Date:** 2026-07-28
**Decider:** Owner
**Related:** LUM-0078, LUM-0079, LUM-0122, LUM-0145, LUM-0149

## The decision

The owner's decision, verbatim:

> "Cross device voice matching could be like this for safety and privacy purposes
> - by default it will off. User can enable it and is so then it will sync those
> data to cloud database and then sync, so it needs to provide user enough
> details about the feature and also the privacy concern and get approval."

Binding consequences:

1. **Default OFF.** No config push, entitlement, migration or "recommended
   settings" flow may turn it on.
2. **Explicit, user-initiated opt-in.** Never implied, never bundled with
   another setting, never pre-ticked.
3. **Disclosure before consent.** The user sees what the feature does *and* the
   specific privacy consequence — voice embeddings, GDPR Article 9 biometric
   data, leaving the device for a cloud database — before the affirmative act.
4. **Durable, revocable, timestamped consent**, recording which copy version was
   shown so a later audit can prove what was disclosed.
5. **Sync only after approval**, and **fail closed**: a missing or unreadable
   consent record means *do not send*.

## Legal reasoning

Voice used to uniquely identify a person is **biometric data** under GDPR
Art. 4(14), and therefore a **special category** under Art. 9(1). Processing is
prohibited unless an Art. 9(2) exception applies. The only one available to a
consumer product here is **Art. 9(2)(a) explicit consent**, which is a higher
bar than ordinary Art. 6(1)(a) consent:

- It must be **specific to the biometric processing** — not folded into a
  general "sync my data" toggle.
- It must be **informed**, which is why the disclosure copy is pinned by SHA-256
  and why changing a single byte requires a **new version id and fresh consent**.
- Art. 7(3): withdrawal must be **as easy as granting**, and must stop future
  processing immediately.
- Art. 7(1): the controller must be able to **demonstrate** consent — hence a
  durable record carrying the consent version, a hash of the exact text shown,
  the app version and the grant timestamp.

The vendor's own posture supports this characterisation. Speechmatics classifies
the equivalent artefact in its Flow product as a "Voice Print", states that it
"falls within the scope of biometric data" and is "Special Category Data" for
GDPR purposes, and that they process it only with consent.

## Labelling is not consent

**This is the load-bearing distinction and the schema must keep it.**

Two different acts were being conflated:

| Act | Who performs it | What it can justify |
| --- | --- | --- |
| "The owner has identified this cluster" — typed a name, corrected a match | The **account holder**, about **someone else** | Local matching quality. A confidence signal, nothing more. |
| "The data subject consents to biometric processing / egress" | The **person whose voice it is** | A legal basis for processing and for egress. |

Before this decision the codebase treated the first as if it were the second.
`voice_profile_has_user_confirmation` returns true when
`match_source = 'manual' OR name IS NOT NULL`, and a "confirmed" profile is
allowed to enrol with **fewer stored prints**
(`transcription/speechmatics.rs:1008-1011`). The practical effect: **naming a
colleague made that colleague's voice data more likely to be shipped to a third
party.** The owner labelling someone is not that person consenting.

The two concepts stay separate in code:

- `voice_profile_has_user_confirmation` — labelling signal. Documented as
  explicitly **not** a legal basis. Used only for local recognition quality.
- `voiceprint_push_scope` / `voiceprint_egress_scope` — the legal predicate.
  Requires an active consent record **and** the self-profile marker, and
  returns at most **one** id, so third-party profiles are unreachable by
  construction rather than filtered out later.

## Scope of what may ever leave

Only the **account holder's own** voice data, and only with active consent. This
is what makes the pinned consent sentence "Voices of other people in your
meetings are **never** synced to the cloud" a true statement rather than an
aspiration. It binds three paths that previously diverged:

| Path | Before | After |
| --- | --- | --- |
| Sealed embedding ciphertext | Consent-scoped (LUM-0078) | unchanged |
| `voice_profile_identifier` (vendor speaker prints) | **No scope at all** | Same consent scope |
| `/sync/named-speakers` display names | **No scope at all** | Same consent scope |

## Consequences

- Cross-device recognition of **third parties** does not work, by design. That
  is the cost of the promise, and it is the correct trade.
- A device with no consent record makes **no network request** on these paths —
  not an empty one.
- Withdrawal stops future egress immediately and queues a remote wipe
  (LUM-0122). What happens to data already synced is tracked there, not assumed
  here.

## Alternatives rejected

- **Opt-out.** Fails Art. 9(2)(a) outright; consent must be an affirmative act.
- **Bundling into general cloud sync.** Fails the specificity requirement, and
  would let a user enabling meeting sync unknowingly enable biometric egress.
- **Treating vendor `speaker_identifiers` as out of scope because they are
  "opaque".** Rejected — see LUM-0145. They are ~1.5 KB encrypted voice
  representations, not random handles, and the vendor holds the key.

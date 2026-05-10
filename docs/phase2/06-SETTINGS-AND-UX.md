# Settings, onboarding & UX transparency (Phase 2)

Goals: concise surface, truthful states, aligns with **`02-ENGINEERING_BEST_PRACTICES`** secret handling.

**Account model:** when cloud mode is on, user must **sign in** before features that write to **synced** state (meetings, transcript rows, etc.). **Session / device** management and “where is my data?” copy should reference **`11-CLOUD-DATABASE-SYNC-AUTH-SUBSCRIPTION.md`** (cloud DB vs local media).

---

## 1. Settings categories (replacement map)

Remove or hide Phase-1-era controls (**implementation detail enumerated in phased plan**) such as:

- Whisper model tiers & Hugging Face token prerequisites for transcription
- Multi-provider LLM keys strictly for recap generation (unless explicitly retained as Phase 3 “power mode” branch)

Introduce coherent **Meeting understanding** grouping:

### 1.0 Entitlement-driven disclosure (subscription mode)

When billing integration is active, **effective controls** visible in Settings are **`user_preference ∩ EffectivePlanConfig`**:

| Layer | Holds |
| --- | --- |
| User prefs | toggles user *wants* (stored locally) |
| Plan snapshot (`plan_snapshot.effective_json`) | toggles tenant *may* use |
| Resolved UI | disabled + tooltip when pref allowed by user but denied by plan (“Upgrade to enable Topics”) |

Engine preset dropdown options are populated from **`allowed_model_profiles`** list in config—not a fixed enum baked into React.

For **solo dev builds** prior to Stripe, **`LocalDevEffectivePlan`** (unrestricted or intentionally throttled YAML) substitutes without UI refactors (**`04-ARCHITECTURE.md` §2, §5**).

### 1.1 Deepgram credential block

In **BYOK** enterprise variant, credential block replaces or augments **`SecretsPort`** for `deepgram` while entitlements still govern concurrency and intelligence mix.

Controls:

| Control | UX |
| --- | --- |
| API Key | Password field → keychain persisted |
| Test | Async toast with granular error |
| Rotate | Clear cached key + revoke guidance link |

Accessibility: announces success/failure to screen readers.

### 1.2 Engine profile

Radios:

- **Balanced latency** preset (Nova streaming lineage)
- **Accuracy oriented** prerecord-heavy post-pass toggles (+ slower stop-to-summary)

Expose advanced drawer only after “Expert” acknowledgement.

### 1.3 Intelligence toggles

Each toggle contains:

| Element | Detail |
| --- | --- |
| Label | e.g., Topics |
| English-only pill | Warn if language auto |
| Estimated load note | qualitative (Low / Medium / High) |
| Dependency lock | Entities disabled unless supported model preset |

Persist per-user boolean map JSON (Rust mirror).

### 1.4 Privacy consent block

Sticky panel text (legal review externally):

```
When transcription is enabled, compressed audio snippets may be transmitted to Deepgram
for processing according to Deepgram's terms. Recording files remain encrypted locally on this device unless you export them.
```

Require explicit acknowledgement toggle before first activate.

---

## 2. Onboarding deltas

Reorder wizard screens:

```
Permissions → Recording Test Gate → Understanding Provider Setup → Finish
```

If user skips key: allow **recording only** muted path? **Decision**: either block Record or allow **silent local-only capture** flagged “No live transcript”—choose one in implementation (charter favors gate until key configured for Phase 2).

---

## 3. Visual treatment in Pulse window

Indicators:

| State | UI |
| --- | --- |
| Streaming healthy | emerald pulse dot |
| Degraded finals only | amber chevron tooltip |
| Hard failure | modal with retry/backoff countdown |

Speaker labels unify color palette against existing glass theme tokens.

---

## 4. Error copy patterns

| Code | Friendly message |
| --- | --- |
| `RATE_LIMIT` | You've hit Deepgram concurrency limits… |
| `UNSUPPORTED_FEATURE_COMBO` | Topics require English + compatible model preset… |
| `OFFLINE_QUEUE` | Transcription paused offline—recording still active |

Avoid raw upstream messages.

---

## 5. Settings ↔ Rust ↔ TS symmetry

Mandatory triple update per Developer Guide §3.4 & §7:

1. Rust `Settings` struct
2. TS `Settings` interface
3. Modal / page controls

Automated codegen (specta) if already present—reuse.

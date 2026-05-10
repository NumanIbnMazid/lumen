# Risks, constraints & edge cases

---

## 1. Risk register

| ID | Risk | Likelihood | Impact | Mitigation |
| --- | --- | --- | --- | --- |
| R1 | Regulatory / privacy backlash for cloud audio | Med | High | Consent UI, export & delete path, doc diff vs original spec |
| R2 | Billing surprises (intelligence multipliers) | Med | Med | Qualitative cost hints, default-off heavy features; **server-derived allowlists** + `usage_event` audits (**`04-ARCHITECTURE.md`**, **`05-DATA-MODEL.md` §7**) |
| R3 | Streaming disconnect storm | Med | Med | Exponential backoff UI, local ring buffer flush |
| R4 | Vendor JSON schema drift | Low | High | Store raw + `schema_version`, diff tests on snapshot fixtures |
| R5 | Removing local ASR blocks offline-first marketing | High | Med | Roadmap communication; optional future adapter |
| R6 | Replacing LLM templates reduces enterprise appeal | Med | High | Client-side composition (F3) + backlog hybrid |
| R7 | Websocket thread pool starvation (Tauri note in guide) | Med | Med | Offload long work from command handler |
| R8 | Duplicate finals after resume | Med | Low | Idempotent sequence keys in reducer |
| R9 | Extremely long meetings → JSON size | Low | Med | External encrypted raw file + pointer |
| R10 | Intellectual property leakage in logs | Low | High | Scrub logs; never log raw transcripts at info level |
| R11 | Sync conflict / data loss on outbox mishandling | Med | High | Server revision wins + durable outbox + idempotent push; chaos tests |
| R12 | Auth token theft on shared machine | Med | Med | Keychain storage, short TTL access token, device list + revoke |
| R13 | Postgres outage blocks new sessions | Med | Med | Graceful read-only local cache; block only **new** cloud vendor spend if policy requires |
| R14 | Regulatory: transcript in cloud DB | Med | High | Data residency choice, encryption at rest, DPA with host, user export/delete jobs |

---

## 2. Edge case catalog

### EC-01 — Short meeting (<50 words)

Summarization skipped per Deepgram rules; UI substitutes **“Meeting too short for auto summary”** with optional **client-side bullet** from first transcript lines.

### EC-02 — Non-English streaming with English-only intelligence toggles

Upstream may return warnings; UI must **badge** each disabled panel with reason.

### EC-03 — Simultaneous recording + prior session intelligence job

CPU contention: job queue concurrency = 1 small default; backlog indicator in status bar.

### EC-04 — User edits transcript while intelligence references word indices

Recompute mapping best-effort:

| Strategy | Tradeoff |
| --- | --- |
| Lock editing until job done | Simple, worse UX |
| Mark dependent panels stale | Preferred |
| Diff re-alignment | Complex—defer |

### EC-05 — Key rotation mid-session

Session continues with old resolved key until teardown; new sessions pick up new key.

### EC-06 — Malformed audio emitted from driver glitch

Adapter surfaces `MALFORMED_AUDIO`; offer **Retry with file re-encode** diagnostic only in dev builds.

### EC-07 — Model mismatch (Base + entity streaming)

Prevent via settings validation matrix; block save with explanation.

### EC-08 — Disk full during raw JSON write

Transactional write pattern: write temp + fsync + atomic rename; rollback path.

### EC-09 — Timezone / daylight saving during long meeting

Timestamps monotonic from capture clock; display uses wall clock zone only at UI format layer.

### EC-10 — Security: malicious Deepgram JSON recursion

Parser depth limit + size cap before `serde_json`.

---

## 3. Testing matrix additions

| Layer | Test |
| --- | --- |
| Unit | reducer partial→final transitions |
| Integration | mock Deepgram fixture JSON → DB row |
| Stress | 3h synthetic audio segmented file (may be heavy—CI nightly) |
| Manual | airplane mode mid-call |

---

## 4. Operational runbook snippets

### Incident: widespread 401

Check key invalidation; toggle global maintenance banner string from remote config (future).

### Incident: partial backlog

Offer user “Re-run intelligence” button reusing stored audio path.

---

## 5. Deferred scientific risk (voice prints)

Cross-meeting biometric matching requires embeddings not natively returned in friendly consumable form identical to prior pyannote path. Tracked as **Phase 3** research spike.

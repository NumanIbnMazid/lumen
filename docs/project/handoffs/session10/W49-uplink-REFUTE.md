# W49 — Adversarial refutation of W43 (uplink closeability)

Branch `feat/lum-0119-speaker-harness`, HEAD `cb3637d`. Read-only throughout.
No writes under `apps/desktop/src-tauri/src/`. No git state-changing commands.
`~/.lumen` copied out with `cp` (read-only on the source) and queried via
`file:…?mode=ro`; never written. No ports bound.

Role: BREAK W43's claims. Independent routes only.

## Isolation verified after the work

* `~/.lumen/lumen.db` — `-rw-------`, `66985984`, `Jul 29 18:45`. Baseline matches.
* `lsof -nP -iTCP:8850-8899` — empty. I bound nothing. I never contacted `127.0.0.1:8787`.
* Git: read-only (`log`/`show`/`status`) only.

## Evidence tiers used

1. **Real user data** — the owner's `lumen.db` (240 transcript documents decoded) and
   his rotating app logs `~/Library/Logs/app.lumen.desktop/`. Used for C1, C2, C3, C4
   and the log attribution.
2. **Natural experiment** — a vendor config flip on 2026-07-25 that acts as an A/B
   across the owner's own logs. Used for C1.
4. **Static verification** — code trace (W43's only tier).

Where I could not measure, I say so explicitly below.

---

# Verdicts

| claim | verdict | tier |
|---|---|---|
| C1 relay is not the path users are on / seed decides | **REFUTED** (conclusion), mechanism confirmed but mis-sited | 1 + 2 |
| C2 stall quartet has exactly one call site | **SURVIVES** (2 factual corrections) | 1 + 4 |
| C3 a zero-line session persists zero of nine fields | **SURVIVES on outcome, PARTLY on mechanism** | 1 |
| C4 gzipped JSON, no per-field column | **SURVIVES** (1 framing correction) | 1 |
| log attribution to Soniox | **conclusion SURVIVES, method REFUTED** | 1 |

---

# C1 — REFUTED

W43: `app.ts:793-795` reads `authMode` from the vendor seed; all three active live-STT
vendors are `temp-token` → Direct; every `server-proxy` vendor is `benchmark-only` with
no desktop live adapter; therefore the relay is the path **no** live vendor routes to
and the default/fallback is direct Speechmatics.

## The load-bearing error: `authMode` does not select the vendor

W43 read the line that maps vendor → authMode and treated it as the router. The vendor
is chosen **before** that line, from a **DB-stored routing policy**:

`apps/api/src/app.ts:691-693`

```ts
const livePolicy = (await deps.store.getRoutingPolicy()) ?? deps.routingPolicy;
const liveVendor = livePolicy
  ? (resolveVendorChain(livePolicy, 'stt.live', {})[0] ?? 'speechmatics')
  : 'speechmatics';
```

Only then does `apps/api/src/app.ts:794-795` look up `authMode` **for the vendor already
chosen**. So the chain is `stored routing policy → liveVendor → seed lookup → authMode →
grant kind`, not `seed → grant kind`.

W43 listed "a stored routing policy in the owner's API DB could override the seed" as a
caveat it chose not to check. It is not a caveat — it is the primary selector, it is
persisted (`deps.store.setRoutingPolicy`, `apps/api/src/app.ts:1478`), and it is
mutable at runtime through `POST /admin/routing-policy`. Note that `validateRoutingPolicy`
(`packages/ai-providers/src/vendor-seed.ts:146-175`) *does* reject a route whose vendor is
not `active` — so today the admin API would refuse to point `stt.live` at a
`benchmark-only` vendor. That constrains the admin route; it does not make the seed the
router, and it does not constrain vendor `status`, which is itself editable (the seed
file's own header calls it "ADVISORY DATA, editable from the dashboard",
`packages/ai-providers/src/vendor-seed.ts:2`).

## "No server-proxy vendor has a desktop live adapter" is false

The relay arm is vendor-agnostic. `apps/desktop/src-tauri/src/ipc/transcription.rs:755-774`
matches `LiveGrant::Relay { vendor, .. }` and passes the vendor string straight into
`start_relay(...)`. Any `server-proxy` vendor is served by it. That *is* the adapter.

And soniox was a `server-proxy` vendor, while `active`, for 16 days:

* `6e19fea` (2026-07-09) — `id: 'soniox'`, `status: 'active'`, `authMode: 'server-proxy'`
* `3a2ab00e` (2026-07-25) — flipped to `temp-token` ("feat(api): soniox scoped temp-key
  direct provisioning; lossless relay fallback")

## Empirical refutation — the owner ran on the relay

`~/Library/Logs/app.lumen.desktop/lumen_2026-07-28_20-04-42.log`, dated **2026-07-22**:

* 469 × `[relay] lossless uplink backlog: …s retained; skip-to-live is disabled`
* 594 × `[relay-progress] queue … · vendor … · finality … · dropped …`
* `[relay:soniox] stream failed: relay connect: HTTP error: 401 Unauthorized`

The relay carried **soniox**. So seven days before W43 declared the relay "the path no
live vendor routes to", it was the path the *only* live vendor routed to, for this user.

## The mechanism W43 asserted is nonetheless correct — proven by natural experiment

I did not verify `authMode → grant kind` by re-reading the code. The 2026-07-25 flip is a
natural experiment across the owner's own logs:

| date | soniox `authMode` | what the logs show |
|---|---|---|
| 2026-07-22 | `server-proxy` | 469 `[relay]` backlog lines, `[relay:soniox]` |
| 2026-07-25 → | `temp-token` | direct `[soniox]` lines only; zero `[relay]` lines |

and his DB agrees: every transcript document from 2026-07-26 onward is `model=live_soniox`
(direct), none is relay. `provisionLive` returns `mode:'relay'` iff
`ctx.authMode === 'server-proxy'` (`apps/api/src/providers/live-provisioning.ts:94-113`).
So the seam is real; W43 simply read a 4-day-old snapshot of a mutable config value and
promoted it to a structural claim.

## The desktop never falls back to Relay on error

`start_relay` has exactly one call site in the tree —
`apps/desktop/src-tauri/src/ipc/transcription.rs:762`, inside the grant match. There is no
error-triggered relay fallback. Commit `3a2ab00e` calls the relay "an operational
fallback", i.e. a config flip, not an automatic one.

## Bonus refutation: the desktop's configured live backend is ignored

`~/.lumen/config.json` — `"liveTranscriptionBackend": "speechmatics"`,
`"transcriptionBackend": "speechmatics"`, and `speechmaticsApiKey`/`sonioxApiKey`/
`elevenlabsApiKey` all `null`; entitlement `byokEnabled: false`. Yet **every** real
session ran Soniox. The managed live vendor is chosen server-side and the desktop setting
does not select it. So W43's "the default/fallback managed path is direct Speechmatics" is
not what this managed user actually receives. (Corroborating: the server ships a
Soniox-specific `sonioxEndpointing` block in the signed platform config.)

---

# C2 — SURVIVES (two factual corrections)

Independent method: rather than grepping the two function names, I enumerated **every**
`.record_*(` call in each streamer, then ruled out the escapes a grep misses.

| file | record\_ calls found |
|---|---|
| `soniox.rs` | dropped\_audio 784, feed 669, flush 679, provider\_audio\_progress 1125, uplink\_backlog\_ms 634, **uplink\_iteration 705**, uplink\_send\_blocked\_ms 681, uplink\_wire 682 |
| `relay.rs` | dropped\_audio 350, feed 507, flush 514, provider\_audio\_progress 809, uplink\_backlog\_ms 469, uplink\_send\_blocked\_ms 522, uplink\_wire 529 — **no uplink\_iteration** |
| `speechmatics.rs` | dropped\_audio 738 **only** |
| `elevenlabs.rs` | dropped\_audio 421, provider\_audio\_progress 941 |

Escapes ruled out:

* **Macro-generated** — no `paste!`, no `concat_idents!`. The crate's only `macro_rules!`
  is `pull_step!` (`sync/pull_tick.rs:181`), unrelated.
* **Feature-gated** — the only cargo feature is `secure_token_storage` (keyring). No
  transcription code is feature-gated.
* **Trait-dispatched** — `record_uplink_iteration` / `record_uplink_wire` /
  `record_uplink_backlog_ms` are inherent `pub fn` on the concrete type
  (`live_transcript_buffer.rs:496,530,550`); no trait declares them and there is no
  `impl … for LiveTranscriptBuffer`.
* **Field-level** — every writer of the four stall fields is in
  `live_transcript_buffer.rs:558-565`. The only other mention, `soniox.rs:1821-1822`, is
  a read inside the `#[cfg(test)]` module that opens at `soniox.rs:1358`.

**Tier-1 corroboration.** The owner's most recent real Soniox session
(`dab24ad5…`, 2026-07-29 18:32, 242 segments) persists all nine fields populated:

```
sent_audio_ms 642180 · uplink_backlog_peak_ms 3480 · uplink_send_blocked_ms 1268
uplink_wire_audio_ms 642100 · uplink_wire_bytes 20547200
uplink_stall_blocked_ms 19 · uplink_stall_starved_ms 126214
uplink_stall_peak_ms 31 · uplink_stall_iterations 6390
```

The discriminator works and is decisive here (19 ms blocked vs 126 s starved = runtime
starvation, not socket backpressure). No non-Soniox document in the DB carries any of them.

### Corrections to W43

1. **elevenlabs records more than `record_dropped_audio`** — it also calls
   `record_provider_audio_progress` (`elevenlabs.rs:941`). W43's "record NONE except
   `record_dropped_audio`" is wrong as stated. The substance survives: neither
   speechmatics nor elevenlabs writes any of the **nine** fields.
2. `record_dropped_audio` in speechmatics is at `:738`, not `:737` (immaterial).

### What I could not measure

**I cannot empirically confirm the relay / speechmatics / elevenlabs columns of W43's
table.** The owner's DB contains no live transcript document from those paths — all 7
evidence-bearing documents are `live_soniox`. Those three columns remain tier-4
(static) only. Stating a measured verdict on them would be a fabricated number.

---

# C3 — SURVIVES on outcome; PARTLY on mechanism

## Outcome: confirmed at tier 1, stronger than W43 argued it

Every zero-segment meeting in the recent window has **zero** `transcript_document` rows:

| meeting | created | dur | segs | doc |
|---|---|---|---|---|
| `6793b0bf` | 07-27 14:03:33 | 3.3 s | 0 | none |
| `71985732` | 07-28 14:31:09 | 19.6 s | 0 | none |
| `10b75402` | 07-28 20:01:36 | 44.1 s | 0 | none |
| `42e7f1ae` | 07-28 20:02:52 | interrupted | 0 | none |
| `548df061` | 07-28 20:04:14 | interrupted | 0 | none |
| `17ed5fae` | 07-28 20:04:41 | 3.1 s | 0 | none |
| `97ec0e7d` | 07-29 18:28:34 | 4.3 s | 0 | none |
| `068f591b` | 07-29 18:29:09 | 17.9 s | 0 | none |

Across all 240 documents, only 7 carry `metadata.stream_evidence`, all `live_soniox`.
`deleted_at` is NULL on all 240 and no zero-size rows exist — so nothing was retained as
a tombstone either.

## Mechanism: the DELETE is NOT load-bearing — W43 mis-sited the destroyer

W43 presents `sync_transcript_document_snapshot` **DELETE**ing the row
(`db/transcript_document.rs:1024-1037`) as the thing that discards the evidence. For the
dead-session case it is a **no-op on a row that never existed**:

* `flush_live_transcript_buffer_with_source` has exactly one production call site,
  `ipc/recording.rs:437` — at **stop**, not periodic (the other hits are `#[cfg(test)]`
  and the `db/mod.rs:6368` wrapper).
* For a zero-line session it early-returns at `db/mod.rs:6399-6402` because
  `transcript_json_from_live_buffer` returned `Ok(None)`
  (`db/transcript_document.rs:535`), so no row is ever written.
* The DELETE at `:1034` then matches nothing.

The evidence is lost at the `Ok(None)` + early return. The DELETE only matters if a row
already existed from an earlier write, which on this code path it cannot.

## I tried to break C3 two other ways and failed

* **Second DB writer?** Only two `DELETE FROM transcript_document` exist
  (`transcript_document.rs:1034`, `db/mod.rs:5894`); the second is inside a whole-meeting
  purge. No other table holds uplink fields — `meeting` and `recording` have no vendor or
  evidence columns (verified against the live schema, not migration code).
* **Does a later rewrite strip evidence?** I hypothesised that speaker rewrites
  (`voice_data_wipe`, `match_source`, `speaker_link` — 94 documents) destroy evidence.
  **Refuted.** `sync_transcript_document_snapshot` reads the existing evidence *first*
  (`db/transcript_document.rs:1022`) and re-attaches it (`:1039`). `dab24ad5` still holds
  all nine fields after that path ran. The preservation is real and correct.

## Where W43 OVERSTATED: two sinks do survive a dead session

W43: "the instrument is switched off exactly in the failure mode it was built for."
Not quite — two coarser records survive:

1. `~/.lumen/capture-failures.json` stores a per-meeting reason code.
2. The rotating log retains uplink warnings. During the interrupted session `42e7f1ae`:
   `[2026-07-28][20:02:57] [soniox] lossless uplink backlog: 5.36s`,
   `[20:03:01] 3.58s`, `[20:03:30] [live-final] arrival lag 6.4s`, and
   `[20:03:36] [soniox] lossless uplink backlog: **35.00s retained**`.

## Where W43 UNDERSTATED: the system writes a cause it cannot support

`capture-failures.json` records, for both 2026-07-29 dead sessions:

```json
"97ec0e7d-…": { "code": "no_speech_detected", "atMs": 1785328118929 },
"068f591b-…": { "code": "no_speech_detected", "atMs": 1785328167381 }
```

`no_speech_detected` is an assertion about **cause**. A genuine uplink stall also produces
zero lines and would be labelled identically. So the failure mode does not merely lose its
evidence — it substitutes a confident, unfalsifiable, and possibly wrong diagnosis. That is
worse than a silent gap, and W43 did not find it.

## And the discriminator is unrecoverable for a dead session

The blocked-vs-starved split never reaches the log. `starved` appears 4 times in the
owner's logs and all four are the **speaker-embedder**, a different subsystem
("acoustic engine starved"). The soniox stall verdict (`soniox.rs:711`) is gated at a 2 s
`STALL_GAP` behind a 5 s rate limiter and never fired. The code says so itself
(`soniox.rs:696-702`): "the verdict below is gated … and lands in a rotating log, so it
cannot settle anything after the fact".

So for a zero-line session: no DB row **and** no log discriminator. C3's conclusion holds.

---

# C4 — SURVIVES (one framing correction)

Ground truth from the live schema (not migration code):

```sql
CREATE TABLE transcript_document (
  meeting_id TEXT PRIMARY KEY …, content BLOB NOT NULL, content_size INTEGER NOT NULL,
  segment_count INTEGER NOT NULL, doc_schema INTEGER …, row_version INTEGER …,
  user_id TEXT, updated_at INTEGER …, deleted_at INTEGER, origin_device_id TEXT,
  created_at INTEGER NOT NULL, model TEXT);
```

No per-field column. `content` is gzip(JSON) — confirmed by decoding all 240 rows. Sole
in-tree reader is `transcript_document_stream_evidence`
(`db/transcript_document.rs:1051-1082`).

**Correction:** the evidence lives at `metadata.stream_evidence`, not a top-level
`stream_evidence` key. I got this wrong on my first pass — my initial scan reported
"ABSENT" for every document because I only checked the top level. Worth recording because
it is exactly the failure mode this project keeps retracting: an absence inferred from the
wrong projection. The `model` column does make source queryable without a decoder, which
slightly softens "nothing is queryable".

---

# Log attribution — conclusion SURVIVES, method REFUTED

W43's premise about the current tree is **correct**: today the string exists only at
`elevenlabs.rs:434` and `speechmatics.rs:761`, and `510e286^:…/soniox.rs:445` did carry
`[soniox] lossless uplink backlog`.

But the **inference is invalid**. The string is not a Soniox discriminator — all four
modules emit it in the owner's retained logs, including `relay.rs` (469 lines), which W43
never checked. Worse, both vendors that still hold the string today *also emitted it on
2026-07-28*, so W43's method could not have excluded them:

| date | soniox | speechmatics | elevenlabs | relay |
|---|---|---|---|---|
| 2026-07-22 | – | 1 | – | **469** |
| 2026-07-25 | 1 | – | – | – |
| 2026-07-26 | 16 | 9 | 11 | – |
| 2026-07-27 | 2 | – | – | – |
| **2026-07-28** | **72** | **4** | **2** | – |
| 2026-07-29 | – | 2 | – | – |

The conclusion is nonetheless right, and I can now say it at tier 1 rather than by
inference: every backlog line in the dead-session window is Soniox —
`20:01:00 (7.24s)`, `20:02:57 (5.36s)`, `20:03:01 (3.58s)`, `20:03:36 (35.00s)`, and the
session's own failure is logged at `20:02:21` as
`[lumen::ipc::pipeline] meeting follow-up error: Transcription produced no usable lines.`

So the failing path **was** the fully instrumented one. W43's good news stands; its
reasoning does not, and the same reasoning applied to the 2026-07-22 incident would have
mis-attributed a relay failure to Soniox.

---

# Net effect on W43's Q1 answer

Q1's verdict — **NO, not closeable as self-diagnosing** — survives, and C3 makes it
stronger than W43 argued. But two of its supporting arguments must be withdrawn or
rewritten:

* The remediation item "Speechmatics is the seed default and the no-grant fallback" is
  built on a refuted premise. The vendor comes from a stored routing policy; this user is
  on Soniox while configured for Speechmatics.
* "The relay is the path no live vendor routes to" must be struck. Relay is one seed edit
  or policy write away, was live for this user on 2026-07-22, and is the designated
  operational fallback per `3a2ab00e`. That makes remediation item 1 (instrument
  `relay.rs`) *more* urgent, not less — W43's own C1 argues for deprioritising the very
  path its evidence shows in production use.

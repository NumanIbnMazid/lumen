# LUM-0166 — Local DB copies stay 0644, and the managed chat path drops `finish_reason`

**Status:** In Progress  
**Track:** desktop-quality  
**Priority:** P1  
**Owner:** Unassigned  
**Created:** 2026-07-29  
**Updated:** 2026-07-29  
**Issue:** #207
**Landed:**  
**Related:** LUM-0145 (local DB file modes), LUM-0143 (evidence guard + token ceiling), LUM-0090 (latency chain), LUM-0157 (wedged uplink socket), `docs/project/handoffs/session6/W14-mandate-sweep.md`

<!-- Left at In Progress deliberately: nothing in this ticket is committed, and LUM-0147
     forbids In Review without a merged SHA. -->

## Problem

Four defects across the local-storage and managed-chat paths, found while sweeping the
session-5 fix mandate. Three are fixed here; one is assessed and deliberately deferred.

**1. Full plaintext DB copies stay world-readable forever.** `restrict_local_db_permissions`
(`db/mod.rs`) covers the live DB, its `-wal`/`-shm`/`-journal` sidecars and its sibling
`.bak` files, but it scans one directory and requires `.bak` in the name. The owner's
machine holds `~/.lumen/backups/local-20260520T180145Z/lumen.db` — **19,161,088 bytes of
full plaintext transcript DB, plus an 8,182,352-byte WAL, both 0644** — which neither
filter can reach: the scan does not recurse, and those copies keep the *original* file
name. They are the residue of the staged-backup writer removed in `265403f`; nothing
writes there any more, but the data is still on disk and would have stayed readable by
every other local account permanently. The function's own doc comment claimed it covered
"every sibling backup this code has ever produced". It did not.

**2. A successful tighten was invisible, and a failure was nearly so.** The sweep logged
nothing on success, which is exactly why "is this actually wired?" could not be answered
from a log, and an unreadable directory returned silently.

**3. The managed chat path discards the provider's stop reason.** `api_client::proxy_llm`
was typed `Result<String, String>` and read only `.get("content")` from an untyped
`serde_json::Value`; the server's `finishReason` (`apps/api/src/app.ts`) arrived on the
wire and was dropped. Even with that fixed, the managed branch called
`guard_assistant_reply`, whose whole body hardcoded `None`. So `truncated` in the
evidence guard was **unconditionally false for managed users — the default configuration**.
A reply cut off at the 2048-token ceiling ends mid-sentence with its last unit uncited,
the guard drops that unit, and the user is told *"I couldn't verify that answer against
this meeting's transcript"* — a grounding failure reported for what is a length problem,
and unactionable. The operational log printed `finish_reason=unknown` on every managed
answer, so the metric could not separate them either. The server half of LUM-0143 landed;
the desktop half did not.

**4. The uplink cannot say why it stalled, after the fact.** The two surviving candidate
causes of the ~1/5-realtime tap — socket backpressure and head-of-line blocking on the
shared current-thread runtime — produce identical persisted evidence, including the
tap-vs-wire pair. The one thing that separates them (`IterationGap::blocked` vs
`starved()`) existed only as a log line gated at a 2 s per-iteration threshold behind a
5 s rate limiter, into a 7-file rotating log. Separately, `relay.rs` never persisted its
wire clock at all, so `sent_audio_ms − uplink_wire_audio_ms` was blank for every managed
session.

## Goals

- No full or partial copy of the local transcript DB is left group/other-readable, in any
  directory the app has ever written one to.
- A truncated assistant answer is reported as truncated, on managed and BYO alike.
- The next real occurrence of the uplink stall names its own cause from the durable
  record, with no log file and no forensics.

## Non-goals

- Encrypting the DB at rest (LUM-0150 / SQLCipher).
- Deleting any of the owner's data. This ticket only narrows file modes.
- Raising `CHAT_MAX_TOKENS`; it is already 2_048 on both sides.
- Threading the stop reason into the cross-meeting guard (see Follow-ups).
- A producer-side ring cap (see Follow-ups — it needs a product decision).

## Scope

### In scope

- `db/mod.rs`: `is_local_db_artifact` predicate; `restrict_db_artifacts_in_dir`; one level
  of `backups/<stamp>/` added to the sweep; `info` on tighten count, `warn` on unreadable
  directory, `error` if the main DB is still not 0600 afterwards. `DbHandle::open` split
  into `open` → `open_at(path)` so the real startup sequence is replayable.
- `cloud/api_client.rs`: `ProxyCompletion { content, finish_reason }`; `proxy_llm_at`;
  `parse_proxy_completion` reading `finishReason` exactly.
- `session_chat_ai.rs`: managed branch and both repair round trips carry the stop reason;
  `guard_decision_reply` gains the parameter; `guard_assistant_reply` becomes `#[cfg(test)]`;
  a truncated-and-wholly-uncited answer now says so.
- `live_transcript_buffer.rs`: `uplink_stall_{blocked,starved,peak}_ms` +
  `uplink_stall_iterations`, and `record_uplink_iteration`.
- `soniox.rs`: record the split every backlogged iteration; the two-arm discriminator replay.
- `relay.rs`: persist the wire clock and backlog on the managed path.

### Out of scope

- `drain_then_finalize` stop-flush metering (understates delivered audio; flagged).
- `audio/buffer.rs`.

## Acceptance criteria

- [x] An existing install whose files are 0644 is repaired by the real startup sequence,
      including `backups/<stamp>/`, proven by replay rather than by reading the diff.
- [x] Sidecars SQLite mints *after* the sweep come up 0600 (they inherit the DB's mode),
      so a once-per-start sweep is sufficient.
- [x] A `finishReason: "length"` on the wire reaches the evidence guard, proven by a real
      reqwest round trip over a loopback socket against the byte-exact server body.
- [x] The reply differs with and without the stop reason, for both the partially-cited and
      the wholly-uncited case — a regression that re-drops the field fails a test.
- [x] The persisted blocked/starved pair attributes a runtime-starved arm and a
      socket-blocked arm correctly, on the production runtime topology.
- [ ] Committed. (Nothing here is committed; status stays In Progress per LUM-0147.)

## Verification

`cargo test` → `test result: ok. 916 passed; 0 failed; 13 ignored`.
`pnpm test` → 1721 passed / 1 skipped / 0 failed, 209 files passed / 1 skipped.
`pnpm typecheck` → 14 successful, 14 total. `cargo fmt --check` clean.
`node scripts/check-ticket-status.mjs` → no new unbacked status claims.
Dead-code warnings: the four sanctioned pre-existing ones, no fifth.

Two-arm uplink replay:

```
[hol] RUNTIME arm: blocked     0ms starved 8177ms wire  6.60s wall 12.63s drain 0.52x
[hol] SOCKET  arm: blocked 33395ms starved  452ms wire 27.00s wall 48.88s drain 0.55x
```

## Owner-gated

The code repairs `~/.lumen` at the next launch of a rebuilt binary. **No file under
`~/.lumen` was modified while doing this work.** To seal it sooner — chmod only, no
deletes:

```sh
chmod 600 ~/.lumen/lumen.db ~/.lumen/lumen.db-wal ~/.lumen/lumen.db-shm \
          ~/.lumen/lumen.db.bak-* ~/.lumen/lumen.db.legacy-*.sqlite.bak \
          ~/.lumen/backups/*/lumen.db ~/.lumen/backups/*/lumen.db-*
```

Note the behaviour change: a rebuilt binary will tighten `~/.lumen/backups/**`, which
previous builds left alone. Same action already ships unconditionally for the `.bak`
siblings; it removes group/other read and cannot lose data.

## What this does NOT establish

The uplink replay shows runtime head-of-line blocking is **sufficient** to produce a
sub-realtime tap with the socket entirely willing, and that the new fields separate the
two causes. It does **not** establish which cause occurred in the owner's 2026-07-28
meeting — the fields did not exist then, and only a recurrence can settle it. Do not
record this as "root cause found".

## Follow-ups

- **Cross-meeting truncation.** `complete_chat_raw_with_op` still drops the stop reason
  because `guard_cross_meeting_reply` has no parameter for it. The drop is now explicit
  and commented rather than hidden in a `String` return type. P2.
- **`try_drain_chunk` is O(ring length)** — now filed as **LUM-0165** by a parallel workstream, which reached the same conclusion independently this session. Recorded here because it surfaced from a different direction (a 300 s ring preload made the Item-B socket replay unrunnable in a debug build) and because it is the better first move on `audio/buffer.rs`.
  Original note: `Vec::drain(..n)` memmoves the whole remaining
  tail on every call. At the measured 149.92 s peak backlog that is ~14.4 MB moved per
  100 ms frame, up to 10 frames per wake, on the single thread the uplink shares with the
  receive loop — a deep ring makes draining more expensive, which starves the runtime
  further, which deepens the ring. `VecDeque` or a head cursor removes it with no product
  decision attached. This is arithmetic on the data structure, **a lead, not a
  measurement of the owner's session.** P2, and the better first move on `audio/buffer.rs`.
- **Producer-side ring cap.** `AudioRingBuffer::push` is unbounded; the mixer pushes mono
  i16 at 48 kHz = 5.76 MB per wedged minute. Deliberately not implemented: a cap in `push`
  cannot reach the `LiveTranscriptBuffer`, so its loss would be **silent**, which is worse
  than growth that is visible in RSS and bounded by meeting length. The correct shape
  routes the drop count through the existing `report_shed` so it lands in
  `dropped_audio_ms` with a typed signal, and needs a cap value — a product decision. P2.
- **`drain_then_finalize` is unmetered**, so the persisted wire clock understates delivered
  audio by the whole stop-flush volume. P3.

## 2026-07-29 (W24, session 7) — residual assessment against landed HEAD `46ae469`

### Half 1 — local DB permissions: **DONE in HEAD. Nothing left to write.**

Verified against the owner's actual files rather than against the handoff. Real exposure
measured read-only: **10 files, 127 624 344 bytes = 121.71 MiB, all `-rw-r--r--` (0644)**,
across **2** directories, not the 3 the record carried:

```
~/.lumen/lumen.db                                                66 162 688
~/.lumen/lumen.db-wal                                             1 149 512
~/.lumen/lumen.db-shm                                                32 768
~/.lumen/lumen.db.bak-20260518-010059                            15 749 120
~/.lumen/lumen.db.bak-20260518-010400-before-transcript-doc-wipe  8 355 840
~/.lumen/lumen.db.legacy-1779310709.sqlite.bak                      765 952
~/.lumen/lumen.db.legacy-1779483568.sqlite.bak                    8 032 256
~/.lumen/backups/local-20260520T180145Z/lumen.db                 19 161 088
~/.lumen/backups/local-20260520T180145Z/lumen.db-wal              8 182 352
~/.lumen/backups/local-20260520T180145Z/lumen.db-shm                 32 768
```

I walked all ten against `is_local_db_artifact` / `restrict_local_db_permissions` /
`restrict_db_artifacts_in_dir` (`db/mod.rs:777-885`) as landed: **all ten match.** The
`backups/<stamp>/` set is reached by the explicit one-level descent at `:825-840` with
`skip_name = None`, and `is_local_db_artifact` returns true on `name == base`, which is
what the earlier sibling-only, `.bak`-filtered scan could not do. `restrict_local_db_permissions`
runs from `open_at` (`:1924`), i.e. every `DbHandle::open`, so it repairs on app start.
**No further code change is needed for this half.**

**Owner-gated, NOT run:** the ten files are still 0644 *right now* because the repair only
executes on the next app start with a build containing it. A one-time
`chmod 600` would fix them immediately. **Reported, deliberately not executed.**

### Half 2 — `finish_reason` on the managed path: **STILL BROKEN for recap. High severity.**

The record says the last hop was fixed in `cloud/api_client.rs`. It was fixed for **chat**
only. Traced the whole wire, both ends:

| hop | carries the stop reason? |
|---|---|
| provider → gateway, `apps/api/src/providers/llm.ts:167-175` | yes, `finishReason` |
| gateway → desktop, `apps/api/src/app.ts:2812-2820` (`proxyAi`) | yes — and `app.post('/recap', …)` at `:1101` uses the **same** `proxyAi` handler, so `/recap` already returns it |
| wire parse, `cloud/api_client.rs:580-588` | yes, into `ProxyCompletion.finish_reason` |
| `proxy_chat` / `proxy_chat_cross` (`:679`, `:685`) | yes — returns `ProxyCompletion` |
| **`proxy_recap` (`:675-677`)** | **NO — discarded** |

```rust
pub fn proxy_recap(meeting_id: &str, messages: &[(&str, &str)]) -> Result<String, String> {
    proxy_llm("recap", meeting_id, messages).map(|completion| completion.content)
}
```

The value is present, parsed, and one `.map` away from the caller, and is thrown out.
`session_chat_ai.rs:1151` uses `finish_reason == Some("length")` to withhold or annotate a
truncated assistant reply; **the recap path has no equivalent because the value never
arrives.** A recap cut off at the token ceiling is therefore returned and rendered as
though it were complete — a truncated summary that looks whole, which this project ranks
as fabrication-adjacent, not cosmetic.

**Not fixed here, on purpose.** Fixing it means changing `proxy_recap`'s return type, which
forces edits in `assemblyai_gateway_recap.rs` (`finish_chat` at `:465`, `:506-511`) — a file
owned by the W20/W21 recap workstream this session. Adding a parallel
`proxy_recap_with_finish` instead would be a function nothing calls, i.e. a new dead-code
warning, which is the failure shape this project explicitly rejects. So: **reported with the
exact shape, not applied.** Recommended change, for whoever owns the recap path:

```rust
// api_client.rs — return the whole completion, like proxy_chat already does.
pub fn proxy_recap(meeting_id: &str, messages: &[(&str, &str)]) -> Result<ProxyCompletion, String> {
    proxy_llm("recap", meeting_id, messages)
}
```

then in `assemblyai_gateway_recap.rs::finish_chat`, treat `Some("length")` the way
`guard_assistant_reply_with_stop` does: surface the cut-off to the user rather than
returning a silently short recap. W21's LUM-0167 audit of the recap evidence guards is the
natural home for the consumer half.

### Verification run

Bare `cargo test` (no isolation quartet — unnecessary after LUM-0162):
`test result: ok. 920 passed; 0 failed; 14 ignored`. `~/.lumen` mtimes and file count
unchanged. Dead-code set unchanged. Nothing committed; status stays In Progress.

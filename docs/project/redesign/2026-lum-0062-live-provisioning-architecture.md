# LUM-0062 — Managed multi-vendor live STT provisioning (architecture)

**Status:** Design (reviewed via /plan-eng-review) — pending owner sign-off before build
**Branch:** redesign/phase-2
**Author:** eng-review pass, 2026-07-09

> **2026-07-25 amendment:** Soniox now provides client-safe, scoped temporary
> API keys for `transcribe_websocket` and explicitly recommends direct streaming
> for the lowest latency. Managed Soniox therefore uses the `temp-token`/direct
> arm. The relay described below is retained as an operational fallback, not the
> primary managed route. This supersedes fixed constraint 2 and the Soniox rows
> in the original diagrams; the master key remains server-only.

## Problem

Managed mode is the main model. An admin picks the live STT vendor per capability
in the dashboard (routing policy). The desktop must run that vendor for live
captions, but today `ipc/transcription.rs` unconditionally mints a Speechmatics
token and calls `start_speechmatics` — the routed vendor is ignored. We need the
managed live path to honor routing **without ever exposing a vendor API key to
the client**, across two fundamentally different auth models.

## Fixed constraints (owner)

1. Speechmatics + ElevenLabs → server mints a **short-lived temp token**; client
   connects directly to the vendor WSS.
2. Soniox → no client-safe token exists → **server relays audio** (Lumen holds
   the key, forwards PCM to Soniox, streams tokens back).
3. Keys live only on the server. Client gets, at most, a short-lived scoped token
   (temp-token vendors) or a relay ticket that is useless off our server.
4. Pluggable: add/remove a vendor = a localized change; one vendor's path can't
   break another.
5. Managed is default; per-user BYOK is the already-built exception.

## The core abstraction — one seam, two strategies

The vendor registry's `authMode` already models the split
(`temp-token` | `server-proxy`). Make that field **drive strategy selection** so
routing → provisioning is data-driven, not branchy.

```
                        POST /session/token  (managed, authed)
                                   │
                 liveVendor = resolveVendorChain(policy,'stt.live')[0]
                                   │
                 registry[liveVendor].authMode  ─────────┐
                                   │                      │
                     'temp-token'  │                      │ 'server-proxy'
                                   ▼                      ▼
                  ┌──────────────────────┐   ┌──────────────────────────┐
                  │ TempTokenProvisioner │   │  RelayProvisioner        │
                  │ mint scoped vendor   │   │  issue relay TICKET      │
                  │ token (TTL ~5 min)   │   │  (JWT, TTL ~30s, 1 use)  │
                  └──────────┬───────────┘   └────────────┬─────────────┘
                             ▼                            ▼
   LiveGrant (discriminated union, signed into the response):
   { mode:'direct', vendor, token, wssUrl, expiresAtMs }
   { mode:'relay',  vendor, relayWssUrl, relayTicket, expiresAtMs }
```

Server seam (TS, `apps/api/src/providers/live-provisioning/`):

```ts
export type LiveGrant =
  | { mode: 'direct'; vendor: VendorId; token: string; wssUrl: string; expiresAtMs: number }
  | { mode: 'relay';  vendor: VendorId; relayWssUrl: string; relayTicket: string; expiresAtMs: number };

export interface LiveProvisioner {
  readonly mode: 'direct' | 'relay';
  provision(ctx: { vendor: VendorId; region: string; userId: string; sessionId: string }): Promise<LiveGrant>;
}
// registry: authMode → provisioner. Adding a vendor = register its key + (optionally) a
// relay upstream adapter; NO endpoint changes.
```

`/session/token` becomes: resolve vendor → look up provisioner by `authMode` →
`provision()` → return the `LiveGrant`. The endpoint no longer knows vendor
specifics; it just dispatches on `authMode`.

### Desktop dispatch — the streamers barely change

The existing `run(...)` contract (ring → WS → LiveTranscriptBuffer + events) is
already the right seam. Only **connection setup** differs per grant:

```
mint_session_token() → LiveGrant
   mode 'direct'  + vendor 'speechmatics' → start_speechmatics(token, wssUrl)
   mode 'direct'  + vendor 'elevenlabs'   → start_elevenlabs(token, wssUrl)   [token, not BYO key]
   mode 'relay'   (any vendor)            → start_relay(relayWssUrl, relayTicket)
```

Key insight: a **relay streamer is vendor-agnostic on the desktop.** It speaks
ONE Lumen relay protocol (send PCM frames, receive normalized transcript
messages). The vendor-specific framing lives server-side in the relay's upstream
adapter. So the desktop needs exactly one new streamer (`relay.rs`), not one per
proxied vendor. `soniox.rs`/`elevenlabs.rs` as written (BYO, key on client) stay
for the BYOK path; managed uses token/relay variants.

```
DIRECT (Speechmatics / ElevenLabs):
  desktop ──PCM──▶ vendor WSS         (auth: short-lived vendor token)
          ◀─txt──

RELAY (Soniox, and any future server-proxy vendor):
  desktop ──PCM──▶ Lumen relay WSS ──PCM──▶ Soniox WSS   (vendor key: server only)
          ◀─txt── (normalized)   ◀─txt──
                    │
              holds LUMEN_SONIOX_API_KEY, never sent downstream
```

## The Soniox relay

- **Where:** same API process, a separate WS route (`/live-relay`) using the
  `ws` lib alongside Hono. Rationale (boring-by-default): no new deploy unit, no
  new service to secure; the relay is thin (byte forwarding + one upstream
  adapter). Split into its own service only if bandwidth/isolation later demands
  it — that's a reversible move behind the same client protocol.
- **Desktop→relay auth:** the `relayTicket` is a JWT signed with the server
  signing key, `{sub:userId, sessionId, vendor, exp:+30s, jti}`, single-use
  (jti burned in a short-TTL set). The relay verifies it on `connection`, opens
  the upstream Soniox socket with the server-held key, then streams. The ticket
  is worthless without the Lumen relay (it is not a Soniox credential).
- **Lifecycle/backpressure:** reuse the desktop ring-drain + skip-to-live model
  unchanged (relay is just a different URL). Server side: bounded queue per
  connection, drop-oldest on Soniox backpressure, hard close on upstream error
  with a normalized `{type:'error'}` frame so the desktop's reconnect logic fires.
- **Normalized downstream protocol:** relay translates Soniox `tokens[]` →
  the same `{type:'partial'|'final', text, speaker?, language?, startMs, endMs}`
  the desktop already builds segments from. This is where per-vendor upstream
  adapters live (`RelayUpstream` interface: `open()`, `pushPcm()`, `onMessage`).
- **Cost/bandwidth:** relay carries full audio uplink (16kHz mono PCM ≈ 256
  kbps/session) through Lumen. Real cost. Attribute + cap it. Acceptable for the
  managed model; it's the price of key isolation for no-temp-token vendors.

## Security — key isolation guarantee

| Mode | What reaches client | If client is fully malicious |
|---|---|---|
| direct (SM/EL) | short-lived scoped vendor token (TTL ~5 min, RT scope) | can stream to that vendor until expiry; cannot derive the master key; blast radius = one session's minutes |
| relay (Soniox) | relay ticket (Lumen JWT, TTL ~30s, single-use) | ticket only opens a Lumen relay socket bound to their own session; Soniox key never leaves the server; nothing to crack |

Threats covered: token replay (short TTL + jti single-use), ticket theft (bound
to userId+sessionId, 30s), key extraction (never on client in either mode),
downgrade (client cannot pick mode — server decides from routing+registry).
The master vendor keys stay in server env only. This meets constraint #3.

## Pluggability — add/remove a vendor

- **Add a temp-token vendor:** add registry entry (`authMode:'temp-token'`) +
  a `mintToken()` adapter (one function) + desktop already has a direct streamer
  or add one. No endpoint/relay changes.
- **Add a server-proxy vendor:** registry entry (`authMode:'server-proxy'`) + a
  `RelayUpstream` adapter (open/pushPcm/normalize). NO desktop change (relay
  streamer is vendor-agnostic). No endpoint change.
- **Remove a vendor:** delete its registry entry + adapter; routing validation
  already rejects unknown vendors. Nothing else references it. One vendor's
  removal cannot touch another's code path — that's the point of the seam.

## Migration / rollout (strangler, reversible)

1. **Phase 0 (no behavior change):** introduce the `LiveProvisioner` seam;
   Speechmatics becomes `TempTokenProvisioner('speechmatics')`. `/session/token`
   returns `{mode:'direct',vendor:'speechmatics',...}`. Desktop reads the grant
   but still routes to `start_speechmatics`. Ship it — proves the seam with zero
   risk to the working flow.
2. **Phase 1 (temp-token vendors):** add ElevenLabs token mint + desktop
   `start_elevenlabs(token)` managed variant. Behind the routing policy — flip
   `stt.live→elevenlabs` for a test user. Reversible via the dashboard.
3. **Phase 2 (relay — the one innovation token):** build `/live-relay` + the
   Soniox upstream adapter + desktop `relay.rs`. Flip `stt.live→soniox`.
4. Cost/usage attribution: `api_call_log.provider` = the actual vendor (the
   CHECK is already dropped). Relay minutes attributed to Soniox; direct minutes
   to SM/EL. Feeds LUM-0061 economics.

## Tests

- Server: provisioner selection by `authMode` (table test); temp-token grant
  shape; relay ticket sign/verify/expire/single-use; `/session/token` returns
  the right discriminated grant per routed vendor; unknown/removed vendor →
  clean error not 500.
- Relay: ticket rejected when expired/replayed/wrong-session; upstream error →
  normalized error frame; backpressure drop path; PCM passthrough byte-parity.
- Desktop: grant→streamer dispatch (direct-SM, direct-EL, relay) picks the right
  start_*; relay streamer feeds LiveTranscriptBuffer identically (reuse existing
  event assertions).
- Regression: existing Speechmatics managed flow unchanged after Phase 0.

## Risks / open calls

- **Relay bandwidth cost** through Lumen (256 kbps/live session). Mitigate: cap
  concurrent relay sessions per plan; monitor. Accepted as the cost of key
  isolation for Soniox.
- **ElevenLabs ephemeral token:** confirm the exact mint endpoint + TTL/scope
  before Phase 1 (their realtime `token` query param). If their token is not
  truly scopable/short, treat ElevenLabs as relay too (it already has a
  vendor-agnostic path — cheap fallback).
- **Innovation-token discipline:** the relay is the ONE new piece of
  infrastructure. Everything else is boring (temp tokens, JWT tickets, existing
  streamer contract). Ship Phases 0–1 first; Phase 2 relay is separable.
- **Recommendation:** build Phase 0 + 1 now (unblocks a real dashboard vendor
  switch for temp-token vendors), Phase 2 relay as a fast follow. This gets you a
  working managed switch quickly while the relay (the heaviest, most security-
  sensitive part) gets its own focused build + /cso pass.

# CRM, webhook & export automation packs — requirements (LUM-0046)

**Date:** 2026-07-25 · **Status:** Proposed (In Review) · **Owner ticket:** LUM-0046
**Related:** LUM-0031 (competitive synthesis), LUM-0053 (action items feed the payloads),
LUM-0047 (clips/export precedent), `export_log` (existing export audit)

## Decision in one paragraph

Automation ships **desktop-fired, generic-first**: the architectural fact driving everything is
that a server-side webhook dispatcher would require Lumen's API to read meeting content, which
breaks the zero-knowledge posture — so **all outbound automation runs from the user's device**,
where the content already legally lives. Order: **W1** generic signed webhooks (HMAC-SHA256,
field-minimized JSON on `recap_ready` / `session_ended` / `action_item_created`), **W2**
file-based export automation (auto-write md/json to a watched folder — the zero-credential
integration that already covers Obsidian/Notion-importer/scripting users), **W3** named CRM packs
(Slack + Notion first; HubSpot/Salesforce/Jira later) as *client-side payload mappings + user's
own OAuth tokens*, each pack individually owner-gated (credentials + vendor review). No Zapier-
style cloud middleman as the default path — that is exactly the egress Lumen's wedge rejects.

## Borrow / adapt / reject

| Competitor pattern | Verdict | Rationale |
|---|---|---|
| Generic webhooks on meeting events | **Borrow (W1)** | Table stakes for automation users; desktop-fired keeps zero-knowledge. |
| Auto-file exports (watch-folder) | **Adapt (W2)** | Cheaper than any API pack; unique fit for local-first (competitors can't write your disk). |
| Native CRM push (HubSpot/Salesforce) | **Defer (W3)** | Real demand but each pack = credential handling + vendor ToS review → owner-gated, one pack at a time (Slack, Notion first). |
| Cloud automation hub (Zapier default) | **Reject** | Routes meeting content through a third party by default; contradicts the wedge. Users can still point W1 webhooks at their own Zapier if *they* choose. |
| Sales-persona default UX | **Reject** | Ticket guard: CRM must not become the default persona; packs are opt-in settings, not onboarding. |

## W1 requirements (generic webhooks)

1. Settings → Integrations: add endpoint (URL + generated secret), choose events, choose payload
   level — **metadata-only** (default), **recap**, or **recap + action items**; transcript is
   never included in any level (export files are the transcript path).
2. Delivery: HMAC-SHA256 signature header (`X-Lumen-Signature`, timestamped, replay-window),
   local retry queue with exponential backoff (max ~24 h), per-delivery log (local DB) with
   status + response code, visible in the settings UI.
3. Events: `recap_ready`, `session_ended`, `action_item_created` (from LUM-0053 annotations).
   Payloads are versioned (`schemaVersion`) and documented in one markdown page.
4. Secrets in the OS keychain (same handling as vendor keys today); endpoints are local config —
   **no cloud sync of integration config in v1** (no contract change, nothing for the server to
   know).

## W2 requirements (export automation)

- Per-user rule: "on recap ready, write `<template>.md` / `.json` to folder X" — reuses the
  existing export renderers + `export_log` (additive kinds), no credentials, works offline.

## Privacy / security / cost review

- **Zero server involvement**: no new API surface, no billing change, no content ever readable
  server-side. The wedge is preserved structurally, not by policy.
- Payload minimization by default (metadata-only); explicit user upgrade to recap-level payloads.
- W3 packs each require: OAuth token storage review, vendor ToS check, and an owner go — filed as
  separate tickets when prioritized (`LUM-01xx` per pack), never bundled silently.
- Abuse/cost: outbound-only from the user's device; rate-limited per endpoint (client-side)
  to avoid accidental self-DoS of the user's own receivers.

## Named surfaces

- **Desktop**: event tap where recap persistence completes (same hook that will feed
  notifications), webhook queue + sender (reqwest, background thread mirroring the sync
  best-effort pattern), settings UI section, local delivery-log table + drift-guard test.
- **Dashboard / API / shared-contracts**: none in W1/W2 (deliberate). Landing: integration page
  copy once shipped.

## Verification plan

- Unit: payload builder per event/level (field-minimization asserted — transcript absence is a
  test, not a hope), HMAC signature + timestamp window, backoff schedule, delivery-log rows.
- Manual smoke: local HTTP listener receives + verifies a signed `recap_ready` delivery; kill the
  listener → observe retries + logged failure; watch-folder rule writes the md/json pair.

## Follow-ups

- W1+W2 implementation ticket when prioritized; W3 pack tickets (Slack, Notion first) each with
  their own security/cost review — owner-gated.

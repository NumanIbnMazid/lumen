# LUM-0301 — Recaps on the EU gateway fail with the default model

**Status:** Todo
**Issue:** #441
**Created:** 2026-09-30
**Updated:** 2026-09-30
**Landed:**
**Owner:** Numan Ibn Mazid
**Track:** desktop-quality
**Priority:** P2
**Type:** bug
**Related:** LUM-0298

## Problem

While measuring LUM-0298 on 2026-09-30, the AssemblyAI LLM Gateway's EU host
(`llm-gateway.eu.assemblyai.com`) answered HTTP 400 "model gpt-5-nano is not supported" (and the same
for `gpt-5-mini`) to the desktop's recap request, with or without `reasoning_effort`. `gpt-5-nano` is
the default recap model both in the managed plan catalog and in the desktop's own-key settings, and
both paths choose the EU host when the region setting is `eu`.

**User impact:** anyone whose gateway region is EU and who keeps the default model gets no recap and
no assistant answer at all, with a raw gateway error. Not measured: which models the EU host does
offer, and whether any real user is on the EU region today.

## Goals

A recap and an assistant answer work on the EU region out of the box, or the app explains before
the meeting that the chosen model is unavailable there.

## Scope

### In scope

- Find the EU host's supported models (its documentation or a models listing) and pick a default
  per region, or refuse an unsupported region/model pair with a clear message when settings are
  saved.
- The managed default (`packages/billing-core/src/catalog.ts`), the desktop's own-key default
  (`apps/desktop/src-tauri/src/ipc/settings.rs`), and both request paths
  (`apps/api/src/providers/llm.ts`, `apps/desktop/src-tauri/src/assemblyai_gateway_recap.rs`,
  `session_chat_ai.rs`).

### Out of scope

- Recap quality and the reasoning setting (LUM-0298).

## Plan

1. List the EU host's models and record which of the configured defaults it serves.
2. Choose per-region defaults or a clear refusal, with tests at the settings and request layers.
3. Probe one recap on the EU host with the result.

## Acceptance criteria

1. With the region set to EU and default settings, a recap on the registered fixture completes.
2. An unsupported region/model pair is refused with a message that names the fix.

## Verification

Unit tests for the default and refusal; one real EU gateway probe on the registered fixture.

## Notes

2026-09-30 — Opened from LUM-0298's measurement. Capabilities: none selected yet.

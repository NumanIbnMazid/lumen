# LUM-0350: Connect ChatGPT plan models through official personal OAuth

**Status:** Done
**Landed:** 35226d32ef07656d7a9325aed2928460d09b87e1
**Issue:** #567
**Created:** 2026-11-03
**Updated:** 2026-11-04
**Owner:** Numan Ibn Mazid
**Track:** desktop-quality
**Priority:** P1
**Type:** feature
**Related:** LUM-0348 / #565; LUM-0349 / #566

## Problem
Personal AI chat currently supports API keys and installed Claude Code. A ChatGPT subscription is not an API key, and the app must not read another application's login tokens. OpenAI now documents an open-source Sign in with ChatGPT preview flow with dynamic registration. Users need an explicit plan connection with honest account/model/effort and billing boundaries.

## Scope
Implement a separate personal ChatGPT plan provider using official dynamic OAuth registration, app-owned protected credentials, account model listing and Responses streaming. Keep managed Lumen authentication separate. Exclude token extraction, coding-agent tool access, audio/transcription entitlement claims and fabricated Ultra support. No partner API key is required by the documented open-source flow.

## Implementation plan
1. Resolve LUM-0349 credential persistence requirements, review a maintained OIDC/JWT dependency and define an injected store/HTTP test interface.
2. Add a native chatgpt_plan module and personal-auth IPC with loopback PKCE, independent state/nonce, signature/issuer/audience/expiry validation, cancellation, refresh rotation and logout. Secrets never enter React Settings, logs, diagnostics, sync or backups.
3. Parse the plan catalog's models array, visibility, display_name and slug. Invalidate on account changes. Offer only documented model effort intersections; API Max is distinct from Codex Ultra.
4. Implement bounded Responses SSE with stream:true, store:false and full input arrays. Omit fields unsupported by the preview, commit answers only on response.completed, and preserve cancellation and grounded recording checks.
5. Add account lifecycle controls to PersonalAiSettings, model picker and composer provenance. Keep incomplete connections unavailable and describe preview/account validation limits.

## Acceptance criteria
- Registration, callback and ID-token validation fail closed; tokens remain native and app-owned.
- Refresh/logout races cannot resurrect or cross account credentials.
- Listed models and supported effort controls describe the actual connection; no copied Codex catalog or assumed access.
- General chat sends no implicit library context; selected recording uses existing evidence validators.
- Partial/failed/disconnected streams never become successful answers; Stop prevents later requests.
- Setup/error/logout states are usable in light/dark themes with clear plan usage disclosure.

## Verification
Synthetic PKCE/callback/JWT/JWKS, token-store/migration/concurrency, account isolation, SSE chunk/error/limit/cancel and UI tests; dependency review; independent security review; full pnpm verify and ticket/rules/privacy checks. User-controlled real sign-in and separately authorized inference remain explicit account-validation gates, never implied by mocks.

## Rollout
Deliver after secure storage and protocol review. Do not enable a partial OAuth UI to imply working subscription support. Local abort limits memory/time but cannot promise a server token or billing cap because the preview rejects max_output_tokens.

## Sources and work record
2026-11-03: Official OpenAI documentation research and independent security architecture review completed without registration, sign-in or inference. A tested cross-platform OAuth/streaming release is a separate work unit from LUM-0348 setup/chat.

- [Open-source Sign in with ChatGPT](https://developers.openai.com/siwc/token-sharing-open-source)
- [Registration and authorization](https://developers.openai.com/siwc/token-sharing-open-source/sign-in)
- [Models and inference](https://developers.openai.com/siwc/token-sharing-open-source/models-and-inference)
- [Preview limitations](https://developers.openai.com/siwc/token-sharing-open-source/preview-limitations)

2026-11-04: User explicitly reiterated other connections including ChatGPT. Refreshed official OpenAI sign-in, sessions, models and preview documentation using OpenAI Docs. Selected parallel native account/OAuth and response/catalog units with disjoint files, parent-owned UI/routing integration, followed by independent correctness/security review. Credential backend prerequisite #566 is being implemented separately; this provider cannot ship before it.

### Refined implementation brief
GOAL: Offer ChatGPT plan usage for direct chat and recaps through explicit app-owned sign-in and account models.
CONTEXT: Existing shared personal transport covers both operations. Official OSS dynamic OAuth and public Responses are separate from API-key Chat Completions.
SCOPE: Account lifecycle, protected native credentials, plan model catalog, completed Responses transport, honest connection/effort controls and setup docs. No extraction of another app tokens, agent tools, audio entitlement, paid inference or automated user login.
ACCEPTANCE: Criteria above; unsupported protected-store platforms clearly unavailable; no incomplete provider UI enabled.
VERIFICATION: Synthetic protocol/security/transport/UI tests, independent review, full gates and green CI. Real sign-in remains user controlled and actual inference is not implied by mocks.
BUDGET: Original four-hour ceiling ends 2026-11-03T22:19:44Z; wind-down21:31Z, reserve delivery/review.
ASSUMPTIONS: Implement the requested official plan connection, without changing current provider selection or sending existing meeting data.

2026-11-04 verification: App-owned OAuth and account-bound catalog/Responses routing implemented with protected storage, explicit plan permission and stale-account rejection. Independent correctness/security reviews approved after refresh-interruption and account-race fixes. All46 synthetic native ChatGPT tests pass, including fragmented browser callbacks and cancellation socket closure. Production default and feature-off checks pass. Browser design QA covered setup, model/effort choices, errors, direct chat and Help in Daybreak and Midnight with synthetic data only. Dependency audit retains eight inherited advisories tracked in LUM-0346 / #562. No real sign-in, catalog fetch or inference was performed; full integration gates remain pending.

2026-11-04 delivery: PR #585 merged after all 13 hosted CI checks passed. Final product-head pnpm verify passed with 3,286 TypeScript and 2,557 Rust tests, with 84 TypeScript and 79 Rust tests skipped. Ticket/rules/privacy checks passed. The connection, catalog and Responses client have synthetic security/protocol coverage; real sign-in, account model access and inference remain user-controlled and were not exercised.

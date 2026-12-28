# Personal AI models, reasoning and installed assistants

Research date: 2026-11-03. Scope: LUM-0348 / issue #565. The source-gap findings and recommendations below describe the pre-implementation baseline at `8af280fb18ad83302deb64f55a887b7c576605b9`, not the final feature state. No authentication stores, credentials, private meetings or paid inference were accessed. Installed CLI checks were limited to version, help and protocol-schema generation.

Publication readback: commit `68de66b8` adds native personal chat and model/effort support, bounded API model discovery, larger budgets for suggested reasoning models, and explicit Claude model/effort arguments. Legacy GPT-5 low-effort behavior and recording-chat cancellation were preserved after review. Effort choices still come from Lumen’s dated catalog, not live Anthropic capability metadata. ChatGPT plan OAuth and a direct Codex agent transport remain unimplemented; account access and real inference remain untested. See the [implemented personal AI guide](../../docs/guides/12-PERSONAL-AI.md) and follow-ups [LUM-0349](../../docs/project/tickets/cloud-platform/LUM-0349-durable-native-credential-storage.md) and [LUM-0350](../../docs/project/tickets/desktop-quality/LUM-0350-chatgpt-plan-connection.md).

## Which exact models and reasoning controls should Lumen expose?

### Takeaway

Use connection-specific model and reasoning controls. GPT-6 Astra supports API `max`; Codex `ultra` is a different, account-dependent agent orchestration mode. The current highest Opus is Claude Opus 5.5; its maximum documented effort is `max`.

### Cited Findings

| Connection | Exact model / wire contract | Selection evidence |
| --- | --- | --- |
| OpenAI API key | `gpt-6-astra`; reasoning levels `low`, `medium`, `high`, `xhigh`, `max`. No `ultra` or `none` listed for Astra. | [Astra model reference](https://developers.openai.com/api/docs/models/gpt-6-astra) |
| OpenAI Responses | `reasoning: { effort: "max" }`; model support determines valid values. `reasoning.mode: "pro"` is a separate control, not an alias for Ultra. | [Reasoning guide](https://developers.openai.com/api/docs/guides/reasoning) |
| OpenAI Chat Completions | `reasoning_effort: "max"`; Astra supports text Chat Completions. Do not add `temperature` / `top_p` to reasoning requests. | [Current model guide](https://developers.openai.com/api/docs/guides/latest-model) |
| Installed Codex | `turn/start` uses `model` and `effort`; use each model's returned `supportedReasoningEfforts`. | [App-server reference](https://learn.chatgpt.com/docs/app-server) |
| Anthropic API key | `claude-opus-5-5`; Messages API `output_config: { effort: "max" }`; supported Opus 5.5 levels are low, medium, high, xhigh, max. | [Opus 5.5](https://platform.claude.com/docs/en/models/opus-5-5/overview), [effort](https://platform.claude.com/docs/en/build-with-claude/effort) |
| Installed Claude Code | `--model claude-opus-5-5 --effort max`; `opus` is a moving alias. Opus 5.5 requires Claude Code 2.1.280+. | [Model configuration](https://code.claude.com/docs/en/model-config) |

- Codex Ultra combines maximum reasoning with proactive subagent delegation. Availability depends on the client, account and model; the API model's supported `max` does not establish Ultra availability. [Codex models](https://learn.chatgpt.com/docs/models), [subagents](https://learn.chatgpt.com/docs/agent-configuration/subagents)
- Claude Code can apply organization effort caps or fall back to supported effort levels. `CLAUDE_CODE_EFFORT_LEVEL` has higher precedence than the command-line effort flag. Therefore a requested effort and its effective value are distinct. [Model configuration](https://code.claude.com/docs/en/model-config)
- Current Anthropic model documentation also lists Fable 5.1, described for demanding long-horizon work. It is a different model family; it should not silently replace the user's requested Opus. [Model overview](https://platform.claude.com/docs/en/models/overview)
- Anthropic's `GET /v1/models` returns paginated `data`, model IDs/display names, lifecycle, limits and nullable `capabilities`, including per-level effort support. The current reference uses API version `2026-10-21`. A null capability is unknown, not permission to assume support. [Models API](https://platform.claude.com/docs/en/api/models/list)
- The Claude Agent SDK documents `supportedModels()` and `ModelInfo.supportedEffortLevels`, with optional resolved model identity. This is a documented SDK discovery interface, not evidence that an undocumented CLI JSON-RPC method is stable. [TypeScript SDK reference](https://code.claude.com/docs/en/agent-sdk/typescript)

### Inferences

- Recommended UI: connection → model → reasoning. Show “Provider default” plus supported explicit levels; show a small explanation that higher effort can increase latency and usage. Keep advanced model-ID entry for newly released API models, but never guess their effort support from a broad `gpt-*` or `claude-*` prefix.
- Keep a dated fallback catalog labelled “Suggested models”, separately from account-discovered choices. Cache discovery by connection/account/workspace, invalidate after credential changes, and show unavailable or stale state honestly. A catalog is not a completed inference entitlement check.
- An API Astra picker must not offer Ultra. An installed Codex picker may offer it only if returned for that model and the integration actually supports its agent behavior. Do not rename API Max to Ultra.
- Use model capability data for Anthropic effort rather than coupling it to model-name spelling. Validate unknown future fields defensively and do not automatically enable new capabilities.

### Gaps

- No real account's Astra, Opus, Max or Ultra entitlement was queried. No latency, quality, cost or inference success was measured.
- Compatibility of Anthropic's richer model metadata with Lumen's current `2023-06-01` Messages version was not exercised. Discovery can explicitly use its documented version without changing inference semantics, but this requires contract tests and graceful handling of absent metadata.
- No stable Claude CLI-only model-list command was found in installed help. SDK discovery must be evaluated under the authentication rules below, rather than reverse-engineering its control protocol.

## Which direct in-app subscription integrations are officially supportable?

### Takeaway

The installed, unmodified Claude Code binary has an explicit documented product-integration route. Codex app-server is a supported client interface, but its read-only sandbox is not a text-only privacy boundary. OpenAI now also documents a direct Sign in with ChatGPT plan-usage flow for open-source/local applications, which is different from copying existing CLI tokens.

### Cited Findings

- Anthropic permits running unmodified Claude Code in a product under the stated commercial conditions. Users must authenticate themselves, built-in authentication methods must remain available, and usage is billed directly to them. It prohibits third-party Claude.ai login/token intermediation, while expressly permitting users to sign into the unmodified Code binary with their own subscriptions. [Legal and compliance](https://code.claude.com/docs/en/legal-and-compliance)
- Claude Code supports headless print output, explicit model/effort, `--tools ""`, `--strict-mcp-config`, no session persistence and safe/restricted modes. `--bare` removes OAuth/keychain authentication and should not be used to implement a subscription connection. Managed policy remains relevant even when user customization is disabled. [CLI reference](https://code.claude.com/docs/en/cli-reference)
- Codex app-server supports initialization, model discovery, threads, streamed turn events and interruption. Successful process startup is not successful inference: inspect terminal turn status and error. Model entries include default/supported reasoning effort. [App-server](https://learn.chatgpt.com/docs/app-server)
- OpenAI recommends app-server for custom clients that manage authentication, history, approvals and streaming. SDKs are available; the TypeScript SDK requires a Node runtime. A read-only sandbox still permits reading files. [Codex SDK](https://learn.chatgpt.com/docs/codex-sdk)
- `codex exec` supports noninteractive operation, JSON events, ephemeral sessions and stdin prompts. Its existence alone does not establish that all local tools, instructions, integrations and policy behavior are disabled. [Noninteractive mode](https://learn.chatgpt.com/docs/non-interactive-mode), [CLI reference](https://learn.chatgpt.com/docs/cli/reference)
- Sign in with ChatGPT now offers optional plan usage for eligible Responses requests from open-source and locally hosted apps. Paid or remotely hosted offerings have a separate interest path. It grants neither ChatGPT conversation history nor general account context. Each installation uses a stable opaque host ID. [Plan-usage overview](https://developers.openai.com/siwc/token-sharing-open-source)
- The documented open-source sign-in uses dynamic registration (`dynamic_agent_client` initially), system-browser consent, loopback callback, PKCE, state, nonce and validated ID tokens. Save the issued client ID, validate account identity/scopes, and protect app-owned credentials. No client secret or partner API key is required for this documented direct flow. [Registration and sign-in](https://developers.openai.com/siwc/token-sharing-open-source/sign-in)
- With that app-authorized token, `GET https://api.openai.com/v1/models` returns a `models` array, not the usual API-key `data` shape. Display entries with `visibility: "list"`, use `display_name` and send `slug`; refresh on account change. The docs explicitly warn that app-server's model list may be bundled/cached. [Models and inference](https://developers.openai.com/siwc/token-sharing-open-source/models-and-inference)
- The plan-usage route requires HTTP `store:false`, `stream:true`, complete context in an `input` array, and instructions/developer messages. It rejects several ordinary API fields, including `max_output_tokens`, `temperature`, `previous_response_id` over HTTP and `multi_agent`. It does not provide transcription or audio input. [Preview limitations](https://developers.openai.com/siwc/token-sharing-open-source/preview-limitations)
- OpenAI documents connecting an app's own authorized token to app-server through a dedicated Responses provider, with token refresh owned by the app. This is not permission to read another application's token files. [App-server with plan usage](https://developers.openai.com/siwc/token-sharing-open-source/codex-app-server)

### Inferences

- Keep Claude Code as an explicit “Use installed Claude Code” connection. Users sign in using Anthropic's own application. Explain that their CLI login determines subscription/API billing and organization policies may apply. Claude Desktop chat itself is not an API or a token source.
- For a future direct ChatGPT subscription connection, the documented open-source OAuth + Responses flow is a stronger fit for text-only meeting chat than running a full local coding agent: omit tools entirely and reject tool outputs. It requires real authentication implementation, refresh/revocation handling, protected credential storage, stream bounds, policy-aware model discovery and separate security review. Do not shoehorn it into today's API-key transport or claim it is already shipped.
- A Codex connection should use native stdio app-server rather than introduce Node/Python just to wrap it. Before enabling meeting text, verify a versioned capability profile for built-in shell, filesystem, MCP, apps, plugins, skills and delegation. `dynamicTools: []` only removes client-defined dynamic tools. `approvalPolicy: never` prevents prompting, not every read or network action. Preserve managed policy; do not use ignore-rules to bypass it.
- If the product intentionally supports a trusted full Codex agent, explain that broader boundary and obtain explicit opt-in; do not market it as a tool-free transport. Ultra needs particular care because delegation is its defining behavior. If the existing narrow privacy promise is retained, leave unsupported Codex modes unavailable with a user-driven handoff instead.

### Gaps

- This research does not prove a complete tool-free profile for the installed Codex version. No live app-server was started against an account. A successful help/schema check is not a sandbox or runtime privacy test.
- Open-source plan-usage documentation is marked preview. No registration, consent, token exchange or account availability was tested. Product eligibility and deployment-specific restrictions must be assessed before publishing that connection.
- No documented third-party API for reusing Claude Desktop chat sessions was established. Do not implement UI automation or token extraction as a substitute.

## What exactly should change in Lumen, and how should it be verified?

### Takeaway

Add provider capabilities and explicit per-connection model/effort settings to the existing native transport. Preserve the guarded Claude subprocess and fail-closed managed routing. Deliver API and Claude model controls first; treat a new OAuth or Codex agent transport as its own tested integration rather than a cosmetic provider option.

### Cited Findings

- Baseline `text_provider.rs` selects OpenAI/Anthropic models from settings, but its Claude model is empty. `Completion` stores only content/finish reason. Chat is capped at 2,048 output tokens and 60 seconds, summary at 16,384 tokens and 300 seconds. It has fixed HTTPS endpoints, no redirects, bounded bodies and a managed-routing guard. [Source, lines 15–216](https://github.com/NumanIbnMazid/lumen/blob/8af280fb18ad83302deb64f55a887b7c576605b9/apps/desktop/src-tauri/src/text_provider.rs)
- Baseline OpenAI uses Chat Completions and the legacy AssemblyAI helper to choose reasoning effort. Baseline Anthropic Messages sends no `output_config.effort`. [Source, lines 258–307](https://github.com/NumanIbnMazid/lumen/blob/8af280fb18ad83302deb64f55a887b7c576605b9/apps/desktop/src-tauri/src/text_provider.rs), [legacy helper, line 107](https://github.com/NumanIbnMazid/lumen/blob/8af280fb18ad83302deb64f55a887b7c576605b9/apps/desktop/src-tauri/src/assemblyai_gateway_recap.rs)
- Baseline Claude subprocess arguments disable tools/user customization and session persistence, but pass neither `--model` nor `--effort`. It preflights required flags, uses a private temporary directory and stdin, clears environment variables and selectively restores OS facilities. Its parser accepts successful result text without recording model/effort metadata. [Source, lines 42–74, 128–153, 237–264, 347–366](https://github.com/NumanIbnMazid/lumen/blob/8af280fb18ad83302deb64f55a887b7c576605b9/apps/desktop/src-tauri/src/assistant_cli.rs)
- Baseline settings contain OpenAI/Anthropic model strings and Claude executable/opt-in fields, but no explicit effort or Claude model selection. [Source, lines 207–221, 1373–1376](https://github.com/NumanIbnMazid/lumen/blob/8af280fb18ad83302deb64f55a887b7c576605b9/apps/desktop/src-tauri/src/ipc/settings.rs)
- Local read-only observations: `codex --version` returned `0.166.0-alpha.5.1`; `claude --version` returned `2.1.296`. Generated app-server schemas represent effort as a nonempty string, expose per-model supported efforts, and mark `multiAgentMode` deprecated/ignored in favor of Ultra effort. `thread/start` includes `allowProviderModelFallback`. These observations align with the documented version-matched schema generation workflow; they are not account tests. [Protocol generation and contracts](https://learn.chatgpt.com/docs/app-server)

### Inferences

Recommended implementation units:

1. Add a native capability module and a bounded model-discovery IPC. Return safe model IDs, display labels, source (`suggested`, `provider catalog`, `CLI catalog`), supported efforts and defaults, not credentials or raw vendor response bodies. Keep model access distinct from model capability. Network discovery should be user initiated and use the selected connection only.
2. Extend `ipc/settings.rs`, frontend `useSettings.tsx` and `PersonalAiSettings.tsx` with per-connection model/effort preferences. Keep “default” explicit. Existing saved settings must migrate without changing vendor or silently enabling a CLI. Keep secrets outside synced settings and portable backups.
3. Extend `text_provider.rs` to validate explicit efforts against connection/model capabilities, map OpenAI Chat Completions to `reasoning_effort` and Anthropic Messages to `output_config.effort`, and preserve provider-specific response/tool validation. Responses migration is optional for API-key text calls, but mandatory for the separate plan-usage route.
4. Extend `assistant_cli.rs` with validated model/effort arguments and preflight support. Preserve stdin, environment allowlist, safe/restricted flags and consent. Continue excluding environment effort/model overrides so they cannot override explicit UI selection. Do not use `--bare`. Display requested versus effective model when the CLI supplies trustworthy metadata; otherwise label it requested, not confirmed.
5. Revisit time/output budgets for high reasoning. The existing 2,048-token/60-second chat ceiling may truncate or time out maximum reasoning. Use bounded, model-aware budgets with clear cancellation and honest failure; never silently lower effort to get a response. Retain summary JSON validation and session/decision-audit evidence validators.
6. If Codex is added, create a separate native app-server adapter with request IDs, initialize/initialized handshake, bounded frame parsing, explicit fallback policy, terminal-status validation, interruption, stderr redaction and owned-child cleanup. Read only Lumen-created threads. Do not discover history, infer entitlement from a bundled catalog, or expose raw account/config payloads to the renderer.

Focused synthetic tests should prove: legacy settings migration; exact Astra/Opus wire bodies; API Ultra rejection; null/unknown capabilities; model-list pagination and byte limits; empty/expired catalogs; account-switch cache invalidation; unsupported CLI flags fail before any transcript input; no prompt in argv; environment overrides excluded; tool events rejected; incomplete/failed/interrupted results not shown as answers; cancellation and output limits; managed routing still blocks personal transport; no credentials in logs, frontend payloads, exports or sync; requested/effective model mismatch is visible rather than a silent fallback. UI tests should cover default/custom/unavailable model, effort changes, setup errors and keyboard use in light and dark themes.

### Gaps

- No code changes or tests were performed by this research unit. The implementation executor must independently verify all new behavior.
- A full Codex tool policy, OAuth credential store, and account-entitlement validation are new security surfaces. Documentation and mock tests alone cannot justify claims of live subscription compatibility or complete process isolation.

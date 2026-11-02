# Personal providers and assistant integrations

Research observed 2026-11-03, against repository base `317a2701`. Product code was read only. No credentials, private recordings, vendor inference, or native app sessions were used. Code citations refer to this base; implementation may move lines.

## What works today and what prevents independent use?

### Takeaway

Lumen already supports direct user-owned keys for three live speech vendors and AssemblyAI Gateway for summaries/chat. The released product is built as managed-only, and setting any Lumen API endpoint overrides direct-key paths; changing UI visibility alone cannot deliver independent use.

### Cited Findings

- Live local selection is explicitly limited to `speechmatics`, `soniox`, and `elevenlabs`; unsupported values normalize to Speechmatics. [Settings backend](../../apps/desktop/src-tauri/src/ipc/settings.rs#L743), lines 743–755; [frontend contract](../../apps/desktop/src/hooks/useSettings.tsx#L59), lines 59–78.
- Native live dispatch first routes every configured Lumen cloud deployment through sign-in, quota checks, and token minting. Managed-release builds without cloud refuse the local path. Direct Soniox, ElevenLabs, and Speechmatics branches then use their separate saved keys. [Transcription IPC](../../apps/desktop/src-tauri/src/ipc/transcription.rs#L751), lines 751–765 and 932–1055.
- The released desktop is compiled with `LUMEN_MANAGED_RELEASE=1` plus maintainer-managed API/auth configuration. This is a concrete release-distribution barrier to a ready-to-use personal edition. [Release workflow](../../.github/workflows/release.yml#L207), lines 207–215.
- `is_managed_mode` means a configured API plus active cloud session, not an explicit user choice. API configuration checks compile-time values before runtime environment. [Cloud client](../../apps/desktop/src-tauri/src/cloud/api_client.rs#L46), lines 46–62 and 108–143.
- Settings hides user keys in cloud-configured or managed builds unless signed entitlement grants `byokEnabled`. This grant changes visibility but does not alter native live routing identified above. [Settings page](../../apps/desktop/src/pages/Settings.tsx#L165), lines 165–176.
- Saved audio batch transcription uses Speechmatics only. The native local path needs a Speechmatics key, but its missing-key message incorrectly tells a personal user to configure Lumen cloud. [Post-meeting](../../apps/desktop/src-tauri/src/post_meeting.rs#L689), lines 689–750; [Settings](../../apps/desktop/src-tauri/src/ipc/settings.rs#L192), lines 192–205.
- Summary transport is hardwired to AssemblyAI Gateway after managed routing. Its missing-key error also incorrectly asks users to configure cloud. The public recap function, chunking, JSON validation, evidence anchors and repairs already form a reusable quality boundary. [Summary transport](../../apps/desktop/src-tauri/src/assemblyai_gateway_recap.rs#L470), lines 470–490, 704–725, 798–829.
- Session and cross-meeting chat use AssemblyAI Gateway directly when not managed. Replacing only summary transport would leave assistant chat inconsistent. Preserve their citation/abstention audit logic. [Chat](../../apps/desktop/src-tauri/src/session_chat_ai.rs#L496), lines 496–588 and 605–652.
- AssemblyAI live and Meta Muse run through server relay adapters, not native personal adapters. AssemblyAI opens its vendor connection with an Authorization header; the Rust desktop only receives a relay ticket. [AssemblyAI upstream](../../apps/api/src/relay/assemblyai-upstream.ts#L155), lines 155–170; [relay dispatch](../../apps/api/src/relay/live-relay.ts#L622); [native relay](../../apps/desktop/src-tauri/src/transcription/mod.rs#L286), lines 286–319.
- Keys are currently plaintext fields in local `config.json`, chmod-restricted after writes on Unix. They are returned in the full settings object through IPC. Synced preferences use a separate allowlisted type and retain local secrets during remote merge. [Settings persistence](../../apps/desktop/src-tauri/src/ipc/settings.rs#L1035), lines 1035–1061 and 1188–1200; [preference merge](../../apps/desktop/src-tauri/src/ipc/settings.rs#L460), lines 460–502. This is local permission protection, not encrypted credential storage.
- Soniox already uses Authorization-header authentication, not URL credentials. [Soniox adapter](../../apps/desktop/src-tauri/src/transcription/soniox.rs#L498), lines 498–526.

### Inferences

- Introduce a coherent personal distribution rather than making signed managed entitlements always succeed. Keep managed-account checks intact. Separate “AI provider” from “backup/sync account”; simply signing in for storage should not silently switch paid AI routing.
- Use a shared native text-completion transport beneath existing summary and chat validation. Return content, finish reason and optional usage; do not rewrite evidence validators or treat a provider response as already trustworthy.
- First release can truthfully support the existing three native live providers plus Speechmatics batch and AssemblyAI Gateway. AssemblyAI live and Muse need their own scoped direct-adapter work or an explicit self-hosted-server path; merely adding dropdown entries is incorrect.
- Credential storage warrants a secret-specific native API with masked presence/status in frontend, rather than syncing or exporting `Settings` wholesale. Any migration must read old keys, write secure storage, verify, and only then remove old values; avoid silent deletion on keychain failure.

### Gaps

- No direct Anthropic/OpenAI/Gemini API or local assistant CLI adapter was found in the inspected runtime paths.
- This audit did not exercise signed managed entitlement behavior or a live provider. Source inspection is not a verified end-to-end result.

## Which vendor and subscription integrations are supported officially?

### Takeaway

User-owned speech API keys are straightforward. Subscription-backed text generation is provider-specific: Codex and Gemini support user-owned CLI sign-in; Anthropic permits unmodified Claude Code with user-operated authentication under stated conditions, while forbidding third-party Claude credential intermediation. Official OpenAI documentation now also describes a separate open-source ChatGPT-plan OAuth flow.

### Cited Findings

- Soniox documents real-time WebSocket transcription and async REST transcription. Async requests accept an API key and either uploaded file ID or audio URL, with optional speaker diarization. [Real-time](https://docs.soniox.com/stt/rt/real-time-transcription); [async create](https://docs.soniox.com/api-reference/stt/transcriptions/create_transcription). This vendor capability does not mean Lumen has implemented Soniox batch.
- Speechmatics requires an API key, supports batch and real-time endpoints, and offers short-lived tokens. Batch jobs must continue using the region in which they were created. [Authentication](https://docs.speechmatics.com/get-started/authentication).
- ElevenLabs documents Scribe v2 real-time streaming and single-use tokens for browser/client-side use. A user-owned desktop key must be held in the native layer; browser examples that protect a vendor master key are not a requirement to introduce a Lumen server. [Client streaming](https://elevenlabs.io/docs/eleven-api/guides/how-to/speech-to-text/realtime/client-side-streaming).
- AssemblyAI supports API-key streaming and requires terminating the WebSocket when finished because billing tracks session duration. Its Gateway is an OpenAI-compatible text API across model providers, authenticated by the user's AssemblyAI key. [Streaming quickstart](https://www.assemblyai.com/docs/streaming/getting-started/transcribe-streaming-audio); [Gateway quickstart](https://www.assemblyai.com/docs/llm-gateway/quickstart).
- Codex CLI supports ChatGPT subscription sign-in or separately billed API-key sign-in. Its official noninteractive mode is `codex exec`, with stdin context, read-only sandbox, JSON events, structured output and ephemeral-session options. [Authentication](https://learn.chatgpt.com/docs/auth); [noninteractive mode](https://learn.chatgpt.com/docs/non-interactive-mode).
- The Codex TypeScript SDK manages local threads and requires Node.js. Official guidance recommends app-server for custom clients handling authentication, history, approvals and streaming events. For Rust/Tauri, invoking an installed CLI avoids adding an embedded Node runtime merely for transport. The latter is an architectural inference. [SDK](https://learn.chatgpt.com/docs/codex-sdk).
- OpenAI's current open-source/local-app flow allows eligible Responses requests to use a user's ChatGPT plan without access to their existing ChatGPT conversations. It uses dynamic client registration, stable host identity and user authorization. Paid or remotely hosted products have a separate interest path. [Overview](https://developers.openai.com/siwc/token-sharing-open-source).
- The official flow starts with `dynamic_agent_client`, then saves the issued client ID; no client secret or partner API key is required. It requires state, nonce, PKCE and a loopback callback. [Registration](https://developers.openai.com/siwc/token-sharing-open-source/sign-in).
- ChatGPT-plan inference uses the public Responses API, requires `store:false` and `stream:true`, account-specific model discovery, and success only after the terminal completed event. The preview excludes transcription/audio input and a number of ordinary Responses fields/tools. Do not use ChatGPT private backend endpoints. [Inference](https://developers.openai.com/siwc/token-sharing-open-source/models-and-inference); [limitations](https://developers.openai.com/siwc/token-sharing-open-source/preview-limitations).
- Anthropic permits running its unmodified Claude Code binary in a product under its Commercial Terms conditions, preserving its authentication options and having each user authenticate and pay directly. It separately prohibits third-party Claude.ai login and collecting, storing, or intermediating Claude session credentials. Its text explicitly preserves end-user sign-in to the unmodified binary. This is not permission to copy Claude Desktop cookies into Lumen. [Legal and compliance](https://code.claude.com/docs/en/legal-and-compliance).
- Claude Code exposes `claude -p` with piped input and structured output. `--tools ""` removes built-in tools but not MCP tools; the documented MCP deny option must also be considered. Newer versions have restricted/safe modes. Version-test required controls rather than silently dropping unsupported safety arguments. [Programmatic usage](https://code.claude.com/docs/en/headless); [CLI reference](https://code.claude.com/docs/en/cli-reference).
- Gemini CLI supports Google account sign-in, including eligible Google AI Pro/Ultra accounts, API keys or Vertex AI. Headless mode can reuse cached authentication; without it the docs direct environment-based API/Vertex configuration. JSON output exposes response, statistics and error, with nonzero failure codes. [Authentication](https://geminicli.com/docs/get-started/authentication/); [headless](https://geminicli.com/docs/cli/headless/).

### Inferences

- Recommended first integration: explicit user-selected installed assistant executable, version/status detection, user-performed login in the vendor's own client, no token copying. A selectable “Codex CLI”, “Claude Code”, or “Gemini CLI” is a text-generation provider, not a speech-to-text provider.
- Keep direct API and subscription/CLI labels separate. Do not promise unlimited usage or that every subscription qualifies. A user's current login may be API billed even when a subscription is available.
- For best long-term UX, OpenAI's documented app-owned OAuth is preferable to reading another app's credentials, but it is a distinct security-sensitive work unit: token refresh, account switching, model catalog and streaming failure tests are required.
- Claude Desktop itself was not established as a callable summary API. An MCP integration could let users query Lumen from an assistant, but that is the opposite direction from using the assistant as Lumen's background model.

### Gaps

- No current account or installed CLI version was tested, and vendor eligibility was not verified for a real user.
- Terms can change. The documented Claude unmodified-binary exception has conditions; this research is not a legal opinion that every bundling arrangement qualifies.
- Gemini tool disabling and inherited configuration require a focused sandbox design before an automated adapter is safe. A read-only filesystem sandbox alone does not prevent a model from reading unrelated sensitive data.

## What should implementation and tests preserve?

### Takeaway

Share the provider transport while preserving Lumen's existing transcript-grounding and cancellation behavior. Keep personal AI configuration independent of sync, and treat external CLI execution as a narrow, opt-in boundary.

### Cited Findings

- Summary chunks and repairs already pass through `request_recap_raw`, making it the natural integration seam. Chat has both ordinary reply and decision-audit calls plus a separate cross-meeting entrypoint. [Summary seam](../../apps/desktop/src-tauri/src/assemblyai_gateway_recap.rs#L704); [chat seams](../../apps/desktop/src-tauri/src/session_chat_ai.rs#L496).
- Frontend configuration is centralized in `useSettings.tsx` and `Settings.tsx`; first-run currently centers a cloud/trial path. [Settings contract](../../apps/desktop/src/hooks/useSettings.tsx#L40); [wizard](../../apps/desktop/src/components/FirstRunWizard.tsx#L17).
- Direct OpenAI supports HTTP Bearer API keys and Chat Completions from message lists. Responses is the recommended newer interface, but Chat Completions remains documented and fits the existing Gateway request shape. Keep this API-key transport distinct from the constrained ChatGPT-plan Responses flow. [API authentication](https://developers.openai.com/api/reference/overview); [Chat Completions](https://developers.openai.com/api/reference/chat-completions/overview).
- Direct Anthropic supports `POST /v1/messages` with API authentication, an explicit `anthropic-version` and JSON content type. Current documentation uses Bearer auth and retains legacy `x-api-key`; unscoped keys may also need an `anthropic-workspace-id`. Its message response contains typed content and a stop reason. [API overview](https://platform.claude.com/docs/en/api/overview); [Messages](https://platform.claude.com/docs/en/api/messages/create). Do not implement Anthropic as an OpenAI endpoint with merely another URL.
- Live read-only CLI inspection on this machine confirmed `claude --help` advertises `--safe-mode`, `--restricted`, `--tools`, `--disallowedTools`, `--strict-mcp-config`, and `--no-session-persistence`. `--bare` explicitly skips OAuth/keychain authentication, so it is unsuitable for subscription reuse. These observations agree with the current [Claude CLI reference](https://code.claude.com/docs/en/cli-reference). Only help output was executed, not inference or login.
- `codex exec --help` confirmed `--ignore-user-config` keeps auth in the existing Codex home while skipping config, and supports `--ephemeral`, stdin, JSON and read-only sandbox. `codex features list` confirmed installed toggles for `shell_tool`, `unified_exec`, `apps`, `plugins`, and `multi_agent`. This proves available switches, not that every possible tool is disabled. [Official noninteractive guide](https://learn.chatgpt.com/docs/non-interactive-mode).

### Inferences

- Proposed implementation modules: native `text_provider` transport and `assistant_cli` subprocess module; Rust settings and secret commands; frontend provider selection/readiness panel; adapters called from summary/chat seams; personal release build configuration. Keep orchestration/secret/transport concerns separate.
- API dispatcher can begin with `assemblyai`, `openai`, and `anthropic`, explicit separate key/model settings, fixed HTTPS vendor endpoints, per-provider serialization and normalized completion results. For OpenAI/Gateway, parse `choices[0].message.content` and `finish_reason`; for Anthropic, join text content blocks and normalize stop reasons. Reject tool requests, empty output, length truncation and malformed results; do not silently change provider or bill a fallback. Use native HTTP, bounded response bytes and timeout. Optional Anthropic workspace selection should be included or the UI should require a workspace-scoped key. Model choice should remain user-configurable.
- Concrete Claude candidate: unmodified installed executable with `--print --output-format json --no-session-persistence --safe-mode --restricted --tools "" --disallowedTools "mcp__*" --strict-mcp-config`, with prompt over stdin and empty temporary cwd. Require all these switches to be present; never retry by dropping a safety switch. Safe/restricted modes are documented and do not replace user authentication. Test exact flag interoperability before declaring support.
- Codex has no single verified no-tools switch in the sources inspected. `--ignore-user-config`, disabling shell/unified-exec/apps/plugins/multi-agent, `web_search=disabled`, read-only sandbox, and ephemeral output are a candidate profile, not yet a proven confidentiality boundary. A read-only sandbox permits reads. Until a pinned runtime demonstrates that no unrelated-file or connector tool is exposed, provide user-driven transcript/prompt export to Codex instead of an unattended integration. Direct OpenAI API or app-owned official plan OAuth avoids the agent-tool problem entirely.
- Launch with an argv array through `std::process::Command`, never a shell template. Send meeting content over stdin, not command arguments. Use an empty isolated working directory, no write tools, no inherited MCP connectors/hooks where supported, bounded stdout/stderr, a deadline and owned-child cancellation. Never log raw prompts, responses or credentials. Check both process exit and provider terminal error fields.
- Require explicit opt-in before sending meeting text to a CLI, explain vendor retention, and disclose any local CLI conversation history that cannot be disabled. Provide a detect/configure path that does not execute inference just to check installation.
- Focused tests: managed-route checks remain fail-closed; personal settings cannot redirect managed credentials; every supported live provider selects the matching credential; summary and all chat paths use selected transport; missing key gives actionable personal guidance; no secrets in preference/export payloads; fake child process verifies argv/stdin separation, timeout, cancellation, oversized output, malformed JSON, nonzero exit and provider-level errors; malicious transcript instructions cannot gain tools. Reuse existing summary/chat grounding tests unchanged.
- For safe release, validate user-facing states in light/dark themes, and document source build versus downloadable personal build precisely. Mocked transport tests prove contracts, not vendor quality or actual subscription eligibility.

### Gaps

- Direct AssemblyAI/Muse speech adapters, app-owned OAuth and hardened multi-CLI adapters are substantive units, not a settings-only patch. Exact delivery selection belongs in the parent architecture plan.

### Implemented Claude policy boundary (2026-11-03)

The integration disables model tools, MCP tool access, and user/project customizations using documented flags, but it is not an OS confidentiality sandbox. Organization-managed hooks and settings remain active. Current [CLI reference](https://code.claude.com/docs/en/cli-reference) documents that safe mode retains policy-configured hooks and restricted mode still loads managed settings. The [disableAllHooks reference](https://code.claude.com/docs/en/settings-reference#disableallhooks) and [hook hierarchy](https://code.claude.com/docs/en/hooks#disable-or-remove-hooks) confirm user-level options cannot turn managed hooks off. The parent product decision is to preserve organizational policy rather than bypass it, disclose its possible processing of meeting text in the explicit opt-in, and require trust in the installed official CLI and its policies. Unsupported tool/privacy flags fail closed. The CLI may use its own subscription or API-billed account; Lumen never extracts authentication tokens and does not promise subscription-only billing. No account-authenticated inference was run during development.

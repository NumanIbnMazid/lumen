# Personal AI connections, models and reasoning

In Settings → AI & summaries → Personal AI, choose your connection before its
model. API keys use the provider’s separate API billing. Installed Claude Code
uses its own sign-in and plan; authenticate in the official CLI yourself.
Lumen never reads another application's login tokens.

Settings changes continue saving when you open another view. Chat waits for
pending choices to save. If saving fails, use Retry saving settings in the banner
before closing Lumen; unsaved changes are kept only in memory.

Model suggestions were checked against official documentation on November 3,
2026. They do not guarantee access for your account. OpenAI and Anthropic offer
**Refresh models**, an authenticated catalog lookup with no inference or meeting
content. Catalogs are kept only in the current view and cleared when the key,
workspace or connection changes. A listed model may lack text/JSON support or
remaining quota. Unknown models can be entered manually; use Provider default
when Lumen has no verified effort capabilities for that exact model.

The current suggestions include `gpt-6-astra` and `gpt-6.1-sol`, and
`claude-opus-5-5`. Their explicit effort choices are low, medium, high, xhigh and
max. API Max is not Codex Ultra. Higher effort can take longer and consume more
quota. Lumen does not silently switch provider or lower your chosen effort.
Suggested reasoning models have a larger bounded output allowance that includes
thinking tokens, with a five-minute timeout. Older saved GPT-5, GPT-5 mini and
GPT-5 nano connections retain their previous low-effort requests until changed.
The picker labels this as Previous setting (low); choosing Provider default
explicitly lets the provider choose.

Claude Code accepts a requested model and effort only when the official binary
supports the required flags. Empty model and Provider default preserve the
CLI's defaults. Organization policies may affect the effective choice; the UI
shows requested values, not a claim of measured effective execution. Lumen
preserves its no-tools, no-session-persistence and safe/restricted controls.
Organization-managed policies still apply and may process the text.

Codex app-server does not yet have a verified tool-free profile in Lumen.
ChatGPT plan-usage OAuth is a separate preview integration requiring its own
registration, secure token lifecycle and review. Neither is exposed as a working
connection. Export a transcript for a user-controlled handoff if needed.

Sources:

- [OpenAI Astra model](https://developers.openai.com/api/docs/models/gpt-6-astra)
- [OpenAI reasoning](https://developers.openai.com/api/docs/guides/reasoning)
- [Claude effort](https://platform.claude.com/docs/en/build-with-claude/effort)
- [Claude model listing](https://platform.claude.com/docs/en/api/models/list)
- [Claude Code model configuration](https://code.claude.com/docs/en/model-config)
- [Claude Code integration terms](https://code.claude.com/docs/en/legal-and-compliance)
- [OpenAI plan usage preview](https://developers.openai.com/siwc/token-sharing-open-source)

## General chat and recording context

Open **AI chat** in the sidebar. **No meetings** is selected initially: only your
messages and replies in that view are sent. Choose a recording explicitly before
the first message to use its transcript and the existing meeting evidence checks.
For a live recording, use its own Assistant instead. Context is fixed after the
first successful turn; **New chat** clears the conversation and returns to no
meetings. Nothing in this view is saved as a chat history, and leaving clears it.

The connection, requested model and effort appear above the composer. Change them
in AI settings. “Configured” means local settings are present, not that a provider
has confirmed access. **Stop response** discards the reply; an API call already
sent may run until its timeout and still be charged. Lumen waits for that call to
finish before accepting another standalone request. Stopping a recording chat
also prevents any subsequent evidence-audit or repair request. Claude subprocesses are
cancelled through their existing owned-process cleanup. No real credentials or
inference were used to verify this feature.

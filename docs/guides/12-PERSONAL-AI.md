# Personal AI connections, models and reasoning

In Settings → AI & summaries → Personal AI, choose your connection before its
model. Choose **ChatGPT plan · own sign-in** for eligible ChatGPT plan usage, or
**OpenAI · API key** for separately billed API access. Installed Claude Code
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

## Connect ChatGPT

1. Choose **ChatGPT plan · own sign-in**, then **Continue with ChatGPT**.
2. Complete sign-in and review plan-usage permission in your own browser. No
   meeting text is sent during sign-in. **Cancel sign-in** stops a pending attempt.
3. Back in Lumen, select **Refresh account models**. Choose a model returned for
   this account, then Provider default or one of its supported effort choices.
4. Open **AI chat** for a general question, choose a recording explicitly for
   meeting context, or generate a recap from a finished recording.

This uses OpenAI's open-source Sign in with ChatGPT preview, not a copied Codex
session. Your ChatGPT plan, app limits and credits apply. Signing in without
plan-usage permission is shown separately from a complete connection. Model
availability and quota can change; Lumen checks the account catalog before a
request and never silently substitutes another model or API key. A saved model
selection alone does not establish access. Max is not Codex Ultra.

Use **Add another account** to create another connection. Select it in
**ChatGPT account**, then refresh its models. Account changes invalidate the
previous catalog and stop in-flight responses; a stale chat request is refused
before text is sent to a different account. A conversation is cleared when its
account changes. **Sign out** removes local tokens and attempts remote
revocation. A notice explains when remote revocation or cleanup could not be
confirmed. The app registration remains available for reconnecting.

Tokens stay in the native protected credential store, separate from API-key
settings, synced preferences and backups. macOS and Windows are supported by
that store. On a device without a supported protected store, the UI clearly
marks ChatGPT plan sign-in unavailable; it does not fall back to plaintext tokens.
Unlock your system credential store if access is denied. If a token refresh is
interrupted, reconnect rather than reusing a possibly rotated token.

The preview has no audio or transcription entitlement. It uses streaming
Responses with storage disabled and only accepts a completed response. Stopping
closes the local connection and discards partial text; it cannot guarantee the
server stopped work or consumed no quota. The preview does not accept an output
token cap, so local time and size bounds are not a spending limit.

Codex app-server is still not offered as an installed connection: Lumen does
not yet have a verified tool-free profile for it. Export a transcript for a
user-controlled handoff if needed.

Verification covers synthetic native protocol and UI fixtures. Actual account
eligibility, system credential prompts, sign-in and plan inference require a
user-controlled check; automated tests do not establish access for an account.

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

## A recap completed with an omission notice

A warning that a point was left out is different from a failed AI connection.
Lumen requires each factual point to have a valid timestamp reference within
that recording. It asks the model for one repair; if a point still has a missing
or invalid reference, it omits that point and keeps the usable recap. This does
not prove that the omitted statement was false. The transcript and audio are
unchanged. Review the relevant transcript or generate another version if the
missing section matters; a new generation uses your provider quota.

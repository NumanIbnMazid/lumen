# Providers and existing subscriptions

## Speech

| Feature | Personal provider choices |
| --- | --- |
| Live captions | Speechmatics, Soniox, ElevenLabs |
| Batch re-transcription | Speechmatics |
| Local speaker matching | On-device models; review matches and corrections |

Enter keys in Settings → Transcription. Choose the live provider separately from batch processing. Speechmatics region must match the account. Keys are local-only settings and are excluded from backup and synchronized preferences. They are currently permission-protected local values, not universally stored in an operating-system keychain.

AssemblyAI and Muse live transcription are implemented through the optional managed relay. They are not direct personal speech choices merely because those vendors offer APIs.

## Summaries and meeting chat

Settings → AI & summaries selects the provider used by summaries and assistant chat:

- **AssemblyAI Gateway:** your AssemblyAI API key, region and model.
- **OpenAI API:** your separately billed API key and model.
- **Anthropic API:** your API key and model; workspace settings may depend on the key.
- **ChatGPT plan:** an eligible plan connected through **Continue with ChatGPT**. It uses the plan's app limits and is separate from an OpenAI API key.
- **Claude Code:** an installed, unmodified CLI, authenticated by you through the vendor. Explicitly enable meeting-text sharing. Lumen requires supported restricted, model-tools-disabled execution controls and refuses an unsupported CLI instead of weakening them. Organization-managed hooks and policy may still process the text; enable this only for an installation and policy you trust.

Model availability and quotas depend on the vendor and your account. Lumen does not silently switch providers after an error. Your chosen service receives meeting text; its retention and account policies apply.

## ChatGPT, Codex, Claude Desktop and other assistants

A chat subscription is not an API key. Do not paste browser cookies, session credentials or CLI authentication files into Lumen.

For a user-controlled session, open a recording's Export menu and choose **Assistant handoff — ChatGPT / Codex / Claude**. Review the JSON file before giving it to your assistant. It contains a task and transcript text with speaker display names; exporting does not send it anywhere. Choose the provider, account and permissions in that assistant yourself.

Claude Code is distinct from Claude Desktop. Lumen's automated CLI integration uses Claude Code's documented noninteractive controls and its own authentication; it does not call Claude Desktop or extract tokens. Whether the CLI uses subscription allowances or API billing depends on your vendor login and plan.

Codex supports user sign-in, but a read-only agent sandbox still allows reading files. Lumen therefore offers a deliberate handoff rather than silently running an unrestricted local coding agent over meeting text. The ChatGPT plan connection above has its own sign-in and doesn't copy Codex tokens.

Official references: [Claude Code CLI](https://code.claude.com/docs/en/cli-reference), [Claude Code legal terms](https://code.claude.com/docs/en/legal-and-compliance), [Codex authentication](https://learn.chatgpt.com/docs/auth), and [OpenAI open-source sign-in](https://developers.openai.com/siwc/token-sharing-open-source).

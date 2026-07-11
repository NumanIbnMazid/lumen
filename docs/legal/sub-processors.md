# Sub-processors

_Last updated: 2026-07-12. Keep current; notify customers of changes._

We use the following sub-processors to provide the Service. Speech-to-text
vendors are selected per managed routing policy (LUM-0043); not every vendor is
active for every account, but any of them may process meeting audio when routed.

| Sub-processor | Purpose | Data processed |
| --- | --- | --- |
| Speechmatics | Speech-to-text (live + batch) | Meeting audio |
| Soniox | Speech-to-text (live, via our audio relay) | Meeting audio |
| ElevenLabs (Scribe) | Speech-to-text (live + batch) | Meeting audio |
| AssemblyAI (LLM Gateway) | Summaries + AI assistant | Transcript text / prompts |
| Supabase | Auth + control-plane database (accounts, billing refs, usage, config) | Account + usage metadata |
| Turso (libSQL) | Cloud sync of the label graph (speaker corrections + named-speaker labels) and usage; **not** transcripts or audio | Speaker labels, correction metadata, usage counts |
| Paddle | Merchant of Record / payments | Billing identity, payment data |
| [Hosting provider] | Application hosting | All of the above in transit |

Notes:

- **Meeting transcripts and audio stay on the user's device** by default. STT
  vendors process audio transiently to return a transcript; we do not persist
  audio or transcripts in the cloud control plane.
- **Voiceprints are special-category (biometric) data (GDPR Art. 9).** They are
  stored **locally only** by default. Optional cross-device sync uses
  **end-to-end encryption** (client-held key; zero-knowledge escrow) and is
  **opt-in with explicit consent**, pending legal sign-off (LUM-0076/0077) before
  any biometric data leaves the device.
- Vendor API keys are held only in our backend; clients never receive them. Live
  STT uses short-lived per-session tokens or a ticket-authenticated relay.
- We will provide reasonable advance notice of new sub-processors so customers
  with a DPA may object.

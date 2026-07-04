# Sub-processors

_Last updated: [DATE]. Template — keep current; notify customers of changes._

We use the following sub-processors to provide the Service:

| Sub-processor | Purpose | Data processed |
| --- | --- | --- |
| Speechmatics | Speech-to-text (live + batch) | Meeting audio |
| AssemblyAI (LLM Gateway) | Summaries + AI assistant | Transcript text / prompts |
| Supabase | Auth + control-plane database (accounts, billing refs, usage, config) | Account + usage metadata |
| Turso (libSQL) | Meeting/transcript sync (if enabled) | Customer Content metadata/transcripts |
| Paddle | Merchant of Record / payments | Billing identity, payment data |
| [Hosting provider] | Application hosting | All of the above in transit |

Notes:

- Vendor API keys are held only in our backend; clients never receive them.
- We will provide reasonable advance notice of new sub-processors so customers
  with a DPA may object.

# Privacy Policy

_Last updated: [DATE]. Template — review with counsel before publishing._

## What we collect

- **Account data**: email, authentication identifiers, profile fields you provide.
- **Billing data**: handled by Paddle (Merchant of Record); we store a
  subscription reference, plan, and status — not full card details.
- **Usage metering**: counts and costs of transcription minutes and AI credits
  (not the content of your meetings).
- **Customer Content**: your recordings, transcripts, and summaries. By default
  these are stored locally on your device; cloud sync (if enabled by your plan)
  stores metadata/transcripts in our infrastructure.
- **Device data**: a device fingerprint used to prevent trial abuse.

## How we use it

- To provide transcription, summarisation, and AI features.
- To meter and bill usage, enforce plan limits, and prevent abuse.
- To provide support and improve the Service.

We do **not** sell your personal data.

## Processing of meeting content

To transcribe and summarise, we send audio and/or transcript text to our speech
and language sub-processors (see `sub-processors.md`). Live transcription uses
short-lived, per-session credentials; batch and AI requests are proxied through
our backend.

## Legal bases (GDPR)

Performance of contract (providing the Service), legitimate interests (security,
abuse prevention), and consent where required (e.g. certain cookies).

## Data retention

We retain account and billing records as required for legal/accounting purposes.
Customer Content is retained until you delete it or close your account.

## Your rights

You may request access, export, correction, or deletion of your personal data.
Account deletion cascades your control-plane records and triggers deletion
requests to sub-processors. Contact [privacy@your-domain].

## Security

Vendor API keys and signing keys are held only in our backend secret store and
are never sent to clients. Entitlements delivered to devices are cryptographically
signed. See the security baseline in `docs/phase3/01-SECURITY-THREAT-MODEL.md`.

## International transfers

Sub-processors may process data outside your country; we rely on appropriate
safeguards (e.g. SCCs) where applicable.

## Contact

[privacy@your-domain] · [Company legal name and address]

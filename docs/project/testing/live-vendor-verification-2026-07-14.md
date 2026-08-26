# Live-vendor verification — sanitized historical record

The original notes were removed under LUM-0186 because they contained
private-runtime provenance and measurements that could not be reproduced from
registered labelled fixtures.

No historical live acceptance claim survives this sanitization. Speechmatics,
Soniox, and ElevenLabs must each be rerun through managed and direct/BYOK routes
using the pinned matrix in
`docs/project/testing/core-feature-hardening-handoff.md`.

For each run, retain only the immutable build SHA, public fixture identifier and
hash, route and policy version, scorer version, aggregate metrics, typed
degradation signals, and pass/fail result. Do not retain account identifiers,
application session identifiers, credentials, private audio/transcript
content, participant identities, or local data paths.

# Security Policy

## Supported versions

| Version | Supported |
|---------|-----------|
| latest  | Yes       |

## Reporting a vulnerability

**Do not open a public GitHub issue for security vulnerabilities.**

Email: security@lumen.app (or the maintainer directly).

Include:
- Description of the vulnerability
- Steps to reproduce
- Affected versions
- Suggested fix if you have one

You will receive a response within 72 hours. Critical issues are patched and released within 7 days.

## Security model

See `docs/03-ARCHITECTURE.md` §12 for the full security model. Key points:

- All recordings are AES-256 encrypted at rest (SQLCipher + file encryption).
- API keys live exclusively in the OS keychain — never in source, config files, or environment variables.
- The Python sidecar binds to 127.0.0.1 only, with a per-launch auth token.
- Zero telemetry by default; opt-in only.

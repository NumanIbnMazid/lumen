# LUM-0346: Resolve remaining native dependency advisories

**Status:** Todo
**Issue:** #562
**Created:** 2026-11-03
**Updated:** 2026-11-04
**Owner:** Numan Ibn Mazid
**Track:** cloud-platform
**Priority:** P1
**Type:** bug
**Related:** LUM-0345 / #560 / PR #561

## Problem

The LUM-0345 audit reduced native vulnerability instances from 26 to 8. All eight retained findings are in libsql's legacy h2/rustls/rustls-webpki chain; the latest examined libsql release still uses that chain. No advisory is suppressed. A glib unsoundness warning and ten unmaintained-package warnings also remain. Managed remote sync uses this TLS boundary; personal builds prohibit managed service configuration.

## Audit inventory

The integrated 2026-11-03 scan retains these eight vulnerability instances:

| Advisory | Resolved package | Boundary |
| --- | --- | --- |
| [RUSTSEC-2026-0258](https://rustsec.org/advisories/RUSTSEC-2026-0258.html) | h2 0.3.27 | libsql resolves HTTP2 code; its normal connector selects HTTP1, so an affected stream was not demonstrated |
| [RUSTSEC-2026-0346](https://rustsec.org/advisories/RUSTSEC-2026-0346.html) | rustls 0.22.4 | Session debug disclosure; no direct application logging of that value found |
| [RUSTSEC-2026-0349](https://rustsec.org/advisories/RUSTSEC-2026-0349.html) | rustls 0.22.4 | Post-quantum downgrade; selected features do not enable hybrid post-quantum exchange |
| [RUSTSEC-2026-0104](https://rustsec.org/advisories/RUSTSEC-2026-0104.html) | rustls-webpki 0.102.8 | CRL parsing panic |
| [RUSTSEC-2026-0098](https://rustsec.org/advisories/RUSTSEC-2026-0098.html) | rustls-webpki 0.102.8 | URI name constraints |
| [RUSTSEC-2026-0099](https://rustsec.org/advisories/RUSTSEC-2026-0099.html) | rustls-webpki 0.102.8 | Wildcard name constraints |
| [RUSTSEC-2026-0049](https://rustsec.org/advisories/RUSTSEC-2026-0049.html) | rustls-webpki 0.102.8 | CRL distribution-point checks |
| [RUSTSEC-2026-0382](https://rustsec.org/advisories/RUSTSEC-2026-0382.html) | rustls-webpki 0.102.8 | Distrusted intermediate acceptance |

The last five are in the remote managed-sync TLS boundary. The connector uses native operating-system roots; no custom CRL setup was found. Neither those observations nor personal-build isolation suppresses or resolves the findings. The latest inspected libsql 0.10.0 still uses the legacy transport; LUM-0345 retains 0.9.30 to avoid changing the database engine without a security benefit.

## Scope

### In scope

Find a supported patched libsql transport or a separately tested replacement for the managed remote connection. Assess glib/framework updates independently. Preserve the local SQLite library, transcript encryption, account isolation and existing sync semantics.

### Out of scope

Blanket advisory suppression, certificate-verification bypasses, changing the local database engine solely to change an audit count, and claims that unproven exploit prerequisites make an advisory disappear.

## Implementation plan

Inspect Cargo.lock, apps/desktop/src-tauri/Cargo.toml and src/sync/turso.rs. Verify upstream releases and actual enabled features. Develop the smallest supported transport update with synthetic authentication/TLS/sync regressions, independent security review and rollback evidence.

## Acceptance criteria

- Remaining native vulnerability findings are patched or removed through supported dependencies.
- TLS verification, tenant isolation and local data preservation stay intact.
- Native audit output, warnings, Windows/Linux gaps and any residual findings are reported accurately.

## Verification

Run cargo-audit on root Cargo.lock without suppressions, strict Clippy, native tests, pnpm verify, platform checks where affected, and ticket/rules/privacy guards.

## Risks / edge cases

An unused protocol feature is not proof the entire TLS boundary is safe. The normal libsql connector uses HTTP1/native roots; certificate-validation code is still security-relevant. No working exploit was reproduced in LUM-0345.

## Work record

2026-11-03: Follow-up from the open-source audit. Select official upstream research and independent security review when implementation begins; no implementation or release verification is claimed here.

2026-11-04: Independent audits for native credential storage and ChatGPT plan support corroborate the same eight inherited vulnerability instances and eleven warnings. The native backend feature changes did not introduce vulnerable package versions; ChatGPT JWT dependencies added no advisory findings. LUM-0356 / #583 was consolidated here to avoid a second implementation queue. No advisory was suppressed.

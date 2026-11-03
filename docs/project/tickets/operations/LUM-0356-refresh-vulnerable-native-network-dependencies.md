# LUM-0356: Refresh vulnerable native network dependencies

**Status:** Deferred
**Issue:** #583
**Created:** 2026-11-04
**Updated:** 2026-11-04
**Owner:** Numan Ibn Mazid
**Track:** operations
**Priority:** P1
**Type:** chore
**Related:** LUM-0349 / #566; LUM-0350 / #567

## Disposition
This audit follow-up duplicates the already tracked LUM-0346 / #562. Keep implementation and security decisions in that ticket; reopen this record only if a distinct dependency boundary is identified. The newer audit corroborates the same eight findings and does not establish additional exposure.

## Problem
Native dependency audits report eight existing vulnerabilities in h2 0.3.27, rustls 0.22.4 and rustls-webpki 0.102.8. The credential backend change did not introduce these versions, but a passing application test suite does not resolve this security debt.

## Scope
Trace vulnerable versions to their direct dependencies, update to compatible maintained releases, audit remaining warnings and document genuine upstream blocks. Do not suppress advisories or weaken TLS validation to make the audit pass.

## Plan
1. Inspect Cargo.lock and reverse dependency trees for each advisory package.
2. Choose the smallest supported direct-dependency upgrades and record maintenance, license and compatibility checks.
3. Test vendor HTTP/streaming, cancellation, TLS and feature-enabled/disabled native builds with synthetic services.
4. Independently review the dependency changes and rerun cargo audit plus repository gates.

## Acceptance
- The eight reported vulnerabilities are removed, or a specific unresolved upstream dependency is recorded with an actionable mitigation and owner.
- Certificate/hostname verification and redirect/token forwarding boundaries remain enforced.
- Dependency audit results and remaining warnings are reported accurately.

## Verification
Cargo audit, dependency feature/reverse-tree evidence, focused protocol regression tests, production builds, pnpm verify and ticket/rules/privacy checks. No real credentials or paid requests.

## Evidence and selected capabilities
2026-11-04: Credential and ChatGPT dependency audits independently reported RUSTSEC-2026-0258, RUSTSEC-2026-0346, RUSTSEC-2026-0349, RUSTSEC-2026-0104, RUSTSEC-2026-0098, RUSTSEC-2026-0099, RUSTSEC-2026-0049 and RUSTSEC-2026-0382. Eleven existing maintenance/unsoundness warnings also require triage. Select dependency research and independent security review before implementation. This ticket records follow-up work, not a passing audit.

## Rollout
Ship upgrades through a separate reviewed PR with green CI; keep the previous lockfile available through git. Do not claim open-source release readiness while unresolved findings are unassessed.

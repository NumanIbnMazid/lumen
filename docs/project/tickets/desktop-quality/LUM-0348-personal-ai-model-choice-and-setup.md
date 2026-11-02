# LUM-0348: Personal AI model choice and simple setup

**Status:** In Progress
**Issue:** #565
**Created:** 2026-11-03
**Updated:** 2026-11-03
**Owner:** Numan Ibn Mazid
**Track:** desktop-quality
**Priority:** P1
**Type:** feature

## Problem
Personal users need direct AI chat with clear connections, available model choices and supported reasoning controls. Startup, optional service roles and documentation should be understandable without maintainer knowledge.

## Scope

### In scope
Research current official API and installed-assistant integrations, implement supported account/model/effort selection and direct chat improvements, simplify personal startup with explicit optional service entrypoints, add in-app help and contributor documentation, audit and verify the changed user journeys.

### Out of scope

Unsupported subscription token extraction, fake model access, private library testing, repository publication and automatic paid experiments are out of scope.

## Acceptance criteria
- Connection/model/effort controls reflect actual provider capabilities and fail clearly for unavailable models.
- Users can chat in Lumen through supported BYOK or officially supported installed-assistant connections.
- Personal startup has a clear standard command and actionable prerequisite diagnostics; optional dashboard/API roles are explained.
- In-app guidance covers setup, credentials, model choice, billing and local/backup data boundaries.
- Focused tests, full verification, independent review and light/dark browser QA pass; native isolated testing is attempted when feasible and its limits reported.

## Verification
Synthetic fixtures and mocked provider contracts; pnpm verify; ticket/rules/privacy checks; safe browser/native tests. No personal content or credentials in evidence.

## Work record
2026-11-03: Owner explicitly requested unattended work and delegated routine product decisions, implementation and testing. Deep research, official OpenAI documentation, independent review and isolated desktop testing selected. Maximum four-hour supervised execution window, thirty work units, default USD25 recorded-cost ceiling; actual cost may be unmeasured. Publication remains a separate reviewed action.

## Implementation plan

1. Audit native text_provider.rs and assistant_cli.rs, Settings/provider controls, session and cross-meeting chat, and source startup scripts. Research official model/effort and subscription boundaries and comparable open-source apps.
2. Implement capability-aware native provider connections and model discovery/selection with validated effort options; preserve existing managed routing and sanitize errors.
3. Integrate direct chat model controls and in-app setup/help; preserve light/dark themes and saved settings.
4. Simplify package.json startup commands and add actionable prerequisite/service guidance in README and apps/website-docs.
5. Run focused contract tests, independent review, synthetic browser/native QA and full gates; ship through green CI PRs.

## Rollout and assumptions

User delegated product decisions and routine implementation/testing while unavailable. Do not expose invented models or reuse private login tokens. Official account/CLI mechanisms only. Existing user libraries and owner processes are preserved. Native test libraries are disposable and synthetic. Paid real-provider calls, credential entry and publication remain outside this run. Research is in research_notes/Lumen model choice and usability/.

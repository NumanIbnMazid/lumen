# LUM-0158 — Managed batch must not transcribe in the recap language

**Status:** In Progress
**Landed:** <pending>
**Track:** cloud-platform
**Priority:** P0
**Owner:** Unassigned
**Created:** 2026-07-29
**Updated:** 2026-07-30
**Issue:** #199
**Related:** LUM-0051, LUM-0043, LUM-0153, LUM-0151

## Problem

The managed batch path can confuse the requested recap output language with the
audio transcription language. When transcription is set to automatic
detection, the provider must receive an automatic-detection configuration,
independently of the language selected for the recap.

## User impact

The system can return a fluent but wrong-language transcript while the recap
appears correctly localized, hiding the routing error.

## Goals

- Separate ASR language, language detection, and recap output language.
- Keep managed and bring-your-own-provider paths behaviorally consistent.
- Surface detected language and routing decisions without storing user content.

## Non-goals

- Translating the transcript unless explicitly requested.
- Inferring transcription language from UI locale.
- Using private recordings as wire evidence.

## Implementation plan

1. Model transcription and recap language as separate typed settings.
2. Pass `auto` plus provider-specific identification configuration when
   automatic transcription language is selected.
3. Validate unsupported language/provider combinations before upload.
4. Add request-shape tests for explicit, auto, multilingual, and recap-language
   combinations on both submit paths.
5. Run isolated live vendor checks with public English, Bengali, and
   multilingual fixtures.

## Acceptance criteria

- [x] Unit tests distinguish transcription language from recap language.
- [x] Automatic mode emits provider language-identification configuration.
- [x] Explicit transcription language remains explicit.
- [ ] Managed and BYO paths produce equivalent routing for every supported
      combination.
- [ ] Public English/Bengali fixtures produce the expected transcript language
      while recap output follows its independent setting.
- [ ] Unsupported combinations fail clearly before processing.

## Verification

- batch-language request-shape tests
- isolated provider wire inspection without transcript logging
- FLEURS Bengali and LibriSpeech English fixtures
- dashboard and desktop language-setting workflow
- `pnpm privacy:check`

## Rollout and risks

Provider APIs represent automatic language detection differently. Keep the
normalized product contract independent of vendor payloads, redact request
credentials, and store only non-sensitive routing metadata in evidence.

## Notes

- **2026-07-30:** private live-run identifiers and transcript details were
  removed. The code change remains unmerged and must be retested at final head.

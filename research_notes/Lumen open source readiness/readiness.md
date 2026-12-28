# Lumen open source readiness and personal use

Observed 2026-11-03 (Asia/Dhaka), baseline commit `9b1c46b67ffe0536310dc1a7e4c1acf5b0d7adb4`. This is a repository-wide structural and product-entry audit, not a line-by-line security certification. Only this research artifact was written. No private application stores, environment secrets, credentials, running applications, paid vendor calls, repository visibility, or published history were changed.

## What prevents a new open-source user from succeeding?

### Takeaway

The project has substantial working desktop and service code, but its public-facing setup and release path describe incompatible products. The highest-value change is a coherent personal edition with optional services, followed by truthful setup and provider guidance.

### Cited Findings

- **P0 product blocker: published build configuration is managed-only.** Release CI sets `LUMEN_MANAGED_RELEASE=1` and embeds the control-plane URL, entitlement public key and Supabase configuration. Rust describes that flag as disabling BYOK. Settings hides user keys whenever a cloud URL or the managed flag is present unless signed entitlements allow BYOK. This is a genuine product policy, not a missing input field. Sources: [release workflow](../../.github/workflows/release.yml) lines 206–215; [Rust managed mode](../../apps/desktop/src-tauri/src/cloud/api_client.rs) lines 108–143; [Settings](../../apps/desktop/src/pages/Settings.tsx) lines 164–176.
- **P1 onboarding omits the personal setup.** The wizard has only welcome/cloud/ready steps, keeps an immutable settings draft, asks about Lumen account/trial, and sets the batch backend to Speechmatics regardless of prior choice when finishing. A local user can skip cloud but is never helped to choose a provider, enter a key, decide whether to auto-process, or configure backup. Sources: [FirstRunWizard](../../apps/desktop/src/components/FirstRunWizard.tsx) lines 17–22, 146–190, 224–230, 277–321, 419–459.
- **P1 contributor quick start is broken.** CONTRIBUTING refers to absent `docs/07-MAAGS.md` and `docs/10-CLAUDE_CODE_BRIEF.md`, and runs nonexistent `pnpm sidecar:install`. There is no sidecar app or docker-compose file in this checkout. The actual start script launches the native Rust/TypeScript app directly. Sources: [contributor guide](../../CONTRIBUTING.md) lines 5–14 and 34–36; [root scripts](../../package.json) lines 5–49; [actual launcher](../../scripts/start.sh) lines 2–17. File existence was checked directly.
- **P1 example environment setup is obsolete and confusing.** Its first instructions require a Docker Python sidecar; later text both describes Python/ECAPA inference and explains that Python is not distributed. It interleaves personal desktop, old Turso bootstrap, managed deployment, billing, and benchmark credentials. Sources: [.env.example](../../.env.example) lines 5–17, 19–89, 111–137; [actual launcher](../../scripts/start.sh) lines 2–17.
- **P1 public docs disagree with actual provider presentation.** README presents Speechmatics and AssemblyAI as the supported stack and its configuration table makes Speechmatics mandatory for captions. Settings already offers Soniox and ElevenLabs. The VitePress front page claims local Ollama and direct Claude/OpenAI/Gemini summaries and links `/quickstart`, but the docs app has no quickstart source page. Sources: [README](../../README.md) lines 3–9, 120–158; [Settings provider UI](../../apps/desktop/src/pages/Settings.tsx) lines 645–705; [docs home](../../apps/website-docs/index.md) lines 9–24. Treat the claimed summary integrations as unverified until the provider audit proves their real execution paths.
- **P1 credential wording must remain precise.** Vendor keys are currently plaintext fields in local `config.json`; the shared write helper restricts permissions. OS keyring is available for Supabase refresh tokens, not proof that every vendor key is in the keychain. New backup must never include this file or call local keys encrypted. Sources: [settings persistence](../../apps/desktop/src-tauri/src/ipc/settings.rs) lines 1031–1060; [Cargo keyring](../../apps/desktop/src-tauri/Cargo.toml) lines 57–58 and 99–103.
- **P1 desktop attack surface merits a focused follow-up.** Tauri permits the asset protocol across `$HOME/**` and CSP includes `unsafe-eval`; neither alone proves an exploit, but arbitrary CLI execution or external-content rendering must not expand these permissions. Source: [Tauri config](../../apps/desktop/src-tauri/tauri.conf.json) lines 29–38.
- **P2 release guidance is old.** Generated release prose still labels every release the first managed v1 with sandbox billing, and recommends recursively stripping macOS quarantine. Open-source installers need accurate personal/managed edition descriptions and normal OS signing/trust guidance. Source: [release prose](../../.github/workflows/release.yml) lines 255–294.

### Inferences

Recommended first-run journey: (1) choose personal use by default, with an explicit optional managed-account route only where configured; (2) choose transcription provider and supply the required key, or continue with recording only; (3) choose summary provider or a supported installed assistant, showing what leaves the device and whether it costs API usage; (4) optionally choose a backup destination, contents, encryption/recovery settings and automation; (5) show an honest readiness summary with links to unfinished setup. Do not make local recording wait for cloud enrollment.

Use Settings groups such as General, Transcription, AI, Storage & backup, and optional Account. Personal backup and managed multi-device sync must have separate labels/status. Provider choice needs independent live/batch capability information, configured/missing-key states, and specific errors. Recording-only is a valid state, not a configuration failure.

Preserve managed-account authentication, tenant isolation and quota enforcement; an explicit personal product route is safer than scattered entitlement bypasses. The backend must validate mode, provider and capabilities independently of UI visibility.

### Gaps

No native UI was operated and no new-user recording was performed. Existing managed/live provider and persistence behavior is being inspected by the parallel provider/storage research. No claim is made that every screen or supported platform works. Desktop theme interaction verification belongs to implementation gates.

## Which parts of the repository are real, optional, stale, or release-sensitive?

### Takeaway

All five app workspaces and eleven shared package workspaces were inventoried. The desktop is the personal product; the API, dashboard, landing account system and Supabase control-plane are optional managed-service components. Some shared packages are scaffolds and should be described honestly rather than expanded during this conversion.

### Cited Findings

| Area | Current role and evidence | Open-source disposition |
| --- | --- | --- |
| `apps/desktop` | Tauri/React UI; first-run gate, recording/library/speakers/settings/account routes. [App.tsx](../../apps/desktop/src/App.tsx):24–70; [Cargo](../../apps/desktop/src-tauri/Cargo.toml):10–83 | Primary personal distribution; onboarding/provider/storage changes and native regression gates. |
| `apps/api` | Hono server, signing, auth, database, provider routing and live relay. [server.ts](../../apps/api/src/server.ts):1–16, 18–78, 82–90 | Document as optional managed control-plane; do not require it for local use. |
| `apps/dashboard` | Admin users, plan, finance, config and vendor operations. [App.tsx](../../apps/dashboard/src/App.tsx):9–23, 57–70 | Optional operator UI; label it clearly so contributors do not mistake it for the personal client. |
| `apps/landing` | Website with login/account/checkout/legal routes. [App.tsx](../../apps/landing/src/App.tsx):1–17 | Separate open-source product information from managed billing offers. |
| `apps/website-docs` | VitePress app with a marketing home and deployment workflow. [index.md](../../apps/website-docs/index.md):1–26; [docs workflow](../../.github/workflows/docs.yml):20–44 | Add real quickstart/provider/data guides; remove unsupported claims and dead links. |
| `packages/core` | Domain entities, audio ports and conversation analytics. [index.ts](../../packages/core/src/index.ts):1–42 | Keep as reusable pure domain layer. |
| `packages/shared-contracts` | Shared managed-provider, entitlement, billing and configuration types. [index.ts](../../packages/shared-contracts/src/index.ts):1–6 | Keep; document the Rust mirror and personal capability contract separately. |
| `packages/ai-providers` | Capability adapters/registry/routing, oriented to server-owned credentials. [index.ts](../../packages/ai-providers/src/index.ts):1–19 | Avoid implying these TypeScript interfaces are already desktop direct adapters. |
| `packages/billing-core` | Pure pricing, quota and economics. [index.ts](../../packages/billing-core/src/index.ts):1–5 | Optional managed feature support; preserve tests. |
| `packages/pricing-presentation` | Shared pricing view models. [index.ts](../../packages/pricing-presentation/src/index.ts):1–19 | Optional managed website/dashboard dependency. |
| `packages/observability-core` | Metadata redaction and metrics primitives. [index.ts](../../packages/observability-core/src/index.ts):1–8 | Reuse redaction principles for new diagnostics; no transcript/key logging. |
| `packages/ui` | Shared visual tokens. [tokens.ts](../../packages/ui/src/tokens.ts):1–25 | Desktop current `--lumen-*` themes remain authoritative. |
| `packages/config` | Shared TypeScript configuration workspace. [manifest](../../packages/config/package.json); [tsconfig](../../packages/config/tsconfig.json) | Document accurately; no functional expansion needed. |
| `packages/exporters` | Empty module with planned export comment. [index.ts](../../packages/exporters/src/index.ts):1–3 | Mark scaffold; do not promise its PDF/DOCX/PPTX exports as implemented. |
| `packages/storage` | Empty module claiming SQLite responsibility. [index.ts](../../packages/storage/src/index.ts):1–4 | Mark scaffold; real desktop database lives in Rust. |
| `packages/i18n` | Empty module describing planned English/Bengali setup. [index.ts](../../packages/i18n/src/index.ts):1–3 | Mark scaffold; avoid a translated-product claim based on this package. |
| `supabase` | Account/billing/entitlement control-plane migrations; meeting sync separately uses Turso. [README](../../supabase/README.md):1–5, 23–39 | Optional self-host operator documentation; never required for personal SQLite. |
| `tests/e2e` | Playwright and launch-smoke scripts. [manifest](../../tests/e2e/package.json):4–10 | Distinguish browser design QA, headless native and real native evidence. |
| `fixtures` | Twenty LibriSpeech excerpts and two derived VoIP fixtures with manifests and attribution. [LibriSpeech attribution](../../fixtures/audio/librispeech/ATTRIBUTION.md); [VoIP attribution](../../fixtures/audio/harness-voip/ATTRIBUTION.md) | Retain provenance and separate CC BY 4.0 notices from app license. |
| `scripts`, `.github`, `.cargo`, `.config`, root manifests | Build, local parity, privacy/ticket checks, CI and release automation. [root manifest](../../package.json); [PR workflow](../../.github/workflows/pr.yml) | Keep gates; add publication-focused verification rather than weaken existing checks. |
| `docs`, `briefs`, `spikes` | Product/process history, specifications and experiments. [README documentation index](../../README.md):172–195 | Distinguish historical plans from current user instructions; audit historical data before publication. |
| `.rules`, `.plumbline`, tool entrypoints | Maintainer governance rather than end-user prerequisites. [rule index](../../.rules/README.md) | Explain contributor/maintainer responsibilities; do not force contributors to hold board admin rights. |

### Inferences

Ordered implementation units with narrow ownership:

1. **Personal mode and capabilities:** Rust provider routing, settings contract and first-run UI; preserve managed tests. Prove personal operation without maintainer services and managed fail-closed behavior.
2. **Provider and assistant UI:** provider forms, capability labels, readiness and explicit data sharing; meaningful interaction tests in both themes. Align with separately researched CLI restrictions.
3. **Personal data portability:** export/backup engine and Storage & backup panel; controlled by storage research, with SQLite and voiceprint safety as acceptance criteria.
4. **Contributor and distribution cleanup:** README, CONTRIBUTING, `.env.example`, LICENSE/third-party notice inventory, docs site and release edition configuration. A fresh clone must follow the instructions without sidecar or maintainer secrets.
5. **Publication review:** history/artifact/issue audit, exact dependency license inventory, verified security contact, binary signing/release checks. Keep private-source publication separate from code implementation.

### Gaps

This audit inventoried 1,831 tracked files by top-level scope but did not read all 1,831 individually. All app/package entrypoints were inspected; deep runtime paths belong to the other investigations. Full build, CI health, dependency vulnerability scanning and license traversal were not run in this read-only audit.

## What remains necessary before public distribution?

### Takeaway

The repository already declares AGPL-3.0-only, but distribution details and publication evidence are unfinished. The existing privacy check passed here; that must not be reported as proof that full history, remote workflow logs or every binary is safe to publish.

### Cited Findings

- Root LICENSE is a 13-line notice plus a URL and command to fetch the full text. Retain the stated license and embed its complete canonical text; include license metadata in manifests and an inventory of third-party notices. Source: [LICENSE](../../LICENSE):1–13. The GNU canonical pages timed out in this research, so no novel legal interpretation is asserted.
- Package manifests and the Rust package lack explicit license fields in their headers; they are all private workspaces rather than published package declarations. Sources: [root package](../../package.json); [desktop Cargo](../../apps/desktop/src-tauri/Cargo.toml):1–8; workspace manifests listed above. This is metadata incompleteness, not a claim that the root license does not apply.
- Production speaker embedding and segmentation downloads are pinned with SHA-256. Sources: [embedding](../../apps/desktop/src-tauri/src/speaker_engine/embedder.rs):34–44; [segmentation](../../apps/desktop/src-tauri/src/speaker_engine/segmentation.rs):40–50. The upstream WeSpeaker repository labels itself Apache-2.0, while pyannote segmentation 3.0 labels its model MIT and separately gates access to its hosted files. Sources: [WeSpeaker upstream](https://github.com/wenet-e2e/wespeaker); [pyannote model card](https://huggingface.co/pyannote/segmentation-3.0). A code license label does not by itself establish the exact redistribution terms of a converted third-party weight file; record provenance for the shipped/downloaded ONNX artifacts.
- The Silero helper uses a mutable `master` download and only minimum-size checking; its sole discovered caller is an evaluation function, so it should not be misreported as the production capture path. Sources: [VAD helper](../../apps/desktop/src-tauri/src/speaker_engine/vad.rs):28–35, 50–85; [evaluation caller](../../apps/desktop/src-tauri/src/speaker_engine/der_eval.rs):5154. Upstream describes Silero VAD as MIT. [Upstream](https://github.com/snakers4/silero-vad). Pinning and hashing this evaluation artifact is a bounded follow-up.
- `node scripts/check-repository-privacy.mjs` completed successfully in this checkout during this audit, outputting `repository-privacy: OK`. The checker scans selected document extensions in current tracked/untracked files (or one selected commit) and attribution in branch commit messages, not all historical blobs, secret formats, images, artifacts or GitHub issues. Source: [checker](../../scripts/check-repository-privacy.mjs):8–27, 225–255. A filename-only tracked inventory found `.env.example`, public-attributed audio fixtures, and no tracked `.env`, SQLite database, private-key or ONNX files. This is inventory evidence, not a secret scan.
- Publishing a private repository also exposes Actions history and logs, and GitHub recommends understanding visibility consequences first. Source: [GitHub visibility documentation](https://docs.github.com/en/repositories/managing-your-repositorys-settings-and-features/managing-repository-settings/setting-repository-visibility).
- SECURITY.md sends reports to `security@lumen.app`, but no evidence here verifies the address is controlled and monitored. Do not silently replace it with another unverified address. Source: [SECURITY.md](../../SECURITY.md):7–23. GitHub provides a private vulnerability reporting feature for public repositories that administrators can enable. [GitHub reporting documentation](https://docs.github.com/en/code-security/how-tos/report-and-fix-vulnerabilities/configure-vulnerability-reporting/configure-for-a-repository).
- Current authorship rules say the codebase is solely human-authored by its owner, while the contributor guide invites contributions. Before accepting outside human code, clarify how legitimate contributor attribution is preserved; the ban on tool signatures is a separate concern. Sources: [authorship rules](../../.rules/git-and-authorship.mdc):8–18; [CONTRIBUTING](../../CONTRIBUTING.md):17–26. This audit does not alter governance.

### Inferences

A professional release should carry complete license text, reproducible dependency/model provenance and notices, an honest platform support table, a tested fresh-clone path, clear personal versus managed installers, and a security-report route verified by the maintainer. Treat changes to repository visibility, existing history and remote historical artifacts as a final explicit publication operation with a reviewable inventory.

The most urgent security design issue for the new feature is preventing credentials from entering backup, CLI command-line arguments, logs or exported diagnostics. Existing local permission protection is valuable but must not be described as keychain storage or complete device encryption.

### Gaps

No generic secret-scanning tool, full-history scan, remote issue/log/artifact review, visual review of tracked images, dependency license/SBOM scan, security-email ownership verification, or signed installer test was performed. No secret was confirmed and no credential value was read or recorded. Exact third-party ONNX redistribution notices still require an artifact-specific review. Public distribution is not certified by this research.

# Lumen startup and development usability

Research date: 2026-11-03. Read-only review of the current `feat/lum-0348-model-choice-and-setup` workspace and primary external documentation. No app launch, paid vendor call, credential read, private-library access or source edit was performed. Recommendations below are proposed work, not implemented behavior.

## What should the standard start command launch?

### Takeaway

Make `pnpm start` the ordinary personal desktop entry point, with `pnpm dev` sharing that implementation. Keep managed services, docs and browser-only UI development explicitly selectable. The existing personal launcher supplies most of the needed security boundary; the larger problem is inconsistent entry points and stale documentation.

### Cited Findings

- Root `package.json:6` currently maps `dev` to `turbo dev`, while `desktop:personal` invokes a separate launcher. The workspace has distinct development processes for native desktop, API, dashboard and docs. Tauri already starts its own Vite frontend via `beforeDevCommand`; a desktop start command need not also orchestrate the API or dashboard. [Root commands](../../package.json#L6), [desktop scripts](../../apps/desktop/package.json#L7), [Tauri configuration](../../apps/desktop/src-tauri/tauri.conf.json#L7), [API scripts](../../apps/api/package.json#L10), [dashboard scripts](../../apps/dashboard/package.json#L7), [docs scripts](../../apps/website-docs/package.json#L7).
- `scripts/desktop-personal.mjs:5–24` strips managed-service and supported speech-vendor environment variables and sets personal build flags. Its command modes are `dev`, `build` and `frontend`; `apps/desktop/vite.config.ts:10` disables dotenv loading for personal builds. The Rust process additionally rejects managed replay variables and clears managed configuration before workers start. [Personal launcher](../../scripts/desktop-personal.mjs#L5), [Vite configuration](../../apps/desktop/vite.config.ts#L10), [native personal guard](../../apps/desktop/src-tauri/src/personal_mode.rs#L31).
- Legacy `scripts/start.sh` and `scripts/start.ps1` install dependencies without `--frozen-lockfile` when absent, then call the desktop package's ordinary `dev` command. They therefore do not use the personal launcher's environment filtering. The Windows `.cmd` wrapper also performs useful MSVC/clang setup and keeps Cargo output outside a potentially synced checkout; retain that platform setup when changing its destination command. [Unix launcher](../../scripts/start.sh), [PowerShell launcher](../../scripts/start.ps1), [Windows wrapper](../../scripts/start.cmd).
- README and current website quickstart agree on personal source startup without Python, Docker, `.env` or a Lumen account. By contrast, `docs/07-DEVELOPMENT.md:16–18,64–81` still asks for Python/uv, a nonexistent `sidecar:install` script, sidecar autostart, Ruff and `bench`; it presents itself as the first contributor document. `tauri:setup` is currently `tauri info`, not dependency installation. [Current README](../../README.md#L11), [current quickstart](../../apps/website-docs/quickstart.md#L3), [stale developer guide](../../docs/07-DEVELOPMENT.md#L9), [actual commands](../../package.json#L34).
- Tauri's official development guide explicitly uses `devUrl` and `beforeDevCommand` to bring up the frontend together with the native application. [Tauri development](https://v2.tauri.app/develop/).
- Screenpipe, a comparable Tauri recording application, documents separate browser mock, browser-with-live-engine and full native commands. It also describes a separate data directory and port for development beside an existing production process. These are useful separation patterns, not instructions to adopt its dependencies. [Screenpipe contribution guide, fast UI loop and concurrent development](https://raw.githubusercontent.com/screenpipe/screenpipe/main/CONTRIBUTING.md).
- Logseq documents browser and desktop loops separately, offers a single-command desktop convenience wrapper, and keeps local sync server setup in its own section. [Logseq development guide](https://raw.githubusercontent.com/logseq/logseq/master/docs/develop-logseq.md).
- AppFlowy recommends packaged downloads for ordinary users and source builds for development. Cap offers named desktop/web commands plus an application-selection setup step; its current guide describes a GPUI desktop, so it is an adjacent product example rather than a current Tauri implementation reference. [AppFlowy installation methods](https://docs.appflowy.io/docs/appflowy/install-appflowy/installation-methods), [Cap contributor guide](https://raw.githubusercontent.com/CapSoftware/Cap/main/CONTRIBUTING.md).

### Inferences

Prioritized implementation proposal:

1. **P0: unify defaults.** Add `start` and change root `dev` to the existing personal launcher. Preserve `desktop:personal` as a compatibility alias. Rename the current workspace-wide command to `dev:all`, documenting that it runs optional services. Add clear aliases such as `dev:ui`, `dev:docs`, `dev:dashboard` and `dev:managed-desktop`; retain `dev:cloud` for the managed stack. Do not change `apps/desktop`'s own `dev:frontend` into an alias that recursively invokes Tauri.
2. **P0: align legacy wrappers.** Route Unix and PowerShell launchers through root `pnpm start`; keep Windows toolchain discovery and exit-code propagation. Either remove implicit dependency installation or make it a clearly documented frozen install. All ordinary start paths must apply the same personal configuration boundary.
3. **P0: update the actual onboarding documents together.** README, CONTRIBUTING, website quickstart, `docs/07-DEVELOPMENT.md`, and native runbook examples need one command vocabulary. Make source setup three explicit steps: prerequisites, `pnpm install --frozen-lockfile`, `pnpm start`. Document first build versus subsequent hot reload without inventing a time estimate. Explain Ctrl+C and report occupied ports instead of killing another process.
4. **P1: distinguish source use from distribution.** Keep source setup honest today; when signed installers are verified, put Download first for ordinary users. A developer startup improvement is not proof that release signing, updates or every OS capture path works.

Suggested focused acceptance tests: command routing/argument forwarding; invoking from another working directory; managed variables and dotenv excluded for every personal alias; managed entry points preserved; child spawn errors/nonzero exits/signals propagated; occupied port never causes another process to be killed; `dev:ui` does not start Cargo. Test injected process runners and temporary fixtures, not the owner's running app.

### Gaps

- No startup command was executed in this research, so actual first-build duration, process teardown and cross-platform launcher behavior remain unverified.
- Existing published installer trust and distribution availability were outside this task. Do not describe download installation as ready based on another project's pattern.

## What should setup, doctor and the in-app guide do?

### Takeaway

Add a small read-only doctor that explains missing prerequisites before a long build. Pair it with an offline in-app getting-started guide that links to existing settings rather than introducing another configuration store or forcing provider setup.

### Cited Findings

- Current version requirements are Node 20+, pnpm 9+ with package manager pinned to 9.15.0, and Rust 1.89 minimum. These are available in machine-readable manifests and should drive checks rather than duplicate constants spread across scripts. [Root engines and package manager](../../package.json#L61), [native manifest](../../apps/desktop/src-tauri/Cargo.toml#L1).
- Tauri requires platform-specific native dependencies. Its official guide permits Xcode Command Line Tools for macOS desktop development, requires C++ Build Tools/WebView2 for Windows, and lists distribution-specific WebKit/GTK dependencies for Linux. MSI building has an additional Windows feature requirement that is distinct from ordinary development. [Tauri prerequisites](https://v2.tauri.app/start/prerequisites/).
- Lumen's fresh-machine document concentrates on managed recovery and maintainer test tools. Its recovery section still uses the old Cloud & sync label and states audio cannot return, which does not describe the new opt-in personal audio backup path. It also explains why `cargo-nextest`, ffmpeg and full Git history matter for particular verification gates. These are not all prerequisites to merely opening the personal application. [Fresh-machine guide](../../docs/guides/12-FRESH-MACHINE-SETUP.md#L8), [personal data guide](../../apps/website-docs/data-and-backup.md), [contributor verification](../../CONTRIBUTING.md#L25).
- FirstRunWizard already distinguishes personal setup from configured managed service and supports an optional provider step. Settings has separate AI & summaries, Storage & backup and Help tabs. Help currently shows diagnostics and issue-reporting controls rather than task guidance; its copied report includes log paths and recent UI errors, so it must not be automatically sent by a new guide or doctor. [Wizard](../../apps/desktop/src/components/FirstRunWizard.tsx#L17), [settings tabs](../../apps/desktop/src/pages/Settings.tsx#L114), [diagnostic report](../../apps/desktop/src/components/HelpDiagnosticsPanel.tsx#L27).
- The website quickstart already covers recording-only use, OS permission prompts, microphone selection, manual export, AI setup and personal backup; these are a suitable small content source for an in-app guide. [First-recording instructions](../../apps/website-docs/quickstart.md#L22).

### Inferences

**P0 doctor scope:** implement `scripts/doctor.mjs`, exposed as `pnpm doctor`, using Node standard library and injected probes. It should report checks as pass, missing, warning or unknown; return nonzero when required startup prerequisites are missing. Bound child-process timeouts. Read versions and installation presence only; do not load `.env`, open the user's database, enumerate secrets or call vendors. Check Node/pnpm/Rust/Cargo, local Tauri CLI/dependencies, selected platform toolchain, and the intended development port. Show remediation links and exact supported commands. A version check is not a guarantee that native libraries link; Linux package discovery and Windows toolchain detection should say unknown when reliable detection is unavailable.

Separate optional `--verify` checks for nextest, formatting/lint components, test audio tooling and full Git history. No automatic `sudo`, toolchain installer, paid API probe, package-manager mutation, reset, cache deletion or process termination. `pnpm setup`, if desired, should explicitly mean a frozen workspace dependency install plus doctor, not a promise to install every OS prerequisite. The setup flow should work noninteractively and reveal exactly what it changes.

**P1 in-app guide scope:** add a compact Getting started section to Help, accessible after first run and usable offline. Five task cards are sufficient: recording only and audio permissions; live captions with vendor key; summaries/chat and model selection; transcript handoff to an existing assistant; personal backup and restore. Each should link directly to the relevant Settings tab and explain when data leaves the device. State that backup success means saved locally, and the storage client determines remote upload. Include a small troubleshooting map for missing key, wrong speech region, insufficient quota, permission denied and disconnected backup folder. Avoid a mandatory tour, new account, provider ranking, fake connectivity check or duplicate key form.

Ownership boundaries: doctor/start scripts and package aliases can be one unit; onboarding docs and Help guide another. Reuse existing routing in Settings (`settingsTabFromLocation`) rather than new route state. Update the native runbook whenever labels or paths change.

Suggested focused tests: doctor with missing binary, old version, invalid version output, timeout and unsupported OS; no secrets in output; fixture-based Windows and macOS branches; guide deep links to actual tabs; recording-only wording; managed state retains its own account instructions; keyboard navigation and daybreak/midnight loading/error/empty rendering. Do not treat mocked UI connectivity as provider validation.

### Gaps

- Host read-only probes succeeded: Node v22.23.2, pnpm 9.15.0, Rust 1.98.0, and `xcode-select -p` resolved an Xcode installation. These establish local tool presence only, not a fresh-machine build or permission grant. Command results were observed during this research; no Cargo compilation ran.
- A doctor cannot reliably certify macOS recording permissions, vendor billing availability or remote storage upload from tool versions. Those remain explicit user/native checks.

## Can native personal startup be tested safely in isolation now?

### Takeaway

The existing managed replay lane has documented isolation, but it cannot test a personal build as configured today. Before an unattended native personal smoke test, add and test a separate debug-only personal data-root mechanism; never bypass the current replay guard or redirect the process home directory as a workaround.

### Cited Findings

- `runtime_paths.rs:93–105` sends ordinary applications to their normal local library. A Rust test binary gets a temporary root, and a debug managed replay gets its explicit root only with the complete replay opt-in/data/token/user tuple. This does not provide a personal desktop smoke-test root. [Runtime paths](../../apps/desktop/src-tauri/src/runtime_paths.rs#L80).
- Both the JavaScript launcher and native personal startup reject managed replay/data-root variables before opening the normal library. The native runbook explicitly says personal browser QA uses synthetic bridge data and that managed replay uses a different build. Removing the rejection would weaken an existing boundary. [Launcher rejection](../../scripts/desktop-personal.mjs#L5), [native rejection](../../apps/desktop/src-tauri/src/personal_mode.rs#L31), [runbook personal lane](../../docs/guides/11-LIVE-DESKTOP-TESTING.md#L1981).
- The runbook's managed native procedure uses a fresh disposable root, approved test-account environment and registered WAV. The background variant is debug/replay-only and still activates once at launch; it requires an idle check and later PID-scoped controls and window-specific screenshots. A different monitor alone is not isolation. [Native launch](../../docs/guides/11-LIVE-DESKTOP-TESTING.md#L660), [background lane](../../docs/guides/11-LIVE-DESKTOP-TESTING.md#L1168), [surface rules](../../.plumbline/project/60-surface-testing.md).
- The runbook warns that `dev-cloud.sh` rewrites normal desktop/dashboard/landing environment files and must not be used to start a second isolated API alongside the owner's stack. Account isolation must be verified in addition to local directory isolation. [Independent replay API procedure](../../docs/guides/11-LIVE-DESKTOP-TESTING.md#L1204), [replay account boundary](../../docs/guides/11-LIVE-DESKTOP-TESTING.md#L1733).
- Comparable local applications explicitly support separate development storage: Screenpipe documents a separate root/port, and Cap documents its dedicated application data override. This supports adding a deliberate test root rather than depending on undocumented process-environment tricks. [Screenpipe concurrent development](https://raw.githubusercontent.com/screenpipe/screenpipe/main/CONTRIBUTING.md), [Cap storage override](https://raw.githubusercontent.com/CapSoftware/Cap/main/CONTRIBUTING.md).

### Inferences

**P0 before native personal QA:** add a separately named debug-only personal test-root opt-in, ideally a launcher mode that creates a new private temporary directory and passes a dedicated variable. Require personal build plus debug assertions, reject coexistence with managed replay, require an absolute fresh empty root, reject symlinks/normal-library overlap, and fail closed on malformed requests rather than falling back to the normal library. Release builds must reject any test-root request rather than silently opening real data under a mistaken isolation assumption. Apply the root consistently to database, keys, settings, audio, models and personal backup job state; review log and WebView storage paths separately because those may be OS-resolved. Keep external AI/CLI calls off and capture unstarted for an onboarding smoke test.

Test this storage contract with injected values and subprocess fixtures first: missing opt-in, wrong build mode, relative/missing/nonempty/symlink root, normal-root containment, both replay modes, valid isolation, and no real-library fallback. This is scoped test infrastructure, not a generic user-controlled live database relocation feature.

Then the first safe native smoke can cover first-run recording-only completion, Settings/Help navigation, configured model persistence using synthetic strings, backup configuration in disposable folders, and a restart proving local persistence. No microphone, system audio, provider request, account sign-in or assistant invocation is necessary. Native capture quality and real backup round trip remain separately named checks. Launch only after confirming a free frontend port and no conflicting owned instance; never stop another process. Observe the native runbook's focus/idle requirements and use PID/window-scoped tools.

For immediate progress, use the existing `desktop:personal frontend` browser design-QA lane on a free port. It can verify the new guide, provider/model controls, keyboard navigation and themes while the native isolation unit is developed. Report it as browser QA, not native IPC or persistence evidence.

### Gaps

- No native app, API stack or browser server was launched. No credentials, account membership, capture permission or currently occupied native port was inspected. Native lane feasibility is a code/runbook assessment, not execution evidence.
- Full isolation requires verifying every persistent storage consumer, including platform logs and WebView caches; the central root alone is insufficient evidence. The proposed unit should explicitly inventory these before claiming native personal isolation.

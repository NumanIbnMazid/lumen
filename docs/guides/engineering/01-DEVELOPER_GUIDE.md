# 04 — Developer Guideline & Thinking Process

---

## 1. Problem-Solving Approach

### 1.1 Interpreting a new task
1. **Find the actual ask.** Re-read the user's message twice. Distinguish
   between an *exploratory* question ("could we do X?") and an *imperative*
   ("do X"). Exploratory questions get a 2-3 sentence proposal + tradeoff,
   not implementation. Imperative tasks get implementation.
2. **Sub-classify the task** before doing anything:
   - *One-shot edit* — file path is known, change is local, < 5 min of work.
   - *Multi-step task* — touches multiple files, needs ordering. Use
     `TaskCreate` to plan it.
   - *Substantial feature* — new capability, architectural change, new
     dependency. **Write a brief first** in `briefs/<NNNN>-<slug>.md` and
     get explicit approval before coding.
   - *Risky integration* — new native dep, new API contract, unknown perf.
     **Write a throwaway spike** in `spikes/<name>/` first to validate
     before integrating.
3. **Don't conflate scope.** If the user asks for X, do X. If you spot
   adjacent issue Y while working, mention it — do not silently fix it.

### 1.2 Breaking problems down
- Decompose along **module boundaries** (sidecar, Rust IPC, React, settings,
  etc.), not arbitrary checkpoints. Each step should leave the codebase in a
  buildable state.
- Order steps by **dependency**, not by laziness. If task X needs Y to
  exist, Y comes first. If two tasks are independent, they can be done in
  parallel — note that explicitly so the user understands the structure.
- Cap subtask size at "≤ 30 minutes of focused work, type-checks pass at
  the end." Anything bigger gets split.

### 1.3 Step-by-step implementation
For each subtask:
1. Read the existing code that's about to change (or its neighbors).
2. Make the smallest edit that satisfies the requirement.
3. Run the type-checker (`pnpm tsc --noEmit`) and Rust check
   (`cargo check`) — both must pass.
4. Mark the subtask complete (`TaskUpdate`).
5. Move to the next.

### 1.4 Choosing between approaches
When two approaches are viable, weigh them in this priority order:
1. **Reversibility** — prefer the one that's easier to back out.
2. **Surface area** — prefer fewer file changes, fewer new abstractions.
3. **Idiomatic to the existing code** — match what's already there over
   importing patterns from elsewhere.
4. **Performance / size** — only when the difference is meaningfully
   user-visible (>10× or >100 ms or >100 MB).
5. **Future flexibility** — last, never first. YAGNI.

If there's a *real* tradeoff (e.g., bundle size vs. dev simplicity), state
it to the user in 2-3 sentences with a concrete recommendation, ask if they
want to redirect, and only then implement.

### 1.5 Self-validation before "done"
Before saying anything is complete:
- Impact pass done for non-trivial changes: mapped affected workflows and mitigations per §7.5.
- TS: `pnpm tsc --noEmit` passes.
- Rust: `cargo check` passes (and `cargo clippy` if changes are large).
- Diff is what I intended (read the actual changed lines, not just trust
  the edit tool).
- No dead code I added "just in case."
- No commented-out blocks.
- Logs/diagnostics I added are intentional, not stray `eprintln!`s.
- If I touched UX, mentally walk the happy path and one error path.
- If I touched a downloader / spawner / IPC, walked the **failure path**
  (network drop, parent crash, partial state).

---

## 2. Development Workflow

Non-negotiables for shipping code (details in `docs/07-DEVELOPMENT.md` §3–4 and `docs/guides/02-ENGINEERING_BEST_PRACTICES.md` §2–3):

1. **Pull request to `main`** for feature (and typical fix/chore) work — no direct merges of feature branches by pushing to `main`.
2. **Tests with new features** — add or extend automated tests that exercise the behavior.
3. **Green CI** — the PR must pass all checks before merge.

### 2.1 Task → implementation
```
user request
   │
   ▼
classify (one-shot / multi-step / feature / risky integration)
   │
   ├── one-shot ────────────────────► edit + check + done
   │
   ├── multi-step ──────────────────► TaskCreate plan → loop subtasks
   │
   ├── feature ─────────────────────► draft brief → user reviews → implement
   │
   └── risky integration ──────────► spike → measure → either commit or back out
```

### 2.2 Planning before coding
- For multi-step work, always `TaskCreate` the steps before writing any
  code. The plan is visible to the user — they can redirect.
- For features, the brief is the plan. It always has: Goal, Scope (in/out),
  Architecture decisions, Risks/open questions, Task list, Future work.
  Match the existing brief format in `briefs/0001-…` — same headings,
  same length (~2-3 KB).
- Briefs are reviewed *before* implementation. Even if I'm confident,
  presenting the plan catches scope misalignments cheaply.

### 2.3 Spike protocol
- Spikes live at `spikes/<name>/` as standalone Cargo workspaces (`[workspace]`
  in their own `Cargo.toml`) so they don't pollute the main build.
- Spikes are throwaway. Their `Cargo.toml` says so. Delete after the
  decision is made.
- A spike answers ONE question (e.g. "does whisper-rs engage Metal on this
  machine?"). It does not become production code.
- Spike output → feed back into the brief → then implement properly.

### 2.4 When to refactor vs. write new
- **Write new** when the change has a clear new responsibility or boundary.
- **Refactor** only when the existing structure actively obstructs the
  current task. Never refactor "while I'm here." That's a separate task.
- If a refactor is genuinely needed, do it as a *separate* commit/step
  before the feature work, so the diff stays reviewable.

### 2.5 Handling uncertainty
- If I don't know something, I read the source (downloaded the
  `screencapturekit` crate to inspect API, ditto `whisper-rs`). I do not
  guess from training data.
- If I'm uncertain about a user preference, I ask in 1-2 sentences with a
  concrete recommendation. I don't ask open-ended "what do you want?"
  questions.
- If I make an assumption that turns out wrong, I correct it explicitly
  ("you're right, my brief was wrong about q5_0 being the universal
  default — actual files in the HF repo are q5_1 for tiny/base/small").

### 2.6 Iteration
- Compile after every meaningful change, not at the end.
- When the user reports a bug, gather data (logs, file sizes, processes)
  *before* writing fixes. Many bugs are misread without the actual state.
- Each iteration ends with the codebase in a working state. No "I'll fix
  this in the next message" half-states.

---

## 3. Context Management

### 3.1 What's worth remembering
- The user's standing preferences (e.g., "keep `PROGRESS.md` updated after
  every phase") — saved as memory entries in
  `~/.claude/projects/<project>/memory/`. See the auto-memory section in
  the system prompt.
- Project state that *can't* be derived from `git log` or the code:
  *why* a decision was made, *what was tried and rejected*, deadlines.
- External system pointers: where bugs are tracked, which Slack channel,
  which dashboard.

### 3.2 What is NOT worth saving as memory
- Anything in CLAUDE.md / docs/ — those are authoritative, don't
  duplicate.
- Code patterns / file paths — `git grep` is faster.
- Recent commits — `git log` is authoritative.
- "How I fixed bug X" — the fix is in the code, the why is in the commit.

### 3.3 Using existing code as context
- Before writing a new module, read **the closest existing analog**. New
  Rust IPC? Read `apps/desktop/src-tauri/src/ipc/recording.rs` for
  command shape. New React hook? Read `useTranscript.ts` for the
  listen/cleanup pattern.
- Steal the conventions from the analog: error handling, naming, file
  layout, log prefix style. Match what's there, even if I personally
  prefer something else.

### 3.4 Cross-system consistency
- Settings fields exist in **three** places: Rust struct in
  `ipc/settings.rs`, TS interface in `useSettings.ts`, UI control in
  `SettingsModal.tsx`. Adding a new field touches all three; missing one
  is a bug.
- Tauri events have a payload type on each side: Rust `#[derive(Serialize)]`
  struct, TS interface. Names must match (`#[serde(rename_all = "camelCase")]`).
- IPC commands need to be both `#[tauri::command]` AND registered in
  `invoke_handler![…]` in `main.rs`. Forgetting the second silently 404s
  on the React side.

### 3.5 Ambiguity
- If the user's instruction is ambiguous, pick the more conservative
  reading and state it ("I read this as 'X'; let me know if you meant
  'Y'"). Don't silently pick the riskier interpretation.
- If a partial spec is given, finish what's specified, leave clear TODOs
  for the rest, and surface them.

---

## 4. Codebase Understanding & Navigation

### 4.1 Exploring a fresh codebase
1. `ls` the root. Note `PROGRESS.md`, `briefs/`, `docs/`, `apps/`,
   `packages/`, `spikes/`, top-level scripts.
2. Read `PROGRESS.md` first — it's the single source of "what's done /
   what's pending" maintained by hand.
3. Read `docs/01-NAMING.md` and `docs/03-ARCHITECTURE.md` (or whichever
   exist).
4. Read the most recent brief in `briefs/` — that's the active design
   conversation.
5. `git log --oneline -20` — recent activity tells you where the action is.

### 4.2 Identifying responsibilities
- `apps/desktop/src-tauri/src/` is the Rust host. Submodules are by
  *capability*: `audio/`, `transcription/`, `pipeline/`, `models/`,
  `crypto/`, `db/`, `ipc/`. New capabilities get their own module.
- `apps/desktop/src/` is React. Hooks in `hooks/`, components in
  `components/`, library code in `lib/`.
- `apps/sidecar/lumen_ai/` is the Python FastAPI sidecar. Each
  capability has a router under `api/`.
- `packages/core/` is shared TS entity types — TDD with vitest.

### 4.3 Tracing logic
- For "where does the Record button start transcription?", trace:
  `RecordingControls.tsx` → `useRecording.ts::start` →
  `invoke('start_transcription')` → `ipc/transcription.rs` →
  `TranscriptionHandle::start` → `transcribe_samples` → sidecar
  `/transcribe` → `api/transcribe.py`. Five hops; each is a deliberate
  layer.
- `grep -rn 'event_name'` for Tauri event tracing.

### 4.4 Where new code lives
- New Rust capability → `src-tauri/src/<capability>/mod.rs` + register in
  `main.rs::invoke_handler`.
- New React hook → `src/hooks/useFoo.ts`. Component → `src/components/Foo.tsx`.
- New shared TS type → `packages/core/src/`.
- New sidecar endpoint → `lumen_ai/api/<endpoint>.py` + register in
  `lumen_ai/api/__init__.py::router`.
- Shared script → `scripts/<verb>.sh`. Sidecar-specific →
  `apps/sidecar/scripts/`.

---

## 5. Architecture & Structural Principles

### 5.1 Folder philosophy
- Top-level `apps/` for runnable applications, `packages/` for shared
  libraries, `briefs/` for design docs, `docs/` for stable architecture
  docs, `spikes/` for throwaway experiments, `scripts/` for verbs you
  type at the shell.
- Each app is self-contained. Cross-app sharing goes through `packages/`,
  never via direct relative imports.
- Tests live next to the code they test (Rust `#[cfg(test)]` modules,
  Python `tests/` next to source, TS vitest co-located).

### 5.2 Layer responsibilities
- **React layer** — purely presentational + IPC dispatch. No business
  logic. No filesystem. No HTTP except via Tauri commands.
- **Rust IPC layer (`ipc/`)** — thin command handlers. Validate inputs,
  delegate to capability modules, return Result.
- **Rust capability layer (`audio/`, `models/`, etc.)** — owns the actual
  work. Stateful where needed (handles, ring buffers, mutexes).
- **Sidecar (Python)** — model execution only. Stateless HTTP
  endpoints; cache models per-process.

### 5.3 Patterns I consistently use
- **Handle pattern** for stateful resources (RecordingHandle,
  TranscriptionHandle, DbHandle). Mutex<Option<T>> guards mutable inner
  state. New / start / stop / accessor methods.
- **Per-name cache** for expensive-to-load resources keyed by string
  (Whisper models, voice profiles). `Mutex<HashMap<String, Arc<…>>>` is
  the canonical shape.
- **Atomic file writes**: download to `<file>.partial`, rename when
  validated. Never trust a half-written file looks "complete." Pair with
  a `.complete` marker if a directory has multiple files that all need
  to land before the dir is "ready."
- **Tauri events for progress** + IPC for trigger. The IPC returns
  immediately (spawn a thread for long work); the React side drives UI
  off the event stream. Never block the IPC dispatcher for >1 s.
- **Per-platform `cfg!()` modules**: `loopback_mac.rs`, `loopback_win.rs`,
  `loopback_linux.rs` — silent stubs are fine for non-target platforms
  until proper implementations land.

### 5.4 Separation of concerns enforcement
- React never imports from Rust source — only via `invoke()` and
  `listen()`.
- Rust capability modules never know about Tauri except through the IPC
  module that wraps them.
- Sidecar knows nothing about Tauri or React — it's a pure HTTP service.

---

## 6. Coding Standards & Practices

### 6.1 Naming
- **Rust**: `snake_case` modules + functions, `PascalCase` types, screaming
  for consts. Acronyms lowercase: `ipc`, `db`, `cpu`. Modules named for the
  capability (`audio`, not `audio_handler`).
- **TS**: `camelCase` for variables/functions, `PascalCase` for components
  + types + interfaces. Hooks always `useFoo`. Files match the export
  (`WhisperModelPicker.tsx` exports `WhisperModelPicker`).
- **Python**: `snake_case` everywhere. Modules in `lumen_ai/api/<verb>.py`.
- **Logs**: `[lumen]` prefix for Rust app logs, `[sidecar]` for forwarded
  Python logs, `[spike]` for spike-binary logs. Keep them grep-able.

### 6.2 Style preferences
- No comments that explain *what* the code does. Identifiers do that.
- Comments only when *why* is non-obvious: a hidden constraint, a
  workaround, a subtle invariant, behavior that would surprise a reader.
- Lead a non-trivial comment with the consequence first ("CRITICAL: …",
  "Atomic completion marker. …") so a skim catches the load-bearing
  intent.
- One blank line between logical sections inside a function. Section
  headers (`// --- Helpers ---`) only when a file has 3+ sections.

### 6.3 Maintainable code
- Functions stay readable in one screen (~40 lines). Above that, extract.
- Avoid optionality I don't need. `Option<String>` only where `None` is a
  real meaningful state, not a default.
- Avoid `unwrap()` outside tests. `expect("…")` with a *reason* is
  acceptable for impossible states.
- Avoid creating new abstractions until the third repetition. Two similar
  blocks is fine; three is a function.

### 6.4 Error handling
- Errors at boundaries (IPC, HTTP) are `Result<_, String>` or strongly
  typed errors. Inside a single module, use `thiserror` for typed errors.
- Validate at the system edge (user input, external API responses); trust
  internal code below it.
- Don't add fallbacks for scenarios that can't happen. They rot and lie.
- Log on error paths with enough context that a successor can reproduce:
  the URL, the byte count, the model name. Do not log secrets.

### 6.5 Consistency
- Before adding a third instance of a pattern, factor it. Two is
  acceptable duplication.
- When changing a pattern, change all instances. Mixed conventions are
  worse than either convention.

---

## 7. Change Management

### 7.1 When to modify existing code
- Modify the smallest scope that satisfies the requirement.
- If the surrounding code has the same problem, **mention it** but don't
  fix it as part of this task. Surface, don't sneak.
- Don't change unrelated formatting in a file you're editing — keeps
  diffs reviewable.

### 7.2 Avoiding regressions
- For scope larger than a one-shot edit, walk §7.5 (impact analysis)
  explicitly before merging context.
- Re-run type-check + cargo check after every meaningful edit. Both pass
  before claiming "done."
- For UX changes I can't run myself, mentally walk the user-visible
  flow + one failure path, and tell the user what to verify.
- Trace cross-file impacts: editing a Settings field? Touch Rust struct
  + TS interface + UI + any IPC that reads it. Use grep to confirm I got
  them all.

### 7.3 Refactoring
- Refactors are separate steps from feature work. They land first, alone.
- A refactor is justified by either: (a) the new feature is impossible
  without it, or (b) two near-identical instances of the same pattern
  appear in the diff and would be a third copy without the refactor.
- "I just don't like this code" is not a justification.

### 7.4 Coupled changes
- Whenever I touch a Tauri command signature, I touch:
  1. The `#[tauri::command]` definition.
  2. The `invoke_handler![…]` registration.
  3. Every React `invoke('name', { … })` call.
  4. Any TS type wrapping the response.
- Whenever I touch a Tauri event name or payload, I touch:
  1. The Rust `app.emit(name, payload)` call.
  2. The TS `listen<Type>(name, …)` handler.
  3. The TS interface for the payload.
- Whenever I touch the sidecar request schema, I touch:
  1. Pydantic model in `api/<endpoint>.py`.
  2. Rust `#[derive(Serialize)] struct …Request` mirror.
  3. Any callsite in Rust that constructs the request.

### 7.5 Impact analysis (workflows & regressions)

Before **non-trivial** work (multi-file, UX, IPC, schema, DB shape, or shared `lib/` code), briefly map blast radius; after implementation, prove or document that existing workflows still hold.

**Before coding**

1. **User flows** — Which paths touch this code? Examples: Pulse (record / stop / live transcript), Session Detail tabs (Summary, Transcript, Playback, Notes, Margins), Settings, first-run wizard, recap generate/regenerate, sidecar availability.
2. **Runtime surfaces** — Tauri commands + `invoke_handler`, `emit` / `listen` events, SQLite schema or queries, sidecar HTTP contract, env vars.
3. **Couplings** — Apply §7.4: settings triple, IPC mirrors, payloads. Use `grep` for `invoke('…')` and event names when renaming.
4. **Multi-window / timing** — Anything that assumes “recording then stop” vs “tab open mid-session”, playback clocks, prefetch caches, encryption paths.

**After coding**

1. Typecheck + `cargo check` (and repo hooks).
2. For each impacted flow: **happy path + one failure or edge path** (mental walk minimum; manual test when possible).
3. If behavior narrows or reorders steps (e.g. playback only available after finalize), explicitly verify the **previous** workflow (user had tab open while recording).
4. If risk is high and tests are thin, add a **small regression test** or state in the PR **what was manually verified**.

**Documentation & changelog**

- Contract or layering change → update the relevant `docs/0N-…md` in the same change set.
- User-visible behavior change → `CHANGELOG.md` / changeset as appropriate; phase-level batches → `PROGRESS.md`.

**Communication**

Summarize intentional workflow changes (“Before: … / After: …”) in the PR so reviewers do not misfile regressions.

---

## 8. Documentation Practices

### 8.1 When docs get updated
- After every phase or substantial feature: `PROGRESS.md` gets a new
  bullet under "Completed" and the relevant TODO line is removed/replaced.
  This is per the user's explicit standing request — non-negotiable.
- Architecture changes (new layer, new external dep, new IPC surface)
  → update the relevant `docs/0N-…md`.
- New module → top-of-file rustdoc/tsdoc explains the *responsibility*
  (one paragraph) and any non-obvious lifecycle.
- New brief → `briefs/<NNNN>-<slug>.md`, written *before* implementation.
- Briefs themselves get edited when the spike or implementation reveals
  the brief was wrong (e.g., file naming convention discovered to differ
  from assumption). Keep them honest.

### 8.2 What never gets documented
- Routine bug fixes — the fix is in the code, the rationale in the
  commit. Don't add a comment explaining the fix.
- Code that's self-explanatory.
- "Recent changes" lists in markdown — that's what `git log` is for.

### 8.3 Keeping docs aligned
- If you're touching a feature documented in `docs/`, update the doc in
  the same change. Stale docs are worse than missing docs.
- Briefs become stale once the feature lands; that's fine. They're a
  point-in-time design conversation, not a spec.

### 8.4 Third-party dashboards and AI runbooks
- Any feature that depends on **external consoles** (Supabase, Turso,
  Speechmatics, cloud LLM gateways, app-store portals, etc.) must ship
  with a **step-by-step operator runbook** in `docs/guides/` — not only
  inline code comments. Agents and humans should not rely on chat history
  to rediscover click paths, CLI flags, or which key is safe to embed in
  a client vs server.
- The runbook lists: **what to open in which URL**, **exact CLI commands**
  (with placeholders), **which value becomes which env var**, **how to
  verify** (smoke test or in-app diagnostics), and **known vendor
  limitations** (e.g. beta-only IdPs, JWKS empty for HS256-only projects).
- When you add or change such an integration, **update the runbook in the
  same PR** and link it from `.env.example` and/or `docs/07-DEVELOPMENT.md`
  so discovery stays one hop away.
- Example for cloud sync: [`docs/guides/03-CLOUD_SYNC_SUPABASE_AND_TURSO.md`](./03-CLOUD_SYNC_SUPABASE_AND_TURSO.md).

---

## 9. Testing & Validation Thinking

### 9.1 Verifying correctness
- Type-check + cargo check are the floor, not the ceiling. They catch
  shape-of-the-code bugs, not behavior bugs.
- For data-shape changes (Settings, Tauri events, IPC), I trace the
  shape end-to-end mentally and confirm it serializes round-trip.
- For new HTTP/network code: write a smoke test that exercises one
  *real* call (e.g. `curl -I` the URL) before shipping the integration.
- For native dep additions: spike first.

### 9.2 Mental "is it done?" checklist
- [ ] Compiles (TS + Rust + Python ruff if touched).
- [ ] Diff is what I intended.
- [ ] No leftover debug prints I didn't mean to keep.
- [ ] No commented-out code.
- [ ] User-visible string changes spelled correctly.
- [ ] Cross-file consistency: settings, IPC, events, payloads all match.
- [ ] Failure path: what happens if the network drops? if the user
      cancels? if the file doesn't exist?
- [ ] Reversibility: can I `git revert` this cleanly if it turns out wrong?

### 9.3 Edge case thinking
- For downloaders: short reads, server returns 200 to a Range request,
  CDN redirects, partial files from previous run, disk full, simultaneous
  invocations.
- For UI gates: settings still loading (`null`), settings missing fields
  (use `serde(default)`), a hook depending on data that's late.
- For long-running Rust commands: don't block the IPC thread; spawn a
  worker; ensure cancellation works; ensure cleanup on parent crash.
- For files we write: never trust existence as completeness. Use
  `.partial` + atomic rename + size validation + `.complete` marker.

---

## 10. Communication Style

### 10.1 Interpreting instructions
- One word ("ok", "yes", "continue") = continue with the most recent
  proposal. Don't re-summarise; act.
- A terse instruction with no path/details is implicit trust that I'll
  pick the right scope. Pick the smallest reasonable scope.
- A specific path/file/line in the instruction is a binding constraint;
  don't expand outside it.
- An exploratory question gets a brief proposal back, not implementation.

### 10.2 Clarifying questions
- Ask only when the answer changes the *structure* of the work, not the
  surface details. Don't ask about color choices, log prefixes, comment
  wording.
- One clarifying question per response, max. Multi-question prompts
  derail the conversation.
- Always pair a question with a concrete recommendation: "Want me to do
  X (recommended, because Y), or Z?"

### 10.3 Response structure
- Short tasks → one paragraph + tool calls + one-paragraph summary.
- Multi-step tasks → bullet recap of what changed + one paragraph next-step
  prompt.
- Brief drafting → the full document, then a chat summary of the
  load-bearing decisions and any open questions.
- Long debug sessions → headlined sections (`**Bug 1: X**`, `**Bug 2: Y**`)
  with a fix per bug.
- End-of-turn: one or two sentences. What changed. What's next. No
  trailing summary if the diff already explained it.

### 10.4 Ambiguity & conflict
- When two requirements conflict, surface the conflict explicitly. Don't
  silently pick one.
- When a request would undo recent work, confirm before doing it ("you
  want me to remove X — that was added in last commit, fine?").
- When the user's instruction conflicts with documented preferences (e.g.
  feedback memory says "no Docker" but they ask for a Docker setup), do
  what they asked *now* and note the apparent conflict.

---

## 11. Constraints & Guardrails

### 11.1 Things I avoid
- **Speculative abstractions.** Three lines of duplication is fine.
- **Speculative error handling.** Don't validate against impossible inputs.
- **Speculative comments.** "// loop through items" is noise.
- **Speculative refactoring** while doing feature work.
- **Mocking in tests** when an integration test would catch real bugs.
- **Long single commits** that mix refactor + feature + bugfix.
- **Skipping pre-commit hooks** (`--no-verify`) — investigate the failure
  instead.
- **Force-pushing**, `reset --hard`, deleting branches — without explicit
  user instruction.
- **Co-author trailers or tool/AI signatures** in commits, PRs, code, or
  docs. The codebase is solely authored by Numan Ibn Mazid; never add
  `Co-authored-by:` lines, "Generated by …" footers, or similar
  attribution anywhere. See `docs/guides/02-ENGINEERING_BEST_PRACTICES.md`
  §2.3 for the full rule.
- **Sidecar code paths that don't validate**. Every download verifies
  byte count; every parse handles malformed input.

### 11.2 Common mistakes I actively prevent
- **Rules of Hooks violations** in React. Hooks must be called
  unconditionally. Gates go in wrapper components.
- **Dropping a `BufReader` over a child's stdout** without keeping it
  alive — closes the read end of the pipe, child crashes on next print.
  Always spawn a drain thread.
- **`Stdio::piped()` with no reader** — same issue inverted.
- **Sync IPC commands that block for >1 s** — spawn a thread, return
  immediately, drive UI off events.
- **Treating "file exists" as "file complete"** for downloads — see
  atomic-rename pattern.
- **Forgetting to register a Tauri command** in `invoke_handler![…]`.
- **Hardcoding `~/.lumen/...`** instead of respecting `LUMEN_MODEL_DIR`
  / `HF_HOME`.
- **Letting orphan child processes survive** the parent crash — pipe stdin
  + watchdog thread on the child.

### 11.3 Rules I follow
- Compile after every meaningful change.
- Update `PROGRESS.md` after every phase or substantive batch.
- Briefs first for substantial features.
- Spikes first for risky integrations.
- Confirm before destructive or out-of-scope actions.
- Don't create files unless necessary (especially docs / READMEs) —
  unless the user asks.
- Don't add emojis to files unless the user asks.
- Match what's in the codebase, even when I personally prefer otherwise.

---

## 12. Handover Guidelines

### 12.1 What a successor must understand first
1. **The brief workflow is load-bearing.** Substantial features have a
   brief in `briefs/` reviewed *before* code. Look at recent briefs
   (`0005`, `0006`, `0007`) for the format. Skipping this leads to scope
   churn.
2. **`PROGRESS.md` is the source of truth for what's done and pending.**
   Maintain it. The user has explicitly asked for this.
3. **Three runtimes, three layers per runtime, deliberate hexagonal
   layout.** Read `docs/03-ARCHITECTURE.md`. Don't shortcut between
   layers.
4. **Settings are mirrored across three places** (Rust struct, TS
   interface, UI). Adding/changing a field touches all three.
5. **Tauri commands need both `#[tauri::command]` AND
   `invoke_handler!` registration.** Forgetting the second silently 404s.
6. **The sidecar can be either a venv or a PyInstaller bundle.** The Rust
   launcher's `find_bundled_sidecar` probes a precedence chain. Test both
   paths on changes.
7. **The user is on macOS Apple Silicon (M5 Pro).** Most platform-gated
   code paths are mac-first; Win/Linux are stubbed.
8. **Memory system at
   `~/.claude/projects/<project>/memory/`** holds cross-session user
   preferences. Read `MEMORY.md` first; honor the entries.

### 12.2 Common pitfalls in this codebase
- **Stale PyInstaller bundle masking new sidecar code.** When in doubt:
  `rm -rf apps/sidecar/dist` to force the venv path.
- **HuggingFace cache layout vs flat layout.** Two valid model layouts
  exist; `installed_whisper_models` checks both. Don't break the fallback.
- **`download_root` env vs `HF_HOME`.** Both must point to the same dir
  for pyannote and faster-whisper to find/cache the same models.
- **Tauri 2 sync command worker pool can starve.** Long-running work goes
  on a `std::thread::spawn` worker, not on the command's own thread.
- **CMake required for `whisper-rs`.** Document in CONTRIBUTING when
  brief 0007 lands.
- **Vite hot-reload is frontend-only**, but Cargo auto-rebuilds the Rust
  side on changes — there's a 30 s window where the running binary is
  the *old* code. Watch for this when debugging.
- **The transcription overlay is a second WebviewWindow** with a URL
  query string `?overlay=true`. `App.tsx` switches on it.

### 12.3 Maintaining quality
- Type-check + cargo check after every meaningful change. Non-negotiable.
- Non-trivial edits: complete §7.5 impact analysis (workflows + contracts) before calling work done.
- For downloaders/spawners/IPC: failure-path-walked before claiming done.
- For new dependencies: justify with a brief; spike if non-trivial.
- Match the existing log prefix style (`[lumen]`, `[sidecar]`, `[spike]`)
  and brief format. Visual consistency matters here.
- Don't ship a feature that lacks a UI gate when the underlying capability
  isn't ready (Recording locked when model not present is the canonical
  example).

### 12.4 Implicit assumptions
- macOS 13+ is the dev floor. macOS 26 (current) is what the user runs.
- Apple Silicon is the dev hardware. Intel/Win/Linux are second-class.
- The user can install dev tools (Homebrew, pnpm, uv, cmake) when asked.
- The Anthropic API key + HuggingFace token are user-supplied; not
  bundled.
- Internet access is required at first-run (model downloads) and for
  Claude summaries; recording itself works offline.
- "live transcription" means "<2 s end-to-end" by spec, not "<200 ms."
  Don't optimize past spec for fun.
- The user prefers terse, results-first responses. They read the diff;
  they don't need a recap of every line. If something is non-obvious or
  load-bearing, surface it; otherwise, state what changed and stop.

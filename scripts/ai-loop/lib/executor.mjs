// Executor seam for the loop. Claude is primary (the owner mainly uses Claude);
// Fugu-via-OpenClaw and Codex are side fallbacks. The COMMAND BUILDER is pure and
// unit-tested; the actual spawn is a thin, timeout-bounded, non-interactive wrapper.
import { spawnSync } from 'node:child_process';

export const EXECUTORS = ['claude', 'openclaw', 'codex'];
const DEFAULT_EXECUTOR = 'claude';
const DEFAULT_TIMEOUT_MS = 20 * 60 * 1000; // 20 min hard cap per turn

/**
 * Resolve which executor to use: --executor flag > LUMEN_LOOP_EXECUTOR env >
 * default 'claude'. Unknown values fall back to the default (never a surprise).
 */
export function resolveExecutor(env = {}, argv = []) {
  let flag = null;
  for (let i = 0; i < argv.length; i += 1) {
    if (argv[i] === '--executor') flag = argv[i + 1];
  }
  const raw = (flag ?? env.LUMEN_LOOP_EXECUTOR ?? DEFAULT_EXECUTOR).toString().toLowerCase();
  return EXECUTORS.includes(raw) ? raw : DEFAULT_EXECUTOR;
}

/**
 * Build the argv for a given executor running one non-interactive coding turn.
 * The bundle (context) is passed as the prompt. Pure: returns {cmd, args}.
 *
 * - claude:   `claude -p <prompt> --permission-mode acceptEdits --output-format json`
 *             (headless / print mode, non-interactive)
 * - openclaw: `openclaw agent --agent lumen --message <prompt> --json`
 * - codex:    `codex exec <prompt> -C <cwd> --json`
 */
export function buildExecutorCommand(executor, bundle, cwd, model) {
  switch (executor) {
    case 'openclaw':
      return {
        cmd: 'openclaw',
        args: ['agent', '--agent', 'lumen', '--message', bundle, '--json'],
      };
    case 'codex':
      return { cmd: 'codex', args: ['exec', bundle, '-C', cwd, '--json'] };
    default: {
      // claude headless; pass the loop-chosen model when provided.
      const args = ['-p', bundle, '--permission-mode', 'acceptEdits', '--output-format', 'json'];
      if (model) args.push('--model', model);
      return { cmd: 'claude', args };
    }
  }
}

/**
 * Run one executor turn. Non-interactive, timeout-bounded, fixed cwd, env
 * allowlist. Returns a uniform descriptor the runner classifies. In dry-run
 * (live=false) it never spawns — it returns the command it WOULD run.
 *
 * @param {object} o
 * @param {string} o.bundle context/prompt
 * @param {string} o.cwd dedicated worktree path
 * @param {boolean} o.live
 * @param {string} [o.executor]
 * @param {string} [o.model] model id for the claude executor
 * @param {number} [o.timeoutMs]
 * @param {object} [o.env]
 */
export function runExecutor({ bundle, cwd, live, executor, model, timeoutMs, env } = {}) {
  const exe = executor ?? DEFAULT_EXECUTOR;
  const { cmd, args } = buildExecutorCommand(exe, bundle ?? '', cwd ?? process.cwd(), model);
  if (!live) {
    return {
      executor: exe,
      spawned: false,
      dryRun: true,
      cmd,
      model: model ?? null,
      argsPreview: args.length,
    };
  }
  // Env allowlist: pass through PATH/HOME/auth-ish vars only; never the whole env.
  const allow = ['PATH', 'HOME', 'USER', 'SHELL', 'LANG', 'TERM'];
  const passEnv = {};
  for (const k of allow) if (env?.[k] ?? process.env[k]) passEnv[k] = env?.[k] ?? process.env[k];
  // Also pass provider auth for the chosen executor if present.
  for (const k of Object.keys(env ?? process.env)) {
    if (/^(ANTHROPIC|CLAUDE|OPENAI|CODEX|OPENCLAW)_/.test(k)) passEnv[k] = (env ?? process.env)[k];
  }
  const res = spawnSync(cmd, args, {
    cwd,
    encoding: 'utf8',
    timeout: timeoutMs ?? DEFAULT_TIMEOUT_MS,
    env: passEnv,
    stdio: ['ignore', 'pipe', 'pipe'], // non-interactive: no stdin
  });
  const timedOut = res.error?.code === 'ETIMEDOUT' || res.signal === 'SIGTERM';
  return {
    executor: exe,
    spawned: true,
    dryRun: false,
    exitCode: res.status,
    timedOut,
    stdout: res.stdout ?? '',
    stderr: (res.stderr ?? '').slice(0, 4000),
  };
}

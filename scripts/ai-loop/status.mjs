#!/usr/bin/env node
// Human-readable view of what the AI loop is doing: recent turns, gated tickets,
// today's token budget, and the last checkpoint. Read-only.
//   pnpm loop:status            # summary
//   pnpm loop:status --watch    # refresh every 5s
import { existsSync, readFileSync, readdirSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

const HERE = dirname(fileURLToPath(import.meta.url));
const RUNS_DIR = join(HERE, '..', '..', 'docs', 'project', 'redesign', 'loop-runs');
const RUN_LOG = join(RUNS_DIR, 'runs.jsonl');
const STATE = join(RUNS_DIR, 'loop-state.json');

function readJsonl(file, n) {
  if (!existsSync(file)) return [];
  const lines = readFileSync(file, 'utf8').trim().split('\n').filter(Boolean);
  return lines
    .slice(-n)
    .map((l) => {
      try {
        return JSON.parse(l);
      } catch {
        return null;
      }
    })
    .filter(Boolean);
}

const EVENT_ICON = {
  turn_complete: '✅ done',
  gated: '⛔ gated',
  blocked: '🚫 blocked',
  guard_reject: '🛡  rejected',
  commit_failed: '✗ commit-failed',
  budget_stop: '💰 budget-stop',
  preflight_fail: '⚠ preflight',
  plan: '· plan',
  select: '· select',
};

function render() {
  const runs = readJsonl(RUN_LOG, 12);
  const state = existsSync(STATE) ? JSON.parse(readFileSync(STATE, 'utf8')) : {};
  const today = new Date().toISOString().slice(0, 10);

  const out = [];
  out.push('# Lumen AI Loop — status\n');

  const dailyTokens = state.daily?.[today] ?? 0;
  out.push(`Tokens today (${today}): ~${dailyTokens.toLocaleString()} (cap 1,500,000)`);
  const gated = Object.keys(state.gatedNotifiedAt ?? {});
  if (gated.length) out.push(`Gated (awaiting approval): ${gated.join(', ')}`);
  out.push('');

  if (runs.length === 0) {
    out.push('No loop runs recorded yet. Run: pnpm loop:run -- --live');
  } else {
    out.push('Recent turns (newest last):');
    for (const r of runs) {
      const when = (r.ts ?? '').replace('T', ' ').replace(/\..+/, '');
      const tag = EVENT_ICON[r.event] ?? `· ${r.event}`;
      const extra = [
        r.ticket,
        r.skill && `/${r.skill}`,
        r.model,
        r.commit && `→ ${r.commit}`,
        r.failures?.length && `(${r.failures.length} guard fail)`,
      ]
        .filter(Boolean)
        .join(' ');
      out.push(`  ${when}  ${tag.padEnd(14)} ${extra}`);
    }
  }

  // Latest checkpoint file.
  try {
    const cps = readdirSync(RUNS_DIR)
      .filter((f) => f.startsWith('checkpoint-'))
      .sort();
    if (cps.length) out.push(`\nLatest checkpoint: loop-runs/${cps[cps.length - 1]}`);
  } catch {
    /* none */
  }
  out.push('\nLive log:  tail -f docs/project/redesign/loop-runs/runs.jsonl');
  out.push('Scheduler: docs/project/redesign/loop-runs/launchd.out.log');
  return out.join('\n');
}

if (process.argv.includes('--watch')) {
  // Simple refresh loop (Ctrl-C to stop).
  const tick = () => {
    process.stdout.write('\x1b[2J\x1b[H'); // clear
    process.stdout.write(`${render()}\n`);
  };
  tick();
  setInterval(tick, 5000);
} else {
  console.log(render());
}

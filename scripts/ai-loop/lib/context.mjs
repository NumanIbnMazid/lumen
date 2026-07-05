// Builds the bounded context bundle a loop would feed to an agent, and writes
// durable checkpoints/run logs so work resumes after token/model/provider switch.
import { appendFileSync, existsSync, mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { PROJECT_DIR, REPO_ROOT } from './board.mjs';

export const LOOP_RUNS_DIR = join(PROJECT_DIR, 'redesign', 'loop-runs');
export const HANDOFF = join(PROJECT_DIR, 'redesign', 'agent-handoff.md');

/** Files every loop must read first (repo-as-memory). */
export const READ_FIRST = [
  'AGENTS.md',
  'docs/project/README.md',
  'docs/project/PROCESS.md',
  'docs/project/status-board.md',
  'docs/project/redesign/agent-handoff.md',
  'docs/project/redesign/ai-loop-engineering.md',
  'docs/project/redesign/gstack-workflow.md',
];

function safeRead(rel) {
  const full = join(REPO_ROOT, rel);
  if (!existsSync(full)) return null;
  return readFileSync(full, 'utf8');
}

/** First N lines of a file, for a bounded bundle. */
function head(text, lines) {
  return text.split('\n').slice(0, lines).join('\n');
}

/**
 * Build the context bundle string for a selected ticket.
 * Bounded on purpose so it stays within a small token budget.
 */
export function buildContextBundle(ticket, { headLines = 60 } = {}) {
  const parts = [];
  parts.push('# LUMEN AI LOOP — CONTEXT BUNDLE');
  parts.push(`Generated: ${new Date().toISOString()}`);
  parts.push('');
  parts.push('## Selected ticket');
  parts.push(`- ${ticket.id} — ${ticket.title}`);
  parts.push(`- Status: ${ticket.status} · Track: ${ticket.track} · Priority: ${ticket.priority}`);
  parts.push(`- File: ${ticket.path.replace(`${REPO_ROOT}/`, '')}`);
  parts.push('');

  parts.push('## Read-first excerpts (bounded)');
  for (const rel of READ_FIRST) {
    const text = safeRead(rel);
    if (!text) continue;
    parts.push(`\n### ${rel}`);
    parts.push('```md');
    parts.push(head(text, headLines));
    parts.push('```');
  }

  const ticketBody = safeRead(ticket.path.replace(`${REPO_ROOT}/`, ''));
  if (ticketBody) {
    parts.push('\n## Full ticket');
    parts.push('```md');
    parts.push(ticketBody);
    parts.push('```');
  }

  parts.push('\n## Loop rules');
  parts.push('- Implement ONLY this ticket. One ticket per loop. Stay within its declared scope.');
  parts.push('- Do NOT edit the status board or agent-handoff — the runner updates those.');
  parts.push('  You may add to THIS ticket file\'s own "Notes / updates" section.');
  parts.push('- Do NOT commit; the runner stages + commits after its guards pass.');
  parts.push('- Do NOT edit test assertions on a non-test ticket.');
  parts.push('- Never write secrets. Never auto-merge. Never force-kill unknown PIDs.');
  parts.push('- On rate/credit limit: stop — do not bypass limits.');
  return parts.join('\n');
}

/** Ensure the run-log directory exists. */
export function ensureRunDir() {
  if (!existsSync(LOOP_RUNS_DIR)) mkdirSync(LOOP_RUNS_DIR, { recursive: true });
}

/** Append a JSONL run record (append-only audit trail). */
export function appendRunLog(record) {
  ensureRunDir();
  const line = JSON.stringify({ ts: new Date().toISOString(), ...record });
  appendFileSync(join(LOOP_RUNS_DIR, 'runs.jsonl'), `${line}\n`);
}

/** Write a human-readable checkpoint markdown file for the current loop. */
export function writeCheckpoint(ticket, summary) {
  ensureRunDir();
  const stamp = new Date().toISOString().replace(/[:.]/g, '-');
  const file = join(LOOP_RUNS_DIR, `checkpoint-${stamp}-${ticket?.id ?? 'none'}.md`);
  const body = [
    `# Loop checkpoint — ${ticket?.id ?? 'none'}`,
    '',
    `- When: ${new Date().toISOString()}`,
    `- Ticket: ${ticket ? `${ticket.id} — ${ticket.title}` : 'none selected'}`,
    `- Status: ${ticket?.status ?? '-'}`,
    '',
    '## Summary',
    summary ?? '(dry-run: no agent executed)',
    '',
    '## Resume steps',
    '1. `git status --short --branch`',
    '2. Open `docs/project/redesign/agent-handoff.md`',
    '3. Open the ticket file above and continue its remaining work.',
  ].join('\n');
  writeFileSync(file, body);
  return file;
}

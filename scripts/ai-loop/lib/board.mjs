// Parses the canonical repo-local ticket board and ticket files.
// Pure Node, no dependencies, so any agent/runtime can run it.
import { existsSync, readFileSync, readdirSync, statSync } from 'node:fs';
import { basename, dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

const HERE = dirname(fileURLToPath(import.meta.url));
export const REPO_ROOT = join(HERE, '..', '..', '..');
export const PROJECT_DIR = join(REPO_ROOT, 'docs', 'project');
export const TICKETS_DIR = join(PROJECT_DIR, 'tickets');
export const STATUS_BOARD = join(PROJECT_DIR, 'status-board.md');

/** Priority ordering for selection (lower sorts first). */
const PRIORITY_RANK = { P0: 0, P1: 1, P2: 2, P3: 3 };

/** Status values we treat as actionable by an implementation loop. */
export const ACTIONABLE_STATUSES = new Set(['Ready', 'In Progress']);

function readFieldFromTicket(body, field) {
  // Matches lines like: **Status:** In Progress
  const re = new RegExp(`\\*\\*${field}:\\*\\*\\s*(.+)`);
  const m = body.match(re);
  return m ? m[1].trim() : null;
}

/** Recursively list ticket markdown files (LUM-####-*.md). */
export function listTicketFiles(dir = TICKETS_DIR) {
  const out = [];
  if (!existsSync(dir)) return out;
  for (const entry of readdirSync(dir)) {
    const full = join(dir, entry);
    const st = statSync(full);
    if (st.isDirectory()) {
      out.push(...listTicketFiles(full));
    } else if (/^LUM-\d{4}.*\.md$/.test(entry)) {
      out.push(full);
    }
  }
  return out;
}

/** Parse one ticket file into a structured record. */
export function parseTicket(path) {
  const body = readFileSync(path, 'utf8');
  const filenameId = basename(path).match(/^(LUM-\d{4})/)?.[1] ?? null;
  const bodyId = body.match(/LUM-\d{4}/)?.[0] ?? null;
  const id = filenameId ?? bodyId;
  const titleMatch = body.match(/^#\s+(?:LUM-\d{4}|LUM)\s+—\s+(.+)$/m);
  const track = readFieldFromTicket(body, 'Track');
  const status = readFieldFromTicket(body, 'Status');
  const priorityRaw = readFieldFromTicket(body, 'Priority');
  const priority = priorityRaw ? (priorityRaw.match(/P[0-3]/)?.[0] ?? priorityRaw) : null;
  return {
    id,
    title: titleMatch ? titleMatch[1].trim() : null,
    track: track ?? null,
    status: status ? status.replace(/\s*\(.*\)\s*$/, '').trim() : null,
    priority,
    path,
  };
}

/** Parse all tickets. */
export function loadTickets() {
  return listTicketFiles()
    .map(parseTicket)
    .filter((t) => t.id);
}

/**
 * Actionable tickets in deterministic loop order: `In Progress` before `Ready`;
 * within a status, priority (P0 first) then ticket id. Deterministic so different
 * agents/models converge on the same order. `onlyId` narrows to one ticket.
 */
export function actionableSorted(tickets, { onlyId } = {}) {
  const candidates = tickets.filter((t) => {
    if (onlyId) return t.id === onlyId;
    return ACTIONABLE_STATUSES.has(t.status ?? '');
  });
  const statusRank = (s) => (s === 'In Progress' ? 0 : s === 'Ready' ? 1 : 2);
  candidates.sort((a, b) => {
    const sr = statusRank(a.status) - statusRank(b.status);
    if (sr !== 0) return sr;
    const pr = (PRIORITY_RANK[a.priority] ?? 9) - (PRIORITY_RANK[b.priority] ?? 9);
    if (pr !== 0) return pr;
    return (a.id ?? '').localeCompare(b.id ?? '');
  });
  return candidates;
}

/** The single next ticket (top of the actionable order), or null. */
export function selectNextTicket(tickets, opts = {}) {
  return actionableSorted(tickets, opts)[0] ?? null;
}

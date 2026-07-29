#!/usr/bin/env node
/**
 * .rules/PROCESS.md §2 — every ticket carries the GitHub issue that mirrors it.
 *
 * The board is only a shared view if the issue exists. Sixteen tickets (LUM-0073,
 * LUM-0096..0102, LUM-0104, LUM-0105, LUM-0110..0114, LUM-0117) sat for weeks with no
 * issue at all: each was filed correctly as a repo file, and the "sync it to GitHub"
 * step was always something to do later. Nobody was careless; the process had no step
 * binding the two together. This is that step.
 *
 * Catch-up syncs are also the risky ones — they publish many bodies at once, and the
 * round that closed that gap had to redact real meeting content from three of them
 * before publishing. A ticket filed one at a time gets scrubbed one at a time.
 *
 * Rules enforced:
 *   1. Every ticket file carries a non-empty `**Issue:**` field naming an issue number.
 *   2. The value actually names an issue — `#212`, `212`, or a github.com issue URL.
 *      A bare word like `filed`, `yes` or `TBD` is an unfalsifiable claim and fails.
 *   3. No two tickets claim the same issue number (copy-paste from a sibling ticket).
 *
 * Adoption is a ratchet, not a big bang, exactly as in check-ticket-status.mjs.
 * Violations already present when the guard was introduced live in the baseline file
 * and are reported as *known* — CI fails only on NEW ones. `--report` shows everything;
 * `--update-baseline` re-pins it (which should only ever shrink).
 *
 * Offline by default: reads files only. `--verify-remote` additionally asks `gh` whether
 * each referenced issue exists and whether its title carries the same ticket id, which
 * catches a number that points at the wrong issue. CI does not run that.
 *
 * Usage:
 *   node scripts/check-ticket-issues.mjs [--report] [--update-baseline] [--verify-remote]
 */
import { execFileSync } from 'node:child_process';
import { existsSync, readFileSync, readdirSync, statSync, writeFileSync } from 'node:fs';
import { dirname, join, relative, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const REPO_ROOT = resolve(dirname(fileURLToPath(import.meta.url)), '..');
const TICKETS_DIR = join(REPO_ROOT, 'docs/project/tickets');
const BASELINE_PATH = join(REPO_ROOT, 'docs/project/ticket-issue-baseline.json');

/**
 * Pulls an issue number out of an `Issue:` value.
 *
 * Deliberately strict, for the same reason `extractShas` is: the whole point is that the
 * claim be checkable. `filed`, `yes`, `TBD`, `see board` name no issue and must not pass.
 * Returns null when the value names no issue.
 */
export function extractIssueNumber(value) {
  if (value == null) return null;
  const cleaned = String(value)
    .replace(/<!--[\s\S]*?-->/g, ' ')
    .replace(/[*_`]/g, '')
    .trim();
  if (!cleaned) return null;
  // Placeholders and explicit absences.
  if (/^(none|n\/?a|pending|tbd|todo|-{1,2}|_+|<[^>]*>)$/i.test(cleaned)) return null;

  // A full issue URL is the most specific form, so it wins.
  const url = cleaned.match(/github\.com\/[^/\s]+\/[^/\s]+\/issues\/(\d+)/i);
  if (url) return Number(url[1]);

  // `#212`, `212`, `#212 (board synced)`.
  const hash = cleaned.match(/#(\d+)\b/);
  if (hash) return Number(hash[1]);
  const bare = cleaned.match(/^(\d+)\b/);
  if (bare) return Number(bare[1]);

  return null;
}

/**
 * Extracts the fields this guard cares about from a ticket markdown file.
 *
 * `fallbackId` should be the ticket's filename. 24 of the oldest tickets carry an H1 of
 * `# LUM — Title` with the number stripped, so an H1-only reader silently skips them —
 * they would be permanently exempt from this guard through nothing but title formatting.
 * The filename always carries the id, so it is the more reliable source; render-issue-body.mjs
 * already relies on it for the same reason.
 */
export function parseTicketFile(text, fallbackId = null) {
  const field = (name) => {
    const re = new RegExp(`^\\s*\\*\\*${name}:\\*\\*\\s*(.*)$`, 'im');
    return re.exec(text)?.[1]?.trim() ?? null;
  };
  const id =
    /^#\s*(LUM-\d{4})/m.exec(text)?.[1] ??
    (fallbackId ? ((String(fallbackId).match(/LUM-\d{4}/) || [])[0] ?? null) : null);
  const issueRaw = field('Issue');
  return { id, issueRaw, issue: extractIssueNumber(issueRaw) };
}

/**
 * Pure evaluation, so this is testable without a repository or a network. Mirrors the
 * shape of check-ticket-status.mjs `evaluate` on purpose — same violation record, same
 * stable `key`, so the two baselines behave identically.
 */
export function evaluate({ tickets, remoteTitles = null }) {
  const violations = [];
  const add = (ticket, kind, detail) =>
    violations.push({ id: ticket.id, kind, detail, key: `${ticket.id}:${kind}` });

  const seen = new Map();

  for (const ticket of tickets) {
    if (!ticket.id) continue;

    if (ticket.issue == null) {
      add(
        ticket,
        'missing-issue',
        `no GitHub issue recorded — add **Issue:** #<number>${
          ticket.issueRaw ? ` (found "${ticket.issueRaw}", which names no issue)` : ''
        }`
      );
      continue;
    }

    const prior = seen.get(ticket.issue);
    if (prior) {
      add(ticket, 'duplicate-issue', `issue #${ticket.issue} is already claimed by ${prior}`);
    } else {
      seen.set(ticket.issue, ticket.id);
    }

    // Only when the caller supplied remote data. A mismatch here means the number points
    // at a real but unrelated issue, which reads as synced and is not.
    if (remoteTitles) {
      const title = remoteTitles.get(ticket.issue);
      if (title === undefined) {
        add(ticket, 'unknown-issue', `issue #${ticket.issue} does not exist in this repository`);
      } else if (!title.includes(ticket.id)) {
        add(
          ticket,
          'issue-mismatch',
          `issue #${ticket.issue} is titled "${title}", which does not name ${ticket.id}`
        );
      }
    }
  }
  return violations;
}

function listTicketFiles(dir) {
  const out = [];
  for (const entry of readdirSync(dir)) {
    const full = join(dir, entry);
    if (statSync(full).isDirectory()) out.push(...listTicketFiles(full));
    else if (/^LUM-\d{4}.*\.md$/.test(entry)) out.push(full);
  }
  return out;
}

function loadBaseline() {
  if (!existsSync(BASELINE_PATH)) return { known: [] };
  try {
    return JSON.parse(readFileSync(BASELINE_PATH, 'utf8'));
  } catch {
    return { known: [] };
  }
}

/** Best-effort `gh` read. Returns null when gh is unavailable, so CI never depends on it. */
function fetchRemoteTitles() {
  try {
    const raw = execFileSync(
      'gh',
      ['issue', 'list', '--limit', '500', '--state', 'all', '--json', 'number,title'],
      { cwd: REPO_ROOT, encoding: 'utf8', stdio: ['ignore', 'pipe', 'ignore'] }
    );
    return new Map(JSON.parse(raw).map((i) => [i.number, i.title]));
  } catch {
    process.stdout.write('check-ticket-issues: `gh` unavailable — remote checks skipped\n');
    return null;
  }
}

export function main(argv = process.argv.slice(2)) {
  const report = argv.includes('--report');
  const updateBaseline = argv.includes('--update-baseline');
  const verifyRemote = argv.includes('--verify-remote');

  const tickets = listTicketFiles(TICKETS_DIR).map((path) => ({
    ...parseTicketFile(readFileSync(path, 'utf8'), path),
    path: relative(REPO_ROOT, path),
  }));

  const remoteTitles = verifyRemote ? fetchRemoteTitles() : null;
  const violations = evaluate({ tickets, remoteTitles });

  if (updateBaseline) {
    const payload = {
      note:
        '.rules/PROCESS.md §2 ratchet. Tickets already lacking a GitHub issue reference when the ' +
        'guard was introduced. This list may shrink, never grow — a new entry means a ' +
        'ticket was created without filing its issue in the same step.',
      generated: new Date().toISOString().slice(0, 10),
      known: violations.map((v) => v.key).sort(),
    };
    writeFileSync(BASELINE_PATH, `${JSON.stringify(payload, null, 2)}\n`);
    process.stdout.write(`baseline updated: ${violations.length} known violations\n`);
    return 0;
  }

  const baseline = new Set(loadBaseline().known ?? []);
  const fresh = violations.filter((v) => !baseline.has(v.key));
  const known = violations.filter((v) => baseline.has(v.key));

  const print = (list, heading) => {
    if (list.length === 0) return;
    process.stdout.write(`\n${heading}\n`);
    for (const v of list.sort((a, b) => a.id.localeCompare(b.id))) {
      process.stdout.write(`  ${v.id}  [${v.kind}]  ${v.detail}\n`);
    }
  };

  print(fresh, `NEW tickets with no GitHub issue (${fresh.length}):`);
  if (report) print(known, `Known/baselined (${known.length}):`);
  else if (known.length > 0) {
    process.stdout.write(
      `\n${known.length} known violations baselined — run with --report to list.\n`
    );
  }

  if (fresh.length === 0) {
    process.stdout.write(
      `\nOK — ${tickets.length} tickets checked, every new one names its issue.\n`
    );
    return 0;
  }
  process.stdout.write(
    '\nFile the GitHub issue in the same step as the ticket (.rules/PROCESS.md §2), add it to the\n' +
      'Lumen Redesign board with every field set, and record it as **Issue:** #<number>.\n' +
      'Scrub meeting content BEFORE publishing, never after.\n'
  );
  return 1;
}

if (import.meta.url === `file://${process.argv[1]}`) {
  process.exit(main());
}

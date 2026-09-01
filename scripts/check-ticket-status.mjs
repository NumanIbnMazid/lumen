#!/usr/bin/env node
/**
 * LUM-0147 — make a ticket's status a verifiable claim about the repository.
 *
 * The board records intent, not reality. LUM-0138 sat at "In Review" with every
 * acceptance criterion checked and a full test-count citation while its code existed
 * only as uncommitted working-tree edits — and the owner then hit that exact bug in a
 * real meeting. Nobody was careless; the process had no step tying a status transition
 * to a durable artifact. This is that step.
 *
 * Rules enforced:
 *   1. A ticket at `In Review` or `Done` carries a non-empty `**Landed:**` field naming
 *      at least one commit SHA.
 *   2. Every referenced SHA exists in this repository...
 *   3. ...and is an ancestor of the integration branch (default `main`).
 *   4. The status in the ticket file and the section it sits in on the board agree.
 *
 * Todo / In Progress / Blocked / Deferred / Retracted are exempt: the point is honest
 * status, not forced landings. A ticket whose work is genuinely unfinished should say so.
 *
 * Adoption is a ratchet, not a big bang. Violations already present when the guard was
 * introduced are recorded in the baseline file and reported as *known* — CI fails only
 * on NEW ones. `--report` shows everything including the baseline; `--update-baseline`
 * re-pins it (which should only ever shrink).
 *
 * Read-only: uses `git cat-file` and `git merge-base --is-ancestor` and nothing else.
 *
 * Usage:
 *   node scripts/check-ticket-status.mjs [--report] [--update-baseline] [--base <ref>]
 */
import { execFileSync } from 'node:child_process';
import { existsSync, readFileSync, readdirSync, statSync, writeFileSync } from 'node:fs';
import { basename, dirname, join, relative, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

export const STATUSES_REQUIRING_LANDED = ['In Review', 'Done'];
export const EXEMPT_STATUSES = [
  'Todo',
  'In Progress',
  'Blocked',
  'Deferred',
  'Retracted',
  'Duplicate',
  "Won't Fix",
];

const REPO_ROOT = resolve(dirname(fileURLToPath(import.meta.url)), '..');
export const TICKETS_DIR = join(REPO_ROOT, 'docs/project/tickets');
const BOARD_PATH = join(REPO_ROOT, 'docs/project/status-board.md');
const BASELINE_PATH = join(REPO_ROOT, 'docs/project/ticket-status-baseline.json');

/** Canonicalises a status so `in review`, `In Review (2026-07-26)` etc. all match. */
export function normalizeStatus(raw) {
  if (!raw) return '';
  // Drop trailing parentheticals, dates and markdown emphasis, keep the leading words.
  const cleaned = String(raw)
    .replace(/<!--[\s\S]*?-->/g, ' ')
    .replace(/[*_`]/g, '')
    .replace(/\(.*?\)/g, ' ')
    .replace(/\d{4}-\d{2}-\d{2}/g, ' ')
    .trim();
  const known = [...STATUSES_REQUIRING_LANDED, ...EXEMPT_STATUSES];
  const match = known.find((s) => cleaned.toLowerCase().startsWith(s.toLowerCase()));
  return match ?? cleaned.split(/\s{2,}|—|\|/)[0].trim();
}

/**
 * Recovers a ticket id from its path. Only the basename names the ticket — a directory
 * called `LUM-0001-something/` must not lend its id to the files inside it.
 */
export function idFromFilename(filePath) {
  if (!filePath) return null;
  return /^(LUM-\d{4})/.exec(basename(filePath))?.[1] ?? null;
}

/**
 * Extracts the fields the guard cares about from a ticket markdown file.
 *
 * `filePath` is optional only so the pure-text tests stay pure; every real call passes
 * it. The id came from the H1 alone until W48, and the 24 oldest tickets are titled
 * `# LUM — Title` with the number stripped — so `id` was null, `evaluate()` dropped them
 * at the `!ticket.id` guard, and the run still printed `OK — 177 tickets checked`. The
 * filename records the same fact and `listTicketFiles` already requires the `LUM-####`
 * prefix to select a file at all, so it is always available.
 *
 * The H1 keeps precedence: this widens *which* tickets are evaluated and changes nothing
 * about a ticket that already identified itself.
 */
export function parseTicketFile(text, filePath = null) {
  const field = (name) => {
    const re = new RegExp(`^\\s*\\*\\*${name}:\\*\\*\\s*(.*)$`, 'im');
    return re.exec(text)?.[1]?.trim() ?? null;
  };
  const id = /^#\s*(LUM-\d{4})/m.exec(text)?.[1] ?? idFromFilename(filePath);
  const landedRaw = field('Landed');
  return {
    id,
    status: normalizeStatus(field('Status')),
    statusRaw: field('Status'),
    landedRaw,
    landedShas: extractShas(landedRaw),
  };
}

/**
 * Pulls commit-shaped tokens out of a `Landed:` value. Deliberately strict: a bare word
 * like `yes` or `merged` is not a commit and must not satisfy the rule — an
 * unfalsifiable claim is the thing this guard exists to stop.
 */
export function extractShas(value) {
  if (!value) return [];
  const cleaned = value.replace(/\(.*?\)/g, ' ');
  if (/^\s*(none|n\/?a|pending|-{1,2})\s*$/i.test(cleaned)) return [];
  // No cleverness about which hex runs "look like" a SHA: `8008560` is all digits and
  // is a real commit in this repository, while `20260728` is a date and is not. Only git
  // can tell them apart, so extract both and let `commitExists()` arbitrate — a date in
  // a Landed field surfaces as `unknown-commit`, which is the correct and useful report.
  return [...cleaned.matchAll(/\b[0-9a-f]{7,40}\b/gi)].map((m) => m[0].toLowerCase());
}

/** Maps every ticket referenced on the board to the section heading it sits under. */
export function parseStatusBoard(text) {
  const sections = new Map();
  let current = null;
  for (const line of text.split('\n')) {
    const heading = /^##\s+(.+?)\s*$/.exec(line);
    if (heading) {
      current = normalizeStatus(heading[1]);
      continue;
    }
    if (!current) continue;
    for (const m of line.matchAll(/\[(LUM-\d{4})\]/g)) {
      // First mention wins; a ticket cited in another row's notes must not move it.
      if (!sections.has(m[1])) sections.set(m[1], current);
    }
  }
  return sections;
}

export function listTicketFiles(dir) {
  const out = [];
  for (const entry of readdirSync(dir)) {
    const full = join(dir, entry);
    if (statSync(full).isDirectory()) out.push(...listTicketFiles(full));
    else if (/^LUM-\d{4}.*\.md$/.test(entry)) out.push(full);
  }
  return out;
}

/**
 * Pure evaluation. `git` access is injected so this is testable without a repository —
 * and so the test can assert on the LUM-0138 case without depending on git history.
 */
export function evaluate({ tickets, board, commitExists, isAncestor, baseRef = 'main' }) {
  const violations = [];
  const add = (ticket, kind, detail) =>
    violations.push({ id: ticket.id, kind, detail, key: `${ticket.id}:${kind}` });

  for (const ticket of tickets) {
    if (!ticket.id) continue;
    const boardStatus = board.get(ticket.id) ?? null;

    if (boardStatus && ticket.status && boardStatus !== ticket.status) {
      add(
        ticket,
        'status-mismatch',
        `ticket file says "${ticket.status}", board section says "${boardStatus}"`
      );
    }

    // The stricter of the two claims is what must be backed by code, so a board row
    // cannot promote a ticket past its own file (or the reverse).
    const claimed = [ticket.status, boardStatus].filter(Boolean);
    if (!claimed.some((s) => STATUSES_REQUIRING_LANDED.includes(s))) continue;

    if (ticket.landedShas.length === 0) {
      add(
        ticket,
        'missing-landed',
        `status "${claimed.join('/')}" requires a **Landed:** commit reference${
          ticket.landedRaw ? ` (found "${ticket.landedRaw}", which names no commit)` : ''
        }`
      );
      continue;
    }
    for (const sha of ticket.landedShas) {
      if (!commitExists(sha)) {
        add(ticket, 'unknown-commit', `commit ${sha} does not exist in this repository`);
      } else if (!isAncestor(sha, baseRef)) {
        add(ticket, 'not-merged', `commit ${sha} is not an ancestor of ${baseRef}`);
      }
    }
  }
  return violations;
}

function gitAvailable() {
  try {
    execFileSync('git', ['rev-parse', '--git-dir'], { cwd: REPO_ROOT, stdio: 'ignore' });
    return true;
  } catch {
    return false;
  }
}

const realCommitExists = (sha) => {
  try {
    execFileSync('git', ['cat-file', '-e', `${sha}^{commit}`], {
      cwd: REPO_ROOT,
      stdio: 'ignore',
    });
    return true;
  } catch {
    return false;
  }
};

const realIsAncestor = (sha, baseRef) => {
  try {
    execFileSync('git', ['merge-base', '--is-ancestor', sha, baseRef], {
      cwd: REPO_ROOT,
      stdio: 'ignore',
    });
    return true;
  } catch {
    return false;
  }
};

/**
 * Candidate spellings of the integration branch, most specific first.
 *
 * LUM-0272: this guard asked about the bare name `main` and had been red on
 * every pull request for it. A developer clone has a local `main`, so it
 * resolved and the guard worked. A CI checkout does not — `actions/checkout`
 * creates a branch only for the ref it checks out, and for a pull request that
 * is the merge ref. Git resolves a bare name against `refs/heads/`,
 * `refs/tags/`, `refs/remotes/<name>` and `refs/remotes/<name>/HEAD`, but not
 * against `refs/remotes/origin/main`. So `merge-base --is-ancestor` failed with
 * "unknown revision", every landed commit was reported as not merged, and 65
 * false violations drowned any real one.
 */
export function baseRefCandidates(baseRef) {
  return [baseRef, `origin/${baseRef}`, `refs/remotes/origin/${baseRef}`];
}

const realResolveRef = (ref) => {
  try {
    execFileSync('git', ['rev-parse', '--verify', '--quiet', `${ref}^{commit}`], {
      cwd: REPO_ROOT,
      stdio: 'ignore',
    });
    return true;
  } catch {
    return false;
  }
};

/**
 * The first candidate that names a real commit, or `null` when none does.
 *
 * `null` is not the same answer as "not merged". A guard that cannot see the
 * integration branch does not know the work is missing — it knows it cannot
 * tell, and saying the first when you mean the second is what made this guard
 * unreadable.
 */
export function resolveBaseRef(baseRef, refExists) {
  return baseRefCandidates(baseRef).find((candidate) => refExists(candidate)) ?? null;
}

function loadBaseline() {
  if (!existsSync(BASELINE_PATH)) return { known: [] };
  try {
    return JSON.parse(readFileSync(BASELINE_PATH, 'utf8'));
  } catch {
    return { known: [] };
  }
}

export function main(argv = process.argv.slice(2)) {
  const report = argv.includes('--report');
  const updateBaseline = argv.includes('--update-baseline');
  const baseIndex = argv.indexOf('--base');
  const baseRef = baseIndex === -1 ? 'main' : (argv[baseIndex + 1] ?? 'main');

  const tickets = listTicketFiles(TICKETS_DIR).map((path) => ({
    ...parseTicketFile(readFileSync(path, 'utf8'), path),
    path: relative(REPO_ROOT, path),
  }));
  // A file the guard cannot identify is skipped by `evaluate()`, so it must never be
  // counted as checked — reporting coverage it does not have is how the blind spot
  // stayed invisible for 24 tickets. `listTicketFiles` only selects `LUM-####*.md`, so
  // `idFromFilename` now always succeeds and this list should be empty; it is kept as a
  // tripwire in case the selection and the id ever drift apart again.
  const unidentified = tickets.filter((t) => !t.id);
  const board = parseStatusBoard(readFileSync(BOARD_PATH, 'utf8'));

  const haveGit = gitAvailable();
  if (!haveGit) {
    process.stdout.write('check-ticket-status: no git repository — commit checks skipped\n');
  }
  const resolvedBase = haveGit ? resolveBaseRef(baseRef, realResolveRef) : null;
  if (haveGit && !resolvedBase) {
    process.stdout.write(
      `check-ticket-status: no ref resolves for "${baseRef}" ` +
        `(tried ${baseRefCandidates(baseRef).join(', ')}) — ancestry checks skipped\n`
    );
  } else if (haveGit && resolvedBase !== baseRef) {
    process.stdout.write(`check-ticket-status: base ref "${baseRef}" → ${resolvedBase}\n`);
  }
  const checkAncestry = haveGit && resolvedBase !== null;
  const violations = evaluate({
    tickets,
    board,
    commitExists: haveGit ? realCommitExists : () => true,
    isAncestor: checkAncestry ? realIsAncestor : () => true,
    baseRef: resolvedBase ?? baseRef,
  });

  if (updateBaseline) {
    const payload = {
      note:
        'LUM-0147 ratchet. Violations already present when the guard was introduced. ' +
        'This list may shrink, never grow — a new entry means a ticket claimed a status ' +
        'its code does not support. It grew once, at W48: the guard read a ticket id from ' +
        'the H1 alone, so the 24 oldest tickets (LUM-0001..LUM-0024, titled "# LUM — Title" ' +
        'with the number stripped) were never evaluated and 101 of 124 violations were all ' +
        'it could see. The 23 entries added then are newly VISIBLE, not newly introduced.',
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

  print(fresh, `NEW status claims not backed by merged code (${fresh.length}):`);
  if (report) print(known, `Known/baselined (${known.length}):`);
  else if (known.length > 0) {
    process.stdout.write(
      `\n${known.length} known violations baselined — run with --report to list.\n`
    );
  }

  if (unidentified.length > 0) {
    process.stdout.write(
      `\nWARNING — ${unidentified.length} ticket file(s) carry no LUM id and were NOT evaluated:\n${unidentified.map((t) => `  ${t.path}\n`).join('')}`
    );
  }

  if (fresh.length === 0) {
    process.stdout.write(
      `\nOK — ${tickets.length - unidentified.length} tickets evaluated, no new unbacked status claims.\n`
    );
    return 0;
  }
  process.stdout.write(
    '\nA ticket at In Review or Done must name a commit reachable from the integration\n' +
      'branch. If the work is not landed, the honest status is In Progress — this guard\n' +
      'exists because a ticket marked done-but-unshipped let the defect reach a real meeting.\n'
  );
  return 1;
}

if (import.meta.url === `file://${process.argv[1]}`) {
  process.exit(main());
}

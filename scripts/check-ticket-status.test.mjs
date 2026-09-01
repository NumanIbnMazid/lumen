import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { test } from 'node:test';
import {
  EXEMPT_STATUSES,
  STATUSES_REQUIRING_LANDED,
  TICKETS_DIR,
  baseRefCandidates,
  evaluate,
  extractShas,
  idFromFilename,
  listTicketFiles,
  normalizeStatus,
  parseStatusBoard,
  parseTicketFile,
  resolveBaseRef,
} from './check-ticket-status.mjs';

const ticket = (over = {}) => ({
  id: 'LUM-0001',
  status: 'In Review',
  statusRaw: 'In Review',
  landedRaw: null,
  landedShas: [],
  ...over,
});

const run = (tickets, board = new Map(), over = {}) =>
  evaluate({
    tickets,
    board,
    commitExists: () => true,
    isAncestor: () => true,
    ...over,
  });

test('normalizeStatus canonicalises the shapes the board actually uses', () => {
  assert.equal(normalizeStatus('In Review'), 'In Review');
  assert.equal(normalizeStatus('**In Review** (2026-07-26)'), 'In Review');
  assert.equal(normalizeStatus('in progress'), 'In Progress');
  assert.equal(normalizeStatus('Done 2026-07-01'), 'Done');
  assert.equal(normalizeStatus(null), '');
});

test('normalizeStatus tolerates the HTML comment used to justify a status', () => {
  assert.equal(normalizeStatus('In Progress\n<!-- deliberately not In Review -->'), 'In Progress');
});

test('extractShas accepts commit-shaped tokens and rejects unfalsifiable claims', () => {
  assert.deepEqual(extractShas('28e5da4'), ['28e5da4']);
  assert.deepEqual(extractShas('28e5da4, 8008560 (main)'), ['28e5da4', '8008560']);
  // The whole point of LUM-0147: a claim with no artifact must not pass.
  assert.deepEqual(extractShas('yes'), []);
  assert.deepEqual(extractShas('merged'), []);
  assert.deepEqual(extractShas('none'), []);
  assert.deepEqual(extractShas('n/a'), []);
  assert.deepEqual(extractShas(null), []);
  assert.deepEqual(extractShas('PR #412'), []);
  // An all-digit run CAN be a real SHA — `8008560` is a commit in this repository — so
  // extraction must not filter on "looks hexy". Git arbitrates: a date like `20260728`
  // is extracted and then reported as `unknown-commit`, which is the useful outcome.
  assert.deepEqual(extractShas('8008560'), ['8008560']);
  assert.deepEqual(extractShas('20260728'), ['20260728']);
  // Too short to be a SHA at all, so never extracted.
  assert.deepEqual(extractShas('1624 passed'), []);
  // A parenthesised branch name must not be mined for hex.
  assert.deepEqual(extractShas('(feature/decaf)'), []);
});

test('a ticket at In Review with no Landed field is a violation', () => {
  const v = run([ticket()]);
  assert.equal(v.length, 1);
  assert.equal(v[0].kind, 'missing-landed');
  assert.equal(v[0].key, 'LUM-0001:missing-landed');
});

test('reproduces the LUM-0138 case — In Review, all criteria checked, zero commits', () => {
  // The known-true fixture named in the ticket's acceptance criteria.
  const file = `# LUM-0138 — 429 vs 402 on live session grant

**Status:** In Review
**Track:** cloud
**Priority:** P0

## Acceptance criteria
- [x] api 115/115
- [x] typecheck 14/14
`;
  const parsed = parseTicketFile(file);
  assert.equal(parsed.id, 'LUM-0138');
  assert.equal(parsed.status, 'In Review');
  assert.deepEqual(parsed.landedShas, []);

  const v = run([{ ...parsed }]);
  assert.equal(v.length, 1);
  assert.equal(v[0].kind, 'missing-landed');
  assert.match(v[0].detail, /requires a \*\*Landed:\*\* commit reference/);
});

test('a checked-off acceptance list does not substitute for a commit', () => {
  // Guards against a future "if all criteria are checked, trust it" shortcut.
  const v = run([ticket({ landedRaw: 'all acceptance criteria checked' })]);
  assert.equal(v[0].kind, 'missing-landed');
  assert.match(v[0].detail, /names no commit/);
});

test('a Landed commit that is merged passes', () => {
  const v = run([ticket({ landedRaw: '28e5da4 (main)', landedShas: ['28e5da4'] })]);
  assert.deepEqual(v, []);
});

test('a Landed commit that does not exist is reported', () => {
  const v = run([ticket({ landedShas: ['deadbee'] })], new Map(), {
    commitExists: () => false,
  });
  assert.equal(v[0].kind, 'unknown-commit');
});

test('a Landed commit that exists but is not merged is reported', () => {
  const v = run([ticket({ landedShas: ['28e5da4'] })], new Map(), {
    isAncestor: () => false,
  });
  assert.equal(v[0].kind, 'not-merged');
  assert.match(v[0].detail, /not an ancestor of main/);
});

test('every commit in a multi-commit Landed field is checked', () => {
  const v = run([ticket({ landedShas: ['aaaaaaa', 'bbbbbbb'] })], new Map(), {
    isAncestor: (sha) => sha === 'aaaaaaa',
  });
  assert.equal(v.length, 1);
  assert.equal(v[0].kind, 'not-merged');
  assert.match(v[0].detail, /bbbbbbb/);
});

test('the base ref is configurable and is reported in the message', () => {
  const v = run([ticket({ landedShas: ['28e5da4'] })], new Map(), {
    isAncestor: () => false,
    baseRef: 'release/1.2',
  });
  assert.match(v[0].detail, /not an ancestor of release\/1\.2/);
});

for (const status of EXEMPT_STATUSES) {
  test(`status "${status}" does not require a commit`, () => {
    assert.deepEqual(run([ticket({ status })]), []);
  });
}

for (const status of STATUSES_REQUIRING_LANDED) {
  test(`status "${status}" requires a commit`, () => {
    assert.equal(run([ticket({ status })]).length, 1);
  });
}

test('a Done board row promotes an In Progress ticket file into scope', () => {
  // Either claim being the strong one is enough; neither surface may launder the other.
  const board = new Map([['LUM-0001', 'Done']]);
  const v = run([ticket({ status: 'In Progress' })], board);
  const kinds = v.map((x) => x.kind).sort();
  assert.deepEqual(kinds, ['missing-landed', 'status-mismatch']);
});

test('board and ticket disagreeing on status is itself a violation', () => {
  const board = new Map([['LUM-0001', 'In Progress']]);
  const v = run([ticket({ status: 'In Review', landedShas: ['28e5da4'] })], board);
  assert.equal(v.length, 1);
  assert.equal(v[0].kind, 'status-mismatch');
  assert.match(v[0].detail, /ticket file says "In Review", board section says "In Progress"/);
});

test('agreeing statuses produce no mismatch', () => {
  const board = new Map([['LUM-0001', 'In Progress']]);
  assert.deepEqual(run([ticket({ status: 'In Progress' })], board), []);
});

test('a ticket absent from the board is still checked on its own status', () => {
  assert.equal(run([ticket({ status: 'Done' })], new Map()).length, 1);
});

test('parseStatusBoard maps each ticket to the section it sits under', () => {
  const board = parseStatusBoard(`# Board

## Done

| Ticket | Title |
| --- | --- |
| [LUM-0010](./tickets/cloud/LUM-0010-x.md) | X |

## In Progress

| [LUM-0011](./tickets/cloud/LUM-0011-y.md) | Y |
`);
  assert.equal(board.get('LUM-0010'), 'Done');
  assert.equal(board.get('LUM-0011'), 'In Progress');
});

test('a ticket cited in another row’s notes does not get moved', () => {
  // Notes routinely say "supersedes LUM-0011"; that must not relocate LUM-0011.
  const board = parseStatusBoard(`## In Progress

| [LUM-0011](./t/a.md) | Y |

## Done

| [LUM-0012](./t/b.md) | Z | supersedes [LUM-0011](./t/a.md) |
`);
  assert.equal(board.get('LUM-0011'), 'In Progress');
  assert.equal(board.get('LUM-0012'), 'Done');
});

test('parseTicketFile reads Status and Landed with trailing whitespace', () => {
  const parsed = parseTicketFile(
    '# LUM-0042 — thing\n\n**Status:** Done   \n**Landed:** 8008560 (main)  \n'
  );
  assert.equal(parsed.status, 'Done');
  assert.deepEqual(parsed.landedShas, ['8008560']);
});

test('a ticket file with no id is skipped rather than crashing', () => {
  assert.deepEqual(run([ticket({ id: null })]), []);
});

// --- W48: the guard was blind to every ticket whose H1 omits the number -------------
// The 24 oldest tickets are titled `# LUM — Title`. `parseTicketFile` read the id from
// the H1 alone, so they parsed as `id: null`, `evaluate()` dropped them at the
// `!ticket.id` guard, and the run still reported success. 153 of 177 tickets were
// checked and the output said 177.

test('a ticket id is recovered from the filename when the H1 omits the number', () => {
  // Verbatim shape of docs/project/tickets/cloud-platform/LUM-0001-*.md.
  const parsed = parseTicketFile(
    '# LUM — Production auth must fail closed\n\n**Status:** Done\n',
    'docs/project/tickets/cloud-platform/LUM-0001-production-auth-fail-closed.md'
  );
  assert.equal(parsed.id, 'LUM-0001');
  assert.equal(parsed.status, 'Done');
});

test('a numberless-H1 ticket is evaluated, not silently skipped', () => {
  // The consequence, not just the cause: without the fallback this ticket yields zero
  // violations and the guard prints OK over a `Done` claim naming no commit.
  const parsed = parseTicketFile(
    '# LUM — Speaker identification quality\n\n**Status:** Done\n',
    'docs/project/tickets/desktop-quality/LUM-0017-speaker-identification-quality.md'
  );
  const v = run([parsed]);
  assert.equal(v.length, 1);
  assert.equal(v[0].key, 'LUM-0017:missing-landed');
});

test('the H1 id wins when the filename disagrees', () => {
  // The filename is a fallback, not an override — widening which tickets are evaluated
  // must not relabel one that already identified itself. (No file in the repo currently
  // disagrees; this pins the precedence so a copy-pasted ticket cannot quietly shift.)
  const parsed = parseTicketFile(
    '# LUM-0101 — thing\n\n**Status:** Done\n',
    '/t/LUM-0100-thing.md'
  );
  assert.equal(parsed.id, 'LUM-0101');
});

test('idFromFilename reads the basename only', () => {
  assert.equal(idFromFilename('docs/project/tickets/ops/LUM-0024-pm-enforcement.md'), 'LUM-0024');
  assert.equal(idFromFilename('docs/project/tickets/README.md'), null);
  assert.equal(idFromFilename(null), null);
  // A directory carrying an id must not lend it to the files beneath it.
  assert.equal(idFromFilename('docs/project/tickets/LUM-0001-epic/notes.md'), null);
});

test('every ticket file the guard selects resolves an id — no silent skips', () => {
  // The corpus check, and the one that would have caught this defect: unit tests over
  // synthetic strings never fail while 24 real files go unevaluated. This asserts over
  // the same walk `main()` performs, so it cannot pass by testing a re-implementation.
  const files = listTicketFiles(TICKETS_DIR);
  assert.ok(files.length > 0, 'expected to find ticket files');
  const unidentified = files.filter((f) => !parseTicketFile(readFileSync(f, 'utf8'), f).id);
  assert.deepEqual(unidentified, [], 'these ticket files would be skipped by evaluate()');
});

test('violation keys are stable so the baseline ratchet can match them', () => {
  const a = run([ticket()])[0].key;
  const b = run([ticket()])[0].key;
  assert.equal(a, b);
  assert.equal(a, 'LUM-0001:missing-landed');
});

// ── LUM-0272: the guard was red on every pull request ──────────────────────
//
// A developer clone has a local `main`, so the bare name resolved and this all
// worked. A CI checkout does not, git will not resolve a bare `main` against
// `refs/remotes/origin/main`, and every landed commit was therefore reported as
// unmerged — 65 false violations, on every PR, drowning any real one.

test('the base ref resolves against the local branch when there is one', () => {
  const exists = (ref) => ref === 'main';
  assert.equal(resolveBaseRef('main', exists), 'main');
});

test('falls back to the remote-tracking ref, which is the CI case', () => {
  // Exactly a fresh `actions/checkout`: full history, no local `main`.
  const exists = (ref) => ref === 'origin/main';
  assert.equal(resolveBaseRef('main', exists), 'origin/main');
});

test('falls back to the fully-qualified remote ref', () => {
  const exists = (ref) => ref === 'refs/remotes/origin/main';
  assert.equal(resolveBaseRef('main', exists), 'refs/remotes/origin/main');
});

test('prefers the local branch over the remote-tracking copy', () => {
  const exists = () => true;
  assert.equal(resolveBaseRef('main', exists), 'main');
});

test('an unresolvable base ref answers null, not a guess', () => {
  assert.equal(
    resolveBaseRef('main', () => false),
    null
  );
});

test('an explicit --base falls back within its own name only', () => {
  assert.deepEqual(baseRefCandidates('release/1.x'), [
    'release/1.x',
    'origin/release/1.x',
    'refs/remotes/origin/release/1.x',
  ]);
  assert.equal(
    resolveBaseRef('release/1.x', (ref) => ref === 'origin/release/1.x'),
    'origin/release/1.x'
  );
});

test('an unresolvable base ref must not manufacture not-merged violations', () => {
  // The caller skips ancestry entirely in this case. Modelled here as the
  // permissive `isAncestor` the caller passes, because "I cannot tell" and
  // "the work is missing" are different answers and only one is honest.
  const v = run([ticket({ landedRaw: 'commit abc1234', landedShas: ['abc1234'] })], new Map(), {
    isAncestor: () => true,
  });
  assert.deepEqual(v, []);
});

test('a real violation is still caught once the base ref does resolve', () => {
  const v = run([ticket({ landedRaw: 'commit abc1234', landedShas: ['abc1234'] })], new Map(), {
    isAncestor: () => false,
  });
  assert.equal(v.length, 1);
  assert.equal(v[0].kind, 'not-merged');
});

import assert from 'node:assert/strict';
import { test } from 'node:test';
import { evaluate, extractIssueNumber, parseTicketFile } from './check-ticket-issues.mjs';

const ticket = (over = {}) => ({
  id: 'LUM-0001',
  issueRaw: null,
  issue: null,
  ...over,
});

const run = (tickets, over = {}) => evaluate({ tickets, ...over });

test('extractIssueNumber accepts the forms a ticket actually uses', () => {
  assert.equal(extractIssueNumber('#212'), 212);
  assert.equal(extractIssueNumber('212'), 212);
  assert.equal(extractIssueNumber('  #212  '), 212);
  assert.equal(extractIssueNumber('**#212**'), 212);
  assert.equal(extractIssueNumber('#212 (board synced 2026-07-29)'), 212);
  assert.equal(extractIssueNumber('https://github.com/NumanIbnMazid/lumen/issues/212'), 212);
  assert.equal(extractIssueNumber('see https://github.com/NumanIbnMazid/lumen/issues/99'), 99);
});

test('extractIssueNumber rejects unfalsifiable claims', () => {
  // Same principle as LUM-0147's extractShas: a claim with no artifact must not pass.
  for (const v of [
    'filed',
    'yes',
    'synced',
    'see board',
    'TBD',
    'todo',
    'none',
    'n/a',
    'pending',
    '-',
    '--',
    '',
  ]) {
    assert.equal(extractIssueNumber(v), null, `expected "${v}" to name no issue`);
  }
  assert.equal(extractIssueNumber(null), null);
  assert.equal(extractIssueNumber(undefined), null);
});

test('extractIssueNumber rejects the unfilled template placeholder', () => {
  // The template ships `#<GitHub issue number — file it NOW...>`; copying the template
  // without filling it in must fail rather than read as a real issue.
  assert.equal(
    extractIssueNumber(
      '#<GitHub issue number — file it NOW, with this ticket, not in a later batch>'
    ),
    null
  );
  assert.equal(extractIssueNumber('<number>'), null);
});

test('a ticket with no Issue field is a violation', () => {
  const v = run([ticket()]);
  assert.equal(v.length, 1);
  assert.equal(v[0].kind, 'missing-issue');
  assert.equal(v[0].key, 'LUM-0001:missing-issue');
  assert.match(v[0].detail, /add \*\*Issue:\*\* #<number>/);
});

test('a ticket whose Issue field names no issue reports what it found', () => {
  const v = run([ticket({ issueRaw: 'filed' })]);
  assert.equal(v[0].kind, 'missing-issue');
  assert.match(v[0].detail, /found "filed", which names no issue/);
});

test('a ticket with a real issue number passes', () => {
  assert.deepEqual(run([ticket({ issueRaw: '#212', issue: 212 })]), []);
});

test('reproduces the LUM-0117 case — a complete ticket that was never filed as an issue', () => {
  const file = `# LUM-0117 — Make admin bonus grants persist with development admin auth

**Status:** Done
**Track:** cloud-platform
**Priority:** P0
**Owner:** Unassigned

## Acceptance criteria
- [x] grants persist
`;
  const parsed = parseTicketFile(file);
  assert.equal(parsed.id, 'LUM-0117');
  assert.equal(parsed.issue, null);

  const v = run([parsed]);
  assert.equal(v.length, 1);
  assert.equal(v[0].kind, 'missing-issue');
});

test('two tickets claiming the same issue number is a violation', () => {
  // The copy-paste failure: a sibling ticket is duplicated and the Issue line survives.
  const v = run([
    ticket({ id: 'LUM-0001', issueRaw: '#212', issue: 212 }),
    ticket({ id: 'LUM-0002', issueRaw: '#212', issue: 212 }),
  ]);
  assert.equal(v.length, 1);
  assert.equal(v[0].id, 'LUM-0002');
  assert.equal(v[0].kind, 'duplicate-issue');
  assert.match(v[0].detail, /already claimed by LUM-0001/);
});

test('distinct issue numbers do not collide', () => {
  assert.deepEqual(
    run([ticket({ id: 'LUM-0001', issue: 212 }), ticket({ id: 'LUM-0002', issue: 213 })]),
    []
  );
});

test('remote checks are skipped unless remote data is supplied', () => {
  // CI runs offline; a missing issue must not be invented as a violation.
  assert.deepEqual(run([ticket({ issue: 999999 })]), []);
});

test('an issue number pointing at a nonexistent issue is reported when verifying', () => {
  const v = run([ticket({ issue: 999999 })], { remoteTitles: new Map() });
  assert.equal(v[0].kind, 'unknown-issue');
  assert.match(v[0].detail, /#999999 does not exist/);
});

test('an issue number pointing at the wrong issue is reported when verifying', () => {
  // Reads as synced but is not — the number resolves, just not to this ticket.
  const remoteTitles = new Map([[212, 'LUM-0073 — Speaker identity v2']]);
  const v = run([ticket({ id: 'LUM-0001', issue: 212 })], { remoteTitles });
  assert.equal(v[0].kind, 'issue-mismatch');
  assert.match(v[0].detail, /does not name LUM-0001/);
});

test('a correctly titled issue passes verification', () => {
  const remoteTitles = new Map([[212, 'LUM-0073 — Speaker identity v2']]);
  assert.deepEqual(run([ticket({ id: 'LUM-0073', issue: 212 })], { remoteTitles }), []);
});

test('parseTicketFile reads Issue with trailing whitespace and markdown', () => {
  const parsed = parseTicketFile('# LUM-0042 — thing\n\n**Status:** Todo  \n**Issue:** #212   \n');
  assert.equal(parsed.id, 'LUM-0042');
  assert.equal(parsed.issue, 212);
  assert.equal(parsed.issueRaw, '#212');
});

test('parseTicketFile does not confuse Issue with another field', () => {
  const parsed = parseTicketFile(
    '# LUM-0042 — thing\n\n**Landed:** 8008560\n**Issue:** #77\n**Related:** #88\n'
  );
  assert.equal(parsed.issue, 77);
});

test('a ticket file with no id is skipped rather than crashing', () => {
  assert.deepEqual(run([ticket({ id: null })]), []);
});

test('the id falls back to the filename when the H1 has none', () => {
  // 24 of the oldest tickets are titled `# LUM — Title` with the number stripped. An
  // H1-only reader skips them, which would exempt them from this guard forever.
  const file = '# LUM — Production auth must fail closed\n\n**Status:** Done\n';
  assert.equal(parseTicketFile(file).id, null);
  assert.equal(
    parseTicketFile(file, 'docs/project/tickets/cloud/LUM-0001-production-auth-fail-closed.md').id,
    'LUM-0001'
  );
});

test('an H1 id wins over the filename when both are present', () => {
  const file = '# LUM-0042 — thing\n\n**Issue:** #7\n';
  assert.equal(parseTicketFile(file, 'some/path/LUM-0099-other.md').id, 'LUM-0042');
});

test('violation keys are stable so the baseline ratchet can match them', () => {
  const a = run([ticket()])[0].key;
  const b = run([ticket()])[0].key;
  assert.equal(a, b);
  assert.equal(a, 'LUM-0001:missing-issue');
});

import assert from 'node:assert/strict';
import test from 'node:test';
import {
  allowRedUnattended,
  classifyTicketRisk,
  parseVerificationCommands,
  resolveMode,
  shouldRunUnattended,
} from './policy.mjs';

// --- classifyTicketRisk: fail-closed is the load-bearing safety property ---

test('unknown/empty ticket is red (fail-closed)', () => {
  assert.equal(classifyTicketRisk(null), 'red');
  assert.equal(classifyTicketRisk({}), 'red');
  assert.equal(classifyTicketRisk({ title: 'do a thing', track: 'mystery' }), 'red');
});

test('docs/fixtures/board work is green', () => {
  assert.equal(classifyTicketRisk({ title: 'Transcription QA harness', track: 'ops' }), 'green');
  assert.equal(
    classifyTicketRisk({ title: 'GitHub board automation', track: 'operations' }),
    'green'
  );
  assert.equal(
    classifyTicketRisk({ title: 'Regression fixtures for core quality', track: 'desktop' }),
    'green'
  );
});

test('"Document ..." titles are green (documentation work)', () => {
  assert.equal(
    classifyTicketRisk({ title: 'Document run-log and state artifacts', track: 'operations' }),
    'green'
  );
  // but a red keyword still wins:
  assert.equal(
    classifyTicketRisk({ title: 'Document the payment flow', track: 'operations' }),
    'red'
  );
});

test('a red keyword always wins over a green one', () => {
  // "fixtures" is green, but "vendor" is red → red.
  assert.equal(
    classifyTicketRisk({ title: 'Vendor benchmark fixtures', track: 'operations' }),
    'red'
  );
});

test('UI/schema/billing/auth tickets are red', () => {
  assert.equal(classifyTicketRisk({ title: 'Desktop UI/UX redesign', track: 'desktop' }), 'red');
  assert.equal(classifyTicketRisk({ title: 'Cloud sync data platform', track: 'cloud' }), 'red');
  assert.equal(classifyTicketRisk({ title: 'Payment gateway review', track: 'cloud' }), 'red');
});

test('self-modification of the loop is always red', () => {
  assert.equal(
    classifyTicketRisk({ title: 'AI Loop engineering runner', track: 'operations' }),
    'red'
  );
  assert.equal(
    classifyTicketRisk({ title: 'tune docs', track: 'ops', path: 'scripts/ai-loop/run.mjs' }),
    'red'
  );
});

test('"dashboard" does not match the green keyword "board" (word-boundary regression)', () => {
  // "Dashboard performance" is product UI work — must NOT be green just because
  // "dashboard" contains the substring "board".
  assert.equal(
    classifyTicketRisk({
      title: 'Dashboard performance and data loading',
      track: 'dashboard-landing',
    }),
    'red'
  );
  // A real board ticket is still green.
  assert.equal(
    classifyTicketRisk({ title: 'GitHub board automation', track: 'operations' }),
    'green'
  );
});

test('the docs/ ticket PATH does not leak the "doc" green keyword (fail-closed regression)', () => {
  // Every ticket file lives under docs/project/tickets/. A product ticket with
  // no green keyword in its title/track must classify red even though its path
  // contains "docs". This is the bug the dry-run caught on LUM-0018.
  assert.equal(
    classifyTicketRisk({
      title: 'Transcription quality and latency',
      track: 'desktop-quality',
      path: 'docs/project/tickets/desktop-quality/LUM-0018-transcription-quality-and-latency.md',
    }),
    'red'
  );
});

// --- resolveMode ---

test('resolveMode default is full', () => {
  assert.equal(resolveMode({}, []), 'full');
});

test('resolveMode reads env then flag (flag wins)', () => {
  assert.equal(resolveMode({ LUMEN_LOOP_MODE: 'human' }, []), 'human');
  assert.equal(resolveMode({ LUMEN_LOOP_MODE: 'human' }, ['--mode', 'hybrid']), 'hybrid');
});

test('resolveMode clamps unknown values to full (no silent upgrade on typo)', () => {
  assert.equal(resolveMode({ LUMEN_LOOP_MODE: 'YOLO' }, []), 'full');
  assert.equal(resolveMode({}, ['--mode', 'supervised']), 'full');
});

// --- allowRedUnattended ---

test('allowRedUnattended defaults off, opt-in via flag or env', () => {
  assert.equal(allowRedUnattended({}, []), false);
  assert.equal(allowRedUnattended({}, ['--allow-red-unattended']), true);
  assert.equal(allowRedUnattended({ LUMEN_LOOP_ALLOW_RED: 'true' }, []), true);
  assert.equal(allowRedUnattended({ LUMEN_LOOP_ALLOW_RED: '0' }, []), false);
});

// --- shouldRunUnattended: full truth table ---

test('human mode never runs unattended', () => {
  assert.equal(shouldRunUnattended({ risk: 'green', mode: 'human' }), false);
  assert.equal(shouldRunUnattended({ risk: 'red', mode: 'human' }), false);
});

test('hybrid runs green unattended, gates red', () => {
  assert.equal(shouldRunUnattended({ risk: 'green', mode: 'hybrid' }), true);
  assert.equal(shouldRunUnattended({ risk: 'red', mode: 'hybrid' }), false);
});

test('full runs green unattended; red needs allowRed', () => {
  assert.equal(shouldRunUnattended({ risk: 'green', mode: 'full' }), true);
  assert.equal(shouldRunUnattended({ risk: 'red', mode: 'full', allowRed: false }), false);
  assert.equal(shouldRunUnattended({ risk: 'red', mode: 'full', allowRed: true }), true);
});

// --- parseVerificationCommands ---

test('parses backtick commands from the Verification section only', () => {
  const body = [
    '## Goals',
    '- Run `should not appear`',
    '',
    '## Verification',
    '- [ ] Run `pnpm loop:test`',
    '- [ ] Also `pnpm exec biome check scripts/ai-loop`',
    '- [ ] A prose-only step with no command',
    '',
    '## Risks',
    '- Run `also not appear`',
  ].join('\n');
  assert.deepEqual(parseVerificationCommands(body), [
    'pnpm loop:test',
    'pnpm exec biome check scripts/ai-loop',
  ]);
});

test('returns empty when no runnable commands (caller treats as red)', () => {
  const body = ['## Verification', '- [ ] Review linked docs for consistency.'].join('\n');
  assert.deepEqual(parseVerificationCommands(body), []);
  assert.deepEqual(parseVerificationCommands(''), []);
});

test('ignores backtick FILE PATHS — only real commands count', () => {
  // Regression: LUM-0032 backticks a file path in its Verification section; the
  // loop must NOT try to execute `docs/project/status-board.md` as a command.
  const body = [
    '## Verification',
    '- [ ] Confirm `docs/project/status-board.md` is updated with the current status.',
    '- [ ] Run `pnpm --filter @lumen/api typecheck`',
  ].join('\n');
  assert.deepEqual(parseVerificationCommands(body), ['pnpm --filter @lumen/api typecheck']);
});

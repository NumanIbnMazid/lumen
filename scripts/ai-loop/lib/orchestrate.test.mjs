import assert from 'node:assert/strict';
import test from 'node:test';
import { decideTurn, pickRunnable, preflightLive } from './orchestrate.mjs';

const green = { id: 'LUM-1', title: 'transcription qa harness docs', track: 'operations' };
const red = { id: 'LUM-2', title: 'desktop UI redesign', track: 'desktop-quality' };

// --- pickRunnable: keep-working + starvation tracking ---

test('pickRunnable skips a top red ticket and runs the next green (full mode)', () => {
  const r = pickRunnable([red, green], { mode: 'full', allowRed: false });
  assert.equal(r.ticket.id, 'LUM-1');
  assert.deepEqual(r.skippedRed, ['LUM-2']); // the red one waited
});

test('pickRunnable runs a red top ticket when allowRed', () => {
  const r = pickRunnable([red, green], { mode: 'full', allowRed: true });
  assert.equal(r.ticket.id, 'LUM-2');
  assert.deepEqual(r.skippedRed, []);
});

test('pickRunnable returns no ticket in human mode (all gate), records skipped reds', () => {
  const r = pickRunnable([red, green], { mode: 'human', allowRed: false });
  assert.equal(r.ticket, null);
  assert.deepEqual(r.skippedRed, ['LUM-2']);
});

test('pickRunnable on an all-red board returns null + all skipped', () => {
  const red2 = { id: 'LUM-3', title: 'billing migration', track: 'cloud' };
  const r = pickRunnable([red, red2], { mode: 'full', allowRed: false });
  assert.equal(r.ticket, null);
  assert.deepEqual(r.skippedRed, ['LUM-2', 'LUM-3']);
});

test('no ticket → none', () => {
  assert.equal(decideTurn({ ticket: null, mode: 'full', live: true }).action, 'none');
});

test('green + full + live → execute', () => {
  assert.equal(decideTurn({ ticket: green, mode: 'full', live: true }).action, 'execute');
});

test('green + full but dry-run → gate (would execute)', () => {
  const d = decideTurn({ ticket: green, mode: 'full', live: false });
  assert.equal(d.action, 'gate');
  assert.match(d.reason, /dry-run/);
});

test('red + full without allowRed → gate', () => {
  const d = decideTurn({ ticket: red, mode: 'full', allowRed: false, live: true });
  assert.equal(d.action, 'gate');
  assert.match(d.reason, /allow-red-unattended/);
});

test('red + full WITH allowRed → execute', () => {
  assert.equal(
    decideTurn({ ticket: red, mode: 'full', allowRed: true, live: true }).action,
    'execute'
  );
});

test('red + hybrid → gate; green + hybrid + live → execute', () => {
  assert.equal(decideTurn({ ticket: red, mode: 'hybrid', live: true }).action, 'gate');
  assert.equal(decideTurn({ ticket: green, mode: 'hybrid', live: true }).action, 'execute');
});

test('human mode always gates', () => {
  assert.equal(decideTurn({ ticket: green, mode: 'human', live: true }).action, 'gate');
});

// --- preflightLive (A2 enforcement) ---

test('preflight blocks when no email fallback and no override', () => {
  const r = preflightLive({ env: {}, argv: [], worktreeClean: true });
  assert.equal(r.ok, false);
  assert.ok(r.blockers.some((b) => /A2/.test(b)));
});

test('preflight passes with email fallback configured', () => {
  const r = preflightLive({
    env: { LUMEN_NOTIFY_EMAIL_CMD: 'send.sh' },
    argv: [],
    worktreeClean: true,
  });
  assert.equal(r.ok, true);
});

test('preflight passes with explicit spof override', () => {
  const r = preflightLive({ env: {}, argv: ['--allow-notify-spof'], worktreeClean: true });
  assert.equal(r.ok, true);
});

test('preflight blocks on a dirty worktree even if notify is fine', () => {
  const r = preflightLive({
    env: { LUMEN_NOTIFY_EMAIL_CMD: 'send.sh' },
    argv: [],
    worktreeClean: false,
  });
  assert.equal(r.ok, false);
  assert.ok(r.blockers.some((b) => /dirty/.test(b)));
});

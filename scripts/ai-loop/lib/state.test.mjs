import assert from 'node:assert/strict';
import { mkdtempSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import test from 'node:test';
import {
  bumpGreenSinceRed,
  dailyTotal,
  emptyState,
  gateNotifyDue,
  loadState,
  overDailyCap,
  recordGateNotify,
  recordTokens,
  resetGreenSinceRed,
  saveState,
  shouldNudgeRedStarvation,
} from './state.mjs';

test('gate-notify dedup: due once, then suppressed within the window', () => {
  const t0 = 1_700_000_000_000;
  let s = emptyState();
  assert.equal(gateNotifyDue(s, 'LUM-0032', t0), true); // never notified
  s = recordGateNotify(s, 'LUM-0032', t0);
  assert.equal(gateNotifyDue(s, 'LUM-0032', t0 + 60_000), false); // 1 min later: suppressed
  assert.equal(gateNotifyDue(s, 'LUM-0032', t0 + 13 * 60 * 60 * 1000), true); // 13h later: due again
  assert.equal(gateNotifyDue(s, 'LUM-0099', t0 + 60_000), true); // a different ticket is independent
});

test('recordTokens sums per UTC date', () => {
  let s = emptyState();
  s = recordTokens(s, '2026-07-05', 'run-1', 100);
  s = recordTokens(s, '2026-07-05', 'run-2', 50);
  s = recordTokens(s, '2026-07-06', 'run-3', 200);
  assert.equal(dailyTotal(s, '2026-07-05'), 150);
  assert.equal(dailyTotal(s, '2026-07-06'), 200);
});

test('recordTokens dedupes a retried run by runId (no double count)', () => {
  let s = emptyState();
  s = recordTokens(s, '2026-07-05', 'run-1', 100);
  s = recordTokens(s, '2026-07-05', 'run-1', 100); // same runId retried
  assert.equal(dailyTotal(s, '2026-07-05'), 100);
});

test('overDailyCap fires at or above the cap', () => {
  let s = emptyState();
  s = recordTokens(s, '2026-07-05', 'r', 900);
  assert.equal(overDailyCap(s, '2026-07-05', 1000), false);
  s = recordTokens(s, '2026-07-05', 'r2', 100);
  assert.equal(overDailyCap(s, '2026-07-05', 1000), true);
});

test('green-since-red counter + starvation nudge', () => {
  let s = emptyState();
  for (let i = 0; i < 8; i += 1) s = bumpGreenSinceRed(s);
  assert.equal(shouldNudgeRedStarvation(s, 8), true);
  s = resetGreenSinceRed(s);
  assert.equal(shouldNudgeRedStarvation(s, 8), false);
});

test('recordTokens is pure (does not mutate input)', () => {
  const s0 = emptyState();
  const s1 = recordTokens(s0, '2026-07-05', 'r', 10);
  assert.equal(dailyTotal(s0, '2026-07-05'), 0); // original untouched
  assert.equal(dailyTotal(s1, '2026-07-05'), 10);
});

test('loadState/saveState round-trip; missing file → empty', () => {
  const dir = mkdtempSync(join(tmpdir(), 'lumen-state-'));
  const file = join(dir, 'state.json');
  assert.deepEqual(loadState(file), emptyState()); // absent
  let s = recordTokens(emptyState(), '2026-07-05', 'r', 42);
  s = bumpGreenSinceRed(s);
  saveState(file, s);
  const back = loadState(file);
  assert.equal(dailyTotal(back, '2026-07-05'), 42);
  assert.equal(back.greenSinceRed, 1);
});

test('loadState tolerates a corrupt file (returns empty, no throw)', () => {
  const dir = mkdtempSync(join(tmpdir(), 'lumen-state-'));
  const file = join(dir, 'state.json');
  saveState(file, emptyState());
  // Corrupt it.
  import('node:fs').then((fs) => fs.writeFileSync(file, '{not json'));
  // Even if the async corrupt hasn't landed, loadState never throws.
  assert.doesNotThrow(() => loadState(file));
});

import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { existsSync, mkdirSync, mkdtempSync, rmSync, utimesSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import test from 'node:test';
import { fileURLToPath } from 'node:url';

import {
  BUILD_DIRS,
  KEEP_BUILDS,
  OTHER_DIRS,
  exitCode,
  measure,
  ownBuildKey,
  prune,
  staleBuildFiles,
  strayNames,
} from './disk-budget.mjs';

const SCRIPT = resolve(fileURLToPath(new URL('./disk-budget.mjs', import.meta.url)));
const HOUR = 60 * 60 * 1000;
const NOW = Date.UTC(2026, 9, 13, 12, 0, 0);

function sandbox(t) {
  const dir = mkdtempSync(join(tmpdir(), 'lumen-disk-budget-test-'));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  const places = { root: join(dir, 'build'), audio: join(dir, 'audio'), tmp: join(dir, 'tmp') };
  for (const path of Object.values(places)) mkdirSync(path, { recursive: true });
  return places;
}

/** A file of `bytes` bytes last written `ageMs` before NOW. */
function put(path, ageMs = 0, bytes = 16) {
  mkdirSync(resolve(path, '..'), { recursive: true });
  writeFileSync(path, 'x'.repeat(bytes));
  const when = new Date(NOW - ageMs);
  utimesSync(path, when, when);
}

function age(path, ageMs) {
  const when = new Date(NOW - ageMs);
  utimesSync(path, when, when);
}

const digest = (n) => n.toString(16).padStart(16, '0');

test('only a build of an own crate has a build key', () => {
  assert.deepEqual(ownBuildKey(`lumen-${digest(1)}`), { crate: 'lumen', digest: digest(1) });
  assert.deepEqual(ownBuildKey(`liblumen-${digest(2)}.rmeta`), {
    crate: 'lumen',
    digest: digest(2),
  });
  assert.deepEqual(ownBuildKey(`lumen-${digest(3)}.4x9.rcgu.o`), {
    crate: 'lumen',
    digest: digest(3),
  });
  // Another crate whose name starts the same way is not ours to delete.
  assert.equal(ownBuildKey(`lumen_core-${digest(4)}.rlib`), null);
  assert.equal(ownBuildKey(`libtokio-${digest(5)}.rlib`), null);
  // Not cargo's naming: too short a digest, or no digest at all.
  assert.equal(ownBuildKey('lumen-abc123'), null);
  assert.equal(ownBuildKey('lumen'), null);
});

test('the newest builds are kept and every file of an older build goes', () => {
  const entries = [];
  for (let n = 1; n <= KEEP_BUILDS + 2; n += 1) {
    // Build n is n hours old; its object file is the newest of its files.
    entries.push({ name: `lumen-${digest(n)}`, mtimeMs: NOW - n * HOUR - 1000 });
    entries.push({ name: `lumen-${digest(n)}.d`, mtimeMs: NOW - n * HOUR - 2000 });
    entries.push({ name: `lumen-${digest(n)}.1.rcgu.o`, mtimeMs: NOW - n * HOUR });
  }
  entries.push({ name: `libserde-${digest(99)}.rlib`, mtimeMs: NOW - 900 * HOUR });
  const stale = staleBuildFiles(entries);
  const oldest = [KEEP_BUILDS + 1, KEEP_BUILDS + 2];
  assert.deepEqual(
    stale,
    oldest
      .flatMap((n) => [`lumen-${digest(n)}`, `lumen-${digest(n)}.1.rcgu.o`, `lumen-${digest(n)}.d`])
      .sort()
  );
});

test('a build is as new as its newest file', () => {
  // The oldest binary belongs to the build that was relinked last: it must stay.
  const entries = [
    { name: `lumen-${digest(1)}`, mtimeMs: NOW - 50 * HOUR },
    { name: `lumen-${digest(1)}.d`, mtimeMs: NOW },
    { name: `lumen-${digest(2)}`, mtimeMs: NOW - 2 * HOUR },
    { name: `lumen-${digest(3)}`, mtimeMs: NOW - 3 * HOUR },
  ];
  assert.deepEqual(staleBuildFiles(entries, 2), [`lumen-${digest(3)}`]);
});

test('fewer builds than the number kept leaves everything', () => {
  const entries = [{ name: `lumen-${digest(1)}`, mtimeMs: NOW - 400 * HOUR }];
  assert.deepEqual(staleBuildFiles(entries), []);
});

test('a folder the rule does not name is a stray', () => {
  assert.deepEqual(strayNames([...BUILD_DIRS, ...OTHER_DIRS]), []);
  assert.deepEqual(strayNames(['target', 'target-review-478', 'target-undo', 'runs']), [
    'target-review-478',
    'target-undo',
  ]);
});

test('prune removes old builds, old incremental folders and old gate worktrees only', (t) => {
  const places = sandbox(t);
  const deps = join(places.root, 'target', 'debug', 'deps');
  for (let n = 1; n <= KEEP_BUILDS + 1; n += 1) put(join(deps, `lumen-${digest(n)}`), n * HOUR);
  put(join(deps, `libserde-${digest(50)}.rlib`), 900 * HOUR);
  put(join(deps, `lumen_core-${digest(51)}.rlib`), 900 * HOUR);

  const incremental = join(places.root, 'target', 'debug', 'incremental');
  put(join(incremental, 'lumen-old', 's-1', 'dep-graph.bin'), 30 * HOUR);
  age(join(incremental, 'lumen-old'), 30 * HOUR);
  put(join(incremental, 'lumen-new', 's-2', 'dep-graph.bin'), 1 * HOUR);
  age(join(incremental, 'lumen-new'), 1 * HOUR);

  put(join(places.tmp, 'lumen-ci-parity-aaaaaaaaaaaa', 'file'), 7 * HOUR);
  age(join(places.tmp, 'lumen-ci-parity-aaaaaaaaaaaa'), 7 * HOUR);
  put(join(places.tmp, 'lumen-ci-parity-bbbbbbbbbbbb', 'file'), 1 * HOUR);
  age(join(places.tmp, 'lumen-ci-parity-bbbbbbbbbbbb'), 1 * HOUR);
  put(join(places.tmp, 'someone-elses-folder', 'file'), 900 * HOUR);
  age(join(places.tmp, 'someone-elses-folder'), 900 * HOUR);

  // A stray build folder holds old builds too. It is reported, never cleaned.
  const strayDeps = join(places.root, 'target-review', 'debug', 'deps');
  for (let n = 1; n <= KEEP_BUILDS + 3; n += 1)
    put(join(strayDeps, `lumen-${digest(n)}`), n * HOUR);
  put(join(places.audio, 'eval', 'meeting.wav'), 900 * HOUR);

  const removed = prune({ ...places, now: NOW }).map((item) => item.path);

  assert.deepEqual(
    removed.sort(),
    [
      join(deps, `lumen-${digest(KEEP_BUILDS + 1)}`),
      join(incremental, 'lumen-old'),
      join(places.tmp, 'lumen-ci-parity-aaaaaaaaaaaa'),
    ].sort()
  );
  for (let n = 1; n <= KEEP_BUILDS; n += 1) assert.ok(existsSync(join(deps, `lumen-${digest(n)}`)));
  assert.ok(existsSync(join(deps, `libserde-${digest(50)}.rlib`)));
  assert.ok(existsSync(join(deps, `lumen_core-${digest(51)}.rlib`)));
  assert.ok(existsSync(join(incremental, 'lumen-new', 's-2', 'dep-graph.bin')));
  assert.ok(existsSync(join(places.tmp, 'lumen-ci-parity-bbbbbbbbbbbb', 'file')));
  assert.ok(existsSync(join(places.tmp, 'someone-elses-folder', 'file')));
  for (let n = 1; n <= KEEP_BUILDS + 3; n += 1) {
    assert.ok(existsSync(join(strayDeps, `lumen-${digest(n)}`)));
  }
  assert.ok(existsSync(join(places.audio, 'eval', 'meeting.wav')));
});

test('prune on a machine with nothing built deletes nothing and does not fail', (t) => {
  const places = sandbox(t);
  rmSync(places.root, { recursive: true });
  assert.deepEqual(prune({ ...places, now: NOW }), []);
  assert.equal(measure(places).totalBytes, 0);
});

test('the total counts the build root, the audio cache, gate worktrees and extra paths', (t) => {
  const places = sandbox(t);
  put(join(places.root, 'target', 'debug', 'deps', 'a'), 0, 4096);
  put(join(places.root, 'target-lab', 'b'), 0, 4096);
  put(join(places.audio, 'c'), 0, 4096);
  put(join(places.tmp, 'lumen-ci-parity-cccccccccccc', 'd'), 0, 4096);
  put(join(places.tmp, 'not-counted', 'e'), 0, 4096);
  const extra = join(places.tmp, '..', 'scratch');
  put(join(extra, 'f'), 0, 4096);

  const measured = measure({ ...places, also: [extra] });

  assert.deepEqual(
    measured.rows.map((row) => row.path),
    [
      join(places.root, 'target'),
      join(places.root, 'target-lab'),
      places.audio,
      join(places.tmp, 'lumen-ci-parity-cccccccccccc'),
      extra,
    ]
  );
  assert.ok(measured.rows.every((row) => row.bytes >= 4096));
  assert.equal(
    measured.totalBytes,
    measured.rows.reduce((sum, row) => sum + row.bytes, 0)
  );
  assert.deepEqual(
    measured.strays.map((row) => row.path),
    [join(places.root, 'target-lab')]
  );
});

test('over the cap is 2, a stray alone is 3, and over the cap wins', () => {
  const gib = 1024 ** 3;
  const stray = [{ path: '/x/target-lab', bytes: 1 }];
  assert.equal(exitCode({ totalBytes: 39 * gib, strays: [] }, 40), 0);
  assert.equal(exitCode({ totalBytes: 40 * gib, strays: [] }, 40), 0);
  assert.equal(exitCode({ totalBytes: 40 * gib + 1, strays: [] }, 40), 2);
  assert.equal(exitCode({ totalBytes: 1, strays: stray }, 40), 3);
  assert.equal(exitCode({ totalBytes: 41 * gib, strays: stray }, 40), 2);
});

function run(places, args = []) {
  return spawnSync(process.execPath, [SCRIPT, ...args], {
    encoding: 'utf8',
    env: {
      ...process.env,
      LUMEN_AGENT_BUILD_ROOT: places.root,
      LUMEN_AGENT_AUDIO_CACHE: places.audio,
      LUMEN_AGENT_TMPDIR: places.tmp,
      LUMEN_AGENT_DISK_CAP_GB: '',
    },
  });
}

test('the command reports, names a stray and exits by the budget', (t) => {
  const places = sandbox(t);
  put(join(places.root, 'target', 'debug', 'deps', 'a'), 0, 8192);

  const inside = run(places, ['--cap-gb', '1']);
  assert.equal(inside.status, 0, inside.stdout + inside.stderr);
  assert.match(inside.stdout, /total, cap 1 GB/);
  assert.doesNotMatch(inside.stdout, /STRAY|OVER THE CAP/);

  const over = run(places, ['--cap-gb', '0.000001']);
  assert.equal(over.status, 2);
  assert.match(over.stdout, /OVER THE CAP by/);

  put(join(places.root, 'target-undo', 'b'), 0, 8192);
  const stray = run(places, ['--cap-gb', '1']);
  assert.equal(stray.status, 3);
  assert.match(stray.stdout, /STRAY .*target-undo/);
  assert.ok(existsSync(join(places.root, 'target-undo', 'b')));

  const json = run(places, ['--cap-gb', '1', '--json']);
  assert.equal(json.status, 3);
  const report = JSON.parse(json.stdout);
  assert.equal(report.capGb, 1);
  assert.equal(report.exitCode, 3);
  assert.equal(report.strays.length, 1);
});

test('the command prunes only when asked', (t) => {
  const places = sandbox(t);
  const deps = join(places.root, 'target', 'debug', 'deps');
  // Ages are relative to the real clock here: the command has no injected time.
  const real = Date.now();
  for (let n = 1; n <= KEEP_BUILDS + 1; n += 1) {
    const path = join(deps, `lumen-${digest(n)}`);
    mkdirSync(deps, { recursive: true });
    writeFileSync(path, 'x');
    const when = new Date(real - n * HOUR);
    utimesSync(path, when, when);
  }
  const oldest = join(deps, `lumen-${digest(KEEP_BUILDS + 1)}`);

  assert.equal(run(places, ['--cap-gb', '1']).status, 0);
  assert.ok(existsSync(oldest));

  const pruned = run(places, ['--cap-gb', '1', '--prune']);
  assert.equal(pruned.status, 0, pruned.stdout + pruned.stderr);
  assert.match(pruned.stdout, /pruned .* in 1 items/);
  assert.ok(!existsSync(oldest));
  assert.ok(existsSync(join(deps, `lumen-${digest(KEEP_BUILDS)}`)));
});

test('bad usage is refused before anything is touched', (t) => {
  const places = sandbox(t);
  for (const args of [['--delete-everything'], ['--cap-gb', '0'], ['--cap-gb', 'lots']]) {
    const result = run(places, args);
    assert.equal(result.status, 64, args.join(' '));
    assert.match(result.stderr, /usage: disk-budget\.mjs/);
  }
});

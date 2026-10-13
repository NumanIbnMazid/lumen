import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import {
  existsSync,
  linkSync,
  mkdirSync,
  mkdtempSync,
  realpathSync,
  rmSync,
  symlinkSync,
  utimesSync,
  writeFileSync,
} from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join, resolve } from 'node:path';
import test from 'node:test';
import { fileURLToPath } from 'node:url';

import {
  BUILD_DIRS,
  BUILD_MAX_AGE_MS,
  DEFAULT_CAP_GB,
  GATE_WORKTREE_MAX_AGE_MS,
  INCREMENTAL_MAX_AGE_MS,
  OTHER_DIRS,
  WORKTREE_SEARCH_DEPTH,
  buildDirsIn,
  exitCode,
  linkedWorktrees,
  measure,
  ownArtifact,
  prune,
  sizeOf,
  staleFiles,
  strayNames,
} from './disk-budget.mjs';

const SCRIPT = resolve(fileURLToPath(new URL('./disk-budget.mjs', import.meta.url)));
const MINUTE = 60 * 1000;
const HOUR = 60 * MINUTE;
const MIB = 1024 * 1024;
const NOW = Date.UTC(2026, 9, 13, 12, 0, 0);
const BUILD = 'lumen-0123456789abcdef';

/**
 * A private folder holding a build root, an audio cache and a temporary folder. `cache` is
 * what XDG_CACHE_HOME points at when the command is run, so its defaults land here too.
 */
function sandbox(t) {
  const dir = realpathSync(mkdtempSync(join(tmpdir(), 'lumen-disk-budget-test-')));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  const cache = join(dir, 'cache');
  const places = {
    dir,
    cache,
    root: join(cache, 'lumen-agent-build'),
    audio: join(cache, 'lumen'),
    tmp: join(dir, 'tmp'),
  };
  for (const path of [places.root, places.audio, places.tmp]) mkdirSync(path, { recursive: true });
  return places;
}

function age(path, ageMs, now = NOW) {
  const when = new Date(now - ageMs);
  utimesSync(path, when, when);
}

/** A file of `bytes` bytes last written `ageMs` before `now`. */
function put(path, ageMs = 0, bytes = 16, now = NOW) {
  mkdirSync(dirname(path), { recursive: true });
  writeFileSync(path, 'x'.repeat(bytes));
  age(path, ageMs, now);
}

/** The object files of one rebuild of `build`: two units, named as an incremental build does. */
function generation(deps, build, token, ageMs, bytes = 16, now = NOW) {
  const names = [`${build}.unit0aa.${token}.rcgu.o`, `${build}.unit1bb.${token}.rcgu.o`];
  for (const name of names) put(join(deps, name), ageMs, bytes, now);
  return names;
}

/** Every order of a short list: a rule must not depend on the order files are listed in. */
function orders(list) {
  if (list.length <= 1) return [list];
  return list.flatMap((item, index) =>
    orders([...list.slice(0, index), ...list.slice(index + 1)]).map((rest) => [item, ...rest])
  );
}

test('the cap and the ages are the ones the rule states', () => {
  // AGENTIC-WORKFLOW.md 7.4 quotes these figures. Change both or neither.
  assert.equal(DEFAULT_CAP_GB, 40);
  assert.equal(BUILD_MAX_AGE_MS, 7 * 24 * HOUR);
  assert.equal(INCREMENTAL_MAX_AGE_MS, 24 * HOUR);
  assert.equal(GATE_WORKTREE_MAX_AGE_MS, 6 * HOUR);
  assert.equal(WORKTREE_SEARCH_DEPTH, 4);
});

test('an artifact of an own crate is read by its build and its generation', () => {
  assert.deepEqual(ownArtifact(BUILD), { crate: 'lumen', build: BUILD, generation: null });
  assert.deepEqual(ownArtifact(`${BUILD}.d`), { crate: 'lumen', build: BUILD, generation: null });
  assert.deepEqual(ownArtifact(`lib${BUILD}.rmeta`), {
    crate: 'lumen',
    build: BUILD,
    generation: null,
  });
  // An incremental build: <build>.<unit>.<generation>.rcgu.o
  assert.equal(ownArtifact(`${BUILD}.00l2bg7cutj0q61x.016o0of.rcgu.o`).generation, '016o0of');
  // A non-incremental build: <build>.<crate>.<generation>-cgu.<n>.rcgu.o
  assert.equal(
    ownArtifact(`${BUILD}.lumen.80b9c2db3865710-cgu.07.rcgu.o`).generation,
    '80b9c2db3865710'
  );
});

test('nothing that is not a build of an own crate is read as one', () => {
  // Another crate whose name starts the same way is not ours to delete.
  assert.equal(ownArtifact('lumen_core-0123456789abcdef.rlib'), null);
  assert.equal(ownArtifact('lumen2-0123456789abcdef.rlib'), null);
  assert.equal(ownArtifact('my_lumen-0123456789abcdef.rlib'), null);
  assert.equal(ownArtifact('libtokio-0123456789abcdef.rlib'), null);
  assert.equal(ownArtifact('tokio-0123456789abcdef.tokio.80b9c2db3865710-cgu.0.rcgu.o'), null);
  // Not cargo's naming: a digest that is too short, too long, or missing.
  assert.equal(ownArtifact('lumen-abc123'), null);
  assert.equal(ownArtifact('lumen-0123456789abcdef0'), null);
  assert.equal(ownArtifact('lumen-0123456789abcdefx.d'), null);
  assert.equal(ownArtifact('lumen-0123456789ABCDEF'), null);
  assert.equal(ownArtifact('lumen'), null);
  assert.equal(ownArtifact('lumen.d'), null);
});

test('every generation of object files but the newest is stale, in whatever order they are listed', () => {
  const fixed = [
    { name: BUILD, mtimeMs: NOW - 2 * MINUTE },
    { name: `${BUILD}.d`, mtimeMs: NOW - 2 * MINUTE },
    { name: `lib${BUILD}.rmeta`, mtimeMs: NOW - 9 * HOUR },
    // A dependency with the same shape of name, far older, is not ours.
    { name: 'serde-fedcba9876543210.serde.aaa-cgu.0.rcgu.o', mtimeMs: NOW - 900 * HOUR },
    { name: 'serde-fedcba9876543210.serde.bbb-cgu.0.rcgu.o', mtimeMs: NOW - 800 * HOUR },
  ];
  const sets = [
    ['old1', 9 * HOUR],
    ['new1', 2 * MINUTE],
    ['old2', 5 * HOUR],
  ].map(([token, ageMs]) => [
    { name: `${BUILD}.unit0aa.${token}.rcgu.o`, mtimeMs: NOW - ageMs },
    { name: `${BUILD}.unit1bb.${token}.rcgu.o`, mtimeMs: NOW - ageMs - MINUTE },
  ]);
  for (const order of orders(sets)) {
    assert.deepEqual(staleFiles([...order.flat(), ...fixed], NOW), [
      `${BUILD}.unit0aa.old1.rcgu.o`,
      `${BUILD}.unit0aa.old2.rcgu.o`,
      `${BUILD}.unit1bb.old1.rcgu.o`,
      `${BUILD}.unit1bb.old2.rcgu.o`,
    ]);
  }
});

test('a generation is as new as its newest file, in whatever order they are listed', () => {
  // Generation `a` holds the oldest file of all and also the newest: it is the one in use.
  const entries = [
    { name: `${BUILD}.unit0aa.a.rcgu.o`, mtimeMs: NOW - 50 * HOUR },
    { name: `${BUILD}.unit1bb.a.rcgu.o`, mtimeMs: NOW },
    { name: `${BUILD}.unit0aa.b.rcgu.o`, mtimeMs: NOW - HOUR },
    { name: `${BUILD}.unit1bb.b.rcgu.o`, mtimeMs: NOW - HOUR },
  ];
  for (const order of orders(entries)) {
    assert.deepEqual(staleFiles(order, NOW), [
      `${BUILD}.unit0aa.b.rcgu.o`,
      `${BUILD}.unit1bb.b.rcgu.o`,
    ]);
  }
});

test('generations tied for newest all stay', () => {
  // A rebuild that recompiles nothing gives the unchanged files new names and leaves their
  // times alone, so the two sets tie. Which one the binary reads cannot be told: keep both.
  const entries = [
    { name: `${BUILD}.unit0aa.first.rcgu.o`, mtimeMs: NOW - HOUR },
    { name: `${BUILD}.unit0aa.again.rcgu.o`, mtimeMs: NOW - HOUR },
    { name: `${BUILD}.unit0aa.older.rcgu.o`, mtimeMs: NOW - 2 * HOUR },
  ];
  for (const order of orders(entries)) {
    assert.deepEqual(staleFiles(order, NOW), [`${BUILD}.unit0aa.older.rcgu.o`]);
  }
});

test('each build keeps its own newest generation', () => {
  // The test binary, a lint check and the app binary are three builds, each in use.
  const other = 'lumen-fedcba9876543210';
  const entries = [
    { name: `${BUILD}.unit0aa.a.rcgu.o`, mtimeMs: NOW - 3 * HOUR },
    { name: `${BUILD}.unit0aa.b.rcgu.o`, mtimeMs: NOW - 2 * HOUR },
    { name: `${other}.unit0aa.c.rcgu.o`, mtimeMs: NOW - 30 * HOUR },
    { name: `${other}.unit0aa.d.rcgu.o`, mtimeMs: NOW - 40 * HOUR },
    { name: `lib${other}.rmeta`, mtimeMs: NOW - 30 * HOUR },
  ];
  assert.deepEqual(staleFiles(entries, NOW), [
    `${BUILD}.unit0aa.a.rcgu.o`,
    `${other}.unit0aa.d.rcgu.o`,
  ]);
});

test('a build nothing has written for a week goes whole, and not a moment sooner', () => {
  const names = [BUILD, `${BUILD}.d`, `${BUILD}.unit0aa.a.rcgu.o`];
  const at = (ageMs) => names.map((name) => ({ name, mtimeMs: NOW - ageMs }));
  assert.deepEqual(staleFiles(at(BUILD_MAX_AGE_MS + 1), NOW), [...names].sort());
  assert.deepEqual(staleFiles(at(BUILD_MAX_AGE_MS), NOW), []);
  // One fresh file keeps the build, wherever it comes in the listing.
  const mixed = [...at(BUILD_MAX_AGE_MS + HOUR), { name: `lib${BUILD}.rmeta`, mtimeMs: NOW }];
  for (const order of orders(mixed)) assert.deepEqual(staleFiles(order, NOW), []);
});

test('a folder the rule does not name is a stray', () => {
  assert.deepEqual(strayNames([...BUILD_DIRS, ...OTHER_DIRS]), []);
  assert.deepEqual(strayNames(['target', 'target-review-478', 'target-undo', 'runs']), [
    'target-review-478',
    'target-undo',
  ]);
});

test('prune deletes replaced object files and stale incremental folders, in both build folders', (t) => {
  const places = sandbox(t);
  const expected = [];
  const kept = [];
  for (const profile of [
    join(places.root, 'target', 'debug'),
    join(places.root, 'target-opt', 'debug'),
    join(places.root, 'target', 'aarch64-apple-darwin', 'release'),
  ]) {
    const deps = join(profile, 'deps');
    put(join(deps, BUILD), 2 * MINUTE);
    put(join(deps, `${BUILD}.d`), 2 * MINUTE);
    kept.push(join(deps, BUILD), join(deps, `${BUILD}.d`));
    expected.push(...generation(deps, BUILD, 'old', 3 * HOUR).map((n) => join(deps, n)));
    kept.push(...generation(deps, BUILD, 'new', 2 * MINUTE).map((n) => join(deps, n)));
    // A dependency, and another crate whose name starts like ours: both far older.
    put(join(deps, 'libserde-fedcba9876543210.rlib'), 900 * HOUR);
    put(join(deps, 'lumen_core-fedcba9876543210.core.x-cgu.0.rcgu.o'), 900 * HOUR);
    kept.push(join(deps, 'libserde-fedcba9876543210.rlib'));
    kept.push(join(deps, 'lumen_core-fedcba9876543210.core.x-cgu.0.rcgu.o'));
    // The same names directly in the profile folder are not build leftovers: cargo puts the
    // finished binary there.
    put(join(profile, BUILD), 900 * HOUR);
    put(join(profile, `${BUILD}.unit0aa.old.rcgu.o`), 900 * HOUR);
    kept.push(join(profile, BUILD), join(profile, `${BUILD}.unit0aa.old.rcgu.o`));

    const incremental = join(profile, 'incremental');
    put(join(incremental, 'lumen-stale', 's-1', 'dep-graph.bin'), 0);
    age(join(incremental, 'lumen-stale'), INCREMENTAL_MAX_AGE_MS + MINUTE);
    put(join(incremental, 'lumen-fresh', 's-2', 'dep-graph.bin'), 0);
    age(join(incremental, 'lumen-fresh'), INCREMENTAL_MAX_AGE_MS - MINUTE);
    expected.push(join(incremental, 'lumen-stale'));
    kept.push(join(incremental, 'lumen-fresh', 's-2', 'dep-graph.bin'));
  }
  // A build folder two levels below a target triple is not a profile: it is not walked.
  const deep = join(places.root, 'target', 'a', 'b', 'debug', 'deps');
  kept.push(...generation(deep, BUILD, 'old', 3 * HOUR).map((n) => join(deep, n)));
  generation(deep, BUILD, 'new', 2 * MINUTE);
  // None of these is the tool's to delete, however old.
  const strayDeps = join(places.root, 'target-review', 'debug', 'deps');
  kept.push(...generation(strayDeps, BUILD, 'old', 900 * HOUR).map((n) => join(strayDeps, n)));
  kept.push(...generation(strayDeps, BUILD, 'new', 800 * HOUR).map((n) => join(strayDeps, n)));
  for (const path of [
    join(places.root, 'bin', BUILD),
    join(places.root, 'runs', 'a-run', 'recording.wav'),
    join(places.audio, 'eval', 'meeting.wav'),
    join(places.tmp, 'someone-elses-folder', 'file'),
  ]) {
    put(path, 900 * HOUR);
    kept.push(path);
  }
  age(join(places.tmp, 'someone-elses-folder'), 900 * HOUR);

  const { removed, failed, skipped } = prune({ ...places, now: NOW });

  assert.deepEqual([...removed].sort(), [...expected].sort());
  assert.deepEqual(failed, []);
  assert.deepEqual(skipped, []);
  for (const path of expected) assert.ok(!existsSync(path), `still there: ${path}`);
  for (const path of kept) assert.ok(existsSync(path), `gone: ${path}`);
});

test('of the gate folders in the temporary folder only old leftovers go', (t) => {
  const places = sandbox(t);
  const gate = (name) => join(places.tmp, `lumen-ci-parity-${name}`);
  // What a finished run left: the worktree is gone, a build step wrote a file afterwards.
  put(join(gate('finished0000'), 'apps', 'desktop', 'leftover'), 0);
  age(gate('finished0000'), GATE_WORKTREE_MAX_AGE_MS + MINUTE);
  // Still a worktree (it has its `.git`), of this checkout or another: somebody kept it,
  // or a run was interrupted. However old, it is not this tool's to delete.
  put(join(gate('keptworktree'), '.git'), 0);
  put(join(gate('keptworktree'), 'apps', 'edited.rs'), 0);
  age(gate('keptworktree'), 900 * HOUR);
  // A young one may belong to a run in progress, `.git` or not.
  put(join(gate('inprogress00'), 'apps', 'file'), 0);
  age(gate('inprogress00'), GATE_WORKTREE_MAX_AGE_MS - MINUTE);
  // A link named like a gate folder is nobody's worktree; what it points at stays.
  put(join(places.dir, 'precious', 'file'), 0);
  symlinkSync(join(places.dir, 'precious'), gate('alinkedone00'));

  const run = (tmp) => prune({ root: places.root, tmp, now: NOW });
  // Reached through a link, as the temporary folder is on macOS, the answer is the same.
  const linkedTmp = join(places.dir, 'tmp-by-link');
  symlinkSync(places.tmp, linkedTmp);
  assert.deepEqual(run(linkedTmp).removed, [join(linkedTmp, 'lumen-ci-parity-finished0000')]);
  assert.deepEqual(run(places.tmp).removed, []);

  assert.ok(!existsSync(gate('finished0000')));
  assert.ok(existsSync(join(gate('keptworktree'), 'apps', 'edited.rs')));
  assert.ok(existsSync(join(gate('inprogress00'), 'apps', 'file')));
  assert.ok(existsSync(join(places.dir, 'precious', 'file')));

  const measured = measure({ ...places, now: NOW });
  assert.deepEqual(
    measured.rows
      .filter((row) => row.path.startsWith(places.tmp))
      .map((row) => [row.path, row.stray, row.note]),
    [
      [gate('inprogress00'), null, null],
      [gate('keptworktree'), 'a worktree of the local CI gate left behind', null],
    ]
  );
});

test('an old leftover of the gate is named as what --prune removes, and is not a stray', (t) => {
  const places = sandbox(t);
  const left = join(places.tmp, 'lumen-ci-parity-finished0000');
  put(join(left, 'apps', 'leftover'), 0);
  age(left, GATE_WORKTREE_MAX_AGE_MS + MINUTE);
  const measured = measure({ ...places, now: NOW });
  assert.deepEqual(
    measured.rows.filter((row) => row.path === left).map((row) => [row.stray, row.note]),
    [[null, 'left by a finished run of the local CI gate: --prune removes it']]
  );
  assert.deepEqual(measured.strays, []);
});

test('prune does not follow a symbolic link, at any level', (t) => {
  const places = sandbox(t);
  // Somebody else's folder, with files that would be stale if they sat in a build folder.
  const elsewhere = join(places.dir, 'elsewhere');
  const outside = [
    ...generation(join(elsewhere, 'deps'), BUILD, 'old', 3 * HOUR),
    ...generation(join(elsewhere, 'deps'), BUILD, 'new', 2 * MINUTE),
  ].map((name) => join(elsewhere, 'deps', name));
  put(join(elsewhere, 'incremental', 'lumen-stale', 'file'), 0);
  age(join(elsewhere, 'incremental', 'lumen-stale'), 900 * HOUR);
  put(join(elsewhere, 'debug', 'deps', `${BUILD}.unit0aa.old.rcgu.o`), 3 * HOUR);
  put(join(elsewhere, 'debug', 'deps', `${BUILD}.unit0aa.new.rcgu.o`), 2 * MINUTE);
  outside.push(
    join(elsewhere, 'incremental', 'lumen-stale', 'file'),
    join(elsewhere, 'debug', 'deps', `${BUILD}.unit0aa.old.rcgu.o`)
  );

  const debug = join(places.root, 'target', 'debug');
  mkdirSync(debug, { recursive: true });
  symlinkSync(join(elsewhere, 'deps'), join(debug, 'deps'));
  symlinkSync(join(elsewhere, 'incremental'), join(debug, 'incremental'));
  // A whole profile that is a link, and a whole build folder that is a link.
  symlinkSync(join(elsewhere, 'debug'), join(places.root, 'target', 'release'));
  symlinkSync(elsewhere, join(places.root, 'target-opt'));

  const { removed, skipped } = prune({ ...places, now: NOW });

  assert.deepEqual(removed, []);
  for (const path of outside) assert.ok(existsSync(path), `gone: ${path}`);
  assert.deepEqual(
    [...skipped].sort(),
    [
      join(debug, 'deps'),
      join(debug, 'incremental'),
      join(places.root, 'target', 'release'),
      join(places.root, 'target-opt'),
    ].sort()
  );

  // A build root that is itself a link is not walked either.
  const realDeps = join(places.dir, 'real-root', 'target', 'debug', 'deps');
  const victims = generation(realDeps, BUILD, 'old', HOUR);
  generation(realDeps, BUILD, 'new', 0);
  const linkedRoot = join(places.dir, 'linked-root');
  symlinkSync(join(places.dir, 'real-root'), linkedRoot);
  const linked = prune({ root: linkedRoot, now: NOW });
  assert.deepEqual(linked.removed, []);
  assert.deepEqual(linked.skipped, [linkedRoot]);
  for (const name of victims) assert.ok(existsSync(join(realDeps, name)));
});

test('a stale link inside an incremental folder is removed without touching what it points at', (t) => {
  const places = sandbox(t);
  const precious = join(places.dir, 'precious');
  put(join(precious, 'file'), 0);
  const incremental = join(places.root, 'target', 'debug', 'incremental');
  mkdirSync(join(places.root, 'target', 'debug', 'deps'), { recursive: true });
  mkdirSync(incremental, { recursive: true });
  // A link's own time cannot be set everywhere, so prune is run from the far future.
  symlinkSync(precious, join(incremental, 'lumen-link'));
  const later = Date.now() + INCREMENTAL_MAX_AGE_MS + HOUR;

  const { removed } = prune({ root: places.root, now: later });

  assert.deepEqual(removed, [join(incremental, 'lumen-link')]);
  assert.ok(existsSync(join(precious, 'file')));
});

/** Two build folders with a replaced set each; the first one's `deps` cannot be written. */
function oneLockedFolder(places, now) {
  const locked = join(places.root, 'target', 'debug', 'deps');
  const open = join(places.root, 'target-opt', 'debug', 'deps');
  const stuck = generation(locked, BUILD, 'old', HOUR, 16, now).map((name) => join(locked, name));
  generation(locked, BUILD, 'new', 0, 16, now);
  const free = generation(open, BUILD, 'old', HOUR, 16, now).map((name) => join(open, name));
  generation(open, BUILD, 'new', 0, 16, now);
  return { locked, stuck, free };
}

function whileReadOnly(folder, work) {
  spawnSync('chmod', ['555', folder]);
  try {
    return work();
  } finally {
    spawnSync('chmod', ['755', folder]);
  }
}

const AS_ROOT = process.getuid?.() === 0;

test(
  'a file that cannot be deleted is reported and the rest still goes',
  { skip: AS_ROOT },
  (t) => {
    const places = sandbox(t);
    const { locked, stuck, free } = oneLockedFolder(places, NOW);

    const { removed, failed } = whileReadOnly(locked, () => prune({ ...places, now: NOW }));

    assert.deepEqual(failed.map((item) => item.path).sort(), [...stuck].sort());
    assert.deepEqual([...removed].sort(), [...free].sort());
    assert.equal(exitCode({ totalBytes: 0, strays: [] }, 40, failed), 1);
  }
);

test('prune on a machine with nothing built deletes nothing and does not fail', (t) => {
  const places = sandbox(t);
  rmSync(places.root, { recursive: true });
  assert.deepEqual(prune({ ...places, now: NOW }), { removed: [], failed: [], skipped: [] });
  assert.equal(measure({ ...places, now: NOW }).totalBytes, 0);
});

test('a size is what a path holds on disk, counted once', (t) => {
  const places = sandbox(t);
  const big = join(places.dir, 'sizes', 'big');
  put(big, 0, 3 * MIB);
  put(join(places.dir, 'sizes', 'small'), 0, 4096);
  const whole = sizeOf(join(places.dir, 'sizes'));
  assert.ok(whole >= 3 * MIB + 4096 && whole < 3 * MIB + 4096 + MIB, `${whole}`);
  assert.ok(sizeOf(big) >= 3 * MIB);
  assert.equal(sizeOf(join(places.dir, 'missing')), 0);

  // A second name for the same file adds nothing. A link to a folder counts as a link.
  linkSync(big, join(places.dir, 'sizes', 'big-again'));
  symlinkSync(join(places.dir, 'sizes'), join(places.dir, 'sizes', 'loop'));
  const again = sizeOf(join(places.dir, 'sizes'));
  assert.ok(again >= whole && again < whole + 64 * 1024, `${again} against ${whole}`);
  symlinkSync(join(places.dir, 'sizes'), join(places.dir, 'link-to-sizes'));
  assert.ok(sizeOf(join(places.dir, 'link-to-sizes')) <= 4096);

  // With one `seen`, a folder reached a second time adds nothing, nor does a folder inside
  // one already counted.
  const seen = new Set();
  const first = sizeOf(join(places.dir, 'sizes'), seen);
  assert.ok(first >= whole);
  assert.equal(sizeOf(join(places.dir, 'sizes'), seen), 0);
  put(join(places.dir, 'outer', 'inner', 'file'), 0, MIB);
  const fresh = new Set();
  assert.ok(sizeOf(join(places.dir, 'outer'), fresh) >= MIB);
  assert.equal(sizeOf(join(places.dir, 'outer', 'inner'), fresh), 0);
});

test('a build folder is found wherever it sits in the top levels of a worktree', (t) => {
  const places = sandbox(t);
  const worktree = join(places.dir, 'wt');
  const mark = (path, kind) => {
    if (kind === 'info') put(join(path, '.rustc_info.json'), 0);
    else {
      put(join(path, 'CACHEDIR.TAG'), 0);
      put(join(path, kind, 'deps', 'x'), 0);
    }
  };
  // Where cargo builds without CARGO_TARGET_DIR, where two scripts of this repository
  // build, and one four levels down.
  mark(join(worktree, 'apps', 'desktop', 'src-tauri', 'target'), 'debug');
  mark(join(worktree, '.qa-fixtures', 'meeting-replay-target'), 'info');
  mark(join(worktree, 'target'), 'release');
  mark(join(worktree, 'a', 'b', 'c', 'deep-target'), 'info');
  // Not found: five levels down; inside node_modules or .git; a build folder inside a
  // build folder; a folder with only one of the two marks; a link to a build folder.
  mark(join(worktree, 'a', 'b', 'c', 'd', 'too-deep'), 'info');
  mark(join(worktree, 'node_modules', 'pkg', 'target'), 'info');
  mark(join(worktree, '.git', 'target'), 'info');
  mark(join(worktree, 'target', 'nested'), 'info');
  put(join(worktree, 'docs', 'CACHEDIR.TAG'), 0);
  put(join(worktree, 'tools', 'debug', 'x'), 0);
  symlinkSync(join(worktree, 'target'), join(worktree, 'linked-target'));

  assert.deepEqual(buildDirsIn(worktree), [
    join(worktree, '.qa-fixtures', 'meeting-replay-target'),
    join(worktree, 'a', 'b', 'c', 'deep-target'),
    join(worktree, 'apps', 'desktop', 'src-tauri', 'target'),
    join(worktree, 'target'),
  ]);
  assert.deepEqual(buildDirsIn(join(places.dir, 'no-such-worktree')), []);
  symlinkSync(worktree, join(places.dir, 'linked-wt'));
  assert.deepEqual(buildDirsIn(join(places.dir, 'linked-wt')), []);
});

test('the main checkout is not one of the worktrees searched', () => {
  // What `git worktree list --porcelain` prints: the main checkout first, then the linked
  // ones, a detached one and a bare-looking line included.
  const porcelain = [
    'worktree /repo/lumen',
    'HEAD 1111111111111111111111111111111111111111',
    'branch refs/heads/main',
    '',
    'worktree /repo/lumen-worktrees/a fix',
    'HEAD 2222222222222222222222222222222222222222',
    'branch refs/heads/fix/a',
    '',
    'worktree /private/var/folders/x/T/lumen-ci-parity-333333333333',
    'HEAD 3333333333333333333333333333333333333333',
    'detached',
    '',
  ].join('\n');
  assert.deepEqual(linkedWorktrees(porcelain), [
    '/repo/lumen-worktrees/a fix',
    '/private/var/folders/x/T/lumen-ci-parity-333333333333',
  ]);
  assert.deepEqual(linkedWorktrees('worktree /repo/lumen\nHEAD 1\n'), []);
  assert.deepEqual(linkedWorktrees(''), []);
});

test('the total counts every watched place once, and says which are strays', (t) => {
  const places = sandbox(t);
  put(join(places.root, 'target', 'debug', 'deps', 'a'), 0, MIB);
  put(join(places.root, 'target-lab', 'b'), 0, MIB);
  put(join(places.root, 'bin', 'c'), 0, MIB);
  // A plain file in the build root is counted and is not a stray: Finder leaves one.
  put(join(places.root, '.DS_Store'), 0, 4096);
  put(join(places.audio, 'd'), 0, MIB);
  put(join(places.tmp, 'lumen-ci-parity-fresh0000000', 'e'), 0, MIB);
  age(join(places.tmp, 'lumen-ci-parity-fresh0000000'), GATE_WORKTREE_MAX_AGE_MS - MINUTE);
  put(join(places.tmp, 'not-counted', 'g'), 0, MIB);
  const worktree = join(places.dir, 'a-worktree');
  put(join(worktree, 'apps', 'desktop', 'src-tauri', 'target', '.rustc_info.json'), 0, MIB);
  put(join(worktree, 'apps', 'desktop', 'src-tauri', 'src', 'main.rs'), 0, MIB);
  const clean = join(places.dir, 'a-clean-worktree');
  put(join(clean, 'README.md'), 0, MIB);
  const scratch = join(places.dir, 'scratch');
  put(join(scratch, 'i'), 0, MIB);

  const measured = measure({
    ...places,
    // The scratch folder twice, and two places that are counted already.
    also: [scratch, scratch, places.audio, join(places.root, 'bin')],
    worktrees: [worktree, clean],
    now: NOW,
  });

  assert.deepEqual(
    measured.rows.map((row) => [row.path, row.stray]),
    [
      [join(places.root, '.DS_Store'), null],
      [join(places.root, 'bin'), null],
      [join(places.root, 'target'), null],
      [join(places.root, 'target-lab'), 'not a folder the rule names'],
      [places.audio, null],
      [join(places.tmp, 'lumen-ci-parity-fresh0000000'), null],
      [
        join(worktree, 'apps', 'desktop', 'src-tauri', 'target'),
        'a build folder inside a worktree',
      ],
      [scratch, null],
      [places.audio, null],
      [join(places.root, 'bin'), null],
    ]
  );
  // Seven megabyte files and one small one, and nothing else: not the worktree's source,
  // not the folder nobody named, and no place twice.
  assert.ok(
    measured.totalBytes >= 7 * MIB + 4096 && measured.totalBytes < 8 * MIB,
    `${measured.totalBytes}`
  );
  for (const row of measured.rows.slice(1, 8)) assert.ok(row.bytes >= MIB && row.bytes < 2 * MIB);
  for (const row of measured.rows.slice(8)) assert.equal(row.bytes, 0);
  assert.deepEqual(
    measured.strays.map((row) => row.path),
    [join(places.root, 'target-lab'), join(worktree, 'apps', 'desktop', 'src-tauri', 'target')]
  );
});

test('a watched place that is a link is a stray, and is not measured through', (t) => {
  const places = sandbox(t);
  const why = 'a symbolic link: not followed, so what is behind it is not counted';
  put(join(places.dir, 'real-target', 'debug', 'deps', 'a'), 0, MIB);
  put(join(places.dir, 'real-audio', 'b'), 0, MIB);
  symlinkSync(join(places.dir, 'real-target'), join(places.root, 'target'));
  rmSync(places.audio, { recursive: true });
  symlinkSync(join(places.dir, 'real-audio'), places.audio);

  const measured = measure({ ...places, now: NOW });
  assert.deepEqual(
    measured.rows.map((row) => [row.path, row.stray]),
    [
      [join(places.root, 'target'), why],
      [places.audio, why],
    ]
  );
  assert.ok(measured.totalBytes < 8192, `${measured.totalBytes}`);
  assert.equal(exitCode(measured, 40), 3);

  // The build root itself as a link.
  rmSync(places.root, { recursive: true });
  put(join(places.dir, 'real-root', 'target', 'c'), 0, MIB);
  symlinkSync(join(places.dir, 'real-root'), places.root);
  const linked = measure({ ...places, now: NOW });
  assert.deepEqual([linked.rows[0].path, linked.rows[0].stray], [places.root, why]);
  assert.ok(linked.totalBytes < 8192, `${linked.totalBytes}`);
});

test('over the cap is 2, a failed delete 1, a stray 3, in that order', () => {
  const gib = 1024 ** 3;
  const stray = [{ path: '/x/target-lab', bytes: 1, stray: 'x' }];
  const failed = [{ path: '/x/y', reason: 'EACCES' }];
  assert.equal(exitCode({ totalBytes: 39 * gib, strays: [] }, 40), 0);
  assert.equal(exitCode({ totalBytes: 40 * gib, strays: [] }, 40), 0);
  assert.equal(exitCode({ totalBytes: 40 * gib + 1, strays: [] }, 40), 2);
  assert.equal(exitCode({ totalBytes: 1, strays: stray }, 40), 3);
  assert.equal(exitCode({ totalBytes: 1, strays: stray }, 40, failed), 1);
  assert.equal(exitCode({ totalBytes: 41 * gib, strays: stray }, 40, failed), 2);
});

/** Runs the command with every folder it could touch pointed inside the sandbox. */
function run(places, args = [], { env = {}, cwd = places.dir, script = SCRIPT } = {}) {
  return spawnSync(process.execPath, [script, ...args], {
    encoding: 'utf8',
    cwd,
    maxBuffer: 64 * MIB,
    env: {
      PATH: process.env.PATH,
      HOME: places.dir,
      XDG_CACHE_HOME: places.cache,
      LUMEN_AGENT_TMPDIR: places.tmp,
      LUMEN_AGENT_WORKTREES: '',
      ...env,
    },
  });
}

test('the command reports each place, the total, the cap and the free space', (t) => {
  const places = sandbox(t);
  put(join(places.root, 'target', 'debug', 'deps', 'a'), 0, MIB);

  const inside = run(places, ['--cap-gb', '1']);
  assert.equal(inside.status, 0, inside.stdout + inside.stderr);
  assert.match(inside.stdout, /^disk-budget \d{4}-\d\d-\d\dT\d\d:\d\dZ$/m);
  assert.match(inside.stdout, /^ +0\.00 GB {2}.*lumen-agent-build\/target$/m);
  assert.match(inside.stdout, /^ +0\.00 GB {2}total, cap 1 GB; free on the home disk \d+ GB$/m);
  assert.doesNotMatch(inside.stdout, /STRAY|OVER THE CAP|pruned|COULD NOT|SKIPPED/);

  const over = run(places, ['--cap-gb', '0.0005']);
  assert.equal(over.status, 2);
  assert.match(over.stdout, /OVER THE CAP by 0\.0 GB/);

  // The cap can come from the environment; the argument wins over it.
  assert.equal(run(places, [], { env: { LUMEN_AGENT_DISK_CAP_GB: '0.0005' } }).status, 2);
  assert.equal(run(places, [], { env: { LUMEN_AGENT_DISK_CAP_GB: '' } }).status, 0);
  const both = run(places, ['--cap-gb', '1'], { env: { LUMEN_AGENT_DISK_CAP_GB: '0.0005' } });
  assert.equal(both.status, 0);

  put(join(places.root, 'target-undo', 'b'), 0, MIB);
  const stray = run(places, ['--cap-gb', '1']);
  assert.equal(stray.status, 3);
  assert.match(stray.stdout, /STRAY 0\.00 GB {2}.*target-undo: not a folder the rule names/);
  assert.match(stray.stdout, /The build root holds only: target, target-opt, bin, runs, logs\./);
  assert.match(stray.stdout, /A stray is never deleted here\./);
  assert.ok(existsSync(join(places.root, 'target-undo', 'b')));

  const json = run(places, ['--cap-gb', '1', '--json']);
  assert.equal(json.status, 3);
  const report = JSON.parse(json.stdout);
  assert.equal(report.capGb, 1);
  assert.equal(report.exitCode, 3);
  assert.equal(report.strays.length, 1);
  assert.ok(report.totalBytes >= 2 * MIB && report.totalBytes < 3 * MIB);
  assert.ok(report.free > 0);
});

test('the command finds a build folder inside a worktree it is told about', (t) => {
  const places = sandbox(t);
  const worktree = join(places.dir, 'wt');
  put(join(worktree, '.qa-fixtures', 'a-target', '.rustc_info.json'), 0, MIB);
  const result = run(places, [], { env: { LUMEN_AGENT_WORKTREES: worktree } });
  assert.equal(result.status, 3);
  assert.match(
    result.stdout,
    /STRAY .*wt\/\.qa-fixtures\/a-target: a build folder inside a worktree/
  );
  // That stray is not in the build root, so the line about the build root is not printed.
  assert.doesNotMatch(result.stdout, /The build root holds only/);
});

test('the command prunes only when asked, and says what came back', (t) => {
  const places = sandbox(t);
  const deps = join(places.root, 'target', 'debug', 'deps');
  // Ages are against the real clock here: the command takes no time from the test.
  const real = Date.now();
  const old = generation(deps, BUILD, 'old', HOUR, MIB, real).map((name) => join(deps, name));
  const fresh = generation(deps, BUILD, 'new', 0, MIB, real).map((name) => join(deps, name));
  // A unit the rebuild reused: one file under the old set's name and the new set's, with
  // the old time, as cargo leaves it.
  const reused = join(deps, `${BUILD}.unit9zz.old.rcgu.o`);
  put(reused, HOUR, MIB, real);
  linkSync(reused, join(deps, `${BUILD}.unit9zz.new.rcgu.o`));

  assert.equal(run(places).status, 0);
  for (const path of [...old, ...fresh, reused]) assert.ok(existsSync(path));

  // Two megabyte files go, and one name of a file that stays: two megabytes come back.
  const pruned = run(places, ['--prune', '--json']);
  assert.equal(pruned.status, 0, pruned.stdout + pruned.stderr);
  const report = JSON.parse(pruned.stdout);
  assert.deepEqual([...report.removed].sort(), [...old, reused].sort());
  assert.ok(report.freedBytes >= 2 * MIB && report.freedBytes < 3 * MIB, `${report.freedBytes}`);
  for (const path of [...old, reused]) assert.ok(!existsSync(path));
  for (const path of fresh) assert.ok(existsSync(path));

  generation(deps, BUILD, 'newer', -MINUTE, 16, Date.now());
  const again = run(places, ['--prune']);
  assert.equal(again.status, 0, again.stdout + again.stderr);
  assert.match(again.stdout, /pruned 3 items, 0\.00 GB freed/);
});

test(
  'the command says what it could not delete and what it would not follow',
  {
    skip: AS_ROOT,
  },
  (t) => {
    const places = sandbox(t);
    const { locked, stuck, free } = oneLockedFolder(places, Date.now());
    symlinkSync(places.dir, join(places.root, 'target', 'release'));

    const result = whileReadOnly(locked, () => run(places, ['--prune']));

    assert.equal(result.status, 1, result.stdout + result.stderr);
    for (const path of stuck) assert.ok(existsSync(path));
    for (const path of free) assert.ok(!existsSync(path));
    assert.match(result.stdout, /COULD NOT DELETE .*unit0aa\.old\.rcgu\.o \(EACCES\)/);
    assert.match(result.stdout, /SKIPPED a symbolic link, not followed: .*target\/release/);
    assert.match(result.stdout, /pruned 2 items/);
  }
);

test('a linked watched place makes the command exit 3', (t) => {
  const places = sandbox(t);
  put(join(places.dir, 'real-audio', 'b'), 0, MIB);
  rmSync(places.audio, { recursive: true });
  symlinkSync(join(places.dir, 'real-audio'), places.audio);
  const result = run(places);
  assert.equal(result.status, 3);
  assert.match(result.stdout, /STRAY 0\.00 GB {2}.*cache\/lumen: a symbolic link: not followed/);
});

test('a long report comes through a pipe whole', (t) => {
  const places = sandbox(t);
  const deps = join(places.root, 'target', 'debug', 'deps');
  const real = Date.now();
  mkdirSync(deps, { recursive: true });
  for (let unit = 0; unit < 1500; unit += 1) {
    const name = join(deps, `${BUILD}.unit${String(unit).padStart(4, '0')}.old.rcgu.o`);
    writeFileSync(name, 'x');
    age(name, HOUR, real);
  }
  generation(deps, BUILD, 'new', 0, 16, real);

  const result = run(places, ['--prune', '--json']);

  assert.equal(result.status, 0, result.stderr);
  assert.ok(result.stdout.length > 128 * 1024, `${result.stdout.length}`);
  assert.equal(JSON.parse(result.stdout).removed.length, 1500);
});

test('bad usage is refused before anything is touched', (t) => {
  const places = sandbox(t);
  const deps = join(places.root, 'target', 'debug', 'deps');
  const real = Date.now();
  const old = generation(deps, BUILD, 'old', HOUR, 16, real).map((name) => join(deps, name));
  generation(deps, BUILD, 'new', 0, 16, real);
  mkdirSync(join(places.cache, '--json'));

  const refused = [
    [['--prune', '--delete-everything'], {}],
    [['--prune', '--cap-gb', '0'], {}],
    [['--prune', '--cap-gb', 'lots'], {}],
    [['--prune', '--cap-gb', 'Infinity'], {}],
    [['--prune', '--cap-gb', '0x10'], {}],
    [['--prune', '--cap-gb', '1e3'], {}],
    [['--prune', '--cap-gb', ' 40 '], {}],
    [['--prune', '--cap-gb'], {}],
    [['--prune', '--also'], {}],
    [['--also', '--prune'], {}],
    // A value never starts with two dashes, even when a folder of that name exists.
    [['--prune', '--also', '--json'], {}],
    [['--prune', '--also', join(places.dir, 'no-such-folder')], {}],
    [['--prune'], { LUMEN_AGENT_DISK_CAP_GB: '4O' }],
    [['--prune'], { LUMEN_AGENT_BUILD_ROOT: 'relative/root' }],
    [['--prune'], { LUMEN_AGENT_AUDIO_CACHE: './audio' }],
    [['--prune'], { LUMEN_AGENT_TMPDIR: 'tmp' }],
    [['--prune'], { LUMEN_AGENT_WORKTREES: 'a-relative-worktree' }],
    [['--prune'], { XDG_CACHE_HOME: 'cache' }],
    // No temporary folder named and a relative one in the environment.
    [['--prune'], { LUMEN_AGENT_TMPDIR: '', TMPDIR: 'relative-tmp' }],
  ];
  for (const [args, env] of refused) {
    const result = run(places, args, { env, cwd: places.cache });
    const label = `${args.join(' ')} ${JSON.stringify(env)}`;
    assert.equal(result.status, 64, `${label}: ${result.stdout}${result.stderr}`);
    assert.match(result.stderr, /usage: disk-budget\.mjs/, label);
    assert.equal(result.stdout, '', label);
    for (const path of old) assert.ok(existsSync(path), label);
  }
});

test('an empty folder setting means the default, never the current folder', (t) => {
  const places = sandbox(t);
  // The current folder looks exactly like a build root.
  const here = join(places.dir, 'here');
  const deps = join(here, 'target', 'debug', 'deps');
  const real = Date.now();
  const old = generation(deps, BUILD, 'old', HOUR, 16, real).map((name) => join(deps, name));
  generation(deps, BUILD, 'new', 0, 16, real);
  // And the default build root holds the same.
  const defaults = join(places.root, 'target', 'debug', 'deps');
  const gone = generation(defaults, BUILD, 'old', HOUR, 16, real).map((n) => join(defaults, n));
  generation(defaults, BUILD, 'new', 0, 16, real);

  const result = run(places, ['--prune'], {
    cwd: here,
    env: { LUMEN_AGENT_BUILD_ROOT: '', LUMEN_AGENT_AUDIO_CACHE: '' },
  });

  assert.equal(result.status, 0, result.stdout + result.stderr);
  for (const path of old) assert.ok(existsSync(path), `pruned in the current folder: ${path}`);
  for (const path of gone) assert.ok(!existsSync(path));
  assert.match(result.stdout, /lumen-agent-build\/target$/m);
});

test('the command works when it is reached through a link', (t) => {
  const places = sandbox(t);
  const link = join(places.dir, 'tool.mjs');
  symlinkSync(SCRIPT, link);
  const result = run(places, [], { script: link });
  assert.equal(result.status, 0, result.stdout + result.stderr);
  assert.match(result.stdout, /total, cap 40 GB/);
});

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
  exitCode,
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

test('the cap and the ages are the ones the rule states', () => {
  // AGENTIC-WORKFLOW.md 7.4 quotes these figures. Change both or neither.
  assert.equal(DEFAULT_CAP_GB, 40);
  assert.equal(BUILD_MAX_AGE_MS, 7 * 24 * HOUR);
  assert.equal(INCREMENTAL_MAX_AGE_MS, 24 * HOUR);
  assert.equal(GATE_WORKTREE_MAX_AGE_MS, 6 * HOUR);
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

test('every generation of object files but the newest is stale', () => {
  const entries = [
    { name: BUILD, mtimeMs: NOW - 2 * MINUTE },
    { name: `${BUILD}.d`, mtimeMs: NOW - 2 * MINUTE },
    { name: `lib${BUILD}.rmeta`, mtimeMs: NOW - 9 * HOUR },
  ];
  for (const [token, ageMs] of [
    ['old1', 9 * HOUR],
    ['new1', 2 * MINUTE],
    ['old2', 5 * HOUR],
  ]) {
    entries.push({ name: `${BUILD}.unit0aa.${token}.rcgu.o`, mtimeMs: NOW - ageMs });
    entries.push({ name: `${BUILD}.unit1bb.${token}.rcgu.o`, mtimeMs: NOW - ageMs - MINUTE });
  }
  // A dependency with the same shape of name, far older, is not ours.
  entries.push({
    name: 'serde-fedcba9876543210.serde.aaa-cgu.0.rcgu.o',
    mtimeMs: NOW - 900 * HOUR,
  });
  entries.push({
    name: 'serde-fedcba9876543210.serde.bbb-cgu.0.rcgu.o',
    mtimeMs: NOW - 800 * HOUR,
  });

  assert.deepEqual(staleFiles(entries, NOW), [
    `${BUILD}.unit0aa.old1.rcgu.o`,
    `${BUILD}.unit0aa.old2.rcgu.o`,
    `${BUILD}.unit1bb.old1.rcgu.o`,
    `${BUILD}.unit1bb.old2.rcgu.o`,
  ]);
});

test('a generation is as new as its newest file', () => {
  // Generation `a` holds the oldest file of all and also the newest: it is the one in use.
  const entries = [
    { name: `${BUILD}.unit0aa.a.rcgu.o`, mtimeMs: NOW - 50 * HOUR },
    { name: `${BUILD}.unit1bb.a.rcgu.o`, mtimeMs: NOW },
    { name: `${BUILD}.unit0aa.b.rcgu.o`, mtimeMs: NOW - HOUR },
    { name: `${BUILD}.unit1bb.b.rcgu.o`, mtimeMs: NOW - HOUR },
  ];
  assert.deepEqual(staleFiles(entries, NOW), [
    `${BUILD}.unit0aa.b.rcgu.o`,
    `${BUILD}.unit1bb.b.rcgu.o`,
  ]);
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
  // One fresh file keeps the build.
  const mixed = [...at(BUILD_MAX_AGE_MS + HOUR), { name: `lib${BUILD}.rmeta`, mtimeMs: NOW }];
  assert.deepEqual(staleFiles(mixed, NOW), []);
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
    expected.push(...generation(deps, BUILD, 'old', 3 * HOUR, MIB).map((n) => join(deps, n)));
    kept.push(...generation(deps, BUILD, 'new', 2 * MINUTE, MIB).map((n) => join(deps, n)));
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
    put(join(incremental, 'lumen-stale', 's-1', 'dep-graph.bin'), 0, MIB);
    age(join(incremental, 'lumen-stale'), INCREMENTAL_MAX_AGE_MS + MINUTE);
    put(join(incremental, 'lumen-fresh', 's-2', 'dep-graph.bin'), 0);
    age(join(incremental, 'lumen-fresh'), INCREMENTAL_MAX_AGE_MS - MINUTE);
    expected.push(join(incremental, 'lumen-stale'));
    kept.push(join(incremental, 'lumen-fresh', 's-2', 'dep-graph.bin'));
  }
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
  // Three folders named like the local CI gate's worktrees. What a finished run left goes
  // once it is six hours old; one git still lists is somebody's, with their edits in it;
  // a young one may belong to a run in progress.
  const gate = (name) => join(places.tmp, `lumen-ci-parity-${name}`);
  put(join(gate('finished0000'), 'apps', 'leftover'), 0, MIB);
  age(gate('finished0000'), GATE_WORKTREE_MAX_AGE_MS + MINUTE);
  put(join(gate('stilllisted0'), 'apps', 'edited.rs'), 0, MIB);
  age(gate('stilllisted0'), 900 * HOUR);
  put(join(gate('inprogress00'), 'apps', 'file'), 0, MIB);
  age(gate('inprogress00'), GATE_WORKTREE_MAX_AGE_MS - MINUTE);
  expected.push(gate('finished0000'));
  kept.push(
    join(gate('stilllisted0'), 'apps', 'edited.rs'),
    join(gate('inprogress00'), 'apps', 'file')
  );

  const { removed, failed, skipped } = prune({
    ...places,
    worktrees: [gate('stilllisted0')],
    now: NOW,
  });

  assert.deepEqual(removed.map((item) => item.path).sort(), [...expected].sort());
  assert.deepEqual(failed, []);
  assert.deepEqual(skipped, []);
  for (const path of expected) assert.ok(!existsSync(path), `still there: ${path}`);
  for (const path of kept) assert.ok(existsSync(path), `gone: ${path}`);
  // What was freed is reported: every deleted item here holds a megabyte or more.
  for (const item of removed) assert.ok(item.bytes >= MIB, `${item.path}: ${item.bytes}`);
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
  const linkedRoot = join(places.dir, 'linked-root');
  mkdirSync(join(places.dir, 'real-root', 'target', 'debug', 'deps'), { recursive: true });
  const victims = generation(
    join(places.dir, 'real-root', 'target', 'debug', 'deps'),
    BUILD,
    'old',
    HOUR
  );
  generation(join(places.dir, 'real-root', 'target', 'debug', 'deps'), BUILD, 'new', 0);
  symlinkSync(join(places.dir, 'real-root'), linkedRoot);
  const linked = prune({ root: linkedRoot, now: NOW });
  assert.deepEqual(linked.removed, []);
  assert.deepEqual(linked.skipped, [linkedRoot]);
  for (const name of victims) {
    assert.ok(existsSync(join(places.dir, 'real-root', 'target', 'debug', 'deps', name)));
  }
});

test('a stale link inside an incremental folder is removed without touching what it points at', (t) => {
  const places = sandbox(t);
  const precious = join(places.dir, 'precious');
  put(join(precious, 'file'), 0);
  const incremental = join(places.root, 'target', 'debug', 'incremental');
  mkdirSync(join(places.root, 'target', 'debug', 'deps'), { recursive: true });
  mkdirSync(incremental, { recursive: true });
  // Make the link itself old: lutimes is not everywhere, so run prune from the far future.
  symlinkSync(precious, join(incremental, 'lumen-link'));
  const later = Date.now() + INCREMENTAL_MAX_AGE_MS + HOUR;

  const { removed } = prune({ ...places, now: later });

  assert.deepEqual(
    removed.map((item) => item.path),
    [join(incremental, 'lumen-link')]
  );
  assert.ok(existsSync(join(precious, 'file')));
});

test(
  'a file that cannot be deleted is reported and the rest still goes',
  { skip: process.getuid?.() === 0 },
  (t) => {
    const places = sandbox(t);
    const locked = join(places.root, 'target', 'debug', 'deps');
    const open = join(places.root, 'target-opt', 'debug', 'deps');
    const stuck = generation(locked, BUILD, 'old', HOUR).map((name) => join(locked, name));
    generation(locked, BUILD, 'new', 0);
    const free = generation(open, BUILD, 'old', HOUR).map((name) => join(open, name));
    generation(open, BUILD, 'new', 0);
    spawnSync('chmod', ['555', locked]);
    let outcome;
    try {
      outcome = prune({ ...places, now: NOW });
    } finally {
      spawnSync('chmod', ['755', locked]);
    }
    const { removed, failed } = outcome;

    assert.deepEqual(failed.map((item) => item.path).sort(), [...stuck].sort());
    assert.deepEqual(removed.map((item) => item.path).sort(), [...free].sort());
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
  assert.ok(sizeOf(join(places.dir, 'link-to-sizes')) < 4096);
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
  put(join(places.tmp, 'lumen-ci-parity-left00000000', 'f'), 0, MIB);
  age(join(places.tmp, 'lumen-ci-parity-left00000000'), GATE_WORKTREE_MAX_AGE_MS + MINUTE);
  put(join(places.tmp, 'lumen-ci-parity-listed000000', 'f'), 0, MIB);
  age(join(places.tmp, 'lumen-ci-parity-listed000000'), GATE_WORKTREE_MAX_AGE_MS + MINUTE);
  put(join(places.tmp, 'not-counted', 'g'), 0, MIB);
  const worktree = join(places.dir, 'a-worktree');
  put(join(worktree, 'apps', 'desktop', 'src-tauri', 'target', 'h'), 0, MIB);
  put(join(worktree, 'apps', 'desktop', 'src-tauri', 'src', 'main.rs'), 0, MIB);
  const clean = join(places.dir, 'a-clean-worktree');
  put(join(clean, 'README.md'), 0, MIB);
  const scratch = join(places.dir, 'scratch');
  put(join(scratch, 'i'), 0, MIB);

  const measured = measure({
    ...places,
    also: [scratch, scratch],
    worktrees: [worktree, clean, join(places.tmp, 'lumen-ci-parity-listed000000')],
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
        join(places.tmp, 'lumen-ci-parity-left00000000'),
        'left by a finished run of the local CI gate: --prune removes it',
      ],
      [
        join(places.tmp, 'lumen-ci-parity-listed000000'),
        'a worktree of the local CI gate left behind',
      ],
      [
        join(worktree, 'apps', 'desktop', 'src-tauri', 'target'),
        'a build folder inside a worktree',
      ],
      [scratch, null],
    ]
  );
  // Nine megabyte files and one small one, and nothing else: not the worktree's source,
  // not the folder nobody named, not the scratch folder twice.
  assert.ok(
    measured.totalBytes >= 9 * MIB + 4096 && measured.totalBytes < 10 * MIB,
    `${measured.totalBytes}`
  );
  for (const row of measured.rows.slice(1)) assert.ok(row.bytes >= MIB && row.bytes < 2 * MIB);
  assert.deepEqual(
    measured.strays.map((row) => row.path),
    [
      join(places.root, 'target-lab'),
      join(places.tmp, 'lumen-ci-parity-left00000000'),
      join(places.tmp, 'lumen-ci-parity-listed000000'),
      join(worktree, 'apps', 'desktop', 'src-tauri', 'target'),
    ]
  );
});

test('a build root that is a link is not measured through', (t) => {
  const places = sandbox(t);
  put(join(places.dir, 'real', 'target', 'a'), 0, MIB);
  rmSync(places.root, { recursive: true });
  symlinkSync(join(places.dir, 'real'), places.root);
  const measured = measure({ ...places, now: NOW });
  assert.ok(measured.totalBytes < 4096, `${measured.totalBytes}`);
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
  assert.match(inside.stdout, /^ +0\.00 GB {2}total, cap 1 GB; free on disk \d+ GB$/m);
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
  put(join(worktree, 'target', 'debug', 'x'), 0, MIB);
  const result = run(places, [], { env: { LUMEN_AGENT_WORKTREES: worktree } });
  assert.equal(result.status, 3);
  assert.match(result.stdout, /STRAY .*wt\/target: a build folder inside a worktree/);
});

test('the command prunes only when asked', (t) => {
  const places = sandbox(t);
  const deps = join(places.root, 'target', 'debug', 'deps');
  // Ages are against the real clock here: the command takes no time from the test.
  const real = Date.now();
  const old = generation(deps, BUILD, 'old', HOUR, MIB, real).map((name) => join(deps, name));
  const fresh = generation(deps, BUILD, 'new', 0, MIB, real).map((name) => join(deps, name));

  assert.equal(run(places).status, 0);
  for (const path of [...old, ...fresh]) assert.ok(existsSync(path));

  const pruned = run(places, ['--prune']);
  assert.equal(pruned.status, 0, pruned.stdout + pruned.stderr);
  assert.match(pruned.stdout, /pruned 0\.00 GB in 2 items/);
  for (const path of old) assert.ok(!existsSync(path));
  for (const path of fresh) assert.ok(existsSync(path));
});

test('bad usage is refused before anything is touched', (t) => {
  const places = sandbox(t);
  const deps = join(places.root, 'target', 'debug', 'deps');
  const real = Date.now();
  const old = generation(deps, BUILD, 'old', HOUR, 16, real).map((name) => join(deps, name));
  generation(deps, BUILD, 'new', 0, 16, real);

  const refused = [
    [['--prune', '--delete-everything'], {}],
    [['--prune', '--cap-gb', '0'], {}],
    [['--prune', '--cap-gb', 'lots'], {}],
    [['--prune', '--cap-gb', 'Infinity'], {}],
    [['--prune', '--cap-gb'], {}],
    [['--prune', '--also'], {}],
    [['--also', '--prune'], {}],
    [['--prune'], { LUMEN_AGENT_DISK_CAP_GB: '4O' }],
    [['--prune'], { LUMEN_AGENT_BUILD_ROOT: 'relative/root' }],
    [['--prune'], { LUMEN_AGENT_AUDIO_CACHE: './audio' }],
    [['--prune'], { LUMEN_AGENT_TMPDIR: 'tmp' }],
    [['--prune'], { XDG_CACHE_HOME: 'cache' }],
  ];
  for (const [args, env] of refused) {
    const result = run(places, args, { env });
    const label = `${args.join(' ')} ${JSON.stringify(env)}`;
    assert.equal(result.status, 64, label);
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

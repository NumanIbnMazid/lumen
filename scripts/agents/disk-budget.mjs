#!/usr/bin/env node
/**
 * LUM-0339: keep agent work inside a written disk budget.
 *
 * An agent filled the owner's disk: 24 Rust build folders, about 530 GB, one per review, lab
 * and undo check, none of them measured and none ever deleted. Nobody was careless in any one
 * step; nothing reported the total, so nothing ever said stop. This is that report.
 *
 * What it counts against the cap (AGENTIC-WORKFLOW.md 7.4):
 *   - the agent build root     $XDG_CACHE_HOME/lumen-agent-build   (LUMEN_AGENT_BUILD_ROOT)
 *   - the public audio cache   $XDG_CACHE_HOME/lumen               (LUMEN_AGENT_AUDIO_CACHE)
 *   - worktrees the local CI gate left in the temporary folder     (LUMEN_AGENT_TMPDIR)
 *   - a Rust build folder inside any git worktree of this repository
 *   - any path given with --also (a session scratch folder, for example)
 *   $XDG_CACHE_HOME defaults to ~/.cache. A size is what the files occupy on disk, a file with
 *   several names is counted once, and GB here means 2^30 bytes.
 *
 * What `--prune` deletes, and nothing else. The first three are inside `target` and
 * `target-opt` under the build root:
 *   1. Object files of the workspace's own crate that a later rebuild replaced. Every rebuild
 *      writes a full new set (about 450 MB for this app) beside the old one, under the same
 *      build name, and nothing reads the old set again. Only the newest set of each build is
 *      kept. This is what makes a reused build folder grow without limit.
 *   2. Every file of a build of the own crate that nothing has written for a week: a
 *      configuration nobody builds any more.
 *   3. Incremental-compilation folders not written for a day.
 *   4. What a finished run of the local CI gate left in the temporary folder: a folder named
 *      like its worktrees, older than six hours, that git no longer lists as a worktree.
 *   Dependencies are never touched.
 *
 * What it only reports, as a stray, and never deletes:
 *   - a folder under the build root that the rule does not name (one build folder per kind);
 *   - a Rust build folder inside a worktree;
 *   - a worktree of the local CI gate older than six hours that git still lists: an
 *     interrupted run leaves one, and so does `--keep-worktree`, with whatever was edited in it.
 * It does not follow a symbolic link, to measure or to delete: a linked folder is reported
 * and skipped.
 *
 * Exit status: 0 inside the budget; 1 something could not be deleted; 2 over the cap;
 * 3 a stray; 64 bad usage. Over the cap wins over the others, then 1, then 3.
 *
 * Usage:
 *   node scripts/agents/disk-budget.mjs [--prune] [--cap-gb <n>] [--also <path>]... [--json]
 */
import { execFileSync } from 'node:child_process';
import { lstatSync, readdirSync, realpathSync, rmSync, statfsSync } from 'node:fs';
import { homedir, tmpdir } from 'node:os';
import { delimiter, isAbsolute, join, resolve, sep } from 'node:path';
import { fileURLToPath } from 'node:url';

/** One build folder per kind. `target`: tests, lint, the local CI gate. `target-opt`: benches. */
export const BUILD_DIRS = ['target', 'target-opt'];
/** Other folders an agent may keep under the build root: copied binaries, driven-run data, logs. */
export const OTHER_DIRS = ['bin', 'runs', 'logs'];
/** Crates built from this workspace. Only their files are ever pruned. */
export const OWN_CRATES = ['lumen'];
/** Where cargo puts a build inside a checkout when CARGO_TARGET_DIR is not set. */
export const WORKTREE_BUILD_DIRS = ['apps/desktop/src-tauri/target', 'target'];
export const DEFAULT_CAP_GB = 40;
export const BUILD_MAX_AGE_MS = 7 * 24 * 60 * 60 * 1000;
export const INCREMENTAL_MAX_AGE_MS = 24 * 60 * 60 * 1000;
export const GATE_WORKTREE_MAX_AGE_MS = 6 * 60 * 60 * 1000;
export const GATE_WORKTREE_PREFIX = 'lumen-ci-parity-';

const GIB = 1024 ** 3;
const REPO_ROOT = resolve(fileURLToPath(new URL('../..', import.meta.url)));

/**
 * What a file in a `deps` folder is, when it belongs to a build of one of our own crates.
 *
 * Cargo names every artifact `<crate>-<16 hex digits>` with an optional `lib` prefix and any
 * suffix. The hyphen must follow the crate name directly: `lumen_core-<digest>` is another
 * crate and must never match `lumen`.
 *
 * An object file also carries the rebuild that wrote it, here called its generation:
 *   `<build>.<unit>.<generation>.rcgu.o`              (incremental builds)
 *   `<build>.<crate>.<generation>-cgu.<n>.rcgu.o`     (non-incremental builds)
 * Every other artifact (the binary, `.d`, `.rmeta`, `.rlib`) has no generation: a rebuild
 * overwrites it in place.
 */
export function ownArtifact(name, crates = OWN_CRATES) {
  const match = /^(?:lib)?([A-Za-z0-9_]+)-([0-9a-f]{16})(?:\.(.+))?$/.exec(name);
  if (!match || !crates.includes(match[1])) return null;
  const rest = match[3] ?? '';
  const whole = /(?:^|\.)([0-9a-z]+)-cgu\.\d+\.rcgu\.o$/.exec(rest);
  const incremental = /(?:^|\.)([0-9a-z]+)\.rcgu\.o$/.exec(rest);
  const generation = whole ? whole[1] : incremental ? incremental[1] : null;
  return { crate: match[1], build: `${match[1]}-${match[2]}`, generation };
}

/**
 * The file names to delete from one `deps` folder.
 *
 * A build nothing has written for `BUILD_MAX_AGE_MS` goes whole. In a build still in use,
 * every generation of object files except the newest goes; a generation is as new as its
 * newest file.
 */
export function staleFiles(entries, now, crates = OWN_CRATES) {
  const builds = new Map();
  for (const entry of entries) {
    const artifact = ownArtifact(entry.name, crates);
    if (!artifact) continue;
    const build = builds.get(artifact.build) ?? { newest: 0, names: [], generations: new Map() };
    build.newest = Math.max(build.newest, entry.mtimeMs);
    build.names.push(entry.name);
    if (artifact.generation !== null) {
      const generation = build.generations.get(artifact.generation) ?? { newest: 0, names: [] };
      generation.newest = Math.max(generation.newest, entry.mtimeMs);
      generation.names.push(entry.name);
      build.generations.set(artifact.generation, generation);
    }
    builds.set(artifact.build, build);
  }
  const stale = [];
  for (const build of builds.values()) {
    if (now - build.newest > BUILD_MAX_AGE_MS) {
      stale.push(...build.names);
      continue;
    }
    const generations = [...build.generations.values()].sort((a, b) => b.newest - a.newest);
    for (const generation of generations.slice(1)) stale.push(...generation.names);
  }
  return stale.sort();
}

/** Names under the build root that are not one of the folders the rule allows. */
export function strayNames(names) {
  const known = new Set([...BUILD_DIRS, ...OTHER_DIRS]);
  return names.filter((name) => !known.has(name)).sort();
}

function stat(path) {
  try {
    return lstatSync(path);
  } catch {
    return null;
  }
}

/** True for a real folder. A symbolic link to a folder is not one. */
function isRealDir(path) {
  return stat(path)?.isDirectory() ?? false;
}

function entriesOf(dir) {
  let names = [];
  try {
    names = readdirSync(dir);
  } catch {
    return [];
  }
  const entries = [];
  for (const name of names) {
    const info = stat(join(dir, name));
    if (info) entries.push({ name, mtimeMs: info.mtimeMs, isDir: info.isDirectory() });
  }
  return entries;
}

/**
 * Bytes a path occupies on disk. A symbolic link counts as the link, never as what it points
 * at. A file with several names (cargo links object files out of its incremental folder) is
 * counted the first time `seen` meets it.
 */
export function sizeOf(path, seen = new Set()) {
  const info = stat(path);
  if (!info) return 0;
  if (info.isDirectory()) {
    let total = 0;
    for (const entry of entriesOf(path)) total += sizeOf(join(path, entry.name), seen);
    return total;
  }
  if (info.nlink > 1) {
    const key = `${info.dev}:${info.ino}`;
    if (seen.has(key)) return 0;
    seen.add(key);
  }
  return info.blocks > 0 ? info.blocks * 512 : info.size;
}

/** `<build folder>/<profile>` and `<build folder>/<target triple>/<profile>`, real folders only. */
function profileDirs(buildDir, skipped) {
  const found = [];
  const visit = (dir, depth) => {
    for (const entry of entriesOf(dir)) {
      const path = join(dir, entry.name);
      if (!entry.isDir) {
        if (stat(path)?.isSymbolicLink()) skipped.push(path);
        continue;
      }
      if (stat(join(path, 'deps'))) found.push(path);
      else if (depth === 0) visit(path, 1);
    }
  };
  visit(buildDir, 0);
  return found;
}

function real(path) {
  try {
    return realpathSync(path);
  } catch {
    return path;
  }
}

/**
 * The folders in `tmp` named like the local CI gate's worktrees: whether each is older than
 * `GATE_WORKTREE_MAX_AGE_MS`, and whether git still lists it as a worktree.
 */
function gateFolders(tmp, worktrees, now) {
  if (tmp === null) return [];
  const listed = new Set(worktrees.map(real));
  return entriesOf(tmp)
    .filter((entry) => entry.isDir && entry.name.startsWith(GATE_WORKTREE_PREFIX))
    .map((entry) => ({
      path: join(tmp, entry.name),
      old: now - entry.mtimeMs > GATE_WORKTREE_MAX_AGE_MS,
      listed: listed.has(real(join(tmp, entry.name))),
    }));
}

/**
 * Deletes what a build no longer needs under `root`. Returns what it deleted, what it could
 * not delete, and the symbolic links it refused to walk.
 */
export function prune({ root, tmp = null, worktrees = [], now = Date.now() }) {
  const removed = [];
  const failed = [];
  const skipped = [];
  const remove = (path) => {
    const bytes = sizeOf(path);
    try {
      rmSync(path, { recursive: true, force: true });
      if (stat(path)) throw new Error('still there');
      removed.push({ path, bytes });
    } catch (error) {
      failed.push({ path, reason: error.code ?? error.message });
    }
  };
  const realDir = (path) => {
    const info = stat(path);
    if (info?.isSymbolicLink()) skipped.push(path);
    return info?.isDirectory() ?? false;
  };
  for (const debris of gateFolders(tmp, worktrees, now)) {
    if (debris.old && !debris.listed) remove(debris.path);
  }
  if (!realDir(root)) return { removed, failed, skipped };
  for (const name of BUILD_DIRS) {
    const buildDir = join(root, name);
    if (!realDir(buildDir)) continue;
    for (const profile of profileDirs(buildDir, skipped)) {
      const deps = join(profile, 'deps');
      if (realDir(deps)) {
        for (const stale of staleFiles(entriesOf(deps), now)) remove(join(deps, stale));
      }
      const incremental = join(profile, 'incremental');
      if (realDir(incremental)) {
        for (const entry of entriesOf(incremental)) {
          if (now - entry.mtimeMs > INCREMENTAL_MAX_AGE_MS) remove(join(incremental, entry.name));
        }
      }
    }
  }
  return { removed, failed, skipped };
}

/**
 * Everything counted against the cap, and the strays among it. A row's `stray` says why it
 * is one; it is `null` for everything the rule allows.
 */
export function measure({ root, audio, tmp, also = [], worktrees = [], now = Date.now() }) {
  const seen = new Set();
  const rows = [];
  const add = (path, stray = null) => rows.push({ path, bytes: sizeOf(path, seen), stray });
  // A build root that is a link is not walked: its own size is the link's.
  const listed = isRealDir(root) ? entriesOf(root) : [];
  const entries = listed.sort((a, b) => (a.name < b.name ? -1 : 1));
  const stray = new Set(strayNames(entries.filter((entry) => entry.isDir).map((e) => e.name)));
  for (const entry of entries) {
    add(join(root, entry.name), stray.has(entry.name) ? 'not a folder the rule names' : null);
  }
  if (listed.length === 0 && stat(root)?.isSymbolicLink()) add(root);
  add(audio);
  for (const folder of gateFolders(tmp, worktrees, now)) {
    const why = folder.listed
      ? 'a worktree of the local CI gate left behind'
      : 'left by a finished run of the local CI gate: --prune removes it';
    add(folder.path, folder.old ? why : null);
  }
  for (const worktree of worktrees) {
    for (const relative of WORKTREE_BUILD_DIRS) {
      const path = join(worktree, relative);
      if (isRealDir(path)) add(path, 'a build folder inside a worktree');
    }
  }
  for (const path of [...new Set(also)]) add(path);
  const strays = rows.filter((row) => row.stray !== null);
  const totalBytes = rows.reduce((sum, row) => sum + row.bytes, 0);
  return { rows, strays, totalBytes };
}

/** 0 inside the budget, 1 a failed delete, 2 over the cap, 3 a stray. Order: 2, then 1, then 3. */
export function exitCode({ totalBytes, strays }, capGb, failed = []) {
  if (totalBytes > capGb * GIB) return 2;
  if (failed.length > 0) return 1;
  if (strays.length > 0) return 3;
  return 0;
}

/** Every worktree of this repository, by asking git. None when git cannot say. */
function gitWorktrees() {
  try {
    const out = execFileSync('git', ['-C', REPO_ROOT, 'worktree', 'list', '--porcelain'], {
      encoding: 'utf8',
      stdio: ['ignore', 'pipe', 'ignore'],
    });
    return out
      .split('\n')
      .filter((line) => line.startsWith('worktree '))
      .map((line) => line.slice('worktree '.length));
  } catch {
    return [];
  }
}

class UsageError extends Error {}

/** A folder from the environment: unset or empty means the default; a relative path is refused. */
function place(name, fallback) {
  const value = process.env[name];
  if (value === undefined || value === '') return fallback;
  if (!isAbsolute(value)) throw new UsageError(`${name} must be an absolute path`);
  return resolve(value);
}

function cap(text, source) {
  const value = Number(text);
  if (!Number.isFinite(value) || value <= 0) {
    throw new UsageError(`${source} must be a number of GB above zero`);
  }
  return value;
}

function parseArgs(argv) {
  const args = { prune: false, json: false, also: [], capGb: null };
  for (let i = 0; i < argv.length; i += 1) {
    const arg = argv[i];
    if (arg === '--prune') args.prune = true;
    else if (arg === '--json') args.json = true;
    else if (arg === '--also' || arg === '--cap-gb') {
      const value = argv[++i];
      if (value === undefined || value.startsWith('--')) {
        throw new UsageError(`${arg} needs a value`);
      }
      if (arg === '--also') args.also.push(resolve(value));
      else args.capGb = cap(value, '--cap-gb');
    } else throw new UsageError(`unknown argument ${arg}`);
  }
  return args;
}

function settings(argv) {
  const args = parseArgs(argv);
  const home = homedir();
  const cache = place('XDG_CACHE_HOME', join(home, '.cache'));
  const envCap = process.env.LUMEN_AGENT_DISK_CAP_GB;
  const listed = process.env.LUMEN_AGENT_WORKTREES;
  return {
    ...args,
    home,
    root: place('LUMEN_AGENT_BUILD_ROOT', join(cache, 'lumen-agent-build')),
    audio: place('LUMEN_AGENT_AUDIO_CACHE', join(cache, 'lumen')),
    tmp: place('LUMEN_AGENT_TMPDIR', tmpdir()),
    worktrees:
      listed === undefined ? gitWorktrees() : listed.split(delimiter).filter((path) => path),
    capGb:
      args.capGb ??
      (envCap === undefined || envCap === ''
        ? DEFAULT_CAP_GB
        : cap(envCap, 'LUMEN_AGENT_DISK_CAP_GB')),
  };
}

function gb(bytes) {
  return (bytes / GIB).toFixed(2);
}

function freeBytes(path) {
  try {
    const fs = statfsSync(path);
    return fs.bavail * fs.bsize;
  } catch {
    return null;
  }
}

function main(argv) {
  let config;
  try {
    config = settings(argv);
  } catch (error) {
    if (!(error instanceof UsageError)) throw error;
    console.error(`disk-budget: ${error.message}`);
    console.error(
      'usage: disk-budget.mjs [--prune] [--cap-gb <n>] [--also <path>]... [--json]\n' +
        'Reports what agent work holds on disk against the cap in AGENTIC-WORKFLOW.md 7.4.'
    );
    return 64;
  }
  const { home, capGb } = config;
  const pruned = config.prune ? prune(config) : { removed: [], failed: [], skipped: [] };
  const measured = measure(config);
  const code = exitCode(measured, capGb, pruned.failed);
  const free = freeBytes(home);

  if (config.json) {
    console.log(JSON.stringify({ capGb, free, ...pruned, ...measured, exitCode: code }, null, 2));
    return code;
  }
  const short = (path) =>
    path === home || path.startsWith(home + sep) ? `~${path.slice(home.length)}` : path;
  console.log(`disk-budget ${new Date().toISOString().slice(0, 16)}Z`);
  for (const row of measured.rows) {
    console.log(`  ${gb(row.bytes).padStart(7)} GB  ${short(row.path)}`);
  }
  const freeText = free === null ? '' : `; free on disk ${Math.round(free / GIB)} GB`;
  console.log(`  ${gb(measured.totalBytes).padStart(7)} GB  total, cap ${capGb} GB${freeText}`);
  if (pruned.removed.length > 0) {
    const bytes = pruned.removed.reduce((sum, item) => sum + item.bytes, 0);
    console.log(`  pruned ${gb(bytes)} GB in ${pruned.removed.length} items`);
  }
  for (const item of pruned.failed) {
    console.log(`  COULD NOT DELETE ${short(item.path)} (${item.reason})`);
  }
  for (const path of pruned.skipped) {
    console.log(`  SKIPPED a symbolic link, not followed: ${short(path)}`);
  }
  for (const row of measured.strays) {
    console.log(`  STRAY ${gb(row.bytes)} GB  ${short(row.path)}: ${row.stray}`);
  }
  if (measured.strays.length > 0) {
    const known = [...BUILD_DIRS, ...OTHER_DIRS].join(', ');
    console.log(`  The build root holds only: ${known}. A stray is never deleted here.`);
    console.log('  Move what you need out of it and remove it by hand, if it is yours.');
  }
  if (code === 2) {
    const over = (measured.totalBytes / GIB - capGb).toFixed(1);
    console.log(`  OVER THE CAP by ${over} GB: free space before any more heavy work.`);
    console.log('  When pruning is not enough, delete a build folder whole: it is rebuilt.');
  }
  return code;
}

function invokedDirectly() {
  try {
    return realpathSync(process.argv[1]) === realpathSync(fileURLToPath(import.meta.url));
  } catch {
    return false;
  }
}

if (invokedDirectly()) {
  process.exit(main(process.argv.slice(2)));
}

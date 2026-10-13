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
 *   - folders the local CI gate left in the temporary folder       (LUMEN_AGENT_TMPDIR)
 *   - a Rust build folder anywhere in the top levels of a linked git worktree of this
 *     repository. Git is asked for the worktrees; LUMEN_AGENT_WORKTREES, a path list,
 *     replaces its answer. The main checkout is left out: its build folder is where the
 *     repository's cargo setting puts a person's own build.
 *   - any path given with --also (a session scratch folder, for example)
 *   $XDG_CACHE_HOME defaults to ~/.cache. A size is what the files occupy on disk, each file
 *   and folder is counted once however it is reached, and GB here means 2^30 bytes.
 *
 * What `--prune` deletes, and nothing else:
 *   1. In `deps` of `target` and `target-opt` under the build root: object files of the
 *      workspace's own crate that a later rebuild replaced. Every rebuild writes a full new
 *      set (about 450 MB for this app) beside the old one, under the same build name. Only
 *      the newest set of each build is kept, and every set tied for newest. This is what
 *      makes a reused build folder grow without limit. The price: a binary copied out
 *      earlier loses file and line information in its backtraces once its set is gone.
 *   2. In the same `deps` folders: every file of a build of the own crate that nothing has
 *      written for a week, a configuration nobody builds any more.
 *   3. Incremental-compilation folders there not written for a day.
 *   4. In the temporary folder: what a finished run of the local CI gate left behind, a
 *      folder named like its worktrees, older than six hours, that is no longer a git
 *      worktree (it has no `.git`).
 *   Dependencies are never touched.
 *
 * What it only reports, as a stray, and never deletes:
 *   - a folder under the build root that the rule does not name (one build folder per kind);
 *   - a Rust build folder inside a worktree;
 *   - a worktree of the local CI gate, older than six hours, that still has its `.git`: an
 *     interrupted run leaves one, and so does `--keep-worktree`, with whatever was edited;
 *   - a watched place that is a symbolic link. No link is followed, to measure or to delete,
 *     so what is behind it is not in the total.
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
/** How many folder levels of a worktree are searched for a Rust build folder. */
export const WORKTREE_SEARCH_DEPTH = 4;
/** Folders of a worktree that are never searched: they are large and hold no build folder. */
export const WORKTREE_SKIP = ['.git', 'node_modules'];
export const DEFAULT_CAP_GB = 40;
export const BUILD_MAX_AGE_MS = 7 * 24 * 60 * 60 * 1000;
export const INCREMENTAL_MAX_AGE_MS = 24 * 60 * 60 * 1000;
export const GATE_WORKTREE_MAX_AGE_MS = 6 * 60 * 60 * 1000;
export const GATE_WORKTREE_PREFIX = 'lumen-ci-parity-';

const GIB = 1024 ** 3;
const REPO_ROOT = resolve(fileURLToPath(new URL('../..', import.meta.url)));
const STRAY = {
  unnamed: 'not a folder the rule names',
  worktreeBuild: 'a build folder inside a worktree',
  gateWorktree: 'a worktree of the local CI gate left behind',
  link: 'a symbolic link: not followed, so what is behind it is not counted',
};
const GATE_DEBRIS = 'left by a finished run of the local CI gate: --prune removes it';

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
 * every generation of object files older than the newest goes; a generation is as new as its
 * newest file. Generations tied for newest all stay: a rebuild that recompiles nothing gives
 * the unchanged files new names without touching their times, and which of the tied sets the
 * binary reads cannot be told from here.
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
    const generations = [...build.generations.values()];
    const newest = Math.max(0, ...generations.map((generation) => generation.newest));
    for (const generation of generations) {
      if (generation.newest < newest) stale.push(...generation.names);
    }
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

function isLink(path) {
  return stat(path)?.isSymbolicLink() ?? false;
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
    if (info) {
      entries.push({
        name,
        mtimeMs: info.mtimeMs,
        isDir: info.isDirectory(),
        isLink: info.isSymbolicLink(),
      });
    }
  }
  return entries;
}

/**
 * Bytes a path occupies on disk. A symbolic link counts as the link, never as what it points
 * at. With a shared `seen`, a folder is counted the first time it is reached and a file with
 * several names (cargo links object files out of its incremental folder) the first time one
 * of its names is.
 */
export function sizeOf(path, seen = new Set()) {
  const info = stat(path);
  if (!info) return 0;
  if (info.isDirectory()) {
    if (seen.has(`d:${path}`)) return 0;
    seen.add(`d:${path}`);
    let total = 0;
    for (const entry of entriesOf(path)) total += sizeOf(join(path, entry.name), seen);
    return total;
  }
  if (info.nlink > 1) {
    const key = `f:${info.dev}:${info.ino}`;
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
      if (entry.isLink) skipped.push(path);
      if (!entry.isDir) continue;
      if (stat(join(path, 'deps'))) found.push(path);
      else if (depth === 0) visit(path, 1);
    }
  };
  visit(buildDir, 0);
  return found;
}

/**
 * The folders in `tmp` named like the local CI gate's worktrees. One that still has a `.git`
 * is a worktree, of this checkout or another, and may hold somebody's edits. One without is
 * what the gate left after removing its worktree.
 */
function gateFolders(tmp, now) {
  return entriesOf(tmp)
    .filter((entry) => entry.isDir && entry.name.startsWith(GATE_WORKTREE_PREFIX))
    .map((entry) => ({
      path: join(tmp, entry.name),
      old: now - entry.mtimeMs > GATE_WORKTREE_MAX_AGE_MS,
      worktree: stat(join(tmp, entry.name, '.git')) !== null,
    }));
}

/** Whether a folder is the top of a cargo build folder. */
function isBuildDir(path) {
  if (stat(join(path, '.rustc_info.json'))?.isFile()) return true;
  return (
    (stat(join(path, 'CACHEDIR.TAG'))?.isFile() ?? false) &&
    (isRealDir(join(path, 'debug')) || isRealDir(join(path, 'release')))
  );
}

/**
 * Cargo build folders in the top `WORKTREE_SEARCH_DEPTH` levels of a worktree, wherever a
 * script or a setting put them. A build folder found is not searched further.
 */
export function buildDirsIn(worktree) {
  const found = [];
  const visit = (dir, depth) => {
    for (const entry of entriesOf(dir)) {
      if (!entry.isDir || WORKTREE_SKIP.includes(entry.name)) continue;
      const path = join(dir, entry.name);
      if (isBuildDir(path)) found.push(path);
      else if (depth < WORKTREE_SEARCH_DEPTH) visit(path, depth + 1);
    }
  };
  if (isRealDir(worktree)) visit(worktree, 1);
  return found.sort();
}

/**
 * Deletes what a build no longer needs under `root`, and gate leftovers in `tmp`. Returns
 * what it deleted, what it could not delete, and the symbolic links it refused to walk.
 */
export function prune({ root, tmp = null, now = Date.now() }) {
  const removed = [];
  const failed = [];
  const skipped = [];
  const remove = (path) => {
    try {
      rmSync(path, { recursive: true, force: true });
      if (stat(path)) throw new Error('still there');
      removed.push(path);
    } catch (error) {
      failed.push({ path, reason: error.code ?? error.message });
    }
  };
  const realDir = (path) => {
    if (isLink(path)) skipped.push(path);
    return isRealDir(path);
  };
  if (tmp !== null) {
    for (const folder of gateFolders(tmp, now)) {
      if (folder.old && !folder.worktree) remove(folder.path);
    }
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
 * Everything counted against the cap. A row's `stray` says why it is one and is `null` for
 * what the rule allows; `note` carries anything else worth a line.
 */
export function measure({ root, audio, tmp, also = [], worktrees = [], now = Date.now() }) {
  const seen = new Set();
  const rows = [];
  const add = (path, stray = null, note = null) => {
    const link = isLink(path);
    rows.push({ path, bytes: sizeOf(path, seen), stray: link ? STRAY.link : stray, note });
  };
  if (isRealDir(root)) {
    const entries = entriesOf(root).sort((a, b) => (a.name < b.name ? -1 : 1));
    const unnamed = new Set(strayNames(entries.filter((e) => e.isDir).map((e) => e.name)));
    for (const entry of entries) {
      add(join(root, entry.name), unnamed.has(entry.name) ? STRAY.unnamed : null);
    }
  } else if (stat(root)) {
    add(root);
  }
  add(audio);
  for (const folder of gateFolders(tmp, now)) {
    if (!folder.old) add(folder.path);
    else if (folder.worktree) add(folder.path, STRAY.gateWorktree);
    else add(folder.path, null, GATE_DEBRIS);
  }
  for (const worktree of worktrees) {
    for (const path of buildDirsIn(worktree)) add(path, STRAY.worktreeBuild);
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

/**
 * The linked worktrees in what `git worktree list --porcelain` prints: every worktree but the
 * first, which is the main checkout. The main checkout's build folder is where the
 * repository's own cargo setting puts a person's build; it is not agent work, so it is
 * neither counted nor reported.
 */
export function linkedWorktrees(porcelain) {
  return porcelain
    .split('\n')
    .filter((line) => line.startsWith('worktree '))
    .map((line) => line.slice('worktree '.length))
    .slice(1);
}

/** The linked worktrees of this repository, by asking git. None when git cannot say. */
function gitWorktrees() {
  try {
    return linkedWorktrees(
      execFileSync('git', ['-C', REPO_ROOT, 'worktree', 'list', '--porcelain'], {
        encoding: 'utf8',
        stdio: ['ignore', 'pipe', 'ignore'],
        timeout: 10_000,
      })
    );
  } catch {
    return [];
  }
}

class UsageError extends Error {}

function absolute(value, what) {
  if (!isAbsolute(value)) throw new UsageError(`${what} must be an absolute path`);
  return resolve(value);
}

/** A folder from the environment: unset or empty means the default; a relative path is refused. */
function place(name, fallback) {
  const value = process.env[name];
  if (value === undefined || value === '') return absolute(fallback, `the default for ${name}`);
  return absolute(value, name);
}

function cap(text, source) {
  const value = /^\d+(\.\d+)?$/.test(text) ? Number(text) : Number.NaN;
  if (!Number.isFinite(value) || value <= 0) {
    throw new UsageError(`${source} must be a number of GB above zero, written in digits`);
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
      if (arg === '--cap-gb') args.capGb = cap(value, '--cap-gb');
      else if (!stat(resolve(value))) throw new UsageError(`--also ${value}: no such path`);
      else args.also.push(resolve(value));
    } else throw new UsageError(`unknown argument ${arg}`);
  }
  return args;
}

function settings(argv) {
  const args = parseArgs(argv);
  const home = absolute(homedir(), 'the home folder');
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
      listed === undefined
        ? gitWorktrees()
        : listed
            .split(delimiter)
            .filter((path) => path)
            .map((path) => absolute(path, 'LUMEN_AGENT_WORKTREES')),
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
  // What was freed is the difference of two measurements: object files share their data
  // with other names, so the sizes of the deleted names add up to more than what came back.
  const before = config.prune ? measure(config).totalBytes : 0;
  const pruned = config.prune ? prune(config) : { removed: [], failed: [], skipped: [] };
  const measured = measure(config);
  const freedBytes = config.prune ? Math.max(0, before - measured.totalBytes) : 0;
  const code = exitCode(measured, capGb, pruned.failed);
  const free = freeBytes(home);

  if (config.json) {
    const report = { capGb, free, freedBytes, ...pruned, ...measured, exitCode: code };
    console.log(JSON.stringify(report, null, 2));
    return code;
  }
  const short = (path) =>
    path === home || path.startsWith(home + sep) ? `~${path.slice(home.length)}` : path;
  console.log(`disk-budget ${new Date().toISOString().slice(0, 16)}Z`);
  for (const row of measured.rows) {
    const note = row.note === null ? '' : `  (${row.note})`;
    console.log(`  ${gb(row.bytes).padStart(7)} GB  ${short(row.path)}${note}`);
  }
  const freeText = free === null ? '' : `; free on the home disk ${Math.round(free / GIB)} GB`;
  console.log(`  ${gb(measured.totalBytes).padStart(7)} GB  total, cap ${capGb} GB${freeText}`);
  if (pruned.removed.length > 0) {
    console.log(`  pruned ${pruned.removed.length} items, ${gb(freedBytes)} GB freed`);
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
  if (measured.strays.some((row) => row.stray === STRAY.unnamed)) {
    const known = [...BUILD_DIRS, ...OTHER_DIRS].join(', ');
    console.log(`  The build root holds only: ${known}.`);
  }
  if (measured.strays.length > 0) {
    console.log('  A stray is never deleted here. If it is yours, move what you need out of it');
    console.log('  and remove it by hand. If it is not, tell the owner and carry on.');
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
  // Not process.exit: output through a pipe is written after this returns, and exiting now
  // would cut a long report short.
  process.exitCode = main(process.argv.slice(2));
}

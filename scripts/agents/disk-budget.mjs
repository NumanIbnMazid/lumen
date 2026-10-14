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
 *   - a Rust build folder anywhere in the top four levels of a git worktree of this
 *     repository. Git is asked for the worktrees; LUMEN_AGENT_WORKTREES, a path list,
 *     replaces its answer. One folder is left out: the main checkout's
 *     `apps/desktop/src-tauri/target`, where the repository's cargo setting puts a person's
 *     own build.
 *   - any path given with --also (a session scratch folder, for example)
 *   $XDG_CACHE_HOME defaults to ~/.cache. A size is what the files occupy on disk, each file
 *   and folder is counted once however it is reached or spelled, and GB here means 2^30 bytes.
 *
 * What `--prune` deletes, and nothing else:
 *   1. In `deps` of `target` and `target-opt` under the build root: object files of the
 *      workspace's own crate that a later rebuild replaced. Every rebuild writes a full new
 *      set (about 450 MB for this app) beside the old one, under the same build name. The
 *      two newest sets of each build are kept, and every set tied with either. This is what
 *      makes a reused build folder grow without limit. Two, because the newest set is not
 *      always the one the binary on disk reads: a build that failed at its link step, or
 *      was stopped, leaves a newer one. Two such builds in a row can still cost the set
 *      in use. A set holding a file dated in the future is never deleted. The price of
 *      pruning: a binary copied out earlier loses file and line information in its
 *      backtraces once its set is gone.
 *   2. In the same `deps` folders: every file of a build of the own crate that nothing has
 *      written for a week, a configuration nobody builds any more.
 *   3. Incremental-compilation folders there not written for a day.
 *   4. In the temporary folder: what a finished run of the local CI gate left behind, a
 *      folder named like its worktrees, older than six hours, that is no longer a git
 *      worktree (it has no `.git`).
 *   Dependencies are never touched. `--dry-run` lists what `--prune` would delete and
 *   deletes nothing.
 *
 * Never prune while a build runs in the same folder: a build's new set of object files
 * starts out as old files under new names, and deleting those breaks the link step. The
 * tool leaves alone any build folder whose `deps` was written in the last two minutes, by
 * a build or by itself, and says so; that narrows the risk, it does not remove it. So a
 * prune straight after a build does nothing in that folder: the next run, two minutes or
 * more later, does it.
 *
 * What it only reports, as a stray, and never deletes:
 *   - a folder under the build root that the rule does not name (one build folder per kind);
 *   - a Rust build folder inside a worktree;
 *   - a worktree of the local CI gate, older than six hours, that still has its `.git`: an
 *     interrupted run leaves one, and so does `--keep-worktree`, with whatever was edited;
 *   - a watched place that is a symbolic link. No link is followed, to measure or to delete,
 *     so what is behind it is not in the total.
 * It also says when a part could not be measured: a folder it may not read, or the
 * worktrees when git cannot list them.
 *
 * Exit status: 0 inside the budget; 1 something could not be deleted; 2 over the cap;
 * 3 a stray, or a part that could not be measured; 64 bad usage; 70 the tool itself failed.
 * Over the cap wins over the others, then 1, then 3.
 *
 * Usage:
 *   node scripts/agents/disk-budget.mjs [--prune | --dry-run] [--cap-gb <n>]
 *                                       [--also <path>]... [--json]
 *   Through pnpm, `--json` needs `pnpm -s agents:disk --json`: pnpm prints a banner first.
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
/** The main checkout's own build folder (`.cargo/config.toml`): a person's, not agent work. */
export const MAIN_CHECKOUT_BUILD_DIR = 'apps/desktop/src-tauri/target';
export const DEFAULT_CAP_GB = 40;
export const BUILD_MAX_AGE_MS = 7 * 24 * 60 * 60 * 1000;
export const INCREMENTAL_MAX_AGE_MS = 24 * 60 * 60 * 1000;
export const GATE_WORKTREE_MAX_AGE_MS = 6 * 60 * 60 * 1000;
export const GATE_WORKTREE_PREFIX = 'lumen-ci-parity-';
/** A build folder whose `deps` was written this recently may have a build running in it. */
export const BUILD_QUIET_MS = 2 * 60 * 1000;
/** How many of a build's sets of object files stay, counted by distinct newest time. */
export const KEEP_SETS = 2;

const GIB = 1024 ** 3;
const REPO_ROOT = resolve(fileURLToPath(new URL('../..', import.meta.url)));
const STRAY = {
  unnamed: 'not a folder the rule names',
  worktreeBuild: 'a build folder inside a worktree',
  gateWorktree: 'a worktree of the local CI gate left behind',
  link: 'a symbolic link: not followed, so what is behind it is not counted',
};
const GATE_DEBRIS = 'left by a finished run of the local CI gate: --prune removes it';
const NO_WORKTREES = 'git could not list the worktrees: build folders inside them are not counted';
const UNREADABLE = 'could not be read: what it holds is not counted';

/**
 * What a file in a `deps` folder is, when it belongs to a build of one of our own crates.
 *
 * Cargo names every artifact `<crate>-<16 hex digits>` with an optional `lib` prefix and any
 * suffix. The hyphen must follow the crate name directly: `lumen_core-<digest>` is another
 * crate and must never match `lumen`.
 *
 * An object file also carries a token for the set it belongs to, here called its generation:
 *   `<build>.<unit>.<generation>.rcgu.o`              (incremental builds)
 *   `<build>.<crate>.<generation>-cgu.<n>.rcgu.o`     (non-incremental builds)
 * In an incremental build every rebuild has a new token, which is what leaves the old sets
 * behind. In a non-incremental build the token stays the same from one rebuild to the next,
 * so there is one set and nothing to prune. Only these two shapes have one. An object file
 * named any other way (an older compiler
 * wrote `<build>.<unit>.rcgu.o`) has none, like the binary, `.d`, `.rmeta` and `.rlib`,
 * which a rebuild overwrites in place: a file with no generation is never taken for a
 * replaced one.
 */
export function ownArtifact(name, crates = OWN_CRATES) {
  const match = /^(?:lib)?([A-Za-z0-9_]+)-([0-9a-f]{16})(?:\.(.+))?$/.exec(name);
  if (!match || !crates.includes(match[1])) return null;
  const rest = match[3] ?? '';
  const whole = /^[A-Za-z0-9_]+\.([0-9a-z]+)-cgu\.\d+\.rcgu\.o$/.exec(rest);
  const incremental = /^[0-9a-z]+\.([0-9a-z]+)\.rcgu\.o$/.exec(rest);
  const generation = whole ? whole[1] : incremental ? incremental[1] : null;
  return { crate: match[1], build: `${match[1]}-${match[2]}`, generation };
}

/**
 * The file names to delete from one `deps` folder.
 *
 * A build nothing has written for `BUILD_MAX_AGE_MS` goes whole. In a build still in use,
 * the `KEEP_SETS` newest generations of object files stay and the older ones go; a
 * generation is as new as its newest file, and generations with the same newest time count
 * as one. So a tie never decides which set goes: a rebuild that recompiles nothing gives
 * the unchanged files new names without touching their times.
 *
 * A file dated in the future (a clock that was wrong when it was written) is never a reason
 * to delete anything. Its build counts as written now. Its set cannot be placed among the
 * others, so it stays and takes none of the places; once the clock has passed its date it
 * is placed like any other.
 */
export function staleFiles(entries, now, crates = OWN_CRATES) {
  const builds = new Map();
  for (const entry of entries) {
    const artifact = ownArtifact(entry.name, crates);
    if (!artifact) continue;
    const ahead = entry.mtimeMs > now;
    const at = ahead ? now : entry.mtimeMs;
    const build = builds.get(artifact.build) ?? {
      newest: Number.NEGATIVE_INFINITY,
      names: [],
      generations: new Map(),
    };
    build.newest = Math.max(build.newest, at);
    build.names.push(entry.name);
    if (artifact.generation !== null) {
      const generation = build.generations.get(artifact.generation) ?? {
        newest: Number.NEGATIVE_INFINITY,
        ahead: false,
        names: [],
      };
      generation.newest = Math.max(generation.newest, at);
      generation.ahead = generation.ahead || ahead;
      generation.names.push(entry.name);
      build.generations.set(artifact.generation, generation);
    }
    builds.set(artifact.build, build);
  }
  const stale = [];
  for (const build of builds.values()) {
    if (now - build.newest > BUILD_MAX_AGE_MS) {
      for (const name of build.names) stale.push(name);
      continue;
    }
    const times = new Set();
    for (const generation of build.generations.values()) {
      if (!generation.ahead) times.add(generation.newest);
    }
    const kept = [...times].sort((a, b) => b - a).slice(0, KEEP_SETS);
    const oldestKept = kept.length === 0 ? Number.NEGATIVE_INFINITY : kept[kept.length - 1];
    for (const generation of build.generations.values()) {
      if (!generation.ahead && generation.newest < oldestKept) {
        for (const name of generation.names) stale.push(name);
      }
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

/**
 * Whether something is at `path`. When it cannot be told (no permission to look), the answer
 * is yes: the callers ask before deleting, and "cannot tell" must never read as "not there".
 */
function exists(path) {
  try {
    lstatSync(path);
    return true;
  } catch (error) {
    return error.code !== 'ENOENT' && error.code !== 'ENOTDIR';
  }
}

/** True for a real folder. A symbolic link to a folder is not one. */
function isRealDir(path) {
  return stat(path)?.isDirectory() ?? false;
}

function isLink(path) {
  return stat(path)?.isSymbolicLink() ?? false;
}

/** The entries of a folder. A folder that exists and cannot be listed is added to `unreadable`. */
function entriesOf(dir, unreadable = null) {
  let names = [];
  try {
    names = readdirSync(dir);
  } catch (error) {
    if (unreadable && error.code !== 'ENOENT' && error.code !== 'ENOTDIR') unreadable.push(dir);
    return [];
  }
  const entries = [];
  for (const name of names) {
    let info;
    try {
      info = lstatSync(join(dir, name));
    } catch (error) {
      // Gone since the listing is nothing to report. Listed but not to be looked at is: a
      // folder that can be read and not entered would otherwise count as empty.
      const gone = error.code === 'ENOENT' || error.code === 'ENOTDIR';
      if (unreadable && !gone && !unreadable.includes(dir)) unreadable.push(dir);
      continue;
    }
    entries.push({
      name,
      mtimeMs: info.mtimeMs,
      isDir: info.isDirectory(),
      isLink: info.isSymbolicLink(),
    });
  }
  return entries;
}

/**
 * Bytes a path occupies on disk. A symbolic link counts as the link, never as what it points
 * at. With a shared `seen`, a folder is counted the first time it is reached, by whatever
 * spelling of its path, and a file with several names (cargo links object files out of its
 * incremental folder) the first time one of its names is.
 */
export function sizeOf(path, seen = new Set(), unreadable = null) {
  const info = stat(path);
  if (!info) return 0;
  const key = `${info.dev}:${info.ino}`;
  if (info.isDirectory()) {
    if (seen.has(key)) return 0;
    seen.add(key);
    let total = 0;
    for (const entry of entriesOf(path, unreadable)) {
      total += sizeOf(join(path, entry.name), seen, unreadable);
    }
    return total;
  }
  if (info.nlink > 1) {
    if (seen.has(key)) return 0;
    seen.add(key);
  }
  // Blocks, where the system reports them: a file with holes occupies less than its length.
  return typeof info.blocks === 'number' ? info.blocks * 512 : info.size;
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
 * What a folder in the temporary folder is to the local CI gate, or `null` when it is not
 * one of its folders. One that still has a `.git` is a worktree, of this checkout or
 * another, and may hold somebody's edits. One without is what the gate left after removing
 * its worktree.
 */
function gateFolder(tmp, name, now) {
  const path = join(tmp, name);
  const info = stat(path);
  if (!info?.isDirectory() || !name.startsWith(GATE_WORKTREE_PREFIX)) return null;
  return {
    path,
    old: now - info.mtimeMs > GATE_WORKTREE_MAX_AGE_MS,
    worktree: exists(join(path, '.git')),
  };
}

function gateFolders(tmp, now, unreadable = null) {
  return entriesOf(tmp, unreadable)
    .map((entry) => gateFolder(tmp, entry.name, now))
    .filter((folder) => folder !== null);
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
export function buildDirsIn(worktree, unreadable = null) {
  const found = [];
  const visit = (dir, depth) => {
    for (const entry of entriesOf(dir, unreadable)) {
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
 * Deletes what a build no longer needs under `root`, and gate leftovers in `tmp`. With
 * `dryRun` it deletes nothing and `removed` is what it would have deleted. Returns that,
 * what it could not delete, the symbolic links it refused to walk, and the build folders it
 * left alone because they were written in the last `BUILD_QUIET_MS`.
 */
export function prune({ root, tmp = null, now = Date.now(), dryRun = false }) {
  const removed = [];
  const failed = [];
  const skipped = [];
  const busy = [];
  const remove = (path) => {
    if (dryRun) {
      removed.push(path);
      return;
    }
    try {
      rmSync(path, { recursive: true, force: true });
      if (exists(path)) throw new Error('still there');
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
    for (const entry of entriesOf(tmp)) {
      // Looked at again at the moment of deleting: a gate run may just have made it.
      const folder = gateFolder(tmp, entry.name, now);
      if (folder?.old && !folder.worktree) remove(folder.path);
    }
  }
  if (!realDir(root)) return { removed, failed, skipped, busy };
  for (const name of BUILD_DIRS) {
    const buildDir = join(root, name);
    if (!realDir(buildDir)) continue;
    for (const profile of profileDirs(buildDir, skipped)) {
      const deps = join(profile, 'deps');
      const depsIsReal = realDir(deps);
      // A build adds and renames files in `deps` all the time it runs, which moves the
      // folder's own time. One written this recently is left for the next run.
      if (depsIsReal && now - (stat(deps)?.mtimeMs ?? now) < BUILD_QUIET_MS) {
        busy.push(profile);
        continue;
      }
      if (depsIsReal) {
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
  return { removed, failed, skipped, busy };
}

/**
 * Everything counted against the cap.
 *
 * `worktrees` are searched whole for build folders; `mainCheckout` too, except for its own
 * configured build folder. `worktrees: null` means git could not list them. A row's `stray`
 * says why it is one and is `null` for what the rule allows; `note` carries anything else
 * worth a line. `unmeasured` lists what could not be counted, and why.
 */
export function measure({
  root,
  audio,
  tmp,
  also = [],
  worktrees = [],
  mainCheckout = null,
  now = Date.now(),
}) {
  const seen = new Set();
  const unreadable = [];
  const rows = [];
  const add = (path, stray = null, note = null) => {
    const link = isLink(path);
    const bytes = sizeOf(path, seen, unreadable);
    rows.push({ path, bytes, stray: link ? STRAY.link : stray, note });
  };
  if (isRealDir(root)) {
    const entries = entriesOf(root, unreadable).sort((a, b) => (a.name < b.name ? -1 : 1));
    const unnamed = new Set(strayNames(entries.filter((e) => e.isDir).map((e) => e.name)));
    for (const entry of entries) {
      add(join(root, entry.name), unnamed.has(entry.name) ? STRAY.unnamed : null);
    }
  } else if (stat(root)) {
    add(root);
  }
  add(audio);
  for (const folder of gateFolders(tmp, now, unreadable)) {
    if (!folder.old) add(folder.path);
    else if (folder.worktree) add(folder.path, STRAY.gateWorktree);
    else add(folder.path, null, GATE_DEBRIS);
  }
  const unmeasured = [];
  if (worktrees === null) unmeasured.push({ path: null, reason: NO_WORKTREES });
  for (const worktree of worktrees ?? []) {
    for (const path of buildDirsIn(worktree, unreadable)) add(path, STRAY.worktreeBuild);
  }
  if (mainCheckout !== null) {
    const own = join(mainCheckout, MAIN_CHECKOUT_BUILD_DIR);
    for (const path of buildDirsIn(mainCheckout, unreadable)) {
      if (path !== own) add(path, STRAY.worktreeBuild);
    }
  }
  for (const path of [...new Set(also)]) add(path);
  for (const path of [...new Set(unreadable)]) unmeasured.push({ path, reason: UNREADABLE });
  const strays = rows.filter((row) => row.stray !== null);
  const totalBytes = rows.reduce((sum, row) => sum + row.bytes, 0);
  return { rows, strays, unmeasured, totalBytes };
}

/**
 * 0 inside the budget, 1 a failed delete, 2 over the cap, 3 a stray or a part that could not
 * be measured. Order: 2, then 1, then 3.
 */
export function exitCode({ totalBytes, strays, unmeasured = [] }, capGb, failed = []) {
  if (totalBytes > capGb * GIB) return 2;
  if (failed.length > 0) return 1;
  if (strays.length > 0 || unmeasured.length > 0) return 3;
  return 0;
}

/** The worktrees in what `git worktree list --porcelain` prints: the main checkout first. */
export function parseWorktrees(porcelain) {
  return porcelain
    .split('\n')
    .filter((line) => line.startsWith('worktree '))
    .map((line) => line.slice('worktree '.length));
}

/** The worktrees of this repository, by asking git, or `null` when git cannot say. */
function gitWorktrees() {
  try {
    const all = parseWorktrees(
      execFileSync('git', ['-C', REPO_ROOT, 'worktree', 'list', '--porcelain'], {
        encoding: 'utf8',
        stdio: ['ignore', 'pipe', 'ignore'],
        timeout: 10_000,
      })
    );
    return all.length === 0 ? null : { mainCheckout: all[0], worktrees: all.slice(1) };
  } catch {
    return null;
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
  const args = { prune: false, dryRun: false, json: false, also: [], capGb: null };
  for (let i = 0; i < argv.length; i += 1) {
    const arg = argv[i];
    if (arg === '--prune') args.prune = true;
    else if (arg === '--dry-run') args.dryRun = true;
    else if (arg === '--json') args.json = true;
    else if (arg === '--also' || arg === '--cap-gb') {
      const value = argv[++i];
      if (value === undefined || value === '' || value.startsWith('--')) {
        throw new UsageError(`${arg} needs a value`);
      }
      if (arg === '--cap-gb') args.capGb = cap(value, '--cap-gb');
      else if (!exists(resolve(value))) throw new UsageError(`--also ${value}: no such path`);
      else args.also.push(resolve(value));
    } else throw new UsageError(`unknown argument ${arg}`);
  }
  if (args.prune && args.dryRun) throw new UsageError('--prune and --dry-run exclude each other');
  return args;
}

function settings(argv) {
  const args = parseArgs(argv);
  const home = absolute(homedir(), 'the home folder');
  const cache = place('XDG_CACHE_HOME', join(home, '.cache'));
  const envCap = process.env.LUMEN_AGENT_DISK_CAP_GB;
  // Nothing listed means the default here, as for every other setting: ask git. A listed
  // worktree that is not there is a mistake to say, not a worktree with nothing in it.
  const listed = (process.env.LUMEN_AGENT_WORKTREES ?? '')
    .split(delimiter)
    .filter((path) => path)
    .map((path) => absolute(path, 'LUMEN_AGENT_WORKTREES'));
  for (const path of listed) {
    if (!exists(path)) throw new UsageError(`LUMEN_AGENT_WORKTREES ${path}: no such path`);
  }
  const fromGit = listed.length === 0 ? gitWorktrees() : null;
  return {
    ...args,
    home,
    root: place('LUMEN_AGENT_BUILD_ROOT', join(cache, 'lumen-agent-build')),
    audio: place('LUMEN_AGENT_AUDIO_CACHE', join(cache, 'lumen')),
    tmp: place('LUMEN_AGENT_TMPDIR', tmpdir()),
    worktrees: listed.length === 0 ? (fromGit?.worktrees ?? null) : listed,
    mainCheckout: fromGit?.mainCheckout ?? null,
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
      'usage: disk-budget.mjs [--prune | --dry-run] [--cap-gb <n>] [--also <path>]... [--json]\n' +
        'Reports what agent work holds on disk against the cap in AGENTIC-WORKFLOW.md 7.4.'
    );
    return 64;
  }
  const { home, capGb } = config;
  const act = config.prune || config.dryRun;
  // What was freed is the difference of two measurements: object files share their data
  // with other names, so the sizes of the deleted names add up to more than what came back.
  const before = config.prune ? measure(config).totalBytes : 0;
  const pruned = act ? prune(config) : { removed: [], failed: [], skipped: [], busy: [] };
  const measured = measure(config);
  const freedBytes = config.prune ? Math.max(0, before - measured.totalBytes) : 0;
  const code = exitCode(measured, capGb, pruned.failed);
  const free = freeBytes(home);

  if (config.json) {
    const report = {
      capGb,
      free,
      dryRun: config.dryRun,
      freedBytes,
      ...pruned,
      ...measured,
      exitCode: code,
    };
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
  if (config.dryRun && pruned.removed.length === 0) {
    console.log('  --prune would delete nothing');
  } else if (config.dryRun) {
    console.log(`  --prune would delete ${pruned.removed.length} items:`);
    for (const path of pruned.removed.slice(0, 20)) console.log(`    ${short(path)}`);
    if (pruned.removed.length > 20) {
      console.log(`    and ${pruned.removed.length - 20} more (--json lists them all)`);
    }
  } else if (pruned.removed.length > 0) {
    console.log(`  pruned ${pruned.removed.length} items, ${gb(freedBytes)} GB freed`);
  }
  for (const item of pruned.failed) {
    console.log(`  COULD NOT DELETE ${short(item.path)} (${item.reason})`);
  }
  for (const path of pruned.skipped) {
    console.log(`  SKIPPED a symbolic link, not followed: ${short(path)}`);
  }
  for (const path of pruned.busy) {
    console.log(`  LEFT ALONE, written in the last two minutes: ${short(path)}`);
  }
  if (pruned.busy.length > 0) {
    console.log('  A build, or this tool, was at work there. Prune again in two minutes.');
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
  for (const item of measured.unmeasured) {
    const where = item.path === null ? '' : `${short(item.path)} `;
    console.log(`  NOT MEASURED ${where}${item.reason}`);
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
  try {
    process.exitCode = main(process.argv.slice(2));
  } catch (error) {
    console.error(`disk-budget: failed: ${error.stack ?? error}`);
    process.exitCode = 70;
  }
}

#!/usr/bin/env node
/**
 * LUM-0339: keep agent work inside a written disk budget.
 *
 * An agent filled the owner's disk: 24 Rust build folders, about 530 GB, one per review, lab
 * and undo check, none of them measured and none ever deleted. Nobody was careless in any one
 * step; nothing reported the total, so nothing ever said stop. This is that report.
 *
 * What it watches:
 *   - the agent build root     ~/.cache/lumen-agent-build   (LUMEN_AGENT_BUILD_ROOT)
 *   - the public audio cache   ~/.cache/lumen               (LUMEN_AGENT_AUDIO_CACHE)
 *   - worktrees the local CI gate left in the system temporary folder (LUMEN_AGENT_TMPDIR)
 *   - any path given with --also (a session scratch folder, for example)
 *
 * What `--prune` deletes, and nothing else:
 *   1. In each known build folder, every build of the workspace's own crate except the newest
 *      KEEP_BUILDS. Each rebuild leaves the previous test binary and its object files behind,
 *      and nothing reads them again. Dependencies are never touched.
 *   2. Incremental-compilation folders not written for a day.
 *   3. Worktrees of the local CI gate older than six hours: an interrupted run leaves one.
 *
 * It never deletes a folder it does not know. The rule is one build folder per kind
 * (AGENTIC-WORKFLOW.md §7.4), so an unknown folder under the build root is a mistake to look
 * at, not a cache to clear: it is reported as a stray and left alone.
 *
 * Exit status: 0 inside the budget; 2 over the cap; 3 a stray folder; 64 bad usage.
 *
 * Usage:
 *   node scripts/agents/disk-budget.mjs [--prune] [--cap-gb <n>] [--also <path>]... [--json]
 */
import { existsSync, lstatSync, readdirSync, rmSync, statfsSync } from 'node:fs';
import { homedir, tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

/** One build folder per kind. `target`: tests, lint, the local CI gate. `target-opt`: benches. */
export const BUILD_DIRS = ['target', 'target-opt'];
/** Other folders an agent may keep under the build root: copied binaries, driven-run data, logs. */
export const OTHER_DIRS = ['bin', 'runs', 'logs'];
/** Crates built from this workspace. Only their old builds are ever pruned. */
export const OWN_CRATES = ['lumen'];
export const KEEP_BUILDS = 3;
export const DEFAULT_CAP_GB = 40;
export const INCREMENTAL_MAX_AGE_MS = 24 * 60 * 60 * 1000;
export const PARITY_WORKTREE_MAX_AGE_MS = 6 * 60 * 60 * 1000;
export const PARITY_WORKTREE_PREFIX = 'lumen-ci-parity-';

const GIB = 1024 ** 3;

/**
 * The build a file in a `deps` folder belongs to, when it is a build of one of our own crates.
 *
 * Cargo names every artifact `<crate>-<16 hex digits>` with an optional `lib` prefix and any
 * suffix (`.d`, `.rmeta`, `.dSYM`, `.3a1b.rcgu.o`). The hyphen must follow the crate name
 * directly: `lumen_core-<digest>` is another crate and must never match `lumen`.
 */
export function ownBuildKey(name, crates = OWN_CRATES) {
  const match = /^(?:lib)?([A-Za-z0-9_]+)-([0-9a-f]{16})(?:\.|$)/.exec(name);
  if (!match || !crates.includes(match[1])) return null;
  return { crate: match[1], digest: match[2] };
}

/**
 * The file names to delete from one `deps` folder: every build of an own crate except the
 * newest `keep`, where a build is as new as its newest file.
 */
export function staleBuildFiles(entries, keep = KEEP_BUILDS, crates = OWN_CRATES) {
  const builds = new Map();
  for (const entry of entries) {
    const key = ownBuildKey(entry.name, crates);
    if (!key) continue;
    const id = `${key.crate}-${key.digest}`;
    const build = builds.get(id) ?? { crate: key.crate, newest: 0, names: [] };
    build.newest = Math.max(build.newest, entry.mtimeMs);
    build.names.push(entry.name);
    builds.set(id, build);
  }
  const stale = [];
  for (const crate of crates) {
    const ofCrate = [...builds.values()]
      .filter((build) => build.crate === crate)
      .sort((a, b) => b.newest - a.newest);
    for (const build of ofCrate.slice(keep)) stale.push(...build.names);
  }
  return stale.sort();
}

/** Names under the build root that are not one of the folders the rule allows. */
export function strayNames(names) {
  const known = new Set([...BUILD_DIRS, ...OTHER_DIRS]);
  return names.filter((name) => !known.has(name)).sort();
}

/** Bytes held by a path, counting what it is, not what it points at. Missing paths hold nothing. */
export function sizeOf(path) {
  let stat;
  try {
    stat = lstatSync(path);
  } catch {
    return 0;
  }
  if (!stat.isDirectory()) return stat.blocks ? stat.blocks * 512 : stat.size;
  let total = 0;
  let names = [];
  try {
    names = readdirSync(path);
  } catch {
    return 0;
  }
  for (const name of names) total += sizeOf(join(path, name));
  return total;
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
    try {
      entries.push({ name, mtimeMs: lstatSync(join(dir, name)).mtimeMs });
    } catch {
      // Deleted between the listing and the stat: nothing to do.
    }
  }
  return entries;
}

function profileDirs(buildDir) {
  return entriesOf(buildDir)
    .map((entry) => join(buildDir, entry.name))
    .filter((dir) => existsSync(join(dir, 'deps')));
}

function remove(path, removed) {
  const bytes = sizeOf(path);
  rmSync(path, { recursive: true, force: true });
  removed.push({ path, bytes });
}

/** Deletes what a build no longer needs under `root`, and returns what it deleted. */
export function prune({ root, tmp, now = Date.now() }) {
  const removed = [];
  for (const name of BUILD_DIRS) {
    for (const profile of profileDirs(join(root, name))) {
      const deps = join(profile, 'deps');
      for (const stale of staleBuildFiles(entriesOf(deps))) remove(join(deps, stale), removed);
      const incremental = join(profile, 'incremental');
      for (const entry of entriesOf(incremental)) {
        if (now - entry.mtimeMs > INCREMENTAL_MAX_AGE_MS) {
          remove(join(incremental, entry.name), removed);
        }
      }
    }
  }
  for (const entry of entriesOf(tmp)) {
    if (!entry.name.startsWith(PARITY_WORKTREE_PREFIX)) continue;
    if (now - entry.mtimeMs > PARITY_WORKTREE_MAX_AGE_MS) remove(join(tmp, entry.name), removed);
  }
  return removed;
}

/** Everything counted against the cap, and the strays among it. */
export function measure({ root, audio, tmp, also = [] }) {
  const rows = [];
  const strays = [];
  const names = entriesOf(root)
    .map((entry) => entry.name)
    .sort();
  const stray = new Set(strayNames(names));
  for (const name of names) {
    const row = { path: join(root, name), bytes: sizeOf(join(root, name)) };
    rows.push(row);
    if (stray.has(name)) strays.push(row);
  }
  rows.push({ path: audio, bytes: sizeOf(audio) });
  for (const entry of entriesOf(tmp)) {
    if (!entry.name.startsWith(PARITY_WORKTREE_PREFIX)) continue;
    rows.push({ path: join(tmp, entry.name), bytes: sizeOf(join(tmp, entry.name)) });
  }
  for (const path of also) rows.push({ path, bytes: sizeOf(path) });
  const totalBytes = rows.reduce((sum, row) => sum + row.bytes, 0);
  return { rows, strays, totalBytes };
}

/** 0 inside the budget, 2 over the cap, 3 a stray folder. Over the cap wins. */
export function exitCode({ totalBytes, strays }, capGb) {
  if (totalBytes > capGb * GIB) return 2;
  if (strays.length > 0) return 3;
  return 0;
}

function parseArgs(argv) {
  const args = { prune: false, json: false, also: [], capGb: null };
  for (let i = 0; i < argv.length; i += 1) {
    const arg = argv[i];
    if (arg === '--prune') args.prune = true;
    else if (arg === '--json') args.json = true;
    else if (arg === '--also') args.also.push(resolve(argv[++i] ?? ''));
    else if (arg === '--cap-gb') args.capGb = Number(argv[++i]);
    else return null;
  }
  if (args.capGb !== null && !(args.capGb > 0)) return null;
  return args;
}

function gb(bytes) {
  return (bytes / GIB).toFixed(2).padStart(7);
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
  const args = parseArgs(argv);
  if (!args) {
    console.error(
      'usage: disk-budget.mjs [--prune] [--cap-gb <n>] [--also <path>]... [--json]\n' +
        'Reports what agent work holds on disk against the cap in AGENTIC-WORKFLOW.md §7.4.'
    );
    return 64;
  }
  const home = homedir();
  const places = {
    root: process.env.LUMEN_AGENT_BUILD_ROOT ?? join(home, '.cache', 'lumen-agent-build'),
    audio: process.env.LUMEN_AGENT_AUDIO_CACHE ?? join(home, '.cache', 'lumen'),
    tmp: process.env.LUMEN_AGENT_TMPDIR ?? tmpdir(),
  };
  const envCap = Number(process.env.LUMEN_AGENT_DISK_CAP_GB);
  const capGb = args.capGb ?? (envCap > 0 ? envCap : DEFAULT_CAP_GB);
  const removed = args.prune ? prune(places) : [];
  const measured = measure({ ...places, also: args.also });
  const code = exitCode(measured, capGb);
  const free = freeBytes(home);

  if (args.json) {
    console.log(JSON.stringify({ capGb, free, removed, ...measured, exitCode: code }, null, 2));
    return code;
  }
  const short = (path) => (path.startsWith(home) ? `~${path.slice(home.length)}` : path);
  console.log(`disk-budget ${new Date().toISOString().slice(0, 16)}Z`);
  for (const row of measured.rows) console.log(`  ${gb(row.bytes)} GB  ${short(row.path)}`);
  const freeText = free === null ? '' : `; free on disk ${Math.round(free / GIB)} GB`;
  console.log(`  ${gb(measured.totalBytes)} GB  total, cap ${capGb} GB${freeText}`);
  if (removed.length > 0) {
    const bytes = removed.reduce((sum, item) => sum + item.bytes, 0);
    console.log(`  pruned ${gb(bytes).trim()} GB in ${removed.length} items`);
  }
  for (const row of measured.strays) {
    console.log(`  STRAY ${gb(row.bytes).trim()} GB  ${short(row.path)}`);
  }
  if (measured.strays.length > 0) {
    const known = [...BUILD_DIRS, ...OTHER_DIRS].join(', ');
    console.log(`  A stray is a folder that is not one of: ${known}.`);
    console.log('  It is left alone. Move what you need out of it and delete it by hand.');
  }
  if (code === 2) {
    const over = (measured.totalBytes / GIB - capGb).toFixed(1);
    console.log(`  OVER THE CAP by ${over} GB: free space before any more heavy work.`);
  }
  return code;
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  process.exit(main(process.argv.slice(2)));
}

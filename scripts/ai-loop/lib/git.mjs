// Git helpers for the loop. The PARSERS are pure (unit-tested); the thin spawn
// wrappers shell out to git and are exercised via the runner's own dry-run.
import { execFileSync } from 'node:child_process';

/** Parse `git status --porcelain` output into a changed-file list. */
export function parsePorcelain(out) {
  if (!out) return [];
  return out
    .split('\n')
    .map((l) => l.trim())
    .filter(Boolean)
    .map((l) => l.replace(/^.{1,2}\s+/, '').replace(/^.*\s->\s/, '')); // handle renames
}

/** Parse `git diff --name-only <base>` output into a path list. */
export function parseNameOnly(out) {
  if (!out) return [];
  return out
    .split('\n')
    .map((l) => l.trim())
    .filter(Boolean);
}

/** Parse `git diff --numstat` into total changed lines (added + deleted). */
export function parseNumstatLines(out) {
  if (!out) return 0;
  let total = 0;
  for (const line of out.split('\n')) {
    const m = line.match(/^(\d+|-)\t(\d+|-)\t/);
    if (!m) continue;
    const added = m[1] === '-' ? 0 : Number(m[1]);
    const deleted = m[2] === '-' ? 0 : Number(m[2]);
    total += added + deleted;
  }
  return total;
}

function git(args, cwd) {
  return execFileSync('git', args, { cwd, encoding: 'utf8' });
}

/** True when the worktree has no staged or unstaged changes. */
export function isWorktreeClean(cwd = process.cwd()) {
  try {
    return parsePorcelain(git(['status', '--porcelain'], cwd)).length === 0;
  } catch {
    return false;
  }
}

/** Current HEAD sha (short) in the given worktree. */
export function headSha(cwd = process.cwd()) {
  try {
    return git(['rev-parse', '--short', 'HEAD'], cwd).trim();
  } catch {
    return null;
  }
}

/** Files changed since baseSha (committed + working tree). */
export function changedFilesSince(baseSha, cwd = process.cwd()) {
  try {
    const committed = parseNameOnly(git(['diff', '--name-only', `${baseSha}`], cwd));
    const working = parsePorcelain(git(['status', '--porcelain'], cwd));
    return [...new Set([...committed, ...working])];
  } catch {
    return [];
  }
}

/** Total changed lines since baseSha (working tree included). */
export function changedLinesSince(baseSha, cwd = process.cwd()) {
  try {
    return parseNumstatLines(git(['diff', '--numstat', `${baseSha}`], cwd));
  } catch {
    return 0;
  }
}

/**
 * File contents at a ref (e.g. the base commit), for before/after comparison.
 * Returns '' when the path did not exist at that ref (a newly added file).
 */
export function showFileAtRef(ref, path, cwd = process.cwd()) {
  try {
    return git(['show', `${ref}:${path}`], cwd);
  } catch {
    return '';
  }
}

/** Heuristic: is this a test/spec file? Covers JS/TS (.test./.spec.), Go
 * (_test.), a tests/ directory, and a file literally named test(s).<ext>
 * (the Rust `tests.rs` convention). */
export function isTestFile(path) {
  return /(\.test\.|\.spec\.|_tests?\.|(^|\/)tests?\/|(^|\/)tests?\.[a-z]+$)/.test(path ?? '');
}

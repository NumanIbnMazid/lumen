// Minimal, dependency-free glob matcher for the loop's diff-scope guard.
// Supports the subset we actually use in ticket globs:
//   **  → any path segments (including none)
//   *   → any run of non-slash chars
//   ?   → a single non-slash char
// Everything else is matched literally. Not a full minimatch; intentionally
// small and auditable since it gates what an autonomous turn may touch.

/** Convert a glob to an anchored RegExp. */
export function globToRegExp(glob) {
  let re = '';
  for (let i = 0; i < glob.length; i += 1) {
    const c = glob[i];
    if (c === '*') {
      if (glob[i + 1] === '*') {
        // ** — any chars including '/'. Consume an optional following '/'.
        re += '.*';
        i += 1;
        if (glob[i + 1] === '/') i += 1;
      } else {
        re += '[^/]*';
      }
    } else if (c === '?') {
      re += '[^/]';
    } else if ('.+^${}()|[]\\'.includes(c)) {
      re += `\\${c}`;
    } else {
      re += c;
    }
  }
  return new RegExp(`^${re}$`);
}

/** True when path matches glob. */
export function minimatch(path, glob) {
  if (!path || !glob) return false;
  return globToRegExp(glob).test(path);
}

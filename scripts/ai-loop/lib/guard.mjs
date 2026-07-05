// Pre-commit guards for an autonomous loop turn. All pure so they are fully
// unit-testable: given a diff + file list, decide reject-or-allow WITHOUT
// touching git or the filesystem.
//
// These bound the blast radius of a turn the verification step can't vouch for
// (a passing `typecheck && test` does not prove the change is correct). See the
// LUM-0040 design doc "Safety Mechanics".

import { minimatch } from './minimatch.mjs';

const DEFAULT_SOFT_SIZE_CAP = 400;

/**
 * Diff-scope guard. A turn is REJECTED when it touches a file outside the
 * ticket's declared globs. Size is a SOFT signal only: exceeding the cap sets
 * `spotCheck`, it never auto-approves and never (alone) rejects — a 20-line
 * change can be catastrophic and a 600-line fixture harmless.
 *
 * @param {string[]} changedFiles repo-relative paths the turn changed
 * @param {string[]} allowedGlobs ticket-declared globs (empty ⇒ reject: undeclared scope)
 * @param {{changedLines?:number, softSizeCap?:number}} [opts]
 * @returns {{ok:boolean, spotCheck:boolean, offending:string[], reason:string|null}}
 */
export function checkDiffScope(changedFiles, allowedGlobs, opts = {}) {
  const files = changedFiles ?? [];
  const globs = allowedGlobs ?? [];
  const softSizeCap = opts.softSizeCap ?? DEFAULT_SOFT_SIZE_CAP;
  const changedLines = opts.changedLines ?? 0;

  if (globs.length === 0) {
    return {
      ok: false,
      spotCheck: false,
      offending: files,
      reason: 'no declared globs — scope undeclared, fail closed',
    };
  }
  const offending = files.filter((f) => !globs.some((g) => minimatch(f, g)));
  const spotCheck = changedLines > softSizeCap;
  if (offending.length > 0) {
    return {
      ok: false,
      spotCheck,
      offending,
      reason: `touched ${offending.length} file(s) outside declared scope`,
    };
  }
  return { ok: true, spotCheck, offending: [], reason: null };
}

/** Count assertion-like calls in a blob of test source. Cheap heuristic. */
function countAssertions(text) {
  if (!text) return 0;
  const patterns = [
    /\bassert(?:\.\w+)?\s*\(/g, // node:assert, chai
    /\bexpect\s*\(/g, // vitest/jest
    /\.(?:toBe|toEqual|toMatch|toThrow|toHaveBeenCalled)\b/g,
    /#\[test\]|assert_eq!|assert!/g, // rust
  ];
  return patterns.reduce((n, re) => n + (text.match(re)?.length ?? 0), 0);
}

/**
 * Assertion-integrity check. Not a blanket "don't edit tests" ban (some tickets
 * legitimately touch tests). Instead: reject when the NET assertion count in the
 * touched test surface DROPS — i.e. the turn deleted or weakened assertions to
 * make things pass. Compare before/after blobs of the changed test files.
 *
 * @param {string} beforeTestSrc concatenated pre-change test source
 * @param {string} afterTestSrc concatenated post-change test source
 * @returns {{ok:boolean, before:number, after:number, reason:string|null}}
 */
export function assertionIntegrityOk(beforeTestSrc, afterTestSrc) {
  const before = countAssertions(beforeTestSrc);
  const after = countAssertions(afterTestSrc);
  if (after < before) {
    return {
      ok: false,
      before,
      after,
      reason: `assertion count dropped ${before} → ${after} (weakened tests)`,
    };
  }
  return { ok: true, before, after, reason: null };
}

// Secret scanning: denylist patterns + high-entropy token detection. Runs on the
// staged diff AND on any text about to be sent in a notification/log.
const SECRET_PATTERNS = [
  /\bsk-[A-Za-z0-9]{20,}\b/, // OpenAI-style
  /\bxox[baprs]-[A-Za-z0-9-]{10,}\b/, // Slack
  /\bghp_[A-Za-z0-9]{30,}\b/, // GitHub PAT
  /\bAKIA[0-9A-Z]{16}\b/, // AWS access key id
  /-----BEGIN (?:RSA |EC |OPENSSH )?PRIVATE KEY-----/,
  /\b(?:api[_-]?key|secret|token|password|passwd)\b\s*[:=]\s*['"][^'"]{8,}['"]/i,
];

/** Shannon entropy of a string (bits/char), for high-entropy token detection. */
export function shannonEntropy(s) {
  if (!s) return 0;
  const freq = new Map();
  for (const ch of s) freq.set(ch, (freq.get(ch) ?? 0) + 1);
  let e = 0;
  for (const c of freq.values()) {
    const p = c / s.length;
    e -= p * Math.log2(p);
  }
  return e;
}

/**
 * Scan text for secrets. Returns the hits; empty ⇒ clean. A caller that gets a
 * non-empty result aborts the commit/notification and alerts the owner.
 *
 * @param {string} text
 * @returns {{clean:boolean, hits:string[]}}
 */
export function scanSecrets(text) {
  if (!text) return { clean: true, hits: [] };
  const hits = [];
  for (const re of SECRET_PATTERNS) {
    const m = text.match(re);
    if (m) hits.push(`pattern:${m[0].slice(0, 12)}…`);
  }
  // High-entropy standalone tokens (length >= 24, entropy >= 4.0 bits/char).
  for (const tok of text.split(/[\s"'`,;]+/)) {
    if (tok.length >= 24 && /^[A-Za-z0-9+/_-]+$/.test(tok) && shannonEntropy(tok) >= 4.0) {
      hits.push(`entropy:${tok.slice(0, 8)}…`);
    }
  }
  return { clean: hits.length === 0, hits };
}

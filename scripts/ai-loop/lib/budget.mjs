// Budget + blocker classification for the AI loop.
// Pure functions so they can be unit-tested without running any agent.

/**
 * Classify agent/provider output to decide whether the loop should:
 *  - continue,
 *  - wait for a credit/rate-limit reset, or
 *  - stop and notify the owner.
 *
 * The runner CANNOT bypass provider limits. It can only detect them, persist a
 * checkpoint, and schedule a safe retry (or notify).
 */

const RATE_LIMIT_PATTERNS = [
  /rate.?limit/i,
  /too many requests/i,
  /\b429\b/,
  /quota (?:exceeded|exhausted)/i,
  /usage limit/i,
  /credit(?:s)?\b[^.\n]*\b(?:exhausted|depleted|limit|remaining: ?0)/i,
  /insufficient (?:credit|quota|balance)/i,
  /overloaded/i,
  /\b529\b/,
];

const AUTH_PATTERNS = [
  /invalid (?:api )?key/i,
  /unauthorized/i,
  /\b401\b/,
  /authentication (?:failed|error)/i,
  /token .* (?:expired|invalid)/i,
];

const NETWORK_PATTERNS = [
  /ETIMEDOUT/,
  / ECONNRESET/,
  /ENOTFOUND/,
  /network (?:error|timeout)/i,
  /getaddrinfo/i,
];

/** Try to extract an explicit reset timestamp/seconds from provider text. */
export function parseResetHint(text) {
  if (!text) return null;
  // "retry-after: 120" or "retry after 120 seconds"
  const secs = text.match(/retry[- ]after[:\s]+(\d+)/i);
  if (secs) return { kind: 'seconds', value: Number(secs[1]) };
  // "resets at 2026-07-05T18:00:00Z"
  const iso = text.match(/reset[s]?\s*(?:at)?[:\s]+(\d{4}-\d{2}-\d{2}T[\d:.]+Z)/i);
  if (iso) return { kind: 'iso', value: iso[1] };
  // "resets in 2h" / "resets in 30m"
  const rel = text.match(/reset[s]?\s*in\s+(\d+)\s*(h|hour|hours|m|min|minutes|s|sec|seconds)/i);
  if (rel) {
    const n = Number(rel[1]);
    const unit = rel[2].toLowerCase();
    const mult = unit.startsWith('h') ? 3600 : unit.startsWith('m') ? 60 : 1;
    return { kind: 'seconds', value: n * mult };
  }
  return null;
}

/**
 * Classify an agent run result.
 * @param {{exitCode?: number, stdout?: string, stderr?: string}} result
 * @returns {{outcome:'ok'|'wait'|'notify', reason:string, resetHint:object|null}}
 */
export function classifyResult(result) {
  const text = `${result.stdout ?? ''}\n${result.stderr ?? ''}`;
  const resetHint = parseResetHint(text);

  if (RATE_LIMIT_PATTERNS.some((re) => re.test(text))) {
    // Rate/credit limit: wait if we know when it resets, else notify.
    return {
      outcome: resetHint ? 'wait' : 'notify',
      reason: 'rate_or_credit_limit',
      resetHint,
    };
  }
  if (AUTH_PATTERNS.some((re) => re.test(text))) {
    return { outcome: 'notify', reason: 'auth_or_credentials', resetHint: null };
  }
  if (NETWORK_PATTERNS.some((re) => re.test(text))) {
    // Transient: wait a short backoff then retry.
    return {
      outcome: 'wait',
      reason: 'network_transient',
      resetHint: { kind: 'seconds', value: 60 },
    };
  }
  if ((result.exitCode ?? 0) !== 0) {
    return { outcome: 'notify', reason: 'nonzero_exit', resetHint: null };
  }
  return { outcome: 'ok', reason: 'success', resetHint: null };
}

/**
 * Compute the next retry delay in seconds with a safety buffer.
 * @param {object|null} resetHint
 * @param {number} nowMs
 * @param {number} bufferSeconds
 */
export function retryDelaySeconds(resetHint, nowMs = Date.now(), bufferSeconds = 120) {
  if (!resetHint) return null;
  if (resetHint.kind === 'seconds') return resetHint.value + bufferSeconds;
  if (resetHint.kind === 'iso') {
    const target = Date.parse(resetHint.value);
    if (Number.isNaN(target)) return null;
    return Math.max(0, Math.round((target - nowMs) / 1000)) + bufferSeconds;
  }
  return null;
}

/**
 * Estimate a rough token budget for a context bundle (chars/4 heuristic).
 * Used to warn before a loop feeds too-large context to a model.
 */
export function estimateTokens(text) {
  if (!text) return 0;
  return Math.ceil(text.length / 4);
}

/**
 * Decide whether to checkpoint now because we are close to a context limit.
 * @param {number} usedTokens
 * @param {number} limitTokens
 * @param {number} thresholdFraction default 0.8
 */
export function shouldCheckpoint(usedTokens, limitTokens, thresholdFraction = 0.8) {
  if (!limitTokens || limitTokens <= 0) return false;
  return usedTokens / limitTokens >= thresholdFraction;
}

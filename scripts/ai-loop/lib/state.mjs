// Persistent, crash-safe loop state: a daily token tally (so the global budget
// survives process restarts and doesn't double-count retries) and a
// green-cycles-since-red counter (so red critical-path tickets don't starve).
//
// The DECISION functions are pure and unit-tested. load/save do the IO
// (atomic write via temp + rename) and live in the gitignored loop-runs dir.
import { existsSync, mkdirSync, readFileSync, renameSync, writeFileSync } from 'node:fs';
import { dirname, join } from 'node:path';

export const DEFAULT_DAILY_CAP = 1_500_000;
export const DEFAULT_STARVATION_THRESHOLD = 8;
export const DEFAULT_GATE_NOTIFY_WINDOW_MS = 12 * 60 * 60 * 1000; // 12h

/** A fresh state object. */
export function emptyState() {
  return { daily: {}, seenRuns: [], greenSinceRed: 0, gatedNotifiedAt: {} };
}

/**
 * Should we notify the owner that a ticket is gated? True only if we haven't
 * already alerted for this ticket within the window — so a scheduled loop
 * doesn't re-send "approval needed for LUM-XXXX" every interval. (pure)
 */
export function gateNotifyDue(state, ticketId, nowMs, windowMs = DEFAULT_GATE_NOTIFY_WINDOW_MS) {
  const last = state?.gatedNotifiedAt?.[ticketId];
  return !last || nowMs - last >= windowMs;
}

/** Record that we alerted for a gated ticket at nowMs. (pure) */
export function recordGateNotify(state, ticketId, nowMs) {
  return {
    ...state,
    gatedNotifiedAt: { ...(state.gatedNotifiedAt ?? {}), [ticketId]: nowMs },
  };
}

/**
 * Record a turn's token usage under a UTC date, deduped by runId so a retried
 * turn is never counted twice. Returns a NEW state (pure).
 */
export function recordTokens(state, dateUtc, runId, tokens) {
  const s = {
    daily: { ...(state.daily ?? {}) },
    seenRuns: [...(state.seenRuns ?? [])],
    greenSinceRed: state.greenSinceRed ?? 0,
  };
  if (runId && s.seenRuns.includes(runId)) return s; // dedupe retries
  if (runId) s.seenRuns.push(runId);
  s.daily[dateUtc] = (s.daily[dateUtc] ?? 0) + (tokens ?? 0);
  return s;
}

/** Total tokens recorded for a UTC date. */
export function dailyTotal(state, dateUtc) {
  return state?.daily?.[dateUtc] ?? 0;
}

/** True when the day's tally is at or above the cap. */
export function overDailyCap(state, dateUtc, cap = DEFAULT_DAILY_CAP) {
  return dailyTotal(state, dateUtc) >= cap;
}

/** Increment the green-cycles-since-a-red-was-gated counter (pure). */
export function bumpGreenSinceRed(state) {
  return { ...state, greenSinceRed: (state.greenSinceRed ?? 0) + 1 };
}

/** Reset the counter (a red ran, or we nudged). (pure) */
export function resetGreenSinceRed(state) {
  return { ...state, greenSinceRed: 0 };
}

/**
 * Whether a red critical-path ticket has been starved: we've run this many green
 * cycles while a red ticket sat at the top waiting for approval.
 */
export function shouldNudgeRedStarvation(state, threshold = DEFAULT_STARVATION_THRESHOLD) {
  return (state?.greenSinceRed ?? 0) >= threshold;
}

// -------- IO (atomic) --------

/** Load state from a JSON file; returns emptyState() when absent/corrupt. */
export function loadState(file) {
  try {
    if (!existsSync(file)) return emptyState();
    const parsed = JSON.parse(readFileSync(file, 'utf8'));
    return { ...emptyState(), ...parsed };
  } catch {
    return emptyState();
  }
}

/** Save state atomically (write temp then rename) so a crash can't corrupt it. */
export function saveState(file, state) {
  const dir = dirname(file);
  if (!existsSync(dir)) mkdirSync(dir, { recursive: true });
  const tmp = join(dir, `.state.${process.pid}.tmp`);
  writeFileSync(tmp, JSON.stringify(state, null, 2));
  renameSync(tmp, file);
}

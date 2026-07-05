// Decides whether a continuous loop should run another turn, based on the last
// turn's run-log event. Pure + unit-tested. Only a clean, committed completion
// (`turn_complete`) continues; anything that gated, blocked, failed, or left the
// tree dirty STOPS so a human looks before the loop marches on.

/** Events after which it is safe to keep going. */
const CONTINUE_EVENTS = new Set(['turn_complete']);

/** Events that mean stop (and why). */
export const STOP_REASONS = {
  gated: 'a ticket needs your approval',
  none: 'no actionable green ticket left',
  blocked: 'provider/credit/auth blocker',
  budget_stop: 'daily token budget reached',
  preflight_fail: 'preflight failed (dirty tree or notify SPOF)',
  guard_reject: 'a guard rejected the turn (changes left in tree)',
  commit_failed: 'commit was rejected (changes left in tree)',
  select: 'nothing selected',
};

/**
 * @param {string|null} lastEvent the `event` field of the most recent run-log line
 * @returns {{continue:boolean, reason:string}}
 */
export function decideContinue(lastEvent) {
  if (CONTINUE_EVENTS.has(lastEvent)) return { continue: true, reason: 'turn completed cleanly' };
  return {
    continue: false,
    reason: STOP_REASONS[lastEvent] ?? `stopped on '${lastEvent ?? 'unknown'}'`,
  };
}

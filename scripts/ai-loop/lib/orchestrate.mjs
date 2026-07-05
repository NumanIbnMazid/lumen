// Pure turn-planning for the loop: given a ticket + resolved policy, decide what
// this turn will DO before any side effect happens. Keeping the decision pure
// makes the whole "what runs unattended, what gets gated" contract unit-testable.
import { classifyTicketRisk, shouldRunUnattended } from './policy.mjs';

/**
 * Pick the next ticket the loop can actually RUN unattended, skipping tickets
 * that would only gate. This is what keeps the loop making progress: if the top
 * ticket is red (and not allowed unattended), the loop moves on to the next
 * green ticket instead of halting — while remembering the skipped red ones so a
 * red critical-path ticket doesn't silently starve.
 *
 * @param {object[]} sortedActionable tickets in loop order (board.actionableSorted)
 * @param {{mode:string, allowRed:boolean}} policy
 * @returns {{ticket:object|null, risk:string|null, skippedRed:string[]}}
 */
export function pickRunnable(sortedActionable, { mode, allowRed = false }) {
  const skippedRed = [];
  for (const t of sortedActionable ?? []) {
    const risk = classifyTicketRisk(t);
    if (shouldRunUnattended({ risk, mode, allowRed })) {
      return { ticket: t, risk, skippedRed };
    }
    if (risk === 'red') skippedRed.push(t.id);
  }
  return { ticket: null, risk: null, skippedRed };
}

/**
 * Decide the action for a turn.
 * @param {object} o
 * @param {object|null} o.ticket selected ticket (null ⇒ nothing to do)
 * @param {'full'|'hybrid'|'human'} o.mode
 * @param {boolean} o.allowRed --allow-red-unattended
 * @param {boolean} o.live
 * @returns {{action:'none'|'execute'|'gate', risk:'green'|'red'|null, reason:string}}
 *   - none:    no actionable ticket
 *   - execute: run the executor unattended (only when live)
 *   - gate:    prepare + notify owner for approval, do not edit
 */
export function decideTurn({ ticket, mode, allowRed = false, live = false }) {
  if (!ticket) return { action: 'none', risk: null, reason: 'no actionable ticket' };
  const risk = classifyTicketRisk(ticket);
  const unattended = shouldRunUnattended({ risk, mode, allowRed });
  if (!unattended) {
    return {
      action: 'gate',
      risk,
      reason: `mode=${mode} risk=${risk}${risk === 'red' && mode === 'full' ? ' (needs --allow-red-unattended)' : ''} → owner approval`,
    };
  }
  if (!live) {
    return {
      action: 'gate',
      risk,
      reason: 'dry-run: would execute unattended (pass --live to run)',
    };
  }
  return { action: 'execute', risk, reason: `mode=${mode} risk=${risk} → run unattended` };
}

/**
 * Live-execution preflight. Enforces the A2 finding: an autonomous turn must have
 * a notification escape hatch that does NOT depend on the same OpenClaw gateway
 * that also runs the executor. So live execution requires either a configured
 * email fallback (`LUMEN_NOTIFY_EMAIL_CMD`) or an explicit acknowledgement flag.
 * Also requires a clean worktree (checked by the caller via git.isWorktreeClean).
 *
 * @param {object} o
 * @param {object} o.env
 * @param {string[]} o.argv
 * @param {boolean} o.worktreeClean
 * @returns {{ok:boolean, blockers:string[]}}
 */
export function preflightLive({ env = {}, argv = [], worktreeClean }) {
  const blockers = [];
  const hasEmail = Boolean(env.LUMEN_NOTIFY_EMAIL_CMD);
  const ackSpof = argv.includes('--allow-notify-spof');
  if (!hasEmail && !ackSpof) {
    blockers.push(
      'notify SPOF (A2): WhatsApp routes through the same OpenClaw gateway as the executor. ' +
        'Set LUMEN_NOTIFY_EMAIL_CMD for an independent fallback, or pass --allow-notify-spof to override.'
    );
  }
  if (!worktreeClean) {
    blockers.push(
      'worktree is dirty: the loop refuses to run so it never commits your uncommitted edits.'
    );
  }
  return { ok: blockers.length === 0, blockers };
}

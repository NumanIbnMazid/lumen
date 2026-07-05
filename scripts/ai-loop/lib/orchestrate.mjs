// Pure turn-planning for the loop: given a ticket + resolved policy, decide what
// this turn will DO before any side effect happens. Keeping the decision pure
// makes the whole "what runs unattended, what gets gated" contract unit-testable.
import { classifyTicketRisk, shouldRunUnattended } from './policy.mjs';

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

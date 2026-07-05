// Notification module for the AI loop.
// Default is DRY-RUN: it prints what it WOULD send. Real sending only happens
// when explicitly enabled AND the required env/credentials exist. No secrets
// are ever read from or written to the repo.
import { spawnSync } from 'node:child_process';

export const OWNER_EMAIL = 'numanibnmazid@gmail.com';
export const OWNER_WHATSAPP = '+8801685238317';

/** Build a standardized subject line. */
export function buildSubject(ticketId, branch, blocker) {
  return `[Lumen AI Loop][${ticketId ?? 'no-ticket'}][${branch ?? 'no-branch'}] ${blocker}`;
}

/** Build a standardized body with everything the owner needs to act. */
export function buildBody({ ticketId, branch, blocker, tried, action, resume }) {
  return [
    `Repo: ${process.env.PWD ?? '(cwd)'}`,
    `Branch: ${branch ?? '-'}`,
    `Ticket: ${ticketId ?? '-'}`,
    '',
    `Blocker: ${blocker}`,
    `Already tried: ${tried ?? '-'}`,
    `Action needed from you: ${action ?? '-'}`,
    `Safe command to resume: ${resume ?? '-'}`,
  ].join('\n');
}

/**
 * Send a WhatsApp message via the locally-configured OpenClaw gateway.
 * Only attempts when live=true. Returns a result descriptor either way.
 */
export function sendWhatsAppViaOpenClaw({ to, message, live }) {
  const target = to ?? OWNER_WHATSAPP;
  if (!live) {
    return { channel: 'whatsapp', sent: false, dryRun: true, to: target, message };
  }
  // Uses the user's own OpenClaw config (WhatsApp plugin already enabled).
  const args = [
    'message',
    'send',
    '--channel',
    'whatsapp',
    '--target',
    target,
    '--message',
    message,
  ];
  const res = spawnSync('openclaw', args, { encoding: 'utf8' });
  return {
    channel: 'whatsapp',
    sent: res.status === 0,
    dryRun: false,
    to: target,
    exitCode: res.status,
    stderr: (res.stderr ?? '').slice(0, 500),
  };
}

/**
 * Send email. Real sending requires a provider configured via env; otherwise
 * dry-run. We intentionally do not embed any SDK — LUMEN_NOTIFY_EMAIL_CMD must be
 * a single EXECUTABLE (e.g. scripts/ai-loop/notify-email.sh, or a himalaya/msmtp
 * wrapper) that receives (recipient, subject) as argv and the body on stdin.
 *
 * NOTE: we run WITHOUT a shell (shell:false). The subject legitimately contains
 * shell metacharacters — `[]`, `()`, `—`, `→` from the standard subject format —
 * and running through /bin/sh both breaks on them (syntax error) and would let a
 * malicious ticket title inject commands. Passing argv directly avoids both.
 */
export function sendEmail({ to, subject, body, live }) {
  const target = to ?? process.env.LUMEN_NOTIFY_EMAIL_TO ?? OWNER_EMAIL;
  const cmd = process.env.LUMEN_NOTIFY_EMAIL_CMD;
  if (!live || !cmd) {
    return {
      channel: 'email',
      sent: false,
      dryRun: true,
      to: target,
      subject,
      hasCmd: Boolean(cmd),
    };
  }
  // Direct exec: subject/body are data, never shell-parsed.
  const res = spawnSync(cmd, [target, subject], { input: body, encoding: 'utf8' });
  return {
    channel: 'email',
    sent: res.status === 0,
    dryRun: false,
    to: target,
    exitCode: res.status,
    stderr: (res.stderr ?? '').slice(0, 500),
  };
}

/**
 * Map a notification severity to channels:
 *   'common'  → WhatsApp only (routine FYI: turn complete, budget stop).
 *   'urgent'  → WhatsApp + email (needs your review/action: approval gate, blocker,
 *               guard reject, commit failed). Belt-and-suspenders so it can't be missed.
 * Explicit `channels` still overrides this mapping.
 */
export function channelsForSeverity(severity) {
  return severity === 'urgent' ? ['whatsapp', 'email'] : ['whatsapp'];
}

/** High-level: notify the owner. Pass `severity` ('common'|'urgent') OR explicit `channels`. */
export function notifyOwner(payload, { live = false, severity = 'urgent', channels } = {}) {
  const chosen = channels ?? channelsForSeverity(severity);
  const subject = buildSubject(payload.ticketId, payload.branch, payload.blocker);
  const body = buildBody(payload);
  const results = [];
  if (chosen.includes('whatsapp')) {
    results.push(sendWhatsAppViaOpenClaw({ message: `${subject}\n\n${body}`, live }));
  }
  if (chosen.includes('email')) {
    results.push(sendEmail({ subject, body, live }));
  }
  return { subject, body, severity, channels: chosen, results };
}

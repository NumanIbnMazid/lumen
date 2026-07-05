import assert from 'node:assert/strict';
import test from 'node:test';
import {
  OWNER_EMAIL,
  OWNER_WHATSAPP,
  buildBody,
  buildSubject,
  notifyOwner,
  sendEmail,
  sendWhatsAppViaOpenClaw,
} from './notify.mjs';

test('buildSubject uses the standard identifying format', () => {
  assert.equal(
    buildSubject('LUM-0040', 'redesign/x', 'credit limit'),
    '[Lumen AI Loop][LUM-0040][redesign/x] credit limit'
  );
  // Missing pieces degrade to explicit placeholders, never empty brackets.
  assert.equal(buildSubject(null, null, 'boom'), '[Lumen AI Loop][no-ticket][no-branch] boom');
});

test('buildBody includes every field the owner needs to act', () => {
  const body = buildBody({
    ticketId: 'LUM-0040',
    branch: 'redesign/x',
    blocker: 'rate limit',
    tried: 'retried once',
    action: 'top up credits',
    resume: 'pnpm loop --live',
  });
  for (const needle of [
    'LUM-0040',
    'redesign/x',
    'rate limit',
    'retried once',
    'top up credits',
    'pnpm loop --live',
  ]) {
    assert.ok(body.includes(needle), `body missing: ${needle}`);
  }
});

test('WhatsApp is dry-run unless live (no send, no throw)', () => {
  const r = sendWhatsAppViaOpenClaw({ message: 'hi', live: false });
  assert.equal(r.dryRun, true);
  assert.equal(r.sent, false);
  assert.equal(r.to, OWNER_WHATSAPP);
});

test('email is dry-run when not live or no command configured', () => {
  const noCmd = sendEmail({ subject: 's', body: 'b', live: true }); // no LUMEN_NOTIFY_EMAIL_CMD
  assert.equal(noCmd.dryRun, true);
  assert.equal(noCmd.hasCmd, false);
  assert.equal(noCmd.to, OWNER_EMAIL);
});

test('notifyOwner previews both channels in dry-run', () => {
  const { subject, body, results } = notifyOwner(
    { ticketId: 'LUM-0040', branch: 'b', blocker: 'x', tried: 't', action: 'a', resume: 'r' },
    { live: false }
  );
  assert.ok(subject.startsWith('[Lumen AI Loop]'));
  assert.ok(body.includes('LUM-0040'));
  assert.equal(results.length, 2);
  assert.ok(results.every((r) => r.dryRun === true && r.sent === false));
});

test('notifyOwner honors an explicit channel subset', () => {
  const { results } = notifyOwner(
    { ticketId: 'LUM-0040', branch: 'b', blocker: 'x' },
    { live: false, channels: ['email'] }
  );
  assert.equal(results.length, 1);
  assert.equal(results[0].channel, 'email');
});

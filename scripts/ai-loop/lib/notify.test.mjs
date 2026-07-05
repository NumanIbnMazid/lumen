import assert from 'node:assert/strict';
import { mkdtempSync, readFileSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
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

test('severity common → WhatsApp only; urgent → both', () => {
  const common = notifyOwner(
    { ticketId: 'LUM-1', branch: 'b', blocker: 'fyi' },
    { severity: 'common' }
  );
  assert.deepEqual(common.channels, ['whatsapp']);
  assert.equal(common.results.length, 1);
  assert.equal(common.results[0].channel, 'whatsapp');

  const urgent = notifyOwner(
    { ticketId: 'LUM-1', branch: 'b', blocker: 'review needed' },
    { severity: 'urgent' }
  );
  assert.deepEqual(urgent.channels, ['whatsapp', 'email']);
  assert.equal(urgent.results.length, 2);
});

test('default severity is urgent (safe default — both channels)', () => {
  const r = notifyOwner({ ticketId: 'LUM-1', branch: 'b', blocker: 'x' }, {});
  assert.deepEqual(r.channels, ['whatsapp', 'email']);
});

test('sendEmail passes a metacharacter subject intact (no shell, no injection)', () => {
  // Regression: a real subject contains [] () — → which a shell would break on
  // (syntax error) or, worse, execute. The command must receive it as literal argv.
  const dir = mkdtempSync(join(tmpdir(), 'lumen-notify-'));
  const capture = join(dir, 'capture.txt');
  const script = join(dir, 'sink.cjs');
  // Sink writes argv[2] (recipient), argv[3] (subject), and stdin (body).
  writeFileSync(
    script,
    [
      'let b="";process.stdin.on("data",d=>b+=d).on("end",()=>{',
      'require("node:fs").writeFileSync(process.argv[2], JSON.stringify({to:process.argv[3],subject:process.argv[4],body:b}));',
      '});',
    ].join('\n')
  );
  const prevCmd = process.env.LUMEN_NOTIFY_EMAIL_CMD;
  // A wrapper exe: `node sink.mjs <capture>` receives (recipient, subject) appended.
  const wrapper = join(dir, 'send');
  writeFileSync(wrapper, `#!/usr/bin/env bash\nexec node ${script} ${capture} "$@"\n`, {
    mode: 0o755,
  });
  process.env.LUMEN_NOTIFY_EMAIL_CMD = wrapper;
  try {
    const nasty =
      '[Lumen AI Loop][LUM-0032][br] Approval — mode=full risk=red (needs --allow-red) → owner $(whoami) `id`';
    const r = sendEmail({ to: 'me@example.com', subject: nasty, body: 'hi\nthere', live: true });
    assert.equal(r.sent, true, `expected send, got ${JSON.stringify(r)}`);
    const got = JSON.parse(readFileSync(capture, 'utf8'));
    assert.equal(got.subject, nasty); // exact, including $(...) and backticks as literal text
    assert.equal(got.body.trim(), 'hi\nthere');
  } finally {
    if (prevCmd === undefined) process.env.LUMEN_NOTIFY_EMAIL_CMD = undefined;
    else process.env.LUMEN_NOTIFY_EMAIL_CMD = prevCmd;
  }
});

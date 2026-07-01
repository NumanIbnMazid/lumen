#!/usr/bin/env node
import { randomUUID } from 'node:crypto';
import { mkdir, writeFile } from 'node:fs/promises';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const root = path.resolve(__dirname, '../../..');

const env = process.env;
const config = {
  apiUrl: normalizeUrl(
    env.LUMEN_SMOKE_API_URL || env.VITE_LUMEN_API_URL || 'http://127.0.0.1:8787'
  ),
  dashboardUrl: normalizeUrl(env.LUMEN_SMOKE_DASHBOARD_URL || 'http://127.0.0.1:1440'),
  landingUrl: normalizeUrl(env.LUMEN_SMOKE_LANDING_URL || 'http://127.0.0.1:1450'),
  adminToken: env.LUMEN_SMOKE_ADMIN_TOKEN || env.VITE_LUMEN_ADMIN_TOKEN || 'tok-admin',
  userToken: env.LUMEN_SMOKE_USER_TOKEN || 'tok-pro',
  trialToken: env.LUMEN_SMOKE_TRIAL_TOKEN || '',
  requireEntitled: env.LUMEN_SMOKE_REQUIRE_ENTITLED === '1',
  requireVendor: env.LUMEN_SMOKE_REQUIRE_VENDOR === '1',
  requirePaddle: env.LUMEN_SMOKE_REQUIRE_PADDLE === '1',
  mutating: env.LUMEN_SMOKE_MUTATING === '1',
  timeoutMs: positiveInt(env.LUMEN_SMOKE_TIMEOUT_MS, 10_000),
  reportDir: env.LUMEN_SMOKE_REPORT_DIR
    ? path.resolve(env.LUMEN_SMOKE_REPORT_DIR)
    : path.join(root, 'reports', 'launch-smoke'),
};

const startedAt = new Date();
const results = [];
let sessionOpened = null;

class SmokeWarning extends Error {
  constructor(message, detail) {
    super(message);
    this.name = 'SmokeWarning';
    this.detail = detail;
  }
}

await step('api.healthz', 'API health endpoint responds', async () => {
  const body = await getJson('/healthz');
  assert(body?.ok === true, 'expected { ok: true }');
  return { ok: body.ok };
});

await step('public.plans', 'Public plan ladder is available', async () => {
  const body = await getJson('/plans');
  const slugs = Array.isArray(body?.plans) ? body.plans.map((p) => p.planSlug) : [];
  for (const required of ['starter', 'pro', 'team']) {
    assert(slugs.includes(required), `missing public ${required} plan`);
  }
  return { publicPlans: slugs };
});

await step('billing.checkout_config', 'Checkout config is coherent', async () => {
  const body = await getJson('/billing/checkout-config');
  assert(Array.isArray(body?.prices), 'prices array missing');
  const missingPrices = body.prices
    .filter((p) => ['starter', 'pro', 'team'].includes(p.planSlug))
    .filter((p) => !p.paddlePriceId)
    .map((p) => `${p.planSlug}:${p.revisionId}`);
  const details = {
    paddleEnvironment: body?.paddleEnvironment,
    hasClientToken: Boolean(body?.paddleClientToken),
    defaultCheckoutUrl: body?.defaultCheckoutUrl,
    priceCount: body.prices.length,
    missingPrices,
  };
  if (config.requirePaddle) {
    assert(details.hasClientToken, 'LUMEN_PADDLE_CLIENT_TOKEN is missing');
    assert(missingPrices.length === 0, `missing Paddle price ids: ${missingPrices.join(', ')}`);
  }
  if (!details.hasClientToken || missingPrices.length > 0) {
    warn(
      'Paddle checkout is not fully configured; set LUMEN_SMOKE_REQUIRE_PADDLE=1 for launch-gate enforcement',
      details
    );
  }
  return details;
});

await step('web.dashboard_shell', 'Admin dashboard shell loads', async () => {
  const html = await getText(config.dashboardUrl);
  assert(
    html.includes('Lumen') || html.includes('root'),
    'dashboard HTML did not look like the app shell'
  );
  return { bytes: html.length };
});

await step('web.landing_shell', 'Landing/checkout shell loads', async () => {
  const html = await getText(config.landingUrl);
  assert(
    html.includes('Lumen') || html.includes('root'),
    'landing HTML did not look like the app shell'
  );
  return { bytes: html.length };
});

await step('admin.overview', 'Admin overview API is reachable', async () => {
  const body = await getJson('/admin/overview', { token: config.adminToken });
  return summarizeKeys(body, ['totals', 'revenue', 'usage', 'plans']);
});

await step('admin.users', 'Admin users API is reachable and paginated', async () => {
  const body = await getJson('/admin/users?limit=5', { token: config.adminToken });
  assert(Array.isArray(body?.users), 'users array missing');
  return { users: body.users.length, nextCursor: body.nextCursor ?? null };
});

await step('identity.entitlements', 'User entitlement snapshot is signed', async () => {
  const body = await getJson('/me/entitlements', { token: config.userToken });
  assert(
    body?.payload && body?.signature && body?.alg === 'ed25519',
    'signed entitlement envelope missing'
  );
  return {
    planSlug: body.payload.planSlug,
    status: body.payload.status,
    minutesRemaining: body.payload.minutesRemaining,
    keyId: body.keyId,
  };
});

await step('identity.config', 'Managed config snapshot is signed', async () => {
  const body = await getJson('/me/config', { token: config.userToken });
  assert(
    body?.payload && body?.signature && body?.alg === 'ed25519',
    'signed config envelope missing'
  );
  return {
    keyId: body.keyId,
    region: body.payload.region?.value,
    liveAccuracy: body.payload.liveAccuracy?.value,
    transcriptLatency: body.payload.transcriptLatency?.value,
  };
});

await step('stt.live_token', 'Live STT token mint is gated correctly', async () => {
  const sessionId = `smoke-live-${Date.now()}`;
  const response = await postJson(
    '/session/token',
    { sessionId },
    { token: config.userToken, allowError: true }
  );
  if (
    response.status === 503 &&
    response.body?.error === 'speechmatics_unconfigured' &&
    !config.requireVendor
  ) {
    warn('Speechmatics is not configured; live-token failure is expected in local dry-run mode', {
      error: response.body.error,
    });
    return { vendorConfigured: false, expectedUnconfigured: true };
  }
  if (response.status === 402 && response.body?.error === 'blocked' && !config.requireEntitled) {
    warn(
      'User token is not entitled for live STT; set LUMEN_SMOKE_REQUIRE_ENTITLED=1 for launch-gate enforcement',
      response.body
    );
  }
  assert(
    response.status === 200,
    `expected 200, got ${response.status}: ${JSON.stringify(response.body)}`
  );
  assert(response.body?.token && response.body?.wssUrl, 'live token response missing token/wssUrl');
  sessionOpened = sessionId;
  return {
    vendorConfigured: true,
    sessionId,
    region: response.body.region,
    expiresAtMs: response.body.expiresAtMs,
  };
});

await step('stt.live_close', 'Live STT session reservation closes', async () => {
  if (!sessionOpened) return skip('no live session was opened');
  const body = await postJson(
    '/session/close',
    { sessionId: sessionOpened },
    { token: config.userToken }
  );
  sessionOpened = null;
  assert(body?.ok === true, 'expected close acknowledgement');
  return { closed: true };
});

await step('stt.batch_gate', 'Batch transcription proxy gate accepts entitled users', async () => {
  const response = await postJson(
    '/transcribe/batch',
    { meetingId: 'smoke-meeting', durationSeconds: 30, language: 'en', reprocess: false },
    { token: config.userToken, allowError: true }
  );
  if (response.status === 402 && response.body?.error === 'blocked' && !config.requireEntitled) {
    warn(
      'User token is not entitled for batch transcription; set LUMEN_SMOKE_REQUIRE_ENTITLED=1 for launch-gate enforcement',
      response.body
    );
  }
  assert(
    response.status === 200,
    `expected 200, got ${response.status}: ${JSON.stringify(response.body)}`
  );
  const body = response.body;
  assert(body?.ok === true, 'expected token gate success');
  return { mode: body.mode, accuracy: body.accuracy, language: body.language };
});

await step('stt.batch_token', 'Batch token mint is gated correctly', async () => {
  const response = await postJson(
    '/session/batch-token',
    { reprocess: false },
    { token: config.userToken, allowError: true }
  );
  if (
    response.status === 503 &&
    response.body?.error === 'speechmatics_unconfigured' &&
    !config.requireVendor
  ) {
    warn('Speechmatics is not configured; batch-token failure is expected in local dry-run mode', {
      error: response.body.error,
    });
    return { vendorConfigured: false, expectedUnconfigured: true };
  }
  if (response.status === 402 && response.body?.error === 'blocked' && !config.requireEntitled) {
    warn(
      'User token is not entitled for batch token mint; set LUMEN_SMOKE_REQUIRE_ENTITLED=1 for launch-gate enforcement',
      response.body
    );
  }
  assert(
    response.status === 200,
    `expected 200, got ${response.status}: ${JSON.stringify(response.body)}`
  );
  assert(response.body?.token, 'batch token response missing token');
  return {
    vendorConfigured: true,
    region: response.body.region,
    expiresAtMs: response.body.expiresAtMs,
  };
});

await step('ai.recap', 'Recap proxy is metered or fails closed when unconfigured', async () => {
  const response = await postJson(
    '/recap',
    {
      meetingId: 'smoke-meeting',
      messages: [{ role: 'user', content: 'Summarize: Launch smoke test.' }],
    },
    { token: config.userToken, allowError: true }
  );
  return assertAiProxyResponse(response, 'recap');
});

await step('ai.chat', 'Chat proxy is metered or fails closed when unconfigured', async () => {
  const response = await postJson(
    '/chat',
    { meetingId: 'smoke-meeting', messages: [{ role: 'user', content: 'What did we verify?' }] },
    { token: config.userToken, allowError: true }
  );
  return assertAiProxyResponse(response, 'chat');
});

await step('usage.ingest', 'Usage ledger accepts idempotent events', async () => {
  if (!config.mutating) return skip('set LUMEN_SMOKE_MUTATING=1 to exercise usage ingest');
  const clientEventId = randomUUID();
  const event = {
    clientEventId,
    userId: 'ignored-client-user-id',
    kind: 'stt.stream.tick',
    meetingId: 'smoke-meeting',
    billableSeconds: 1,
    estCostUsd: 0,
    createdAt: Date.now(),
  };
  const first = await postJson('/usage/ingest', { events: [event] }, { token: config.userToken });
  const second = await postJson('/usage/ingest', { events: [event] }, { token: config.userToken });
  assert(first?.accepted === 1, 'first usage ingest should accept one event');
  assert(second?.duplicates === 1, 'second usage ingest should deduplicate the event');
  return { first, second };
});

await step(
  'trial.claim',
  'Trial claim path can be smoke-tested with a disposable user',
  async () => {
    if (!config.mutating) return skip('set LUMEN_SMOKE_MUTATING=1 to exercise trial claim');
    if (!config.trialToken)
      return skip('set LUMEN_SMOKE_TRIAL_TOKEN for an unclaimed disposable user');
    const response = await postJson(
      '/trial/claim',
      { deviceFingerprint: `launch-smoke-${Date.now()}` },
      { token: config.trialToken, allowError: true }
    );
    if (
      response.status === 409 &&
      ['already_claimed', 'has_subscription'].includes(response.body?.error)
    ) {
      warn(
        'Trial token is not disposable; claim path returned an expected duplicate/subscriber guard',
        response.body
      );
      return { guarded: true, error: response.body.error };
    }
    assert(
      response.status === 200,
      `expected 200, got ${response.status}: ${JSON.stringify(response.body)}`
    );
    assert(response.body?.ok === true, 'trial claim did not return ok');
    return { ok: true, minutes: response.body.minutes, aiCredits: response.body.aiCredits };
  }
);

if (sessionOpened) {
  await step('stt.live_close_cleanup', 'Cleanup any open smoke-test live session', async () => {
    const body = await postJson(
      '/session/close',
      { sessionId: sessionOpened },
      { token: config.userToken }
    );
    sessionOpened = null;
    assert(body?.ok === true, 'expected close acknowledgement');
    return { closed: true };
  });
}

const finishedAt = new Date();
const failed = results.filter((r) => r.status === 'fail');
const warned = results.filter((r) => r.status === 'warn');
const skipped = results.filter((r) => r.status === 'skip');
const passed = results.filter((r) => r.status === 'pass');
const report = {
  tool: 'lumen-launch-smoke',
  startedAt: startedAt.toISOString(),
  finishedAt: finishedAt.toISOString(),
  durationMs: finishedAt.getTime() - startedAt.getTime(),
  config: {
    apiUrl: config.apiUrl,
    dashboardUrl: config.dashboardUrl,
    landingUrl: config.landingUrl,
    requireEntitled: config.requireEntitled,
    requireVendor: config.requireVendor,
    requirePaddle: config.requirePaddle,
    mutating: config.mutating,
  },
  summary: {
    pass: passed.length,
    warn: warned.length,
    skip: skipped.length,
    fail: failed.length,
  },
  results,
};

await mkdir(config.reportDir, { recursive: true });
const stamp = startedAt.toISOString().replace(/[:.]/g, '-');
const reportPath = path.join(config.reportDir, `launch-smoke-${stamp}.json`);
await writeFile(reportPath, `${JSON.stringify(report, null, 2)}\n`);
await writeFile(path.join(config.reportDir, 'latest.json'), `${JSON.stringify(report, null, 2)}\n`);

console.log('\nLaunch smoke summary');
console.log(`  pass: ${passed.length}`);
console.log(`  warn: ${warned.length}`);
console.log(`  skip: ${skipped.length}`);
console.log(`  fail: ${failed.length}`);
console.log(`  report: ${path.relative(root, reportPath)}`);

if (failed.length > 0) {
  console.error('\nFailing checks:');
  for (const item of failed) console.error(`  - ${item.id}: ${item.error}`);
  process.exitCode = 1;
}

function normalizeUrl(value) {
  return value.replace(/\/+$/, '');
}

function positiveInt(raw, fallback) {
  const parsed = Number.parseInt(raw || '', 10);
  return Number.isFinite(parsed) && parsed > 0 ? parsed : fallback;
}

async function step(id, label, run) {
  const t0 = Date.now();
  try {
    const detail = await run();
    const normalized = detail?.__skip ? { status: 'skip', detail: detail.reason } : null;
    if (normalized) {
      results.push({
        id,
        label,
        status: normalized.status,
        durationMs: Date.now() - t0,
        detail: normalized.detail,
      });
      console.log(`- SKIP ${id}: ${normalized.detail}`);
      return;
    }
    results.push({
      id,
      label,
      status: 'pass',
      durationMs: Date.now() - t0,
      detail: detail ?? null,
    });
    console.log(`- PASS ${id}`);
  } catch (err) {
    const status = err instanceof SmokeWarning ? 'warn' : 'fail';
    results.push({
      id,
      label,
      status,
      durationMs: Date.now() - t0,
      error: err instanceof Error ? err.message : String(err),
      detail: err instanceof SmokeWarning ? err.detail : undefined,
    });
    console.log(
      `- ${status.toUpperCase()} ${id}: ${err instanceof Error ? err.message : String(err)}`
    );
  }
}

function skip(reason) {
  return { __skip: true, reason };
}

function warn(message, detail) {
  throw new SmokeWarning(message, detail);
}

function assert(condition, message) {
  if (!condition) throw new Error(message);
}

async function getJson(urlOrPath, options = {}) {
  const response = await request(urlOrPath, { token: options.token });
  const body = await parseJson(response);
  if (!response.ok)
    throw new Error(`GET ${urlOrPath} returned ${response.status}: ${JSON.stringify(body)}`);
  return body;
}

async function getText(urlOrPath) {
  const response = await request(urlOrPath);
  const body = await response.text();
  if (!response.ok) throw new Error(`GET ${urlOrPath} returned ${response.status}`);
  return body;
}

async function postJson(urlPath, body, options = {}) {
  const response = await request(urlPath, {
    method: 'POST',
    token: options.token,
    headers: { 'content-type': 'application/json' },
    body: JSON.stringify(body),
  });
  const parsed = await parseJson(response);
  if (options.allowError) return { status: response.status, body: parsed };
  if (!response.ok)
    throw new Error(`POST ${urlPath} returned ${response.status}: ${JSON.stringify(parsed)}`);
  return parsed;
}

async function request(urlOrPath, init = {}) {
  const controller = new AbortController();
  const timeout = setTimeout(() => controller.abort(), config.timeoutMs);
  const url = urlOrPath.startsWith('http') ? urlOrPath : `${config.apiUrl}${urlOrPath}`;
  try {
    const headers = { ...(init.headers || {}) };
    if (init.token) headers.authorization = `Bearer ${init.token}`;
    return await fetch(url, { ...init, headers, signal: controller.signal });
  } catch (err) {
    if (err?.name === 'AbortError') throw new Error(`${url} timed out after ${config.timeoutMs}ms`);
    throw err;
  } finally {
    clearTimeout(timeout);
  }
}

async function parseJson(response) {
  const text = await response.text();
  if (!text) return null;
  try {
    return JSON.parse(text);
  } catch {
    return { nonJsonBody: text.slice(0, 200) };
  }
}

function summarizeKeys(body, expectedKeys) {
  const keys = body && typeof body === 'object' ? Object.keys(body) : [];
  assert(keys.length > 0, 'response body is empty');
  return {
    keys,
    expectedPresent: expectedKeys.filter((key) => keys.includes(key)),
  };
}

function assertAiProxyResponse(response, kind) {
  if (
    response.status === 402 &&
    ['blocked'].includes(response.body?.error) &&
    !config.requireEntitled
  ) {
    warn(
      `User token is not entitled for ${kind}; set LUMEN_SMOKE_REQUIRE_ENTITLED=1 for launch-gate enforcement`,
      response.body
    );
  }
  if (
    response.status === 503 &&
    response.body?.error === 'assemblyai_unconfigured' &&
    !config.requireVendor
  ) {
    warn('AssemblyAI is not configured; AI proxy failure is expected in local dry-run mode', {
      kind,
      error: response.body.error,
    });
  }
  assert(
    response.status === 200,
    `expected 200, got ${response.status}: ${JSON.stringify(response.body)}`
  );
  assert(typeof response.body?.content === 'string', `${kind} response missing content`);
  return {
    vendorConfigured: true,
    inTokens: response.body.usage?.inTokens,
    outTokens: response.body.usage?.outTokens,
  };
}

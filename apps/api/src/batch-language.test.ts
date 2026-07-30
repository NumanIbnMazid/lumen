import { defaultRoutingPolicy } from '@lumen/ai-providers';
import type { Subscription } from '@lumen/shared-contracts';
import { describe, expect, it } from 'vitest';
import { type AppDeps, createApp } from './app.js';
import { StaticAuthVerifier } from './auth/verifier.js';
import type { PaddleBillingApi } from './billing/paddle-api.js';
import { generateSignerKeys } from './crypto/signing.js';
import { InMemoryStore } from './db/memory.js';
import type { ApiEnv } from './env.js';
import type { BatchTranscribeRequest, BatchTranscriber } from './providers/batch.js';
import { FakeLanguageDetector } from './providers/language.js';
import { FakeLlmGateway } from './providers/llm.js';
import { FakeSpeechmaticsMinter } from './providers/speechmatics.js';

/**
 * LUM-0158 — what language does the managed batch path actually ASK THE VENDOR FOR?
 *
 * The route resolves an `effectiveLanguage` for routing and attribution, and that value
 * must always be a concrete tag. Sending the same value to the vendor is a different
 * decision, and the wrong one: with no `LUMEN_LANGUAGE_DETECT` detector wired — the
 * shipped default — `resolveEffectiveLanguage` returns the *fallback*, which the desktop
 * fills from `settings.summary_output_language`, i.e. the **recap output language**. A
 * Bengali meeting was therefore submitted as `language: "en"` with no language
 * identification requested, and came back as confident, complete, wrong English.
 *
 * This is a silent-wrong-output failure, which this product treats as worse than a loud
 * one: the user only discovers it after the meeting, and the meeting is unrepeatable.
 *
 * These tests assert on the request the transcriber actually receives, because the
 * response is identical either way — which is why nothing caught this.
 */

const NOW = 1_700_000_000_000;

/** Captures every request handed to the transcriber and returns a minimal transcript. */
class RecordingBatchTranscriber implements BatchTranscriber {
  public readonly requests: BatchTranscribeRequest[] = [];
  async transcribe(req: BatchTranscribeRequest) {
    this.requests.push(req);
    return {
      jobId: `rec-${this.requests.length}`,
      transcript: {
        results: [{ alternatives: [{ content: 'hi', speaker: 'S1', time: 0, end_time: 1 }] }],
      },
    };
  }
  get last(): BatchTranscribeRequest {
    const req = this.requests.at(-1);
    if (!req) throw new Error('the transcriber was never called');
    return req;
  }
}

function env(): ApiEnv {
  return {
    port: 0,
    databaseUrl: null,
    signingPrivateKeyPem: null,
    signingKeyId: 'test',
    snapshotTtlMs: 7 * 86_400_000,
    speechmaticsApiKey: null,
    speechmaticsRegion: 'eu1',
    languageDetectEnabled: false,
    elevenLabsApiKey: null,
    sonioxApiKey: null,
    relayWssBaseUrl: 'ws://127.0.0.1:8787/live-relay',
    assemblyAiApiKey: null,
    paddleWebhookSecret: 'test_paddle_webhook_secret',
    paddleApiKey: 'api_test',
    paddleClientToken: null,
    paddleEnvironment: 'sandbox',
    paddlePriceByRevision: {},
    supabaseJwksUrl: null,
    supabaseJwtIssuer: null,
    corsOrigins: ['http://127.0.0.1:1440'],
    checkoutDefaultUrl: 'http://127.0.0.1:1450/checkout?plan=starter',
  };
}

function proSubscription(userId: string): Subscription {
  return {
    id: `sub_${userId}`,
    userId,
    orgId: null,
    paddleSubscriptionId: 'pad_1',
    paddleCustomerId: 'ctm_test',
    status: 'active',
    planRevisionId: 'rev_pro_1',
    currentPeriodEnd: NOW + 30 * 86_400_000,
    createdAt: NOW,
    canceledAt: null,
  };
}

const fakePaddle = {
  async getTransaction() {
    throw new Error('unused');
  },
  async getSubscriptionDetails() {
    throw new Error('unused');
  },
} as unknown as PaddleBillingApi;

function makeDeps(over: Partial<AppDeps> = {}): AppDeps & { batch: RecordingBatchTranscriber } {
  const store = new InMemoryStore();
  store.seedSubscription(proSubscription('pro_user'));
  const batch = new RecordingBatchTranscriber();
  return {
    env: env(),
    store,
    verifier: new StaticAuthVerifier(
      new Map([['tok-pro', { userId: 'pro_user', isAdmin: false }]])
    ),
    signer: generateSignerKeys(),
    speechmatics: new FakeSpeechmaticsMinter(),
    llm: new FakeLlmGateway(),
    batch,
    paddleBilling: fakePaddle,
    now: () => NOW,
    ...over,
  } as AppDeps & { batch: RecordingBatchTranscriber };
}

async function postBatch(
  deps: AppDeps,
  fields: { language: string; fallbackLanguage: string }
): Promise<Response> {
  const form = new FormData();
  form.set('meetingId', 'm-lang');
  form.set('durationSeconds', '20');
  form.set('language', fields.language);
  form.set('fallbackLanguage', fields.fallbackLanguage);
  form.set('reprocess', 'false');
  form.set('audio', new Blob([new Uint8Array([1, 2, 3])], { type: 'audio/wav' }), 'a.wav');
  return createApp(deps).request('/transcribe/batch', {
    method: 'POST',
    headers: { authorization: 'Bearer tok-pro' },
    body: form,
  });
}

describe('managed batch — the language asked of the vendor', () => {
  it('asks the vendor for `auto` when the user chose auto and nothing detected the language', async () => {
    // The shipped default: transcription_language = "auto",
    // summary_output_language = "en", no LUMEN_LANGUAGE_DETECT detector wired.
    const deps = makeDeps();
    const res = await postBatch(deps, { language: 'auto', fallbackLanguage: 'en' });

    expect(res.status).toBe(200);
    // Pre-fix this was 'en' — the recap language silently became the ASR language.
    expect(deps.batch.last.language).toBe('auto');
    // The fallback is still carried, so the vendor's LID has a default to fall back to.
    expect(deps.batch.last.fallbackLanguage).toBe('en');
  });

  it('does not let a non-English recap language become the transcription language', async () => {
    // The failure mode in reverse: an English meeting whose recap language is Bengali
    // must not be transcribed as Bengali.
    const deps = makeDeps();
    await postBatch(deps, { language: 'auto', fallbackLanguage: 'bn' });
    expect(deps.batch.last.language).toBe('auto');
    expect(deps.batch.last.fallbackLanguage).toBe('bn');
  });

  it('honours a manually pinned language and does not ask for auto', async () => {
    const deps = makeDeps();
    await postBatch(deps, { language: 'bn', fallbackLanguage: 'en' });
    expect(deps.batch.last.language).toBe('bn');
  });

  it('uses a confident detection instead of auto when a detector is wired', async () => {
    // The detector must report something OTHER than the fallback, or the assertion
    // cannot distinguish "used the detection" from "fell back" — both would read `en`.
    const deps = makeDeps({
      languageDetector: new FakeLanguageDetector('bn'),
    } as Partial<AppDeps>);
    await postBatch(deps, { language: 'auto', fallbackLanguage: 'en' });
    // A confident detection is a better answer than `auto`; asking the vendor to
    // re-identify would throw away information we already paid for.
    expect(deps.batch.last.language).toBe('bn');
  });

  it('applies the same rule on the capability-routed path (LUM-0043)', async () => {
    // Two code paths submit the job — the direct one and the SpeechmaticsBatchAdapter.
    // A fix applied to only one of them is the shape of bug this project keeps hitting.
    const deps = makeDeps({ routingPolicy: defaultRoutingPolicy(NOW) } as Partial<AppDeps>);
    const res = await postBatch(deps, { language: 'auto', fallbackLanguage: 'en' });
    expect(res.status).toBe(200);
    expect(deps.batch.last.language).toBe('auto');
  });
});

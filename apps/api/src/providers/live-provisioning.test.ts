import { afterEach, describe, expect, it, vi } from 'vitest';
import { generateSignerKeys, signPayload } from '../crypto/signing.js';
import {
  type LiveProvisionDeps,
  provisionLive,
  signRelayTicket,
  verifyRelayTicket,
} from './live-provisioning.js';
import { FakeSpeechmaticsMinter } from './speechmatics.js';

function deps(): LiveProvisionDeps {
  return {
    speechmatics: new FakeSpeechmaticsMinter(),
    elevenLabsApiKey: null,
    sonioxApiKey: 'soniox-master',
    assemblyAiApiKey: 'assemblyai-master-fixture',
    metaApiKey: 'meta-master-fixture',
    relayWssBaseUrl: 'ws://127.0.0.1:8787/live-relay',
    signingPrivateKey: generateSignerKeys().privateKey,
  };
}

const baseCtx = { region: 'eu1', userId: 'u1', sessionId: 's1' };

describe('provisionLive — authMode dispatch', () => {
  afterEach(() => {
    vi.restoreAllMocks();
  });

  it('temp-token vendor (speechmatics) → direct grant with a token', async () => {
    const g = await provisionLive(deps(), {
      ...baseCtx,
      vendor: 'speechmatics',
      authMode: 'temp-token',
    });
    expect(g.mode).toBe('direct');
    if (g.mode === 'direct') {
      expect(g.vendor).toBe('speechmatics');
      expect(g.token.length).toBeGreaterThan(0);
    }
  });

  it('soniox uses a scoped temporary key for the lowest-latency direct stream', async () => {
    vi.spyOn(globalThis, 'fetch').mockResolvedValue(
      new Response(
        JSON.stringify({
          api_key: 'temp:soniox-single-use',
          expires_at: '2026-07-25T15:00:00.000Z',
        }),
        { status: 201, headers: { 'content-type': 'application/json' } }
      )
    );
    const g = await provisionLive(deps(), {
      ...baseCtx,
      vendor: 'soniox',
      authMode: 'temp-token',
      sonioxEndpointing: {
        enabled: true,
        latencyAdjustmentLevel: 2,
        sensitivity: 0.3,
        maxDelayMs: 1500,
      },
    });
    expect(g.mode).toBe('direct');
    if (g.mode === 'direct') {
      expect(g.vendor).toBe('soniox');
      expect(g.token).toBe('temp:soniox-single-use');
      expect(g.wssUrl).toBe('wss://stt-rt.soniox.com/transcribe-websocket');
    }
    expect(fetch).toHaveBeenCalledWith(
      'https://api.soniox.com/v1/auth/temporary-api-key',
      expect.objectContaining({
        method: 'POST',
        body: JSON.stringify({
          usage_type: 'transcribe_websocket',
          expires_in_seconds: 60,
          client_reference_id: 's1',
          single_use: true,
          max_session_duration_seconds: 3_600,
        }),
      })
    );
  });

  it('elevenlabs temp-token without a key configured → clean error', async () => {
    await expect(
      provisionLive(deps(), { ...baseCtx, vendor: 'elevenlabs', authMode: 'temp-token' })
    ).rejects.toThrow(/elevenlabs_unconfigured/);
  });

  it('elevenlabs mints a single-use direct grant with timestamped finals enabled', async () => {
    vi.spyOn(globalThis, 'fetch').mockResolvedValue(
      new Response(JSON.stringify({ token: 'elevenlabs-single-use' }), {
        status: 200,
        headers: { 'content-type': 'application/json' },
      })
    );
    const g = await provisionLive(
      { ...deps(), elevenLabsApiKey: 'elevenlabs-master' },
      { ...baseCtx, vendor: 'elevenlabs', authMode: 'temp-token' }
    );
    expect(g.mode).toBe('direct');
    if (g.mode === 'direct') {
      expect(g.vendor).toBe('elevenlabs');
      expect(g.token).toBe('elevenlabs-single-use');
      expect(g.wssUrl).toContain('include_timestamps=true');
      expect(g.wssUrl).toContain('commit_strategy=vad&vad_silence_threshold_secs=0.8');
    }
    expect(fetch).toHaveBeenCalledWith(
      'https://api.elevenlabs.io/v1/single-use-token/realtime_scribe',
      expect.objectContaining({
        method: 'POST',
        headers: { 'xi-api-key': 'elevenlabs-master' },
      })
    );
  });

  it('rejects an unknown temp-token vendor instead of silently granting Speechmatics', async () => {
    await expect(
      provisionLive(deps(), { ...baseCtx, vendor: 'phantom-live', authMode: 'temp-token' })
    ).rejects.toThrow('unsupported_live_vendor:phantom-live');
  });

  it('issues relay tickets only for the relay protocol actually implemented', async () => {
    const grant = await provisionLive(deps(), {
      ...baseCtx,
      vendor: 'soniox',
      authMode: 'server-proxy',
    });
    expect(grant).toMatchObject({ mode: 'relay', vendor: 'soniox' });

    await expect(
      provisionLive(deps(), { ...baseCtx, vendor: 'phantom-relay', authMode: 'server-proxy' })
    ).rejects.toThrow('unsupported_live_vendor:phantom-relay');
  });

  it.each(['assemblyai', 'meta'])(
    'issues %s relay grants with immutable mode and language, without exposing keys',
    async (vendor) => {
      const keys = generateSignerKeys();
      const dependencies = { ...deps(), signingPrivateKey: keys.privateKey };
      const fetchSpy = vi.spyOn(globalThis, 'fetch');
      for (const source of ['local', 'vendor'] as const) {
        const grant = await provisionLive(dependencies, {
          ...baseCtx,
          vendor,
          authMode: 'server-proxy',
          speakerIdentitySource: source,
          language: vendor === 'meta' ? ' BN ' : ' EN ',
          sonioxEndpointing: {
            enabled: true,
            latencyAdjustmentLevel: 2,
            sensitivity: 0.3,
            maxDelayMs: 1500,
          },
        });
        expect(grant).toMatchObject({
          mode: 'relay',
          vendor,
          relayWssUrl: dependencies.relayWssBaseUrl,
        });
        if (grant.mode !== 'relay') throw new Error('expected relay grant');
        const claims = verifyRelayTicket(grant.relayTicket, keys.publicKey);
        expect(claims).toMatchObject({
          sub: baseCtx.userId,
          sessionId: baseCtx.sessionId,
          vendor,
          speakerIdentitySource: source,
          language: vendor === 'meta' ? 'bn' : 'en',
          exp: grant.expiresAtMs,
        });
        expect(claims?.sonioxEndpointing).toBeUndefined();
        expect(JSON.stringify(grant)).not.toContain('master-fixture');
        expect(JSON.stringify(claims)).not.toContain('master-fixture');
        expect(grant.expiresAtMs - Date.now()).toBeLessThanOrEqual(30_000);
        expect(grant.expiresAtMs - Date.now()).toBeGreaterThan(20_000);
      }
      expect(fetchSpy).not.toHaveBeenCalled();
    }
  );

  it.each(['assemblyai', 'meta', 'soniox'])(
    'fails before a %s relay grant when the key is missing or blank',
    async (vendor) => {
      for (const key of [null, '', '   ']) {
        const dependencies = {
          ...deps(),
          assemblyAiApiKey: key,
          metaApiKey: key,
          sonioxApiKey: key,
        };
        await expect(
          provisionLive(dependencies, {
            ...baseCtx,
            vendor,
            authMode: 'server-proxy',
          })
        ).rejects.toThrow(`${vendor}_unconfigured`);
      }
    }
  );

  it.each(['assemblyai', 'meta'])(
    'defaults %s to local identity and omits automatic language hints',
    async (vendor) => {
      const keys = generateSignerKeys();
      for (const language of ['', ' auto ', undefined]) {
        const grant = await provisionLive(
          { ...deps(), signingPrivateKey: keys.privateKey },
          {
            ...baseCtx,
            vendor,
            authMode: 'server-proxy',
            language,
          }
        );
        if (grant.mode !== 'relay') throw new Error('expected relay grant');
        const claims = verifyRelayTicket(grant.relayTicket, keys.publicKey);
        expect(claims?.speakerIdentitySource).toBe('local');
        expect(claims).not.toHaveProperty('language');
      }
    }
  );

  it.each([
    ['assemblyai', 'bn'],
    ['assemblyai', 'en-US'],
    ['meta', 'zz'],
    ['meta', 'bn-BD'],
  ])('rejects unsupported %s hint %s before granting', async (vendor, language) => {
    await expect(
      provisionLive(deps(), {
        ...baseCtx,
        vendor,
        authMode: 'server-proxy',
        language,
      })
    ).rejects.toThrow(`${vendor}_unsupported_language`);
  });

  it('issues distinct connection tickets for the same managed session', async () => {
    const keys = generateSignerKeys();
    const dependencies = { ...deps(), signingPrivateKey: keys.privateKey };
    const context = { ...baseCtx, vendor: 'assemblyai', authMode: 'server-proxy' };
    const first = await provisionLive(dependencies, context);
    const second = await provisionLive(dependencies, context);
    if (first.mode !== 'relay' || second.mode !== 'relay') throw new Error('expected relay grants');
    const initial = verifyRelayTicket(first.relayTicket, keys.publicKey);
    const renewed = verifyRelayTicket(second.relayTicket, keys.publicKey);
    expect(initial?.sessionId).toBe(renewed?.sessionId);
    expect(initial?.jti).not.toBe(renewed?.jti);
    expect(first.relayTicket).not.toBe(second.relayTicket);
  });

  it('rejects an invalid auth mode rather than silently minting direct access', async () => {
    await expect(
      provisionLive(deps(), {
        ...baseCtx,
        vendor: 'speechmatics',
        authMode: 'invalid',
      })
    ).rejects.toThrow('unsupported_live_auth_mode');
  });
});

describe('relay ticket', () => {
  const keys = generateSignerKeys();
  const claims = () => ({
    sub: 'u1',
    sessionId: 's1',
    vendor: 'assemblyai',
    jti: 'fixture-connection',
    exp: Date.now() + 30_000,
    speakerIdentitySource: 'vendor',
    language: 'en',
  });
  const signUnknown = (value: unknown) => {
    const payload = Buffer.from(JSON.stringify(value)).toString('base64url');
    const signature = Buffer.from(signPayload(value, keys.privateKey), 'base64').toString(
      'base64url'
    );
    return `${payload}.${signature}`;
  };

  it('signs and verifies round-trip, binds session, expires', () => {
    const keys = generateSignerKeys();
    const claims = {
      sub: 'u1',
      sessionId: 's1',
      vendor: 'soniox',
      jti: 'j1',
      exp: Date.now() + 30_000,
      sonioxEndpointing: {
        enabled: true,
        latencyAdjustmentLevel: 2,
        sensitivity: 0.3,
        maxDelayMs: 1500,
      },
    };
    const ticket = signRelayTicket(claims, keys.privateKey);
    const ok = verifyRelayTicket(ticket, keys.publicKey);
    expect(ok?.sub).toBe('u1');
    expect(ok?.sessionId).toBe('s1');
    expect(ok?.sonioxEndpointing).toMatchObject({ maxDelayMs: 1500 });

    // Tampered payload fails.
    const tampered = `${'x'}${ticket}`;
    expect(verifyRelayTicket(tampered, keys.publicKey)).toBeNull();

    // Wrong key fails.
    expect(verifyRelayTicket(ticket, generateSignerKeys().publicKey)).toBeNull();

    // Expired fails.
    const expired = signRelayTicket({ ...claims, exp: Date.now() - 1 }, keys.privateKey);
    expect(verifyRelayTicket(expired, keys.publicKey)).toBeNull();
  });

  it.each([
    ['missing sub', { sub: undefined }],
    ['empty session', { sessionId: '' }],
    ['numeric jti', { jti: 123 }],
    ['empty jti', { jti: '' }],
    ['whitespace id', { sub: ' user ' }],
    ['long id', { sessionId: 'x'.repeat(257) }],
    ['unknown vendor', { vendor: 'other' }],
    ['invalid mode', { speakerIdentitySource: 'guess' }],
    ['missing new-vendor mode', { speakerIdentitySource: undefined }],
    ['numeric language', { language: 1 }],
    ['unsupported language', { language: 'bn' }],
    ['invalid language case', { language: 'EN' }],
    ['long language', { language: 'x'.repeat(36) }],
    ['unknown field', { credential: 'must-not-be-admitted' }],
    ['fractional expiry', { exp: Date.now() + 0.5 }],
    ['string expiry', { exp: 'later' }],
    ['null expiry', { exp: null }],
    ['negative expiry', { exp: -1 }],
    ['unsafe expiry', { exp: Number.MAX_SAFE_INTEGER + 1 }],
    ['far future expiry', { exp: Date.now() + 60_000 }],
    [
      'wrong vendor settings',
      {
        sonioxEndpointing: {
          enabled: true,
          latencyAdjustmentLevel: 2,
          sensitivity: 0.3,
          maxDelayMs: 1500,
        },
      },
    ],
  ])('rejects correctly signed %s claims', (_name, changes) => {
    expect(verifyRelayTicket(signUnknown({ ...claims(), ...changes }), keys.publicKey)).toBeNull();
  });

  it.each([null, [], 'string', 123])('rejects a signed non-object payload %#', (value) => {
    expect(verifyRelayTicket(signUnknown(value), keys.publicKey)).toBeNull();
  });

  it.each([
    { enabled: true },
    { enabled: true, latencyAdjustmentLevel: 9, sensitivity: 0.3, maxDelayMs: 1500 },
    { enabled: true, latencyAdjustmentLevel: 2, sensitivity: 2, maxDelayMs: 1500 },
    { enabled: true, latencyAdjustmentLevel: 2, sensitivity: 0.3, maxDelayMs: 1 },
    { enabled: true, latencyAdjustmentLevel: 2, sensitivity: 0.3, maxDelayMs: 1500, extra: true },
  ])('rejects malformed signed Soniox endpoint policy %#', (sonioxEndpointing) => {
    expect(
      verifyRelayTicket(
        signUnknown({
          ...claims(),
          vendor: 'soniox',
          sonioxEndpointing,
        }),
        keys.publicKey
      )
    ).toBeNull();
  });

  it('expires at the deadline itself, not one millisecond later', () => {
    const now = Date.now();
    vi.spyOn(Date, 'now').mockReturnValue(now);
    try {
      expect(verifyRelayTicket(signUnknown({ ...claims(), exp: now }), keys.publicKey)).toBeNull();
      expect(
        verifyRelayTicket(signUnknown({ ...claims(), exp: now + 1 }), keys.publicKey)
      ).not.toBeNull();
    } finally {
      vi.restoreAllMocks();
    }
  });

  it('rejects alternate encodings, extra separators and oversized payloads', () => {
    const ticket = signUnknown(claims());
    for (const malformed of [
      '',
      ticket.replace('.', '=.'),
      `${ticket}=`,
      `${ticket}.extra`,
      ticket.replace('.', '.!'),
      'x'.repeat(8_193),
    ]) {
      expect(verifyRelayTicket(malformed, keys.publicKey)).toBeNull();
    }
    const huge = signUnknown({ ...claims(), extra: 'x'.repeat(4_096) });
    expect(verifyRelayTicket(huge, keys.publicKey)).toBeNull();
  });

  it('binds source and language against tampering despite otherwise valid claims', () => {
    const ticket = signUnknown(claims());
    const signature = ticket.split('.')[1];
    for (const altered of [
      { ...claims(), speakerIdentitySource: 'local' },
      { ...claims(), language: 'es' },
    ]) {
      const payload = Buffer.from(JSON.stringify(altered)).toString('base64url');
      expect(verifyRelayTicket(`${payload}.${signature}`, keys.publicKey)).toBeNull();
    }
  });
});

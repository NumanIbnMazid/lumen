import { afterEach, describe, expect, it, vi } from 'vitest';
import { generateSignerKeys } from '../crypto/signing.js';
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
});

describe('relay ticket', () => {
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
});

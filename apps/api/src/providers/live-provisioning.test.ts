import { describe, expect, it } from 'vitest';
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
    relayWssBaseUrl: 'ws://127.0.0.1:8787/live-relay',
    signingPrivateKey: generateSignerKeys().privateKey,
  };
}

const baseCtx = { region: 'eu1', userId: 'u1', sessionId: 's1' };

describe('provisionLive — authMode dispatch', () => {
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

  it('server-proxy vendor (soniox) → relay grant with a ticket, no vendor token', async () => {
    const g = await provisionLive(deps(), {
      ...baseCtx,
      vendor: 'soniox',
      authMode: 'server-proxy',
      sonioxEndpointing: {
        enabled: true,
        latencyAdjustmentLevel: 2,
        sensitivity: 0.3,
        maxDelayMs: 1500,
      },
    });
    expect(g.mode).toBe('relay');
    if (g.mode === 'relay') {
      expect(g.vendor).toBe('soniox');
      expect(g.relayTicket.length).toBeGreaterThan(0);
      expect(g.relayWssUrl).toContain('/live-relay');
      const ticketClaims = JSON.parse(
        Buffer.from(g.relayTicket.split('.')[0] ?? '', 'base64url').toString('utf8')
      ) as { sonioxEndpointing?: { maxDelayMs?: number } };
      expect(ticketClaims.sonioxEndpointing).toMatchObject({ maxDelayMs: 1500 });
      // A relay grant must never carry a vendor token/key.
      expect(JSON.stringify(g)).not.toContain('token"');
    }
  });

  it('elevenlabs temp-token without a key configured → clean error', async () => {
    await expect(
      provisionLive(deps(), { ...baseCtx, vendor: 'elevenlabs', authMode: 'temp-token' })
    ).rejects.toThrow(/elevenlabs_unconfigured/);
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

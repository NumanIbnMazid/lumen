import { generateKeyPairSync } from 'node:crypto';
import { createServer } from 'node:http';
import { createRequire } from 'node:module';
import type { AddressInfo } from 'node:net';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { WebSocket, WebSocketServer } from 'ws';
import { signRelayTicket } from '../providers/live-provisioning.js';
import { attachLiveRelay } from './live-relay.js';

const testEndpoint = vi.hoisted(() => ({ url: '' }));
vi.mock('./meta-upstream.js', async (original) => {
  const actual = await original<typeof import('./meta-upstream.js')>();
  return {
    ...actual,
    openMetaUpstream: (...args: Parameters<typeof actual.openMetaUpstream>) =>
      actual.openMetaUpstream(args[0], args[1], {
        ...args[2],
        connect: () => new WebSocket(testEndpoint.url),
      }),
  };
});

describe('managed Muse relay', () => {
  const cleanup: Array<() => Promise<void>> = [];
  afterEach(async () => {
    for (const close of cleanup.reverse()) await close();
    cleanup.length = 0;
  });

  it('binds signed mode/language to the server handshake and delivers revisions before completion', async () => {
    const vendor = new WebSocketServer({ port: 0, host: '127.0.0.1' });
    await new Promise<void>((resolve) => vendor.once('listening', resolve));
    testEndpoint.url = `ws://127.0.0.1:${(vendor.address() as AddressInfo).port}`;
    cleanup.push(
      () =>
        new Promise((resolve) => {
          for (const client of vendor.clients) client.terminate();
          vendor.close(() => resolve());
        })
    );
    let handshake: Record<string, unknown> | undefined;
    let receivedBytes = 0;
    vendor.on('connection', (socket) => {
      socket.on('message', (raw, binary) => {
        if (binary) {
          receivedBytes += Array.isArray(raw)
            ? Buffer.concat(raw).length
            : raw instanceof ArrayBuffer
              ? raw.byteLength
              : raw.length;
          return;
        }
        const event = JSON.parse(raw.toString());
        if (!handshake) {
          handshake = event;
          socket.send(JSON.stringify({ sessionId: 'synthetic-muse-session' }));
        } else if (event.type === 'endStream') {
          for (const frame of [
            { type: 'speechStart', turnId: 4, audioProcessedMs: 0 },
            { type: 'speechEnd', turnId: 4, audioProcessedMs: 100 },
            {
              type: 'speechComplete',
              turnId: 4,
              audioProcessedMs: 100,
              transcript: 'Synthetic fixture.',
            },
            { type: 'speaker', label: 'A', audioProcessedMs: 100 },
          ])
            socket.send(JSON.stringify(frame));
          socket.close(1000);
        }
      });
    });
    const { privateKey, publicKey } = generateKeyPairSync('ed25519');
    const api = createServer();
    attachLiveRelay(api, {
      sonioxApiKey: null,
      metaApiKey: 'server-only-test-key',
      signingPublicKey: publicKey,
    });
    await new Promise<void>((resolve) => api.listen(0, '127.0.0.1', resolve));
    cleanup.push(() => new Promise((resolve) => api.close(() => resolve())));
    const claims = {
      sub: 'synthetic-user',
      sessionId: 'synthetic-recording',
      vendor: 'meta',
      jti: 'synthetic-once',
      exp: Date.now() + 30000,
      speakerIdentitySource: 'vendor',
      language: 'bn',
    };
    const ticket = signRelayTicket({ ...claims, speakerIdentitySource: 'vendor' }, privateKey);
    const address = `ws://127.0.0.1:${(api.address() as AddressInfo).port}/live-relay?ticket=${ticket}`;
    const desktop = new WebSocket(address);
    cleanup.push(async () => {
      desktop.terminate();
    });
    const frames: Array<Record<string, unknown>> = [];
    await new Promise<void>((resolve, reject) => {
      desktop.on('error', reject);
      desktop.on('message', (raw) => {
        const frame = JSON.parse(raw.toString());
        frames.push(frame);
        if (frame.t === 'ready') {
          desktop.send(Buffer.alloc(3200));
          desktop.send(Buffer.alloc(0));
        }
      });
      desktop.on('close', () => resolve());
    });
    expect(handshake).toMatchObject({
      authorization: { accessToken: 'Bearer server-only-test-key' },
      languageBias: ['Bengali'],
      mode: 'DIARIZATION',
    });
    expect(receivedBytes).toBe(3200);
    expect(frames.map((frame) => frame.t)).toEqual([
      'ready',
      'final',
      'speaker_revision',
      'complete',
    ]);
    expect(frames[1]).toMatchObject({
      sourceTurnId: 'meta:4',
      text: 'Synthetic fixture.',
      speakerSegments: [{ startMs: 0, endMs: 100 }],
    });
    expect(frames[2]).toMatchObject({
      sourceTurnId: 'meta:4',
      segments: [{ startMs: 0, endMs: 100, speaker: 'A' }],
    });
    expect(JSON.stringify(frames)).not.toContain('server-only-test-key');
    const replay = new WebSocket(address);
    const rejection = await new Promise<number>((resolve) => {
      replay.on('unexpected-response', (_request, response) => {
        response.resume();
        replay.terminate();
        resolve(response.statusCode ?? 0);
      });
      replay.on('error', () => {});
    });
    expect(rejection).toBe(401);
  });
});

describe('Soniox relay opening request (LUM-0337 review)', () => {
  it('sends the key in the Authorization header and no protocols list', async () => {
    // ws reads `https.request` each time it opens a wss:// socket, so this sees
    // exactly what the relay sends Soniox. Throwing keeps the test off the
    // network; the relay then reports that the provider could not start.
    const https = createRequire(import.meta.url)('node:https') as typeof import('node:https');
    const opened: Array<{ host?: string; headers?: Record<string, unknown> }> = [];
    const spy = vi.spyOn(https, 'request').mockImplementation((...args: unknown[]) => {
      opened.push(args[0] as { host?: string; headers?: Record<string, unknown> });
      throw new Error('synthetic: no network in this test');
    });
    const { privateKey, publicKey } = generateKeyPairSync('ed25519');
    const api = createServer();
    attachLiveRelay(api, {
      sonioxApiKey: 'server-only-soniox-key',
      signingPublicKey: publicKey,
    });
    await new Promise<void>((resolve) => api.listen(0, '127.0.0.1', resolve));
    try {
      const ticket = signRelayTicket(
        {
          sub: 'synthetic-user',
          sessionId: 'synthetic-recording',
          vendor: 'soniox',
          jti: 'synthetic-soniox-once',
          exp: Date.now() + 20_000,
        },
        privateKey
      );
      const desktop = new WebSocket(
        `ws://127.0.0.1:${(api.address() as AddressInfo).port}/live-relay?ticket=${ticket}`
      );
      const frames: Array<Record<string, unknown>> = [];
      await new Promise<void>((resolve, reject) => {
        desktop.on('error', reject);
        desktop.on('message', (raw) => {
          frames.push(JSON.parse(raw.toString()));
        });
        desktop.on('close', () => resolve());
      });
      expect(opened).toHaveLength(1);
      expect(opened[0]?.host).toBe('stt-rt.soniox.com');
      // Header names match whatever their case, as HTTP reads them.
      const headers = Object.fromEntries(
        Object.entries(opened[0]?.headers ?? {}).map(([name, value]) => [name.toLowerCase(), value])
      );
      expect(headers.authorization).toBe('Bearer server-only-soniox-key');
      expect(headers['sec-websocket-protocol']).toBeUndefined();
      expect(frames).toEqual([
        expect.objectContaining({ t: 'error', code: 'relay:upstream_start_failed' }),
      ]);
    } finally {
      spy.mockRestore();
      await new Promise<void>((resolve) => api.close(() => resolve()));
    }
  });
});

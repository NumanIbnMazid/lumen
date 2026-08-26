import type { SpeechmaticsRegion } from '@lumen/shared-contracts';

/**
 * Mints short-lived Speechmatics realtime tokens. The desktop never sees the
 * master key: it asks `apps/api` for a per-session token (~60s TTL) and opens
 * the WebSocket directly to Speechmatics with it.
 */
export interface SpeechmaticsTokenMinter {
  mintRealtimeToken(opts: {
    region: SpeechmaticsRegion;
    ttlSeconds: number;
  }): Promise<{ token: string; expiresAtMs: number; wssUrl: string }>;
  /** Short-lived batch API key for client-side Speechmatics batch upload. */
  mintBatchToken(opts: {
    region: SpeechmaticsRegion;
    ttlSeconds: number;
  }): Promise<{ token: string; expiresAtMs: number }>;
}

/**
 * Management API `region` field when minting batch temporary keys (`eu`, `usa`, `au`).
 * Distinct from the ASR hostname slug (`eu1`, `us1`, …) used for job submit.
 */
export function batchTempKeyRegion(region: SpeechmaticsRegion): string {
  switch (region) {
    case 'us1':
    case 'us2':
      return 'usa';
    case 'au1':
      return 'au';
    default:
      return 'eu';
  }
}

export function realtimeWssUrl(region: SpeechmaticsRegion): string {
  // Runtime callers can carry persisted values that predate the shared
  // schema. Default first so even a malformed legacy slug cannot interpolate
  // an unreviewed hostname.
  let host: 'global' | 'eu' | 'us' = 'global';
  switch (region) {
    case 'us1':
    case 'us2':
      host = 'us';
      break;
    case 'au1':
      // Realtime SaaS no longer publishes a dedicated Australian hostname.
      // Global routing is the latency-aware fallback for this legacy value.
      host = 'global';
      break;
    case 'eu1':
    case 'eu2':
    case 'uk':
      host = 'eu';
      break;
  }
  return `wss://${host}.rt.speechmatics.com/v2`;
}

/** Deterministic fake for tests/dev. Never contacts the network. */
export class FakeSpeechmaticsMinter implements SpeechmaticsTokenMinter {
  public calls = 0;
  async mintRealtimeToken(opts: {
    region: SpeechmaticsRegion;
    ttlSeconds: number;
  }): Promise<{ token: string; expiresAtMs: number; wssUrl: string }> {
    this.calls += 1;
    return {
      token: `fake-rt-token-${this.calls}`,
      expiresAtMs: Date.now() + opts.ttlSeconds * 1000,
      wssUrl: realtimeWssUrl(opts.region),
    };
  }

  async mintBatchToken(opts: {
    region: SpeechmaticsRegion;
    ttlSeconds: number;
  }): Promise<{
    token: string;
    expiresAtMs: number;
  }> {
    this.calls += 1;
    return {
      token: `fake-batch-token-${this.calls}`,
      expiresAtMs: Date.now() + opts.ttlSeconds * 1000,
    };
  }
}

/**
 * Real implementation: exchanges the master key for a temporary realtime key
 * via the Speechmatics management API. Thin network wrapper (covered by manual
 * integration testing, not unit tests).
 */
export class HttpSpeechmaticsMinter implements SpeechmaticsTokenMinter {
  constructor(private readonly masterKey: string) {}

  async mintRealtimeToken(opts: {
    region: SpeechmaticsRegion;
    ttlSeconds: number;
  }): Promise<{ token: string; expiresAtMs: number; wssUrl: string }> {
    const res = await fetch('https://mp.speechmatics.com/v1/api_keys?type=rt', {
      method: 'POST',
      headers: {
        Authorization: `Bearer ${this.masterKey}`,
        'Content-Type': 'application/json',
      },
      body: JSON.stringify({ ttl: opts.ttlSeconds }),
    });
    if (!res.ok) throw new Error(`speechmatics token mint failed: ${res.status}`);
    const json = (await res.json()) as { key_value: string };
    return {
      token: json.key_value,
      expiresAtMs: Date.now() + opts.ttlSeconds * 1000,
      wssUrl: realtimeWssUrl(opts.region),
    };
  }

  async mintBatchToken(opts: {
    region: SpeechmaticsRegion;
    ttlSeconds: number;
  }): Promise<{
    token: string;
    expiresAtMs: number;
  }> {
    const res = await fetch('https://mp.speechmatics.com/v1/api_keys?type=batch', {
      method: 'POST',
      headers: {
        Authorization: `Bearer ${this.masterKey}`,
        'Content-Type': 'application/json',
      },
      body: JSON.stringify({
        ttl: opts.ttlSeconds,
        region: batchTempKeyRegion(opts.region),
      }),
    });
    if (!res.ok) throw new Error(`speechmatics batch token mint failed: ${res.status}`);
    const json = (await res.json()) as { key_value: string };
    return {
      token: json.key_value,
      expiresAtMs: Date.now() + opts.ttlSeconds * 1000,
    };
  }
}

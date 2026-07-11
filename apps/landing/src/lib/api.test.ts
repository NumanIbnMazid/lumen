import { afterEach, describe, expect, it, vi } from 'vitest';
import { fetchMyExport } from './api.js';

afterEach(() => vi.restoreAllMocks());

describe('fetchMyExport (LUM-0041)', () => {
  it('GETs /me/export with the bearer token and returns the payload', async () => {
    const spy = vi
      .spyOn(globalThis, 'fetch')
      .mockResolvedValue(new Response(JSON.stringify({ userId: 'u1' }), { status: 200 }));
    const data = await fetchMyExport('tok-abc');
    expect(data).toEqual({ userId: 'u1' });
    const [url, init] = spy.mock.calls[0] as [string, RequestInit];
    expect(url).toContain('/me/export');
    expect((init.headers as Record<string, string>).authorization).toBe('Bearer tok-abc');
  });

  it('throws on a non-2xx response', async () => {
    vi.spyOn(globalThis, 'fetch').mockResolvedValue(new Response(null, { status: 500 }));
    await expect(fetchMyExport('tok')).rejects.toThrow('export HTTP 500');
  });
});

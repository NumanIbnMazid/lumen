import { DEFAULT_OBSERVABILITY_CONFIG, MetricsRegistry } from '@lumen/observability-core';
import { describe, expect, it } from 'vitest';
import { InMemoryStore } from '../db/memory.js';
import { ApiCallRecorder } from '../observability/recorder.js';
import { listApiCallLogs, parseApiCallLogQuery } from './api-call-logs.js';

describe('parseApiCallLogQuery', () => {
  it('parses provider filter', () => {
    const q = parseApiCallLogQuery({
      provider: 'speechmatics',
      fromMs: null,
      toMs: null,
      limit: null,
      offset: null,
    });
    expect(q.provider).toBe('speechmatics');
  });

  it.each(['soniox', 'elevenlabs'])('parses routed provider filter %s', (provider) => {
    const q = parseApiCallLogQuery({
      provider,
      fromMs: null,
      toMs: null,
      limit: null,
      offset: null,
    });
    expect(q.provider).toBe(provider);
  });

  it.each(['Speechmatics', 'x', 'not a vendor'])(
    'rejects malformed provider filter %s instead of silently removing it',
    (provider) => {
      expect(() =>
        parseApiCallLogQuery({
          provider,
          fromMs: null,
          toMs: null,
          limit: null,
          offset: null,
        })
      ).toThrow('invalid_query');
    }
  );

  it('rejects a negative limit (Count is nonnegative) rather than passing it through', () => {
    // A negative limit reaching SQLite would mean LIMIT -1 == unbounded; the
    // schema must reject it at the door.
    expect(() =>
      parseApiCallLogQuery({ fromMs: null, toMs: null, limit: -5, offset: null })
    ).toThrow();
    expect(() =>
      parseApiCallLogQuery({ fromMs: null, toMs: null, limit: null, offset: -1 })
    ).toThrow();
  });
});

describe('listApiCallLogs', () => {
  it('returns persisted api call rows', async () => {
    const store = new InMemoryStore();
    const metrics = new MetricsRegistry();
    const recorder = new ApiCallRecorder({ store, metrics });
    await recorder.record({
      provider: 'speechmatics',
      operation: 'speechmatics.session_token',
      status: 'ok',
      httpStatus: 200,
      durationMs: 42,
      channel: 'rt_enhanced',
      userId: '26e3d5a9-a9ef-4705-9f32-4b50033fd71d',
      userEmail: 'test@example.com',
      metadata: { accuracy: 'enhanced' },
    });
    const res = await listApiCallLogs(store, { provider: 'speechmatics', limit: 10, offset: 0 });
    expect(res.total).toBe(1);
    expect(res.entries[0]?.channel).toBe('rt_enhanced');
  });

  it('clamps an over-large limit to maxListLimit (the sole guard vs. an unbounded admin query)', async () => {
    // `Count` has no upper bound, so parseApiCallLogQuery accepts a huge limit;
    // listApiCallLogs' Math.min is what actually caps the page size.
    const store = new InMemoryStore();
    const res = await listApiCallLogs(store, { limit: 10_000_000, offset: 0 });
    expect(res.limit).toBe(DEFAULT_OBSERVABILITY_CONFIG.maxListLimit);
  });

  it('applies the default limit when none is provided', async () => {
    const store = new InMemoryStore();
    const res = await listApiCallLogs(store, { offset: 0 });
    expect(res.limit).toBe(DEFAULT_OBSERVABILITY_CONFIG.defaultListLimit);
  });
});

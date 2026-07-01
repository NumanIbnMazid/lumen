import { MetricsRegistry } from '@lumen/observability-core';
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
});

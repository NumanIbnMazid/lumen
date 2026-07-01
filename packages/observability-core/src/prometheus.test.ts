import { describe, expect, it } from 'vitest';
import { API_CALLS_TOTAL, MetricsRegistry } from './prometheus.js';
import { redactMetadata } from './redact.js';

describe('redactMetadata', () => {
  it('redacts sensitive keys', () => {
    const out = redactMetadata({ apiKey: 'secret', region: 'eu1' });
    expect(out.apiKey).toBe('[redacted]');
    expect(out.region).toBe('eu1');
  });
});

describe('MetricsRegistry', () => {
  it('renders prometheus counters', () => {
    const reg = new MetricsRegistry();
    reg.incCounter(API_CALLS_TOTAL, 'calls', {
      provider: 'speechmatics',
      operation: 'speechmatics.session_token',
      status: 'ok',
    });
    const text = reg.renderPrometheus();
    expect(text).toContain('lumen_api_calls_total');
    expect(text).toContain('speechmatics');
  });
});

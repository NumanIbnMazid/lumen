import { describe, expect, it } from 'vitest';
import { type AccessLogEntry, formatAccessLog } from './access-log.js';

describe('formatAccessLog', () => {
  it('emits a stable single-line tagged JSON record', () => {
    const entry: AccessLogEntry = {
      requestId: 'req-1',
      method: 'GET',
      path: '/healthz',
      status: 200,
      durationMs: 4,
    };
    const line = formatAccessLog(entry);
    expect(line).not.toContain('\n');
    expect(JSON.parse(line)).toEqual({ t: 'api.access', ...entry });
  });
});

import { describe, expect, it } from 'vitest';
import { formatEventLog } from './event-log.js';

describe('formatEventLog (LUM-0060)', () => {
  it('emits a stable tagged line with the correlation id and flattened fields', () => {
    const line = formatEventLog({
      event: 'usage.ingested',
      requestId: 'req_1',
      userId: 'u1',
      fields: { accepted: 3, duplicates: 1 },
    });
    expect(JSON.parse(line)).toEqual({
      t: 'api.event',
      event: 'usage.ingested',
      requestId: 'req_1',
      userId: 'u1',
      accepted: 3,
      duplicates: 1,
    });
  });

  it('works with no extra fields', () => {
    expect(
      JSON.parse(formatEventLog({ event: 'session.close', requestId: 'r', userId: 'u' }))
    ).toEqual({ t: 'api.event', event: 'session.close', requestId: 'r', userId: 'u' });
  });
});

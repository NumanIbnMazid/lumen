import { describe, expect, it } from 'vitest';
import { apiLogsQueryString } from './admin-api.js';

describe('apiLogsQueryString', () => {
  it.each(['soniox', 'elevenlabs'])('keeps routed provider %s in the request', (provider) => {
    expect(apiLogsQueryString({ provider })).toBe(`provider=${provider}`);
  });

  it('serializes the complete API-log filter set', () => {
    const query = new URLSearchParams(
      apiLogsQueryString({
        userEmail: 'operator@example.com',
        provider: 'elevenlabs',
        operation: 'speechmatics.session_token',
        status: 'ok',
        meetingId: 'meeting-1',
        fromMs: 10,
        toMs: 20,
        limit: 50,
        offset: 100,
      })
    );

    expect(Object.fromEntries(query)).toEqual({
      userEmail: 'operator@example.com',
      provider: 'elevenlabs',
      operation: 'speechmatics.session_token',
      status: 'ok',
      meetingId: 'meeting-1',
      from: '10',
      to: '20',
      limit: '50',
      offset: '100',
    });
  });
});

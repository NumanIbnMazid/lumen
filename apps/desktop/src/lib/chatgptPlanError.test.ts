import { describe, expect, it } from 'vitest';
import { describeUnknownError } from './userFacingError.js';

describe('ChatGPT plan recovery', () => {
  it.each([
    'AUTH',
    'INVALID',
    'STORAGE',
    'CONSENT',
    'POLICY',
    'USAGE',
    'UNAVAILABLE',
    'MODEL',
    'CAPABILITY',
    'CATALOG',
    'TRANSPORT',
    'RESPONSE',
    'LIMIT',
    'INPUT',
    'TIMEOUT',
    'CANCELLED',
    'BUSY',
    'BROWSER',
    'MANAGED',
  ])('keeps %s actionable without exposing raw account data', (code) => {
    const error = describeUnknownError(
      `CHATGPT_PLAN_${code}: synthetic-private-account@example.test bearer-synthetic-secret`,
      { command: 'generate_summary' }
    );
    expect(error.code).toBe(`AI_PLAN_${code}`);
    expect(error.action).toBe('Generate recap');
    expect(error.userMessage.length).toBeGreaterThan(20);
    expect(JSON.stringify(error)).not.toContain('synthetic-private-account');
    expect(JSON.stringify(error)).not.toContain('bearer-synthetic-secret');
  });
  it('keeps an unknown plan category safe', () => {
    const error = describeUnknownError('CHATGPT_PLAN_FUTURE: private detail');
    expect(error.code).toBe('AI_PLAN_CONNECTION');
    expect(error.copyReportText).not.toContain('private detail');
  });
});

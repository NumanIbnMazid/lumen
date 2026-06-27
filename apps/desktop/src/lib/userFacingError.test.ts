import { describe, expect, it } from 'vitest';
import {
  describeQuotaBlockedError,
  describeUnknownError,
  parseQuotaBlockedReason,
} from './userFacingError.js';

describe('parseQuotaBlockedReason', () => {
  it('extracts reason from quota_blocked backend strings', () => {
    expect(
      parseQuotaBlockedReason('quota_blocked: {"error":"blocked","reason":"subscription_inactive"}')
    ).toBe('subscription_inactive');
  });
});

describe('describeQuotaBlockedError', () => {
  it('maps subscription_inactive to plan copy', () => {
    const described = describeQuotaBlockedError(
      'quota_blocked: {"error":"blocked","reason":"subscription_inactive"}'
    );
    expect(described?.code).toBe('PLAN_LIMIT');
    expect(described?.userMessage).toContain('lumen.app');
  });
});

describe('describeUnknownError', () => {
  it('routes quota_blocked through plan messaging', () => {
    const described = describeUnknownError(
      'quota_blocked: {"error":"blocked","reason":"minutes_exhausted"}'
    );
    expect(described.code).toBe('PLAN_LIMIT');
    expect(described.userMessage).toContain('minutes');
  });

  it('maps missing AssemblyAI server config to actionable cloud AI copy', () => {
    const described = describeUnknownError('recap http 503: {"error":"assemblyai_unconfigured"}');
    expect(described.title).toBe('Cloud AI unavailable');
    expect(described.userMessage).toContain('LUMEN_ASSEMBLYAI_API_KEY');
  });
});

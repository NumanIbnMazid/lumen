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
});

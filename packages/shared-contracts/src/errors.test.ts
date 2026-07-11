import { describe, expect, it } from 'vitest';
import {
  ERROR_CODES,
  ERROR_CODE_PREFIX_BY_CATEGORY,
  LumenErrorCode,
  SafeError,
  describeError,
  isKnownErrorCode,
  toSafeError,
} from './errors.js';

describe('error taxonomy (LUM-0060)', () => {
  it('every registered code parses as a stable code and has a non-empty safe message', () => {
    for (const code of ERROR_CODES) {
      expect(LumenErrorCode.safeParse(code).success).toBe(true);
      const d = describeError(code);
      expect(d).toBeDefined();
      expect(d?.userMessage.trim().length ?? 0).toBeGreaterThan(0);
    }
  });

  it('each code prefix matches its category (the log join namespace is consistent)', () => {
    for (const code of ERROR_CODES) {
      const d = describeError(code);
      if (!d) throw new Error(`missing descriptor for ${code}`);
      expect(code.startsWith(`${ERROR_CODE_PREFIX_BY_CATEGORY[d.category]}-`)).toBe(true);
    }
  });

  it('codes are unique — no accidental duplicate registry rows', () => {
    expect(new Set(ERROR_CODES).size).toBe(ERROR_CODES.length);
  });

  it('isKnownErrorCode gates known vs unknown', () => {
    expect(isKnownErrorCode('SYNC-001')).toBe(true);
    expect(isKnownErrorCode('SYNC-999')).toBe(false);
    expect(isKnownErrorCode('not-a-code')).toBe(false);
  });

  it('toSafeError builds the safe envelope from the registry and threads the correlation id', () => {
    const safe = toSafeError('VENDOR-001', { correlationId: 'req_abc123' });
    expect(SafeError.safeParse(safe).success).toBe(true);
    expect(safe).toMatchObject({
      code: 'VENDOR-001',
      category: 'vendor',
      action: 'retry',
      retryable: true,
      correlationId: 'req_abc123',
    });
    // No free-text detail field can ride along — the shape is closed.
    expect(Object.keys(safe).sort()).toEqual(
      ['action', 'category', 'code', 'correlationId', 'retryable', 'userMessage'].sort()
    );
  });

  it('omits correlationId when none is provided (never emits an empty join key)', () => {
    const safe = toSafeError('NET-001');
    expect('correlationId' in safe).toBe(false);
    expect(SafeError.safeParse(safe).success).toBe(true);
  });

  it('falls back to INTERNAL-001 for an unknown code so no un-vetted message can leak', () => {
    const safe = toSafeError('TOTALLY-MADE-UP');
    expect(safe.code).toBe('INTERNAL-001');
    expect(safe.category).toBe('internal');
    expect(safe.action).toBe('report');
  });

  it('accepts a safe userMessage override without changing the code semantics', () => {
    const safe = toSafeError('SYNC-002', { userMessage: 'Retrying your changes…' });
    expect(safe.userMessage).toBe('Retrying your changes…');
    expect(safe.code).toBe('SYNC-002');
    expect(safe.retryable).toBe(true);
  });
});

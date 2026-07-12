import { SafeError } from '@lumen/shared-contracts';
import { describe, expect, it } from 'vitest';
import { httpStatusForErrorCode, safeErrorResponse } from './safe-error.js';

describe('safe-error HTTP mapping (LUM-0060)', () => {
  it('maps codes to the right status (per-code overrides + category defaults)', () => {
    expect(httpStatusForErrorCode('AUTH-001')).toBe(401); // expired session
    expect(httpStatusForErrorCode('AUTH-002')).toBe(403); // entitled? no → forbidden
    expect(httpStatusForErrorCode('AUTH-003')).toBe(403); // suspended
    expect(httpStatusForErrorCode('SYNC-001')).toBe(409); // conflict
    expect(httpStatusForErrorCode('VENDOR-002')).toBe(429); // rate-limited
    expect(httpStatusForErrorCode('VENDOR-001')).toBe(503); // upstream down
    expect(httpStatusForErrorCode('STORAGE-003')).toBe(507); // out of space
    expect(httpStatusForErrorCode('INTERNAL-001')).toBe(500);
  });

  it('falls back to the category default for a code with no override', () => {
    expect(httpStatusForErrorCode('NET-001')).toBe(503); // network category
    expect(httpStatusForErrorCode('STORAGE-001')).toBe(500); // storage category
  });

  it('treats an unknown code as an internal 500', () => {
    expect(httpStatusForErrorCode('NOPE-999')).toBe(500);
  });

  it('builds a {status, body} with a valid safe envelope + correlation id', () => {
    const { status, body } = safeErrorResponse('AUTH-001', 'req_xyz');
    expect(status).toBe(401);
    expect(body.error).toBe('auth');
    expect(SafeError.safeParse(body.safe).success).toBe(true);
    expect(body.safe).toMatchObject({ code: 'AUTH-001', correlationId: 'req_xyz' });
  });

  it('routes an unknown code through INTERNAL-001 (status + envelope stay consistent)', () => {
    const { status, body } = safeErrorResponse('MADE-UP');
    expect(status).toBe(500);
    expect(body.error).toBe('internal');
    expect(body.safe.code).toBe('INTERNAL-001');
    expect('correlationId' in body.safe).toBe(false); // none supplied → omitted
  });

  it('passes a safe userMessage override through to the envelope', () => {
    const { body } = safeErrorResponse('SYNC-002', 'req_1', { userMessage: 'Retrying…' });
    expect(body.safe.userMessage).toBe('Retrying…');
    expect(body.safe.code).toBe('SYNC-002');
  });
});

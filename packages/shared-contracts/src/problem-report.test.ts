import { describe, expect, it } from 'vitest';
import { toSafeError } from './errors.js';
import { ProblemReport, buildProblemReport } from './problem-report.js';

const baseInput = {
  surface: 'desktop' as const,
  appVersion: '2.1.0',
  platform: 'macOS 15.5',
  createdAt: 1_700_000_000_000,
};

describe('problem report (LUM-0060)', () => {
  it('builds a valid, allowlisted report from a SafeError', () => {
    const report = buildProblemReport({
      error: toSafeError('SYNC-002', { correlationId: 'req_abc' }),
      ...baseInput,
    });
    expect(report).not.toBeNull();
    expect(ProblemReport.safeParse(report).success).toBe(true);
    expect(report).toMatchObject({
      correlationId: 'req_abc',
      code: 'SYNC-002',
      category: 'sync',
      surface: 'desktop',
      appVersion: '2.1.0',
    });
  });

  it('returns null when there is no correlation id to join a report to', () => {
    expect(buildProblemReport({ error: toSafeError('SYNC-002'), ...baseInput })).toBeNull();
  });

  it('drops any stray/PII field on the inputs (allowlist by construction)', () => {
    const dirtyError = {
      ...toSafeError('VENDOR-001', { correlationId: 'req_x' }),
      // A malicious/careless caller sneaks extra data onto the error object.
      transcript: 'the secret meeting transcript',
      email: 'user@example.com',
    } as ReturnType<typeof toSafeError>;
    const report = buildProblemReport({ error: dirtyError, ...baseInput });
    const serialized = JSON.stringify(report);
    expect(serialized).not.toContain('secret meeting');
    expect(serialized).not.toContain('example.com');
    // Only the declared keys survive.
    expect(Object.keys(report ?? {}).sort()).toEqual(
      ['appVersion', 'category', 'code', 'correlationId', 'createdAt', 'platform', 'surface'].sort()
    );
  });

  it('keeps a trimmed user note but caps its length (no transcript smuggling)', () => {
    const ok = buildProblemReport({
      error: toSafeError('INTERNAL-001', { correlationId: 'req_n' }),
      ...baseInput,
      userNote: '  it broke when I clicked save  ',
    });
    expect(ok?.userNote).toBe('it broke when I clicked save');

    const tooLong = () =>
      buildProblemReport({
        error: toSafeError('INTERNAL-001', { correlationId: 'req_n' }),
        ...baseInput,
        userNote: 'x'.repeat(1001),
      });
    expect(tooLong).toThrow(); // strict schema rejects an over-cap note
  });

  it('omits an empty/whitespace user note rather than emitting a blank field', () => {
    const report = buildProblemReport({
      error: toSafeError('INTERNAL-001', { correlationId: 'req_n' }),
      ...baseInput,
      userNote: '   ',
    });
    expect(report && 'userNote' in report).toBe(false);
  });
});

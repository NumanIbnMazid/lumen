import { describe, expect, it, vi } from 'vitest';
import {
  buildLandingReport,
  renderErrorToView,
  safeErrorTitle,
  submitProblemReport,
} from './error-view.js';

describe('error-view (LUM-0060)', () => {
  it('maps a render crash to the internal taxonomy code, never leaking the raw error', () => {
    const secret = new Error('DB dsn postgres://user:pw@host leaked in stack');
    const view = renderErrorToView(secret, 'land_boundary_1');
    expect(view.code).toBe('INTERNAL-002');
    expect(view.category).toBe('internal');
    expect(view.action).toBe('report');
    expect(view.correlationId).toBe('land_boundary_1');
    const shown = `${view.title} ${view.userMessage}`;
    expect(shown).not.toContain('postgres://');
    expect(shown).not.toContain('leaked');
  });

  it('omits correlationId when the boundary provides none', () => {
    const view = renderErrorToView(new Error('x'));
    expect('correlationId' in view).toBe(false);
  });

  it('titles each category and falls back generically', () => {
    expect(safeErrorTitle('network')).toBe('Connection problem');
    expect(safeErrorTitle('internal')).toBe('Something went wrong');
    expect(safeErrorTitle('nonsense')).toBe('Something went wrong');
  });

  it('builds a landing-pinned report from the crash view', () => {
    const view = renderErrorToView(new Error('x'), 'land_r1');
    const report = buildLandingReport(view, { platform: 'Win32', now: 1_700_000_000_000 });
    expect(report).toMatchObject({
      surface: 'landing',
      code: 'INTERNAL-002',
      correlationId: 'land_r1',
    });
  });

  it('returns null when the crash view carries no correlation id', () => {
    expect(
      buildLandingReport(renderErrorToView(new Error('x')), { platform: 'x', now: 1 })
    ).toBeNull();
  });

  it('submitProblemReport posts to /report and resolves ok on 2xx', async () => {
    const fetchImpl = vi.fn(async () => new Response(null, { status: 202 }));
    const report = buildLandingReport(renderErrorToView(new Error('x'), 'land_ok'), {
      platform: 'x',
      now: 1,
    });
    if (!report) throw new Error('expected a report');
    const result = await submitProblemReport(report, { apiBase: 'http://api.test', fetchImpl });
    expect(result).toEqual({ ok: true, correlationId: 'land_ok' });
    expect(fetchImpl).toHaveBeenCalledWith(
      'http://api.test/report',
      expect.objectContaining({ method: 'POST' })
    );
  });

  it('submitProblemReport never throws — a network failure returns ok:false', async () => {
    const report = buildLandingReport(renderErrorToView(new Error('x'), 'land_fail'), {
      platform: 'x',
      now: 1,
    });
    if (!report) throw new Error('expected a report');
    await expect(
      submitProblemReport(report, {
        apiBase: 'http://api.test',
        fetchImpl: vi.fn(async () => {
          throw new Error('offline');
        }),
      })
    ).resolves.toEqual({ ok: false });
  });
});

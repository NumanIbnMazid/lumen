import { describe, expect, it, vi } from 'vitest';
import {
  buildDashboardReport,
  renderErrorToView,
  safeErrorTitle,
  submitProblemReport,
} from './error-view.js';

describe('error-view (LUM-0060)', () => {
  it('maps a render crash to the internal taxonomy code, never leaking the raw error', () => {
    const secret = new Error('DB dsn postgres://user:pw@host leaked in stack');
    const view = renderErrorToView(secret, 'req_boundary_1');
    expect(view.code).toBe('INTERNAL-002');
    expect(view.category).toBe('internal');
    expect(view.action).toBe('report');
    expect(view.correlationId).toBe('req_boundary_1');
    // The thrown message must not survive into anything shown to the user.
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

  it('builds a dashboard-pinned report from the crash view', () => {
    const view = renderErrorToView(new Error('x'), 'req_r1');
    const report = buildDashboardReport(view, {
      platform: 'macOS',
      now: 1_700_000_000_000,
      userNote: 'clicked save',
    });
    expect(report).toMatchObject({
      surface: 'dashboard',
      code: 'INTERNAL-002',
      correlationId: 'req_r1',
      userNote: 'clicked save',
    });
  });

  it('returns null when the crash view carries no correlation id', () => {
    const view = renderErrorToView(new Error('x')); // no id
    expect(buildDashboardReport(view, { platform: 'macOS', now: 1 })).toBeNull();
  });

  it('submitProblemReport resolves ok on a 2xx and posts to /report', async () => {
    const fetchImpl = vi.fn(async () => new Response(null, { status: 202 }));
    const report = buildDashboardReport(renderErrorToView(new Error('x'), 'req_ok'), {
      platform: 'macOS',
      now: 1,
    });
    if (!report) throw new Error('expected a report');
    const result = await submitProblemReport(report, { apiBase: 'http://api.test', fetchImpl });
    expect(result).toEqual({ ok: true, correlationId: 'req_ok' });
    expect(fetchImpl).toHaveBeenCalledWith(
      'http://api.test/report',
      expect.objectContaining({ method: 'POST' })
    );
  });

  it('submitProblemReport never throws — a network failure returns ok:false', async () => {
    const fetchImpl = vi.fn(async () => {
      throw new Error('offline');
    });
    const report = buildDashboardReport(renderErrorToView(new Error('x'), 'req_fail'), {
      platform: 'macOS',
      now: 1,
    });
    if (!report) throw new Error('expected a report');
    await expect(
      submitProblemReport(report, { apiBase: 'http://api.test', fetchImpl })
    ).resolves.toEqual({ ok: false });
  });
});

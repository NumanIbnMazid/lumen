import { describe, expect, it } from 'vitest';
import { renderErrorToView, safeErrorTitle } from './error-view.js';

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
});

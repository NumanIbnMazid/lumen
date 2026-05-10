import { beforeEach, describe, expect, it } from 'vitest';

import {
  clearClientErrorBuffer,
  getRecentClientErrors,
  recordClientError,
} from './clientErrorBuffer.js';

describe('clientErrorBuffer', () => {
  beforeEach(() => {
    clearClientErrorBuffer();
  });

  it('shows placeholder when empty', () => {
    expect(getRecentClientErrors()).toContain('no recent UI errors');
  });

  it('records lines with ISO timestamps', () => {
    recordClientError('something failed');
    const text = getRecentClientErrors();
    expect(text).toMatch(/\[\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}\.\d{3}Z\]/);
    expect(text).toContain('something failed');
  });

  it('retains at most 40 entries (drops oldest)', () => {
    for (let i = 0; i < 45; i++) {
      recordClientError(`entry-${i}`);
    }
    const text = getRecentClientErrors();
    const payloads = text.split('\n').map((line) => line.replace(/^\[[^\]]+\]\s*/, ''));
    expect(payloads).toHaveLength(40);
    expect(payloads[0]).toBe('entry-5');
    expect(payloads[39]).toBe('entry-44');
    expect(payloads).not.toContain('entry-4');
  });

  it('clear resets buffer', () => {
    recordClientError('a');
    clearClientErrorBuffer();
    expect(getRecentClientErrors()).toContain('no recent UI errors');
  });
});

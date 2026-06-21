import { describe, expect, it, vi } from 'vitest';
import { invokeErrorMessage, withMinDuration } from './planRefreshStatus.js';

describe('invokeErrorMessage', () => {
  it('returns Tauri string rejections', () => {
    expect(invokeErrorMessage('entitlement signature invalid')).toBe(
      'entitlement signature invalid'
    );
  });

  it('falls back when the error is empty', () => {
    expect(invokeErrorMessage('')).toContain('Could not refresh');
  });
});

describe('withMinDuration', () => {
  it('waits until the minimum elapsed time', async () => {
    vi.useFakeTimers();
    const work = vi.fn(async () => {
      await Promise.resolve();
    });
    const promise = withMinDuration(500, work);
    await vi.runAllTimersAsync();
    await promise;
    expect(work).toHaveBeenCalledOnce();
    vi.useRealTimers();
  });
});

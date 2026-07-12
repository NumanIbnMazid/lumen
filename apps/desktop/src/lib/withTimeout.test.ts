import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

import { TimeoutError, withTimeout } from './withTimeout.js';

describe('withTimeout', () => {
  beforeEach(() => vi.useFakeTimers());
  afterEach(() => vi.useRealTimers());

  it('resolves with the value when the promise settles before the timeout', async () => {
    const p = withTimeout(Promise.resolve('ok'), 1000, 'Task');
    await expect(p).resolves.toBe('ok');
  });

  it('rejects with TimeoutError when the promise does not settle in time', async () => {
    // A promise that never settles → the timeout must fire.
    const p = withTimeout(new Promise<never>(() => {}), 5000, 'Sync');
    const assertion = expect(p).rejects.toBeInstanceOf(TimeoutError);
    await vi.advanceTimersByTimeAsync(5000);
    await assertion;
  });

  it('propagates the underlying rejection (not a timeout) when it fails fast', async () => {
    const p = withTimeout(Promise.reject(new Error('boom')), 5000, 'Task');
    await expect(p).rejects.toThrow('boom');
  });

  it('does not reject after the underlying promise already resolved', async () => {
    const p = withTimeout(Promise.resolve(42), 1000, 'Task');
    await expect(p).resolves.toBe(42);
    // Advancing past the timeout must not turn a resolved value into a rejection.
    await vi.advanceTimersByTimeAsync(2000);
    await expect(p).resolves.toBe(42);
  });
});

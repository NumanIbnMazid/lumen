import { describe, expect, it, vi } from 'vitest';
import { makePartialCoalescer } from './transcriptPartialCoalescer.js';

/** Drive `scheduler` flushes by hand. Returns the captured callback so tests can flush at will. */
function stepScheduler() {
  let pending: (() => void) | null = null;
  let nextHandle = 1;
  const scheduler = (cb: () => void) => {
    pending = cb;
    return nextHandle++;
  };
  const canceler = (_handle: number) => {
    pending = null;
  };
  return {
    scheduler,
    canceler,
    tick: () => {
      const cb = pending;
      pending = null;
      cb?.();
    },
    pending: () => pending !== null,
  };
}

describe('makePartialCoalescer', () => {
  it('applies a single enqueued payload on the next scheduled tick', () => {
    const apply = vi.fn();
    const sched = stepScheduler();
    const coalescer = makePartialCoalescer<string>({
      apply,
      scheduler: sched.scheduler,
      canceler: sched.canceler,
    });

    coalescer.enqueue('hello');
    expect(apply).not.toHaveBeenCalled();

    sched.tick();
    expect(apply).toHaveBeenCalledTimes(1);
    expect(apply).toHaveBeenCalledWith('hello');
  });

  it('coalesces a burst of payloads into a single latest-wins apply', () => {
    const apply = vi.fn();
    const sched = stepScheduler();
    const coalescer = makePartialCoalescer<string>({
      apply,
      scheduler: sched.scheduler,
      canceler: sched.canceler,
    });

    coalescer.enqueue('hel');
    coalescer.enqueue('hell');
    coalescer.enqueue('hello');
    coalescer.enqueue('hello wo');
    coalescer.enqueue('hello world');
    expect(apply).not.toHaveBeenCalled();
    expect(sched.pending()).toBe(true);

    sched.tick();
    expect(apply).toHaveBeenCalledTimes(1);
    expect(apply).toHaveBeenCalledWith('hello world');
  });

  it('after a flush, the next enqueue schedules a fresh frame', () => {
    const apply = vi.fn();
    const sched = stepScheduler();
    const coalescer = makePartialCoalescer<number>({
      apply,
      scheduler: sched.scheduler,
      canceler: sched.canceler,
    });

    coalescer.enqueue(1);
    sched.tick();
    expect(apply).toHaveBeenLastCalledWith(1);

    coalescer.enqueue(2);
    expect(sched.pending()).toBe(true);
    sched.tick();
    expect(apply).toHaveBeenLastCalledWith(2);
    expect(apply).toHaveBeenCalledTimes(2);
  });

  it('does not schedule extra frames while one is already pending', () => {
    const apply = vi.fn();
    const sched = vi.fn((cb: () => void) => {
      void cb;
      return 1;
    });
    const cancel = vi.fn();
    const coalescer = makePartialCoalescer<number>({
      apply,
      scheduler: sched,
      canceler: cancel,
    });

    coalescer.enqueue(1);
    coalescer.enqueue(2);
    coalescer.enqueue(3);

    expect(sched).toHaveBeenCalledTimes(1);
    expect(apply).not.toHaveBeenCalled();
  });

  it('cancel() drops the pending payload and prevents the next flush', () => {
    const apply = vi.fn();
    const sched = stepScheduler();
    const coalescer = makePartialCoalescer<string>({
      apply,
      scheduler: sched.scheduler,
      canceler: sched.canceler,
    });

    coalescer.enqueue('first');
    coalescer.cancel();
    sched.tick();
    expect(apply).not.toHaveBeenCalled();

    coalescer.enqueue('second');
    sched.tick();
    expect(apply).toHaveBeenCalledTimes(1);
    expect(apply).toHaveBeenCalledWith('second');
  });

  it('flushNow() applies the pending payload synchronously and clears the frame', () => {
    const apply = vi.fn();
    const sched = stepScheduler();
    const coalescer = makePartialCoalescer<string>({
      apply,
      scheduler: sched.scheduler,
      canceler: sched.canceler,
    });

    coalescer.enqueue('forced');
    coalescer.flushNow();
    expect(apply).toHaveBeenCalledWith('forced');

    sched.tick();
    expect(apply).toHaveBeenCalledTimes(1);
  });

  it('flushNow() is a no-op when nothing is pending', () => {
    const apply = vi.fn();
    const sched = stepScheduler();
    const coalescer = makePartialCoalescer<string>({
      apply,
      scheduler: sched.scheduler,
      canceler: sched.canceler,
    });

    coalescer.flushNow();
    expect(apply).not.toHaveBeenCalled();
  });
});

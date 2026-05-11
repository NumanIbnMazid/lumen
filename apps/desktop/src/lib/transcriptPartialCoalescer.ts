/**
 * Coalesce a high-frequency stream of partial transcript events into at most
 * one applied update per animation frame.
 *
 * Speechmatics' realtime endpoint emits `AddPartialTranscript` roughly every
 * 100–200 ms while a sentence is forming, and on Windows WebView2 those raw
 * updates compete with the recording-state heartbeat for the React commit
 * queue. The visible symptom is the last transcript line flickering as it
 * grows: every partial replaces the same `partial:<meetingId>` segment, so
 * `setState` runs N times per second and React reconciles N text-node swaps
 * — sometimes mid-frame, which the browser repaints as glitchy redraws.
 *
 * The fix is a classic latest-wins rAF batcher: store only the most recent
 * payload, schedule a single flush, and apply once per frame (≤ 60 Hz, in
 * practice matched to the display refresh). Older payloads are intentionally
 * dropped — by construction every Speechmatics partial supersedes the prior
 * one (same `start_ms`, growing text), so dropping intermediates is lossless
 * for what users see on the screen.
 *
 * The scheduler is injected so the coalescer can be unit-tested without
 * a real animation frame loop.
 */
export interface PartialCoalescer<T> {
  /** Stash the latest payload; schedule a flush if one is not already pending. */
  enqueue(payload: T): void;
  /** Drop any pending payload and cancel the scheduled flush. */
  cancel(): void;
  /** Apply the pending payload immediately, if any. Useful in tests. */
  flushNow(): void;
}

export interface PartialCoalescerOptions<T> {
  apply: (payload: T) => void;
  scheduler?: (cb: () => void) => number;
  canceler?: (handle: number) => void;
}

/**
 * Build a coalescer that defers `apply` to the next animation frame, keeping
 * only the most-recent payload across redundant `enqueue` calls.
 *
 * In production the default scheduler is `requestAnimationFrame`. Tests pass
 * a synchronous or step-driven scheduler.
 */
export function makePartialCoalescer<T>({
  apply,
  scheduler,
  canceler,
}: PartialCoalescerOptions<T>): PartialCoalescer<T> {
  let pending: T | null = null;
  let hasPending = false;
  let handle: number | null = null;
  const schedule = scheduler ?? ((cb: () => void) => requestAnimationFrame(cb));
  const cancelScheduled = canceler ?? ((h: number) => cancelAnimationFrame(h));

  const flush = (): void => {
    handle = null;
    if (!hasPending) return;
    const payload = pending as T;
    pending = null;
    hasPending = false;
    apply(payload);
  };

  return {
    enqueue(payload: T): void {
      pending = payload;
      hasPending = true;
      if (handle === null) {
        handle = schedule(flush);
      }
    },
    cancel(): void {
      if (handle !== null) {
        cancelScheduled(handle);
        handle = null;
      }
      pending = null;
      hasPending = false;
    },
    flushNow(): void {
      if (handle !== null) {
        cancelScheduled(handle);
        handle = null;
      }
      flush();
    },
  };
}

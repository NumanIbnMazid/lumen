/**
 * Reject if `promise` does not settle within `ms`. A Tauri `invoke` can't be
 * cancelled, so the underlying work keeps running — the timeout only exists to
 * UNBLOCK the UI (clear a busy flag, re-enable buttons) instead of wedging a
 * panel forever when a Rust command stalls on an unreachable remote.
 */
export class TimeoutError extends Error {
  constructor(label: string, ms: number) {
    super(`${label} timed out after ${ms}ms`);
    this.name = 'TimeoutError';
  }
}

export function withTimeout<T>(promise: Promise<T>, ms: number, label: string): Promise<T> {
  return new Promise<T>((resolve, reject) => {
    const timer = setTimeout(() => reject(new TimeoutError(label, ms)), ms);
    promise.then(
      (value) => {
        clearTimeout(timer);
        resolve(value);
      },
      (err) => {
        clearTimeout(timer);
        reject(err);
      }
    );
  });
}

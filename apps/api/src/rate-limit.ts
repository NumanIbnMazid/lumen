// A tiny in-process token-bucket rate limiter (LUM-0060). Used to protect the
// unauthenticated /report ingest from log-flooding without a Redis dependency.
// Per-key buckets refill continuously; an injectable clock keeps it testable.
// The key map is bounded: once it exceeds `maxKeys`, idle (full) buckets are
// swept so a spoofed-IP flood can't grow memory without bound.

export interface RateLimiter {
  /** Consume one token for `key`. Returns true if allowed, false if throttled. */
  check(key: string): boolean;
}

interface Bucket {
  tokens: number;
  updatedAt: number;
}

export interface RateLimiterOptions {
  /** Max burst — the bucket size and the starting token count. */
  capacity: number;
  /** Sustained rate: tokens added per second. */
  refillPerSec: number;
  /** Distinct-key cap before idle buckets are swept. */
  maxKeys?: number;
  /** Injectable clock (ms). */
  now: () => number;
}

export function createRateLimiter(opts: RateLimiterOptions): RateLimiter {
  const { capacity, refillPerSec, now } = opts;
  const maxKeys = opts.maxKeys ?? 10_000;
  const buckets = new Map<string, Bucket>();

  const sweepIfNeeded = () => {
    if (buckets.size <= maxKeys) return;
    // Drop buckets that have fully refilled — they carry no state worth keeping.
    for (const [key, b] of buckets) {
      if (b.tokens >= capacity) buckets.delete(key);
    }
  };

  return {
    check(key: string): boolean {
      const t = now();
      const bucket = buckets.get(key);
      if (!bucket) {
        sweepIfNeeded();
        // First hit consumes one of a full bucket.
        buckets.set(key, { tokens: capacity - 1, updatedAt: t });
        return true;
      }
      const elapsedSec = Math.max(0, (t - bucket.updatedAt) / 1000);
      bucket.tokens = Math.min(capacity, bucket.tokens + elapsedSec * refillPerSec);
      bucket.updatedAt = t;
      if (bucket.tokens >= 1) {
        bucket.tokens -= 1;
        return true;
      }
      return false;
    },
  };
}

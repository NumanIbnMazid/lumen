import {
  type ErrorCategory,
  type KnownErrorCode,
  type SafeError,
  describeError,
  toSafeError,
} from '@lumen/shared-contracts';

// HTTP mapping for the transport-pure error taxonomy (LUM-0060). The
// shared-contracts registry deliberately knows nothing about HTTP — status
// codes are an API-layer concern, so the code→status map lives here. `onError`
// already returns a generic INTERNAL-001 500; this lets individual handlers
// answer with the RIGHT status (401 on an expired session, 409 on a sync
// conflict, 429 on a rate-limit) while still emitting the same safe envelope.

// Per-category default — used for any code without a specific override, so new
// codes get a sane status the moment they're added to the registry.
const STATUS_BY_CATEGORY: Record<ErrorCategory, number> = {
  network: 503,
  auth: 401,
  vendor: 502,
  sync: 409,
  storage: 500,
  internal: 500,
};

// Per-code overrides where the category default isn't specific enough.
const STATUS_BY_CODE: Partial<Record<KnownErrorCode, number>> = {
  'AUTH-002': 403, // authenticated but not entitled → forbidden, not 401
  'AUTH-003': 403, // account suspended/deleted → forbidden
  'VENDOR-001': 503, // upstream transcription temporarily unavailable
  'VENDOR-002': 429, // upstream rate-limited → surface as Too Many Requests
  'STORAGE-003': 507, // out of storage → Insufficient Storage
};

/** The HTTP status a given error code should be returned with. */
export function httpStatusForErrorCode(code: string): number {
  const override = STATUS_BY_CODE[code as KnownErrorCode];
  if (override) return override;
  const descriptor = describeError(code);
  if (descriptor) return STATUS_BY_CATEGORY[descriptor.category];
  return 500; // unknown code → treat as internal
}

/** The wire body the API returns for an error: a machine slug + the safe envelope. */
export interface SafeErrorBody {
  error: ErrorCategory | 'internal';
  safe: SafeError;
}

/**
 * Build the `{ status, body }` an API handler returns for a known error code.
 * Threads the request's correlation id so the user's "report a problem" flow
 * joins to the server-side trail. Usage:
 *   const { status, body } = safeErrorResponse('AUTH-001', c.get('requestId'));
 *   return c.json(body, status);
 */
export function safeErrorResponse(
  code: KnownErrorCode | string,
  correlationId?: string,
  opts: { userMessage?: string } = {}
): { status: number; body: SafeErrorBody } {
  const safe = toSafeError(code, {
    ...(correlationId !== undefined ? { correlationId } : {}),
    ...(opts.userMessage !== undefined ? { userMessage: opts.userMessage } : {}),
  });
  return {
    status: httpStatusForErrorCode(safe.code),
    body: { error: safe.category, safe },
  };
}

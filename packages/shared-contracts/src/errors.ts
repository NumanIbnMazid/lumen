import { z } from 'zod';

/**
 * Error taxonomy + stable code registry (LUM-0060). Every error surfaced to a
 * user — desktop, dashboard, landing, or an API response body — resolves to a
 * stable {@link LumenErrorCode} that carries a **safe, PII-free** user-facing
 * message plus a machine-readable {@link ErrorCategory} and remediation
 * {@link ErrorAction}. Full detail (stack, request params, transcript context)
 * NEVER travels in this contract — it stays server-side, joined to the user's
 * report by a correlation ID.
 *
 * Invariants (why this file is a contract, not a helper):
 *  - **Codes are append-only.** Once shipped, a code's number is never reused
 *    or renumbered — users read it back to support and our logs join on it.
 *    Retire a code by leaving it in place (mark deprecated in a comment), add
 *    a new one for the new meaning.
 *  - **Messages are safe by construction.** The registry message is the default
 *    and is guaranteed free of transcripts, names, audio, tokens, emails, and
 *    file paths. A caller may override the message, but only with equally-safe
 *    copy — never interpolate user data.
 *  - Pure zod + pure functions only (package rule: no HTTP/SQL/framework).
 */

/** Machine-readable failure domains. Closed set — extend deliberately. */
export const ERROR_CATEGORIES = [
  'network',
  'auth',
  'vendor',
  'sync',
  'storage',
  'internal',
] as const;
export const ErrorCategory = z.enum(ERROR_CATEGORIES);
export type ErrorCategory = z.infer<typeof ErrorCategory>;

/** Stable per-category code prefix. Also the join key namespace in logs. */
export const ERROR_CODE_PREFIX_BY_CATEGORY: Record<ErrorCategory, string> = {
  network: 'NET',
  auth: 'AUTH',
  vendor: 'VENDOR',
  sync: 'SYNC',
  storage: 'STORAGE',
  internal: 'INTERNAL',
};

/**
 * Suggested next step the UI can turn into a primary action. `report` means
 * "there's nothing the user can do but tell us" (always paired with the
 * correlation ID); `none` means the message is purely informational.
 */
export const ERROR_ACTIONS = [
  'retry',
  'sign_in',
  'upgrade',
  'free_space',
  'wait',
  'report',
  'none',
] as const;
export const ErrorAction = z.enum(ERROR_ACTIONS);
export type ErrorAction = z.infer<typeof ErrorAction>;

/** A stable error code: an uppercase category prefix + a 3-digit number. */
export const LumenErrorCode = z
  .string()
  .regex(/^[A-Z]+-\d{3}$/, 'error code must look like SYNC-001');
export type LumenErrorCode = z.infer<typeof LumenErrorCode>;

/** One registry entry: the durable meaning of a code. */
export interface ErrorDescriptor {
  code: string;
  category: ErrorCategory;
  /** Safe, actionable, PII-free copy shown to the user by default. */
  userMessage: string;
  /** Suggested remediation the UI can promote to a button. */
  action: ErrorAction;
  /** Whether retrying the same operation may succeed (drives a Retry affordance). */
  retryable: boolean;
}

// The starter registry. Append-only: add rows, never renumber existing ones.
// Numbers are sequential per category and otherwise arbitrary — their only
// contract is stability. Keep messages generic enough to never leak context.
const DESCRIPTORS = [
  // network
  {
    code: 'NET-001',
    category: 'network',
    userMessage: 'You appear to be offline. Check your connection and try again.',
    action: 'retry',
    retryable: true,
  },
  {
    code: 'NET-002',
    category: 'network',
    userMessage: 'The request timed out. Try again in a moment.',
    action: 'retry',
    retryable: true,
  },
  {
    code: 'NET-003',
    category: 'network',
    userMessage: "Couldn't reach Lumen's servers. Please try again shortly.",
    action: 'retry',
    retryable: true,
  },
  // auth
  {
    code: 'AUTH-001',
    category: 'auth',
    userMessage: 'Your session has expired. Sign in again to continue.',
    action: 'sign_in',
    retryable: false,
  },
  {
    code: 'AUTH-002',
    category: 'auth',
    userMessage: "Your plan doesn't include this feature.",
    action: 'upgrade',
    retryable: false,
  },
  {
    code: 'AUTH-003',
    category: 'auth',
    userMessage: 'This account is not active. Contact support if you think this is a mistake.',
    action: 'report',
    retryable: false,
  },
  // vendor
  {
    code: 'VENDOR-001',
    category: 'vendor',
    userMessage: 'The transcription service is temporarily unavailable. Please try again.',
    action: 'retry',
    retryable: true,
  },
  {
    code: 'VENDOR-002',
    category: 'vendor',
    userMessage: "You're going a bit fast for the service. Wait a moment and try again.",
    action: 'wait',
    retryable: true,
  },
  {
    code: 'VENDOR-003',
    category: 'vendor',
    userMessage:
      "The transcription service rejected the request. We're on it — report with this code.",
    action: 'report',
    retryable: false,
  },
  // sync
  {
    code: 'SYNC-001',
    category: 'sync',
    userMessage: 'This item changed on another device. Your latest version was kept.',
    action: 'none',
    retryable: false,
  },
  {
    code: 'SYNC-002',
    category: 'sync',
    userMessage: "Couldn't save your changes to the cloud. They'll retry automatically.",
    action: 'retry',
    retryable: true,
  },
  {
    code: 'SYNC-003',
    category: 'sync',
    userMessage: "Couldn't load the latest from the cloud. Pull to refresh, or try again.",
    action: 'retry',
    retryable: true,
  },
  // storage
  {
    code: 'STORAGE-001',
    category: 'storage',
    userMessage: "Couldn't save to this device. Free up some space and try again.",
    action: 'free_space',
    retryable: true,
  },
  {
    code: 'STORAGE-002',
    category: 'storage',
    userMessage: "Couldn't open a local file. It may be corrupted — report with this code.",
    action: 'report',
    retryable: false,
  },
  {
    code: 'STORAGE-003',
    category: 'storage',
    userMessage: 'Your device is out of storage. Free up space to keep recording.',
    action: 'free_space',
    retryable: false,
  },
  // internal
  {
    code: 'INTERNAL-001',
    category: 'internal',
    userMessage: 'Something went wrong on our end. Please report it with this code.',
    action: 'report',
    retryable: false,
  },
  {
    code: 'INTERNAL-002',
    category: 'internal',
    userMessage: 'The app hit an unexpected state. Please report it with this code.',
    action: 'report',
    retryable: false,
  },
] as const satisfies readonly ErrorDescriptor[];

/** Union of every known code, so callers get autocomplete + compile-time safety. */
export type KnownErrorCode = (typeof DESCRIPTORS)[number]['code'];

const DESCRIPTOR_BY_CODE: ReadonlyMap<string, ErrorDescriptor> = new Map(
  DESCRIPTORS.map((d) => [d.code, d])
);

/** All registered codes (stable order = declaration order). */
export const ERROR_CODES = DESCRIPTORS.map((d) => d.code) as readonly KnownErrorCode[];

export function isKnownErrorCode(code: string): code is KnownErrorCode {
  return DESCRIPTOR_BY_CODE.has(code);
}

/** The durable descriptor for a known code, or `undefined`. */
export function describeError(code: string): ErrorDescriptor | undefined {
  return DESCRIPTOR_BY_CODE.get(code);
}

/**
 * The safe, client-facing error envelope — the ONLY error shape that crosses to
 * a UI, an API response, or a report bundle. No free-text `detail`: anything
 * that could carry PII stays server-side, keyed by {@link SafeError.correlationId}.
 */
export const SafeError = z.object({
  code: LumenErrorCode,
  category: ErrorCategory,
  /** Safe, PII-free copy (registry default, or a caller-provided safe override). */
  userMessage: z.string().min(1),
  action: ErrorAction,
  retryable: z.boolean(),
  /** Opaque id that joins the user's report to full server-side detail. */
  correlationId: z.string().min(1).optional(),
});
export type SafeError = z.infer<typeof SafeError>;

/**
 * Build a {@link SafeError} from a known code. Unknown codes fall back to
 * `INTERNAL-001` so a mis-typed code can never leak an un-vetted message or
 * crash a surface. A `userMessage` override must itself be safe (no user data).
 */
export function toSafeError(
  code: KnownErrorCode | string,
  opts: { correlationId?: string; userMessage?: string } = {}
): SafeError {
  const descriptor = describeError(code) ?? (describeError('INTERNAL-001') as ErrorDescriptor);
  return {
    code: descriptor.code,
    category: descriptor.category,
    userMessage: opts.userMessage ?? descriptor.userMessage,
    action: descriptor.action,
    retryable: descriptor.retryable,
    ...(opts.correlationId ? { correlationId: opts.correlationId } : {}),
  };
}

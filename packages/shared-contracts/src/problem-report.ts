import { z } from 'zod';
import { ErrorCategory, LumenErrorCode, type SafeError } from './errors.js';
import { EpochMs } from './primitives.js';

/**
 * The redacted "report a problem" payload (LUM-0060). This is the ONLY shape
 * that leaves a device when a user reports an error, and the exact object the UI
 * shows them before sending (consent). It is **allowlist by construction**: only
 * the fields declared here can ever be emitted — no transcript, name, audio,
 * token, email, file path, or raw error text. Investigation joins to full
 * server-side detail via {@link ProblemReport.correlationId}.
 */
export const REPORT_SURFACES = ['desktop', 'dashboard', 'landing'] as const;
export const ReportSurface = z.enum(REPORT_SURFACES);
export type ReportSurface = z.infer<typeof ReportSurface>;

export const ProblemReport = z
  .object({
    /** Join key to the full server-side error trail. Not PII. */
    correlationId: z.string().min(1),
    /** Stable taxonomy code (e.g. SYNC-002) + its category. */
    code: LumenErrorCode,
    category: ErrorCategory,
    /** Which app produced the report. */
    surface: ReportSurface,
    /** App build — safe diagnostic context. */
    appVersion: z.string().min(1),
    /** OS / platform string (e.g. "macOS 15.5"). No device identifiers. */
    platform: z.string().min(1),
    /** When the report was captured (timing only). */
    createdAt: EpochMs,
    /**
     * The user's optional, self-typed note — the ONE place free text is allowed,
     * because the user writes it and sees it in the payload before sending.
     * Capped so a giant paste can't smuggle a transcript in.
     */
    userNote: z.string().trim().min(1).max(1000).optional(),
  })
  .strict();
export type ProblemReport = z.infer<typeof ProblemReport>;

/**
 * Assemble a {@link ProblemReport} from a {@link SafeError} and safe app context.
 * The result is parsed through the strict schema, so any stray field on the
 * inputs is dropped rather than forwarded — the redaction guarantee holds even
 * if a caller passes extra data. Returns `null` when the error carries no
 * correlation id (nothing to join a report to, so we don't send one).
 */
export function buildProblemReport(input: {
  error: SafeError;
  surface: ReportSurface;
  appVersion: string;
  platform: string;
  createdAt: number;
  userNote?: string;
}): ProblemReport | null {
  if (!input.error.correlationId) return null;
  const note = input.userNote?.trim();
  return ProblemReport.parse({
    correlationId: input.error.correlationId,
    code: input.error.code,
    category: input.error.category,
    surface: input.surface,
    appVersion: input.appVersion,
    platform: input.platform,
    createdAt: input.createdAt,
    ...(note ? { userNote: note } : {}),
  });
}

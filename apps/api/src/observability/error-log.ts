// Structured sink for uncaught handler errors (the cause behind a 500). The
// client only ever receives a safe, stack-free code + correlation id (LUM-0060),
// so the actual message/stack MUST be captured here or every 500 is undiagnosable
// (e.g. the /admin/users 500 that motivated this — the error was being swallowed).
// Carries the request-id so the cause joins the access-log line and any user report.

export interface ErrorLogEntry {
  requestId: string;
  method: string;
  /** Pathname only (no query string — avoids logging ids/tokens in params). */
  path: string;
  message: string;
  stack?: string;
}

export type ErrorLogSink = (entry: ErrorLogEntry) => void;

/** Stable single-line JSON for one error. `t` tags the line type for parsing. */
export function formatErrorLog(entry: ErrorLogEntry): string {
  return JSON.stringify({ t: 'api.error', ...entry });
}

/** Normalise an unknown throw into a loggable message/stack pair. */
export function describeError(err: unknown): { message: string; stack?: string } {
  if (err instanceof Error) {
    return err.stack === undefined
      ? { message: err.message }
      : { message: err.message, stack: err.stack };
  }
  return { message: typeof err === 'string' ? err : JSON.stringify(err) };
}

/** Default sink: one structured line to stderr. */
export const defaultErrorLogSink: ErrorLogSink = (entry) => {
  // eslint-disable-next-line no-console -- structured operational log line
  console.error(formatErrorLog(entry));
};

// Structured API access logging (LUM-0022). One JSON line per request, keyed on
// the request-id correlation token, so a request can be traced end to end across
// logs. Deliberately carries only routing metadata (method / path / status /
// duration) — never bodies, query strings, headers, or user identifiers — so the
// line is safe to ship to any log sink without a redaction pass.

export interface AccessLogEntry {
  requestId: string;
  method: string;
  /** Pathname only (no query string — avoids logging ids/tokens in params). */
  path: string;
  status: number;
  durationMs: number;
}

export type AccessLogSink = (entry: AccessLogEntry) => void;

/** Stable single-line JSON for one request. `t` tags the line type for parsing. */
export function formatAccessLog(entry: AccessLogEntry): string {
  return JSON.stringify({ t: 'api.access', ...entry });
}

/** Default sink: one structured line to stdout. */
export const defaultAccessLogSink: AccessLogSink = (entry) => {
  // eslint-disable-next-line no-console -- structured operational log line
  console.log(formatAccessLog(entry));
};

// Structured domain-event log (LUM-0060). Complements the per-request access log:
// where the access log carries only routing metadata (method/path/status), these
// events carry the semantic WHO/WHAT for investigation — a `userId` + a small set
// of counts/ids — keyed on the same `requestId` correlation token so an event and
// its request join. Deliberately no content/PII (no transcripts, emails, tokens);
// `userId` is a pseudonymous account id, which is the point of a tracked event.

export interface EventLogEntry {
  /** Dotted event name, e.g. `session.open`, `usage.ingested`. */
  event: string;
  /** Correlation id (x-request-id) — joins the event to its request trail. */
  requestId: string;
  /** Pseudonymous account id. */
  userId: string;
  /** Extra safe, non-PII fields (counts, ids, flags). */
  fields?: Record<string, string | number | boolean>;
}

export type EventLogSink = (entry: EventLogEntry) => void;

/** Stable single-line JSON for one event. `t` tags the line type for parsing. */
export function formatEventLog(entry: EventLogEntry): string {
  return JSON.stringify({
    t: 'api.event',
    event: entry.event,
    requestId: entry.requestId,
    userId: entry.userId,
    ...(entry.fields ?? {}),
  });
}

/** Default sink: one structured line to stdout. */
export const defaultEventLogSink: EventLogSink = (entry) => {
  // eslint-disable-next-line no-console -- structured operational log line
  console.log(formatEventLog(entry));
};

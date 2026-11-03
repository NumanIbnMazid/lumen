import {
  type ErrorContext,
  type UserFacingError,
  describeUnknownError,
} from './userFacingError.js';

const MAX = 40;
const entries: string[] = [];

/** Classify at the sink: arbitrary strings may contain unrecognizable private content. */
export function recordClientError(reason: unknown, context?: ErrorContext): UserFacingError {
  const report = describeUnknownError(reason, context);
  entries.push(report.copyReportText);
  while (entries.length > MAX) entries.shift();
  return report;
}

export function getRecentClientErrors(): string {
  return entries.length ? entries.join('\n\n') : '(no recent UI errors captured)';
}

export function clearClientErrorBuffer(): void {
  entries.length = 0;
}

import type { ProblemReport } from '@lumen/shared-contracts';

// Structured sink for user-submitted problem reports (LUM-0060). The inbound
// ProblemReport is already redacted by construction (allowlist contract, no
// transcript/name/token/PII) and carries the correlation id that joins it to the
// server-side request trail, so the whole payload is safe to log as one line.
// Forwarding to a self-hosted GlitchTip is a later, owner-gated slice; until then
// a structured log line is the sink.

export type ReportSink = (report: ProblemReport) => void;

/** Stable single-line JSON for one report. `t` tags the line type for parsing. */
export function formatReportLog(report: ProblemReport): string {
  return JSON.stringify({ t: 'api.report', ...report });
}

/** Default sink: one structured line to stdout. */
export const defaultReportSink: ReportSink = (report) => {
  // eslint-disable-next-line no-console -- structured operational log line
  console.log(formatReportLog(report));
};

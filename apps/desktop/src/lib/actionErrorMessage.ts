import { reportAppError } from './globalErrorHandlers.js';

/** Safe inline copy for legacy string notices; the same event is available in Help diagnostics. */
export function actionErrorMessage(reason: unknown, command: string): string {
  const report = reportAppError(reason, { command });
  return `${report.action}: ${report.userMessage}`;
}

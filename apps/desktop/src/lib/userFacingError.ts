export type UserFacingError = {
  title: string;
  userMessage: string;
  /** Stable category for support / bug reports (no vendor or library names). */
  code: string;
  /** Text for the Copy button: safe to paste when reporting an issue. */
  copyReportText: string;
};

const C_DATA_CONSTRAINT = 'DATA_CONSTRAINT';
const C_DATABASE = 'DATABASE_ERROR';
const C_FILE = 'FILE_ACCESS';
const C_NETWORK = 'NETWORK';
const C_UNKNOWN = 'UNEXPECTED';

function compact(s: string): string {
  return s.replace(/\s+/g, ' ').trim();
}

function redactPaths(s: string): string {
  return s
    .replace(/\/Users\/[^)\s'"]+/g, '[folder]')
    .replace(/\/home\/[^)\s'"]+/g, '[folder]')
    .replace(/C:\\Users\\[^)\s'"]+/gi, '[folder]');
}

function stringifyReason(reason: unknown): string {
  if (reason == null) return 'Unknown error';
  if (typeof reason === 'string') return reason;
  if (reason instanceof Error) {
    return compact(`${reason.name}: ${reason.message}`);
  }
  try {
    return JSON.stringify(reason);
  } catch {
    return String(reason);
  }
}

/**
 * Maps thrown values (including backend strings) to user-safe copy and a support bundle without
 * exposing implementation details.
 */
export function describeUnknownError(reason: unknown): UserFacingError {
  const raw = redactPaths(compact(stringifyReason(reason)));
  const lower = raw.toLowerCase();

  // SQLite: only FK misuse gets the “dependency” copy; other constraints are broader DB issues.
  if (lower.includes('foreign key constraint')) {
    return {
      title: 'Could not complete the action',
      userMessage:
        'Something in your library still depends on data we tried to remove. Try again in a moment. If this keeps happening, restart the app and retry.',
      code: C_DATA_CONSTRAINT,
      copyReportText: buildCopyBlock(
        C_DATA_CONSTRAINT,
        'Data dependency prevented completing the action. Try again after restarting the app.'
      ),
    };
  }

  if (
    lower.includes('not null constraint') ||
    lower.includes('unique constraint') ||
    lower.includes('check constraint') ||
    lower.includes('constraint failed')
  ) {
    return {
      title: 'Could not save changes',
      userMessage:
        'There was a problem updating your local library. Try again. If it continues, restart the app.',
      code: C_DATABASE,
      copyReportText: buildCopyBlock(
        C_DATABASE,
        'A database constraint prevented completing the action.'
      ),
    };
  }

  if (
    lower.includes('permission denied') ||
    lower.includes('access denied') ||
    lower.includes('eacces')
  ) {
    return {
      title: 'File access problem',
      userMessage:
        'The app could not read or write a file it needs. Check that your disk is available and that other apps are not locking the same folder.',
      code: C_FILE,
      copyReportText: buildCopyBlock(C_FILE, 'File access was denied when completing the action.'),
    };
  }

  if (
    lower.includes('network') ||
    lower.includes('fetch') ||
    lower.includes('connection refused') ||
    lower.includes('timed out') ||
    lower.includes('timeout')
  ) {
    return {
      title: 'Connection problem',
      userMessage: 'A network request failed. Check your connection and try again.',
      code: C_NETWORK,
      copyReportText: buildCopyBlock(C_NETWORK, 'A network request failed.'),
    };
  }

  if (
    lower.includes('database') ||
    lower.includes('sqlite') ||
    lower.includes('rusqlite') ||
    lower.includes('disk i/o')
  ) {
    return {
      title: 'Could not save changes',
      userMessage:
        'There was a problem reading or updating your local library. Try again. If it continues, restart the app.',
      code: C_DATABASE,
      copyReportText: buildCopyBlock(C_DATABASE, 'Local library update failed.'),
    };
  }

  return {
    title: 'Something went wrong',
    userMessage:
      'An unexpected problem occurred. Try again. If it keeps happening, use Copy details below when reporting the issue.',
    code: C_UNKNOWN,
    copyReportText: buildCopyBlock(C_UNKNOWN, 'Unexpected error while completing the action.'),
  };
}

function buildCopyBlock(code: string, summaryLine: string): string {
  const ref =
    typeof crypto !== 'undefined' && typeof crypto.randomUUID === 'function'
      ? crypto.randomUUID()
      : `${Date.now()}`;
  const time = new Date().toISOString();
  return [
    'Lumen — issue report (safe to share)',
    `Time: ${time}`,
    `Reference: ${ref}`,
    `Code: ${code}`,
    '',
    summaryLine,
  ].join('\n');
}

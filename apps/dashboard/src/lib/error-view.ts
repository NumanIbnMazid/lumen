// Presentation helpers for the app-wide React error boundary (LUM-0060). Maps an
// arbitrary thrown value from a render into a SAFE, displayable view built on the
// shared error taxonomy — the raw error message/stack never reaches the UI, only
// a stable code + a correlation id the user can quote in a report.
import {
  type ProblemReport,
  type SafeError,
  buildProblemReport,
  toSafeError,
} from '@lumen/shared-contracts';
import { API_BASE } from './admin-api.js';

/** Dashboard build tag — safe diagnostic context on a report. */
const APP_VERSION =
  (import.meta.env?.VITE_APP_VERSION as string | undefined)?.trim() || '0.0.0-dev';

export interface SafeErrorView extends SafeError {
  /** Short human title for the fallback card, derived from the category. */
  title: string;
}

const TITLE_BY_CATEGORY: Record<string, string> = {
  network: 'Connection problem',
  auth: 'Sign-in needed',
  vendor: 'Service unavailable',
  sync: 'Sync issue',
  storage: 'Storage problem',
  internal: 'Something went wrong',
};

/** Category → a short, safe title. Unknown categories fall back generically. */
export function safeErrorTitle(category: string): string {
  return TITLE_BY_CATEGORY[category] ?? 'Something went wrong';
}

/**
 * A render crash is an internal client fault → INTERNAL-002. We deliberately
 * ignore the thrown value's message/stack (it can hold user data or internals);
 * the view carries only the stable code, the safe message, and the correlation
 * id the boundary minted so the user's report joins to our logs.
 */
export function renderErrorToView(_err: unknown, correlationId?: string): SafeErrorView {
  const safe = toSafeError('INTERNAL-002', correlationId ? { correlationId } : {});
  return { ...safe, title: safeErrorTitle(safe.category) };
}

/**
 * Assemble the redacted problem report for THIS dashboard crash. Thin wrapper
 * over the shared builder (surface pinned to `dashboard`); returns null when the
 * view has no correlation id. The result is exactly what the UI shows the user
 * before sending (consent) and what POSTs to `/report`.
 */
export function buildDashboardReport(
  view: SafeErrorView,
  opts: { userNote?: string; platform: string; now: number }
): ProblemReport | null {
  const note = opts.userNote?.trim();
  return buildProblemReport({
    error: view,
    surface: 'dashboard',
    appVersion: APP_VERSION,
    platform: opts.platform,
    createdAt: opts.now,
    ...(note ? { userNote: note } : {}),
  });
}

export type ReportSubmitResult = { ok: true; correlationId: string } | { ok: false };

/**
 * POST a report to the ingest endpoint. Never throws — a failed send returns
 * `{ ok: false }` so the UI can fall back to "quote this reference to support".
 * `fetchImpl`/`apiBase` are injectable for tests.
 */
export async function submitProblemReport(
  report: ProblemReport,
  opts: { apiBase?: string; fetchImpl?: typeof fetch } = {}
): Promise<ReportSubmitResult> {
  const apiBase = opts.apiBase ?? API_BASE;
  const fetchImpl = opts.fetchImpl ?? fetch;
  try {
    const res = await fetchImpl(`${apiBase}/report`, {
      method: 'POST',
      headers: { 'content-type': 'application/json' },
      body: JSON.stringify(report),
    });
    return res.ok ? { ok: true, correlationId: report.correlationId } : { ok: false };
  } catch {
    return { ok: false };
  }
}

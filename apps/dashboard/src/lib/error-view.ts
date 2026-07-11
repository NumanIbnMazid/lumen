// Presentation helpers for the app-wide React error boundary (LUM-0060). Maps an
// arbitrary thrown value from a render into a SAFE, displayable view built on the
// shared error taxonomy — the raw error message/stack never reaches the UI, only
// a stable code + a correlation id the user can quote in a report.
import { type SafeError, toSafeError } from '@lumen/shared-contracts';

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

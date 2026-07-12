import { redactSensitive } from './userFacingError.js';

const MAX = 40;
const entries: string[] = [];

export function recordClientError(line: string): void {
  const ts = new Date().toISOString();
  // Scrub secrets/PII at the sink: this buffer is dumped verbatim into the
  // shareable "Copy diagnostic report" bundle, and callers (error boundaries, the
  // folder picker, window.onerror) pass raw error text. Redacting here — rather
  // than trusting every caller — keeps a username-path, email, or token out of the
  // bundle no matter who records it (LUM-0060 default-deny).
  entries.push(`[${ts}] ${redactSensitive(line)}`);
  while (entries.length > MAX) entries.shift();
}

export function getRecentClientErrors(): string {
  return entries.length ? entries.join('\n') : '(no recent UI errors captured)';
}

export function clearClientErrorBuffer(): void {
  entries.length = 0;
}

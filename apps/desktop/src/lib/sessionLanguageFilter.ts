import type { SessionRow } from '../hooks/useSessions.js';

/**
 * Distinct concrete spoken-language codes present across the given sessions — the
 * declared language (excluding the sentinel `auto`) plus any resolved detected language,
 * lowercased. Powers the Meetings Library language filter (LUM-0054). Order is not
 * guaranteed; callers sort for display (e.g. by `languageLabel`).
 */
export function availableLanguageCodes(sessions: SessionRow[]): string[] {
  const set = new Set<string>();
  for (const s of sessions) {
    const declared = s.declaredLanguage?.toLowerCase();
    if (declared && declared !== 'auto') set.add(declared);
    const detected = s.detectedLanguage?.toLowerCase();
    if (detected) set.add(detected);
  }
  return Array.from(set);
}

/**
 * Sessions whose declared OR detected language matches `code` (case-insensitive).
 * An empty `code` is treated as "no filter" and returns the input unchanged. A meeting
 * recorded in `auto` matches by its detected language, not the `auto` sentinel.
 */
export function filterSessionsByLanguage(sessions: SessionRow[], code: string): SessionRow[] {
  if (!code) return sessions;
  const c = code.toLowerCase();
  return sessions.filter(
    (s) =>
      (s.declaredLanguage ?? '').toLowerCase() === c ||
      (s.detectedLanguage ?? '').toLowerCase() === c
  );
}

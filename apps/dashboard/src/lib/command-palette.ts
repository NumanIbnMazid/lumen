// Pure ranking for the operator command palette (LUM-0037). Kept out of the
// component so the match/rank policy is unit-testable without a DOM. Filters the
// existing NAV_ITEMS registry so the palette can never drift from the sidebar.
import { NAV_ITEMS } from './nav.js';

export interface PaletteCommand {
  path: string;
  label: string;
  description: string;
}

export interface PaletteMatch {
  command: PaletteCommand;
  score: number;
}

/**
 * Score one field against the query. Tiered so better matches always outrank
 * weaker ones: exact > label-prefix > word-start > substring > subsequence.
 * 0 means no match. Case-insensitive.
 */
export function scoreText(query: string, text: string): number {
  const q = query.toLowerCase().trim();
  if (!q) return 0;
  const t = text.toLowerCase();
  if (t === q) return 100;
  if (t.startsWith(q)) return 80;
  if (t.split(/\s+/).some((word) => word.startsWith(q))) return 60;
  if (t.includes(q)) return 40;
  // Subsequence: every query char appears in order (fuzzy typo tolerance).
  let i = 0;
  for (const ch of t) {
    if (ch === q[i]) i += 1;
    if (i === q.length) break;
  }
  return i === q.length ? 20 : 0;
}

/**
 * Rank commands for a query. An empty query returns every command in registry
 * order (the palette opens showing all destinations). Label matches are weighted
 * above description matches. Ties keep registry order (Array.sort is stable).
 */
export function filterCommands(
  query: string,
  commands: readonly PaletteCommand[] = NAV_ITEMS
): PaletteMatch[] {
  const q = query.trim();
  if (!q) return commands.map((command) => ({ command, score: 0 }));
  return commands
    .map((command) => ({
      command,
      score: Math.max(scoreText(q, command.label) * 2, scoreText(q, command.description)),
    }))
    .filter((match) => match.score > 0)
    .sort((a, b) => b.score - a.score);
}

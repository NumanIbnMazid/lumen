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
 * Move recently-visited commands to the front, most-recent first, keeping every
 * other command in its existing order (stable). Used only for the empty-query
 * list so operators land on the pages they actually hop between; a real query
 * always ranks by relevance instead. `recentPaths` is most-recent-first.
 */
export function orderByRecency(
  matches: readonly PaletteMatch[],
  recentPaths: readonly string[]
): PaletteMatch[] {
  if (recentPaths.length === 0) return [...matches];
  const rank = new Map(recentPaths.map((path, i) => [path, i]));
  const recent = matches
    .filter((m) => rank.has(m.command.path))
    .sort((a, b) => (rank.get(a.command.path) ?? 0) - (rank.get(b.command.path) ?? 0));
  const rest = matches.filter((m) => !rank.has(m.command.path));
  return [...recent, ...rest];
}

/** Max recent destinations remembered for the palette's empty-query ordering. */
export const MAX_RECENT_COMMANDS = 5;

/**
 * Prepend `path` to the most-recent-first recents list: dedupe (a re-visit moves
 * it to the front, not a duplicate) and cap the length. Pure so the persistence
 * layer (localStorage) stays out of the policy.
 */
export function pushRecent(
  recent: readonly string[],
  path: string,
  cap: number = MAX_RECENT_COMMANDS
): string[] {
  return [path, ...recent.filter((p) => p !== path)].slice(0, Math.max(0, cap));
}

/**
 * Rank commands for a query. An empty query returns every command with recently
 * visited destinations first (then registry order), so the palette opens on the
 * pages the operator actually uses. A non-empty query ranks by relevance (label
 * weighted above description; ties keep registry order — Array.sort is stable).
 */
export function filterCommands(
  query: string,
  commands: readonly PaletteCommand[] = NAV_ITEMS,
  recentPaths: readonly string[] = []
): PaletteMatch[] {
  const q = query.trim();
  if (!q) {
    return orderByRecency(
      commands.map((command) => ({ command, score: 0 })),
      recentPaths
    );
  }
  return commands
    .map((command) => ({
      command,
      score: Math.max(scoreText(q, command.label) * 2, scoreText(q, command.description)),
    }))
    .filter((match) => match.score > 0)
    .sort((a, b) => b.score - a.score);
}

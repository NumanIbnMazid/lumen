import { describe, expect, it } from 'vitest';
import { filterCommands, orderByRecency, pushRecent, scoreText } from './command-palette.js';
import { NAV_ITEMS } from './nav.js';

const CMDS = [
  { path: '/', label: 'Overview', description: 'Platform snapshot' },
  { path: '/users', label: 'Users', description: 'Subscriptions & usage' },
  { path: '/vendor-routing', label: 'Vendor routing', description: 'Capability → vendor policy' },
  { path: '/rate-cards', label: 'Rate cards', description: 'Vendor COGS' },
];

describe('command palette ranking (LUM-0037)', () => {
  it('scores exact > prefix > word-start > substring > subsequence > none', () => {
    expect(scoreText('users', 'Users')).toBe(100);
    expect(scoreText('use', 'Users')).toBe(80);
    expect(scoreText('routing', 'Vendor routing')).toBe(60); // second word starts with query
    expect(scoreText('endor', 'Vendor routing')).toBe(40); // substring, no word-start
    expect(scoreText('vnr', 'Vendor routing')).toBe(20); // subsequence
    expect(scoreText('zzz', 'Vendor routing')).toBe(0);
  });

  it('empty query returns every command in registry order', () => {
    const all = filterCommands('', CMDS);
    expect(all.map((m) => m.command.path)).toEqual(CMDS.map((c) => c.path));
  });

  it('ranks a label match above a description-only match', () => {
    // "vendor" is in the Vendor routing label AND the Rate cards description.
    const matches = filterCommands('vendor', CMDS);
    expect(matches[0]?.command.path).toBe('/vendor-routing'); // label hit wins
    expect(matches.some((m) => m.command.path === '/rate-cards')).toBe(true); // desc hit still present
  });

  it('drops non-matches', () => {
    const matches = filterCommands('overview', CMDS);
    expect(matches).toHaveLength(1);
    expect(matches[0]?.command.label).toBe('Overview');
  });

  it('surfaces recent destinations first on an empty query, rest in registry order', () => {
    // Visited vendor-routing then users most recently.
    const matches = filterCommands('', CMDS, ['/vendor-routing', '/users']);
    expect(matches.map((m) => m.command.path)).toEqual([
      '/vendor-routing', // most recent
      '/users',
      '/', // then the untouched registry order
      '/rate-cards',
    ]);
  });

  it('ignores recency once the operator types a query (relevance wins)', () => {
    const matches = filterCommands('users', CMDS, ['/vendor-routing']);
    expect(matches[0]?.command.path).toBe('/users');
  });

  it('orderByRecency is a no-op with no recents and drops unknown recent paths', () => {
    const base = CMDS.map((command) => ({ command, score: 0 }));
    expect(orderByRecency(base, []).map((m) => m.command.path)).toEqual(CMDS.map((c) => c.path));
    // A stale recent path (page since removed) is simply ignored.
    const reordered = orderByRecency(base, ['/gone', '/rate-cards']);
    expect(reordered[0]?.command.path).toBe('/rate-cards');
  });

  it('pushRecent dedupes to the front and caps the list', () => {
    expect(pushRecent(['/a', '/b'], '/c', 3)).toEqual(['/c', '/a', '/b']);
    // Re-visiting moves to front, no duplicate.
    expect(pushRecent(['/a', '/b', '/c'], '/b', 3)).toEqual(['/b', '/a', '/c']);
    // Cap drops the oldest.
    expect(pushRecent(['/a', '/b', '/c'], '/d', 3)).toEqual(['/d', '/a', '/b']);
  });

  it('defaults to the real NAV_ITEMS registry so it never drifts from the sidebar', () => {
    const matches = filterCommands('config');
    // Both "Config rollouts" and "Managed config" should surface.
    const paths = matches.map((m) => m.command.path);
    expect(paths).toContain('/config');
    expect(paths).toContain('/config-rollouts');
    expect(filterCommands('').length).toBe(NAV_ITEMS.length);
  });
});

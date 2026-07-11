import { describe, expect, it } from 'vitest';
import { filterCommands, scoreText } from './command-palette.js';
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

  it('defaults to the real NAV_ITEMS registry so it never drifts from the sidebar', () => {
    const matches = filterCommands('config');
    // Both "Config rollouts" and "Managed config" should surface.
    const paths = matches.map((m) => m.command.path);
    expect(paths).toContain('/config');
    expect(paths).toContain('/config-rollouts');
    expect(filterCommands('').length).toBe(NAV_ITEMS.length);
  });
});

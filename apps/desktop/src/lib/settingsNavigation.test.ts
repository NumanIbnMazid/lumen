import { describe, expect, it } from 'vitest';

import { settingsTabFromLocation } from './settingsNavigation.js';

describe('settingsTabFromLocation', () => {
  it('reads tab from query string', () => {
    expect(settingsTabFromLocation('?tab=cloudSync', '', null)).toBe('cloudSync');
  });

  it('reads tab from location state', () => {
    expect(settingsTabFromLocation('', '', { settingsTab: 'help' })).toBe('help');
  });

  it('maps conflict hash to cloud sync tab', () => {
    expect(settingsTabFromLocation('', '#cloud-sync-conflicts', null)).toBe('cloudSync');
  });

  it('ignores invalid tabs', () => {
    expect(settingsTabFromLocation('?tab=nope', '', null)).toBeNull();
  });
});

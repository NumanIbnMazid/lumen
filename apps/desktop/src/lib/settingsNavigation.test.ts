import { describe, expect, it, vi } from 'vitest';

import { focusCloudSyncSection, settingsTabFromLocation } from './settingsNavigation.js';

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

describe('transcript backup navigation', () => {
  it('selects Storage & backup for the backup hash', () => {
    expect(settingsTabFromLocation('', '#transcript-backup', null)).toBe('cloudSync');
  });

  it('focuses recovery after its async section mounts and can be cancelled', async () => {
    const stop = focusCloudSyncSection('#transcript-backup');
    const section = document.createElement('section');
    section.id = 'transcript-backup';
    section.tabIndex = -1;
    section.scrollIntoView = vi.fn();
    document.body.appendChild(section);
    await new Promise((resolve) => setTimeout(resolve, 0));
    expect(document.activeElement).toBe(section);
    expect(section.scrollIntoView).toHaveBeenCalled();
    stop();
    section.remove();

    const cancel = focusCloudSyncSection('#transcript-backup');
    cancel();
    document.body.appendChild(section);
    await new Promise((resolve) => setTimeout(resolve, 0));
    expect(document.activeElement).not.toBe(section);
    section.remove();
  });
});

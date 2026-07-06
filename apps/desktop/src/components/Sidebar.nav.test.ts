import { describe, expect, it } from 'vitest';
import { NAV_DESTINATIONS } from './Sidebar.js';

describe('five-surface IA (LUM-0034 phase C)', () => {
  it('exposes exactly the five surfaces in order', () => {
    expect(NAV_DESTINATIONS.map((d) => d.label)).toEqual([
      'Live',
      'Meetings',
      'Speakers',
      'Automations',
      'Settings',
    ]);
  });

  it('keeps existing route paths so deep links stay valid', () => {
    const byLabel = Object.fromEntries(NAV_DESTINATIONS.map((d) => [d.label, d.to]));
    expect(byLabel.Live).toBe('/'); // Home
    expect(byLabel.Meetings).toBe('/sessions'); // SessionsList
    expect(byLabel.Speakers).toBe('/voices-library'); // VoicesLibrary
    expect(byLabel.Automations).toBe('/automations'); // new scaffold
    expect(byLabel.Settings).toBe('/settings');
  });

  it('marks only Live as an exact match (index route)', () => {
    const live = NAV_DESTINATIONS.find((d) => d.label === 'Live');
    expect(live?.exact).toBe(true);
    expect(NAV_DESTINATIONS.filter((d) => d.exact)).toHaveLength(1);
  });
});

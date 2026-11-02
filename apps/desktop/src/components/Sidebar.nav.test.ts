import { describe, expect, it } from 'vitest';
import { NAV_DESTINATIONS } from './Sidebar.js';

describe('desktop navigation', () => {
  it('exposes AI chat alongside the existing surfaces', () => {
    expect(NAV_DESTINATIONS.map((d) => d.label)).toEqual([
      'Live',
      'Meetings',
      'AI chat',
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

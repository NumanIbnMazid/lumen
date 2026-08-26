import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it, vi } from 'vitest';

// Isolate the layout's OWN a11y shell (skip link + main landmark) from its
// auth/router-bound children — they are irrelevant to what we're locking.
vi.mock('./Sidebar.js', () => ({ Sidebar: () => null }));
vi.mock('./TopBar.js', () => ({ TopBar: () => null }));
vi.mock('../CommandPalette.js', () => ({ CommandPalette: () => null }));

const { DashboardLayout } = await import('./DashboardLayout.js');

// The operator console is navigated heavily by keyboard; without a skip link,
// every page load forces a tab through the whole sidebar (WCAG 2.4.1, Bypass
// Blocks, Level A). Lock the shell's bypass affordance so a layout refactor
// can't silently drop it.
const html = renderToStaticMarkup(
  <DashboardLayout
    pendingAlerts={0}
    storeBackend="postgres"
    lastRefresh={null}
    onRefresh={() => {}}
    refreshing={false}
  >
    <div>PAGE_BODY_MARKER</div>
  </DashboardLayout>
);

describe('DashboardLayout accessibility shell', () => {
  it('renders a skip-to-content link targeting #main', () => {
    expect(html).toContain('href="#main"');
    expect(html).toContain('Skip to content');
  });

  it('marks the content region as the focusable #main landmark', () => {
    expect(html).toMatch(/<main[^>]*id="main"[^>]*>/);
    expect(html).toContain('tabindex="-1"');
    expect(html).toContain('PAGE_BODY_MARKER');
  });

  it('places the skip link before the main content (first in DOM order)', () => {
    expect(html.indexOf('href="#main"')).toBeLessThan(html.indexOf('id="main"'));
  });
});

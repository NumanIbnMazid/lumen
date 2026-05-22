/**
 * Accessibility audit – runs axe-core against the main routes and reports
 * violations as test failures.
 *
 * Requires: @axe-core/playwright   (install via `pnpm add -D @axe-core/playwright`)
 * When not installed, tests are skipped with a clear message.
 */

import { expect, test } from '@playwright/test';
import { injectTauriMock } from '../setup/tauri-mock';

// Dynamically import so the test file still loads if the package is absent.
async function tryGetAxe() {
  try {
    const mod = await import('@axe-core/playwright');
    return mod.default ?? mod;
  } catch {
    return null;
  }
}

test.beforeEach(async ({ page }) => {
  await injectTauriMock(page);
});

const routes = ['/', '/sessions', '/settings'];

for (const route of routes) {
  test(`${route} has no critical accessibility violations`, async ({ page }) => {
    const AxeBuilder = await tryGetAxe();
    if (!AxeBuilder) {
      test.skip(true, '@axe-core/playwright not installed – run: pnpm add -D @axe-core/playwright');
      return;
    }

    await page.goto(route);
    await page.waitForLoadState('networkidle');

    const results = await new AxeBuilder({ page })
      .withTags(['wcag2a', 'wcag2aa'])
      .exclude('[class*="tooltip"], [class*="Tooltip"]')
      .analyze();

    const critical = results.violations.filter((v) => v.impact === 'critical');
    expect(
      critical,
      `Critical a11y violations on ${route}:\n${critical.map((v) => `  [${v.id}] ${v.description}`).join('\n')}`
    ).toHaveLength(0);
  });
}

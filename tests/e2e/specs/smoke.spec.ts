/**
 * Smoke tests – verify the app boots, renders its chrome, and is free of
 * hard JS errors on the most common entry points.
 *
 * Prerequisites:
 *   pnpm --filter @lumen/desktop dev:frontend   (or let Playwright auto-start it)
 */

import { expect, test } from '@playwright/test';
import { injectTauriMock } from '../setup/tauri-mock';

test.beforeEach(async ({ page }) => {
  await injectTauriMock(page);
});

test.describe('App shell', () => {
  test('loads the home page without JS errors', async ({ page }) => {
    const jsErrors: string[] = [];
    page.on('pageerror', (err) => jsErrors.push(err.message));

    await page.goto('/');
    await page.waitForLoadState('networkidle');

    expect(jsErrors, `JS errors on boot: ${jsErrors.join(', ')}`).toHaveLength(0);
  });

  test('renders the sidebar navigation', async ({ page }) => {
    await page.goto('/');
    await page.waitForLoadState('networkidle');

    // Sidebar is always rendered after firstRunComplete = true (mocked above).
    const sidebar = page.locator('nav, [class*="sidebar"], [class*="Sidebar"]').first();
    await expect(sidebar).toBeVisible({ timeout: 10_000 });
  });

  test('renders a main content area', async ({ page }) => {
    await page.goto('/');
    await page.waitForLoadState('networkidle');

    const main = page.locator('main').first();
    await expect(main).toBeVisible({ timeout: 10_000 });
  });

  test('page title is set', async ({ page }) => {
    await page.goto('/');
    await expect(page).toHaveTitle(/.+/);
  });
});

test.describe('First-run wizard', () => {
  test('shows the wizard when firstRunComplete is false', async ({ page }) => {
    await injectTauriMock(page, {
      get_settings: {
        theme: 'midnight',
        locale: 'en',
        firstRunComplete: false,
        cloudSyncEnabled: false,
        recordMicAudio: true,
        speechmaticsApiKey: null,
      },
    });

    await page.goto('/');
    await page.waitForLoadState('networkidle');

    // The FirstRunWizard renders a heading; confirm the main shell is NOT shown.
    const sidebar = page.locator('[class*="sidebar"], [class*="Sidebar"]').first();
    await expect(sidebar).not.toBeVisible({ timeout: 5_000 });
  });
});

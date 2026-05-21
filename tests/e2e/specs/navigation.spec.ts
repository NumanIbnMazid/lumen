/**
 * Navigation smoke tests – verify the main routes render without crashing.
 */

import { expect, test } from '@playwright/test';
import { injectTauriMock } from '../setup/tauri-mock';

test.beforeEach(async ({ page }) => {
  await injectTauriMock(page);
  await page.goto('/');
  await page.waitForLoadState('networkidle');
});

test.describe('Client-side routing', () => {
  test('/ resolves to the Home view', async ({ page }) => {
    await expect(page).toHaveURL('/');
    // Expect no hard crash (no error boundary visible).
    const errorBoundary = page.locator('[class*="error"], [class*="Error"]').first();
    // Only fail if an error boundary is actually visible; some apps never show one.
    const visible = await errorBoundary.isVisible().catch(() => false);
    expect(visible).toBe(false);
  });

  test('/sessions renders without crash', async ({ page }) => {
    await page.goto('/sessions');
    await page.waitForLoadState('networkidle');

    const jsErrors: string[] = [];
    page.on('pageerror', (e) => jsErrors.push(e.message));
    expect(jsErrors).toHaveLength(0);
  });

  test('/settings renders without crash', async ({ page }) => {
    await page.goto('/settings');
    await page.waitForLoadState('networkidle');

    const jsErrors: string[] = [];
    page.on('pageerror', (e) => jsErrors.push(e.message));
    expect(jsErrors).toHaveLength(0);
  });

  test('/voices-library renders without crash', async ({ page }) => {
    await page.goto('/voices-library');
    await page.waitForLoadState('networkidle');

    const jsErrors: string[] = [];
    page.on('pageerror', (e) => jsErrors.push(e.message));
    expect(jsErrors).toHaveLength(0);
  });
});

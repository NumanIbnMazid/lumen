import path from 'node:path';
import { defineConfig, devices } from '@playwright/test';

const ROOT = path.resolve(__dirname, '../..');

export default defineConfig({
  testDir: './specs',
  fullyParallel: false,
  forbidOnly: !!process.env.CI,
  retries: process.env.CI ? 2 : 0,
  workers: 1,
  reporter: [
    ['html', { outputFolder: path.join(ROOT, 'reports/playwright'), open: 'never' }],
    ['junit', { outputFile: path.join(ROOT, 'reports/e2e-results.xml') }],
    ['list'],
  ],
  use: {
    baseURL: 'http://localhost:1420',
    trace: 'on-first-retry',
    screenshot: 'only-on-failure',
    video: 'retain-on-failure',
  },
  projects: [
    {
      name: 'chromium',
      use: { ...devices['Desktop Chrome'] },
    },
  ],
  // Start the Vite dev server before running tests.
  // Requires `pnpm dev:frontend` to respond at localhost:1420.
  webServer: {
    command: 'pnpm --filter @lumen/desktop dev:frontend',
    url: 'http://localhost:1420',
    reuseExistingServer: !process.env.CI,
    timeout: 120_000,
    cwd: ROOT,
  },
});

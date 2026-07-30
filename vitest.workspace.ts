import { defineWorkspace } from 'vitest/config';

export default defineWorkspace([
  {
    test: {
      name: 'packages',
      include: ['packages/*/src/**/*.{test,spec}.ts'],
      environment: 'node',
      reporters: ['default', 'junit'],
      outputFile: { junit: 'reports/junit/packages.xml' },
      coverage: {
        provider: 'v8',
        include: ['packages/*/src/**'],
        exclude: ['**/*.test.ts', '**/*.spec.ts'],
        reporter: ['text', 'html', 'json', 'json-summary'],
        reportsDirectory: 'reports/coverage',
        thresholds: {
          lines: 50,
          functions: 40,
          branches: 40,
        },
      },
    },
  },
  {
    test: {
      name: 'api',
      include: ['apps/api/src/**/*.{test,spec}.ts', 'apps/api/scripts/**/*.{test,spec}.mjs'],
      environment: 'node',
      reporters: ['default', 'junit'],
      outputFile: { junit: 'reports/junit/api.xml' },
      coverage: {
        provider: 'v8',
        include: ['apps/api/src/**'],
        exclude: [
          '**/*.test.ts',
          '**/*.spec.ts',
          'apps/api/src/server.ts',
          'apps/api/src/index.ts',
        ],
        reporter: ['text', 'html', 'json', 'json-summary'],
        reportsDirectory: 'reports/coverage',
        thresholds: {
          lines: 35,
          functions: 35,
          branches: 55,
        },
      },
    },
  },
  {
    test: {
      name: 'desktop',
      include: ['apps/desktop/src/**/*.{test,spec}.{ts,tsx}'],
      environment: 'happy-dom',
      reporters: ['default', 'junit'],
      outputFile: { junit: 'reports/junit/desktop.xml' },
      coverage: {
        provider: 'v8',
        include: ['apps/desktop/src/**'],
        exclude: ['**/*.test.ts', '**/*.test.tsx', '**/*.spec.ts', '**/*.spec.tsx'],
        reporter: ['text', 'html', 'json', 'json-summary'],
        reportsDirectory: 'reports/coverage',
        thresholds: {
          lines: 30,
          functions: 20,
          branches: 20,
        },
      },
    },
  },
  // Dashboard + landing were authoring tests (74 total) that the root `pnpm test`
  // never ran — they weren't registered as workspace projects, so `verify.sh` and
  // CI (`pnpm test --coverage`) silently skipped them. Registering them here puts
  // their existing suites under the enforced gate. No coverage threshold yet
  // (only `lib/` is covered today); raise once component/page coverage grows.
  {
    test: {
      name: 'dashboard',
      include: ['apps/dashboard/src/**/*.{test,spec}.{ts,tsx}'],
      environment: 'node',
      reporters: ['default', 'junit'],
      outputFile: { junit: 'reports/junit/dashboard.xml' },
      coverage: {
        provider: 'v8',
        include: ['apps/dashboard/src/**'],
        exclude: ['**/*.test.ts', '**/*.test.tsx', '**/*.spec.ts', '**/*.spec.tsx'],
        reporter: ['text', 'html', 'json', 'json-summary'],
        reportsDirectory: 'reports/coverage',
      },
    },
  },
  {
    test: {
      name: 'landing',
      include: ['apps/landing/src/**/*.{test,spec}.{ts,tsx}'],
      environment: 'node',
      reporters: ['default', 'junit'],
      outputFile: { junit: 'reports/junit/landing.xml' },
      coverage: {
        provider: 'v8',
        include: ['apps/landing/src/**'],
        exclude: ['**/*.test.ts', '**/*.test.tsx', '**/*.spec.ts', '**/*.spec.tsx'],
        reporter: ['text', 'html', 'json', 'json-summary'],
        reportsDirectory: 'reports/coverage',
      },
    },
  },
]);

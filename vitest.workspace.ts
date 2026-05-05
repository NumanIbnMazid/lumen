import { defineWorkspace } from 'vitest/config';

export default defineWorkspace([
  {
    test: {
      name: 'packages',
      include: ['packages/*/src/**/*.{test,spec}.ts'],
      environment: 'node',
      coverage: {
        provider: 'v8',
        include: ['packages/*/src/**'],
        thresholds: {
          lines: 0,
        },
      },
    },
  },
  {
    test: {
      name: 'desktop',
      include: ['apps/desktop/src/**/*.{test,spec}.{ts,tsx}'],
      environment: 'happy-dom',
      coverage: {
        provider: 'v8',
        include: ['apps/desktop/src/**'],
        thresholds: {
          lines: 0,
        },
      },
    },
  },
]);

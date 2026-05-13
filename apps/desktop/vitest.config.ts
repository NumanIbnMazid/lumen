import { defineConfig } from 'vitest/config';

/** Keeps `pnpm test` from `apps/desktop` aligned with `vitest.workspace.ts` at the repo root. */
export default defineConfig({
  test: {
    environment: 'happy-dom',
    include: ['src/**/*.{test,spec}.{ts,tsx}'],
  },
});

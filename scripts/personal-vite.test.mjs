import assert from 'node:assert/strict';
import { mkdtemp, rm, writeFile } from 'node:fs/promises';
import { createRequire } from 'node:module';
import os from 'node:os';
import path from 'node:path';
import test from 'node:test';
import { fileURLToPath, pathToFileURL } from 'node:url';

const requireDesktop = createRequire(new URL('../apps/desktop/package.json', import.meta.url));
const viteEntry = path.join(
  path.dirname(requireDesktop.resolve('vite/package.json')),
  'dist/node/index.js'
);
const { resolveConfig } = await import(pathToFileURL(viteEntry).href);

test('personal frontend does not load a checkout environment file', async () => {
  const root = await mkdtemp(path.join(os.tmpdir(), 'lumen-personal-vite-'));
  const previous = process.env.LUMEN_PERSONAL_BUILD;
  try {
    await writeFile(
      path.join(root, '.env'),
      'VITE_LUMEN_REVIEW_SENTINEL=synthetic-managed-value\n'
    );
    process.env.LUMEN_PERSONAL_BUILD = '1';
    const config = await resolveConfig(
      {
        root,
        configFile: fileURLToPath(new URL('../apps/desktop/vite.config.ts', import.meta.url)),
        logLevel: 'silent',
      },
      'serve'
    );
    assert.equal(config.envDir, false);
    assert.equal(config.env.VITE_LUMEN_REVIEW_SENTINEL, undefined);
  } finally {
    if (previous === undefined) Reflect.deleteProperty(process.env, 'LUMEN_PERSONAL_BUILD');
    else process.env.LUMEN_PERSONAL_BUILD = previous;
    await rm(root, { recursive: true, force: true });
  }
});

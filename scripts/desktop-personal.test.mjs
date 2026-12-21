import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import test from 'node:test';
import { personalArguments, personalEnvironment } from './desktop-personal.mjs';

test('personal build excludes managed credentials while retaining signing and toolchain configuration', () => {
  const source = {
    PATH: '/synthetic/bin',
    CARGO_TARGET_DIR: '/synthetic/build',
    APPLE_SIGNING_IDENTITY: 'synthetic',
    LUMEN_API_URL: 'https://managed.invalid',
    LUMEN_SUPABASE_ANON_KEY: 'synthetic-key',
    LUMEN_CLOUD_SYNC_AUTH_TOKEN: 'synthetic-token',
    LUMEN_SONIOX_API_KEY: 'synthetic-vendor-key',
    VITE_LUMEN_API_URL: 'https://managed.invalid',
    LUMEN_MANAGED_RELEASE: '1',
  };
  const env = personalEnvironment(source);
  assert.equal(env.LUMEN_PERSONAL_BUILD, '1');
  assert.equal(env.LUMEN_MANAGED_RELEASE, '0');
  for (const key of [
    'LUMEN_API_URL',
    'LUMEN_SUPABASE_ANON_KEY',
    'LUMEN_CLOUD_SYNC_AUTH_TOKEN',
    'LUMEN_SONIOX_API_KEY',
    'VITE_LUMEN_API_URL',
  ])
    assert.equal(env[key], undefined);
  assert.equal(env.CARGO_TARGET_DIR, source.CARGO_TARGET_DIR);
  assert.equal(env.APPLE_SIGNING_IDENTITY, source.APPLE_SIGNING_IDENTITY);
  assert.equal(source.LUMEN_MANAGED_RELEASE, '1');
});

test('only documented desktop modes are accepted and target arguments are passed as argv', () => {
  assert.deepEqual(personalArguments(['build', '--target', 'aarch64-apple-darwin']), [
    '--filter',
    '@lumen/desktop',
    'exec',
    'tauri',
    'build',
    '--target',
    'aarch64-apple-darwin',
  ]);
  assert.deepEqual(personalArguments(['frontend']), ['--filter', '@lumen/desktop', 'dev:frontend']);
  assert.throws(() => personalArguments(['arbitrary-command']));
});

test('personal launch refuses replay isolation variables before stripping their authentication guards', () => {
  assert.throws(
    () =>
      personalEnvironment({
        LUMEN_TEST_REPLAY: '1',
        LUMEN_TEST_DATA_DIR: '/synthetic/replay',
        LUMEN_TEST_API_TOKEN: 'synthetic',
        LUMEN_TEST_API_USER_ID: 'synthetic-user',
      }),
    /isolated replay/
  );
  assert.throws(
    () => personalEnvironment({ LUMEN_TEST_DATA_DIR: '/synthetic/replay' }),
    /isolated replay/
  );
});

test('macOS bundle declares microphone usage description and hardened-runtime audio-input entitlement', () => {
  const tauriConf = JSON.parse(
    readFileSync(new URL('../apps/desktop/src-tauri/tauri.conf.json', import.meta.url), 'utf8')
  );
  assert.equal(tauriConf.bundle?.macOS?.infoPlist, 'Info.plist');
  assert.equal(tauriConf.bundle?.macOS?.entitlements, 'Entitlements.plist');

  const infoPlist = readFileSync(
    new URL('../apps/desktop/src-tauri/Info.plist', import.meta.url),
    'utf8'
  );
  assert.match(infoPlist, /<key>NSMicrophoneUsageDescription<\/key>/);

  const entitlements = readFileSync(
    new URL('../apps/desktop/src-tauri/Entitlements.plist', import.meta.url),
    'utf8'
  );
  assert.match(entitlements, /<key>com\.apple\.security\.device\.audio-input<\/key>\s*<true\/>/);
  assert.doesNotMatch(entitlements, /com\.apple\.security\.app-sandbox/);
});

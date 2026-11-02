// @vitest-environment happy-dom
import { invoke } from '@tauri-apps/api/core';
import { afterEach, expect, it, vi } from 'vitest';
import { installDevBrowserMock } from './devBrowserMock.js';

afterEach(() => vi.unstubAllEnvs());
it.each([
  ['false', false],
  ['true', true],
])('matches account setup to managed release flag %s', async (mode, configured) => {
  vi.stubEnv('VITE_LUMEN_MANAGED_RELEASE', mode);
  installDevBrowserMock();
  expect(await invoke('get_supabase_auth_status')).toEqual({
    signedIn: false,
    userId: null,
    userEmail: null,
    supabaseUrlConfigured: configured,
  });
});

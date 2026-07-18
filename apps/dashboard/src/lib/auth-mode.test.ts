import { describe, expect, it } from 'vitest';
import { dashboardAuthMode } from './auth-mode.js';

describe('dashboardAuthMode', () => {
  it('keeps the explicit development token for a loopback API', () => {
    expect(
      dashboardAuthMode({
        apiBase: 'http://127.0.0.1:8787',
        explicitDevToken: 'tok-admin',
        supabaseConfigured: true,
      })
    ).toBe('dev-token');
  });

  it('keeps Supabase authentication for a non-local control plane', () => {
    expect(
      dashboardAuthMode({
        apiBase: 'https://api.lumen.example',
        explicitDevToken: 'tok-admin',
        supabaseConfigured: true,
      })
    ).toBe('supabase');
  });

  it('uses a development token when Supabase is not configured', () => {
    expect(
      dashboardAuthMode({
        apiBase: 'https://api.lumen.example',
        explicitDevToken: undefined,
        supabaseConfigured: false,
      })
    ).toBe('dev-token');
  });
});

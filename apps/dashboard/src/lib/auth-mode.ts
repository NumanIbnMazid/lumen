export type DashboardAuthMode = 'dev-token' | 'supabase';

function isLoopbackApiBase(apiBase: string): boolean {
  try {
    const host = new URL(apiBase).hostname.toLowerCase();
    return host === 'localhost' || host === '127.0.0.1' || host === '::1';
  } catch {
    return false;
  }
}

/**
 * A configured browser Supabase session is useful for deployed admin consoles,
 * but cannot authenticate against the local API's development verifier. When
 * an operator explicitly configures a development token for a loopback API,
 * keep that local control plane usable even if the browser has a real Supabase
 * session from another Lumen environment.
 */
export function dashboardAuthMode(input: {
  apiBase: string;
  explicitDevToken: string | undefined;
  supabaseConfigured: boolean;
}): DashboardAuthMode {
  if (input.explicitDevToken?.trim() && isLoopbackApiBase(input.apiBase)) {
    return 'dev-token';
  }
  return input.supabaseConfigured ? 'supabase' : 'dev-token';
}

import { type Session, type SupabaseClient, createClient } from '@supabase/supabase-js';
import {
  type ReactNode,
  createContext,
  useCallback,
  useContext,
  useEffect,
  useMemo,
  useState,
} from 'react';
import { setAdminAccessToken } from './admin-api.js';
import { type DashboardAuthMode, dashboardAuthMode } from './auth-mode.js';

const SUPABASE_URL = import.meta.env.VITE_LUMEN_SUPABASE_URL ?? '';
const SUPABASE_ANON = import.meta.env.VITE_LUMEN_SUPABASE_ANON_KEY ?? '';
const DEV_TOKEN = import.meta.env.VITE_LUMEN_ADMIN_TOKEN ?? 'tok-admin';
const API_BASE = import.meta.env.VITE_LUMEN_API_URL ?? 'http://127.0.0.1:8787';

/** Comma-separated OAuth providers to show on the sign-in screen (e.g. google,apple). */
const OAUTH_PROVIDERS: OAuthProvider[] = (import.meta.env.VITE_LUMEN_OAUTH_PROVIDERS ?? 'google')
  .split(',')
  .map((s: string) => s.trim())
  .filter((s: string): s is OAuthProvider => s === 'google' || s === 'apple');

type AuthMode = DashboardAuthMode;
export type OAuthProvider = 'google' | 'apple';

interface AuthContextValue {
  mode: AuthMode;
  session: Session | null;
  loading: boolean;
  mfaRequired: boolean;
  oauthProviders: readonly OAuthProvider[];
  signIn: (email: string, password: string) => Promise<string | null>;
  signInWithOAuth: (provider: OAuthProvider) => Promise<string | null>;
  verifyMfa: (code: string) => Promise<string | null>;
  signOut: () => Promise<void>;
}

const AuthContext = createContext<AuthContextValue | null>(null);

function supabaseEnabled(): boolean {
  return Boolean(SUPABASE_URL && SUPABASE_ANON);
}

async function syncMfaRequirement(
  supabase: SupabaseClient,
  setMfaRequired: (v: boolean) => void,
  setMfaFactorId: (id: string | null) => void
): Promise<void> {
  const aal = await supabase.auth.mfa.getAuthenticatorAssuranceLevel();
  if (aal.data?.nextLevel === 'aal2' && aal.data.currentLevel !== 'aal2') {
    const factors = await supabase.auth.mfa.listFactors();
    const totp = factors.data?.totp.find((f) => f.status === 'verified');
    if (totp) {
      setMfaFactorId(totp.id);
      setMfaRequired(true);
      return;
    }
  }
  setMfaFactorId(null);
  setMfaRequired(false);
}

export function AuthProvider({ children }: { children: ReactNode }) {
  const mode = dashboardAuthMode({
    apiBase: API_BASE,
    explicitDevToken: import.meta.env.VITE_LUMEN_ADMIN_TOKEN,
    supabaseConfigured: supabaseEnabled(),
  });
  const supabase = useMemo(
    () =>
      mode === 'supabase'
        ? createClient(SUPABASE_URL, SUPABASE_ANON, {
            auth: {
              detectSessionInUrl: true,
              flowType: 'pkce',
              persistSession: true,
            },
          })
        : null,
    [mode]
  );
  const [session, setSession] = useState<Session | null>(null);
  const [loading, setLoading] = useState(mode === 'supabase');
  const [mfaRequired, setMfaRequired] = useState(false);
  const [mfaFactorId, setMfaFactorId] = useState<string | null>(null);

  const applyToken = useCallback((token: string | null) => {
    setAdminAccessToken(token ?? DEV_TOKEN);
  }, []);

  const hydrateSession = useCallback(
    async (next: Session | null) => {
      setSession(next);
      applyToken(next?.access_token ?? null);
      if (next && supabase) {
        await syncMfaRequirement(supabase, setMfaRequired, setMfaFactorId);
      } else {
        setMfaRequired(false);
        setMfaFactorId(null);
      }
    },
    [applyToken, supabase]
  );

  useEffect(() => {
    if (mode === 'dev-token') {
      applyToken(DEV_TOKEN);
      setLoading(false);
      return;
    }
    if (!supabase) return;

    supabase.auth
      .getSession()
      .then(({ data }) => hydrateSession(data.session))
      .finally(() => setLoading(false));

    const { data: sub } = supabase.auth.onAuthStateChange((_event, next) => {
      hydrateSession(next).catch(console.error);
    });
    return () => sub.subscription.unsubscribe();
  }, [applyToken, hydrateSession, mode, supabase]);

  const signIn = async (email: string, password: string): Promise<string | null> => {
    if (!supabase) return null;
    const { data, error } = await supabase.auth.signInWithPassword({ email, password });
    if (error) return error.message;
    await hydrateSession(data.session);
    return null;
  };

  const signInWithOAuth = async (provider: OAuthProvider): Promise<string | null> => {
    if (!supabase) return 'Supabase is not configured';
    const redirectTo = `${window.location.origin}${window.location.pathname}`;
    const { error } = await supabase.auth.signInWithOAuth({
      provider,
      options: { redirectTo },
    });
    return error?.message ?? null;
  };

  const verifyMfa = async (code: string): Promise<string | null> => {
    if (!supabase || !mfaFactorId) return 'MFA not initialized';
    const challenge = await supabase.auth.mfa.challenge({ factorId: mfaFactorId });
    if (challenge.error) return challenge.error.message;
    const verify = await supabase.auth.mfa.verify({
      factorId: mfaFactorId,
      challengeId: challenge.data.id,
      code,
    });
    if (verify.error) return verify.error.message;
    const { data } = await supabase.auth.getSession();
    await hydrateSession(data.session);
    return null;
  };

  const signOut = async () => {
    if (supabase) await supabase.auth.signOut();
    await hydrateSession(null);
    applyToken(mode === 'dev-token' ? DEV_TOKEN : null);
  };

  return (
    <AuthContext.Provider
      value={{
        mode,
        session,
        loading,
        mfaRequired,
        oauthProviders: OAUTH_PROVIDERS,
        signIn,
        signInWithOAuth,
        verifyMfa,
        signOut,
      }}
    >
      {children}
    </AuthContext.Provider>
  );
}

export function useAuth(): AuthContextValue {
  const ctx = useContext(AuthContext);
  if (!ctx) throw new Error('useAuth must be used within AuthProvider');
  return ctx;
}

export function isAdminSession(session: Session | null, mode: AuthMode): boolean {
  if (mode === 'dev-token') return true;
  const role = session?.user.app_metadata?.role;
  return role === 'admin';
}

export function oauthProviderLabel(provider: OAuthProvider): string {
  return provider === 'google' ? 'Google' : 'Apple';
}

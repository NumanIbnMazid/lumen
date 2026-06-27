import { type Session, createClient } from '@supabase/supabase-js';
import {
  type ReactNode,
  createContext,
  useCallback,
  useContext,
  useEffect,
  useMemo,
  useState,
} from 'react';

const SUPABASE_URL = import.meta.env.VITE_LUMEN_SUPABASE_URL ?? '';
const SUPABASE_ANON = import.meta.env.VITE_LUMEN_SUPABASE_ANON_KEY ?? '';

interface AuthContextValue {
  configured: boolean;
  session: Session | null;
  loading: boolean;
  accessToken: string | null;
  userId: string | null;
  email: string | null;
  signIn: (
    email: string,
    password: string
  ) => Promise<{ error: string | null; accessToken: string | null; userId: string | null }>;
  signUp: (
    email: string,
    password: string
  ) => Promise<{ error: string | null; accessToken: string | null; userId: string | null }>;
  signInWithOAuth: (provider: 'google' | 'apple', redirectPath?: string) => Promise<string | null>;
  signOut: () => Promise<void>;
}

const AuthContext = createContext<AuthContextValue | null>(null);

export function AuthProvider({ children }: { children: ReactNode }) {
  const configured = Boolean(SUPABASE_URL && SUPABASE_ANON);
  const supabase = useMemo(
    () =>
      configured
        ? createClient(SUPABASE_URL, SUPABASE_ANON, {
            auth: { detectSessionInUrl: true, flowType: 'pkce', persistSession: true },
          })
        : null,
    [configured]
  );
  const [session, setSession] = useState<Session | null>(null);
  const [loading, setLoading] = useState(configured);

  const hydrate = useCallback((next: Session | null) => {
    setSession(next);
  }, []);

  useEffect(() => {
    if (!supabase) {
      setLoading(false);
      return;
    }
    supabase.auth
      .getSession()
      .then(({ data }) => hydrate(data.session))
      .finally(() => setLoading(false));
    const { data: sub } = supabase.auth.onAuthStateChange((_event, next) => {
      hydrate(next);
    });
    return () => sub.subscription.unsubscribe();
  }, [hydrate, supabase]);

  const signIn = async (
    email: string,
    password: string
  ): Promise<{ error: string | null; accessToken: string | null; userId: string | null }> => {
    if (!supabase)
      return {
        error: 'Supabase is not configured (VITE_LUMEN_SUPABASE_*).',
        accessToken: null,
        userId: null,
      };
    const { data, error } = await supabase.auth.signInWithPassword({ email, password });
    if (error) return { error: error.message, accessToken: null, userId: null };
    hydrate(data.session);
    return {
      error: null,
      accessToken: data.session?.access_token ?? null,
      userId: data.session?.user.id ?? null,
    };
  };

  const signUp = async (
    email: string,
    password: string
  ): Promise<{ error: string | null; accessToken: string | null; userId: string | null }> => {
    if (!supabase)
      return {
        error: 'Supabase is not configured (VITE_LUMEN_SUPABASE_*).',
        accessToken: null,
        userId: null,
      };
    const { data, error } = await supabase.auth.signUp({ email, password });
    if (error) return { error: error.message, accessToken: null, userId: null };
    if (!data.session) {
      return {
        error: 'Check your email to confirm your account, then sign in.',
        accessToken: null,
        userId: null,
      };
    }
    hydrate(data.session);
    return {
      error: null,
      accessToken: data.session.access_token,
      userId: data.session.user.id,
    };
  };

  const signOut = async () => {
    if (supabase) await supabase.auth.signOut();
    hydrate(null);
  };

  const signInWithOAuth = async (
    provider: 'google' | 'apple',
    redirectPath = '/account'
  ): Promise<string | null> => {
    if (!supabase) return 'Supabase is not configured (VITE_LUMEN_SUPABASE_*).';
    const { error } = await supabase.auth.signInWithOAuth({
      provider,
      options: { redirectTo: `${window.location.origin}${redirectPath}` },
    });
    return error?.message ?? null;
  };

  return (
    <AuthContext.Provider
      value={{
        configured,
        session,
        loading,
        accessToken: session?.access_token ?? null,
        userId: session?.user.id ?? null,
        email: session?.user.email ?? null,
        signIn,
        signUp,
        signInWithOAuth,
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

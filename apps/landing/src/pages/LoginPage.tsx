import { useEffect, useState } from 'react';
import { Link, useLocation, useNavigate } from 'react-router-dom';
import { PageMain } from '../components/PageMain.js';
import { SiteHeader } from '../components/SiteHeader.js';
import { useAuth } from '../lib/auth.js';
import { applyDocumentHead } from '../lib/document-head.js';
import { LOGIN_META } from '../lib/landing-content.js';

export function LoginPage() {
  const { signIn, signUp, signInWithOAuth, configured } = useAuth();
  useEffect(() => applyDocumentHead(LOGIN_META), []);
  const navigate = useNavigate();
  const location = useLocation();
  const redirectTo = (location.state as { from?: string } | null)?.from ?? '/account';
  const [mode, setMode] = useState<'signin' | 'signup'>('signin');
  const [email, setEmail] = useState('');
  const [password, setPassword] = useState('');
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  const submit = async () => {
    setBusy(true);
    setError(null);
    const result =
      mode === 'signin' ? await signIn(email, password) : await signUp(email, password);
    setBusy(false);
    if (result.error) {
      setError(result.error);
      return;
    }
    navigate(redirectTo, { replace: true });
  };

  return (
    <div className="min-h-screen bg-gray-50">
      <SiteHeader />
      <PageMain className="mx-auto max-w-md px-6 py-16">
        <h1 className="text-2xl font-bold text-gray-900">
          {mode === 'signin' ? 'Sign in' : 'Create account'}
        </h1>
        <p className="mt-2 text-sm text-gray-600">
          Use the same email as the Lumen desktop app to sync your plan and usage.
        </p>
        {!configured ? (
          <p className="mt-6 rounded-lg border border-amber-200 bg-amber-50 px-4 py-3 text-sm text-amber-950">
            Supabase is not configured on this site.
          </p>
        ) : (
          <div className="mt-6 space-y-3 rounded-xl border border-gray-200 bg-white p-6 shadow-sm">
            <button
              type="button"
              disabled={busy}
              onClick={async () => {
                setBusy(true);
                setError(null);
                const err = await signInWithOAuth('google', redirectTo);
                if (err) {
                  setError(err);
                  setBusy(false);
                }
              }}
              className="w-full rounded-lg border border-gray-200 px-4 py-2 text-sm font-semibold text-gray-800 hover:bg-gray-50 disabled:opacity-50"
            >
              Continue with Google
            </button>
            <p className="text-center text-xs text-gray-400">or use email</p>
            <input
              type="email"
              className="w-full rounded-lg border border-gray-200 px-3 py-2 text-sm"
              placeholder="Email"
              value={email}
              onChange={(e) => setEmail(e.target.value)}
            />
            <input
              type="password"
              className="w-full rounded-lg border border-gray-200 px-3 py-2 text-sm"
              placeholder="Password"
              value={password}
              onChange={(e) => setPassword(e.target.value)}
            />
            {error ? (
              <p className="rounded-lg border border-rose-200 bg-rose-50 px-3 py-2 text-sm text-rose-800">
                {error}
              </p>
            ) : null}
            <button
              type="button"
              disabled={busy}
              onClick={() => void submit()}
              className="w-full rounded-lg bg-indigo-600 px-4 py-2 text-sm font-semibold text-white hover:bg-indigo-500 disabled:opacity-50"
            >
              {busy ? 'Please wait…' : mode === 'signin' ? 'Sign in' : 'Create account'}
            </button>
            <button
              type="button"
              className="w-full text-sm text-gray-600 underline"
              onClick={() => setMode(mode === 'signin' ? 'signup' : 'signin')}
            >
              {mode === 'signin'
                ? 'Need an account? Create one'
                : 'Already have an account? Sign in'}
            </button>
          </div>
        )}
        <p className="mt-6 text-center text-sm text-gray-500">
          <Link to="/" className="text-indigo-600 hover:underline">
            ← Back to home
          </Link>
        </p>
      </PageMain>
    </div>
  );
}

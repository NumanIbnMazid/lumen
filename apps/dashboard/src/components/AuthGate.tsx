import { type ReactNode, useState } from 'react';
import { Button } from '../components/ui/Button.js';
import { Card } from '../components/ui/Card.js';
import { Spinner } from '../components/ui/Spinner.js';
import { isAdminSession, oauthProviderLabel, useAuth } from '../lib/auth.js';

function MfaForm(props: {
  busy: boolean;
  error: string | null;
  mfaCode: string;
  setMfaCode: (v: string) => void;
  onVerify: () => void;
}) {
  return (
    <form
      className="space-y-4"
      onSubmit={(e) => {
        e.preventDefault();
        props.onVerify();
      }}
    >
      <p className="text-sm text-slate-600">Enter the 6-digit code from your authenticator app.</p>
      <input
        className="w-full rounded-lg border border-slate-200 px-3 py-2 font-mono text-sm"
        value={props.mfaCode}
        onChange={(e) => props.setMfaCode(e.target.value)}
        placeholder="123456"
        autoComplete="one-time-code"
        aria-label="6-digit authentication code"
      />
      {props.error ? <p className="text-sm text-rose-600">{props.error}</p> : null}
      <Button type="submit" disabled={props.busy} className="w-full">
        Verify MFA
      </Button>
    </form>
  );
}

function AccessDenied(props: { email?: string; onSignOut: () => void }) {
  return (
    <div className="space-y-4">
      <p className="text-sm text-slate-700">
        Signed in{props.email ? ` as ${props.email}` : ''}, but this account is not an admin.
      </p>
      <p className="text-sm text-slate-600">
        In Supabase, set <code className="text-xs">app_metadata.role</code> to{' '}
        <code className="text-xs">admin</code> for your user, then sign in again.
      </p>
      <Button variant="secondary" onClick={props.onSignOut} className="w-full">
        Sign out
      </Button>
    </div>
  );
}

function SignInForm(props: {
  auth: ReturnType<typeof useAuth>;
  busy: boolean;
  error: string | null;
  setBusy: (v: boolean) => void;
  setError: (v: string | null) => void;
}) {
  const [email, setEmail] = useState('');
  const [password, setPassword] = useState('');
  const { auth, busy, error, setBusy, setError } = props;
  const hasOAuth = auth.oauthProviders.length > 0;

  const onPasswordSubmit = async () => {
    setBusy(true);
    setError(null);
    const err = await auth.signIn(email, password);
    setBusy(false);
    if (err) setError(err);
  };

  return (
    <div className="space-y-4">
      {hasOAuth ? (
        <>
          <div className="space-y-2">
            {auth.oauthProviders.map((provider) => (
              <Button
                key={provider}
                type="button"
                variant="secondary"
                className="w-full"
                disabled={busy}
                onClick={async () => {
                  setBusy(true);
                  setError(null);
                  const err = await auth.signInWithOAuth(provider);
                  if (err) {
                    setError(err);
                    setBusy(false);
                  }
                }}
              >
                Continue with {oauthProviderLabel(provider)}
              </Button>
            ))}
          </div>
          <p className="text-center text-xs text-slate-400">or sign in with email</p>
        </>
      ) : null}
      <input
        type="email"
        className="w-full rounded-lg border border-slate-200 px-3 py-2 text-sm"
        placeholder="admin@example.com"
        value={email}
        onChange={(e) => setEmail(e.target.value)}
        autoComplete="username"
        aria-label="Admin email"
      />
      <input
        type="password"
        className="w-full rounded-lg border border-slate-200 px-3 py-2 text-sm"
        placeholder="Password"
        value={password}
        onChange={(e) => setPassword(e.target.value)}
        autoComplete="current-password"
        aria-label="Password"
      />
      {error ? <p className="text-sm text-rose-600">{error}</p> : null}
      <Button
        type="button"
        disabled={busy}
        className="w-full"
        onClick={() => void onPasswordSubmit()}
      >
        Sign in with password
      </Button>
      <p className="text-xs text-slate-500">
        SSO users: use <strong>Continue with Google</strong> (same account as the desktop app).
        Password sign-in is optional. Admin role: <code>app_metadata.role = admin</code>.
      </p>
    </div>
  );
}

export function AuthGate({ children }: { children: ReactNode }) {
  const auth = useAuth();
  const [mfaCode, setMfaCode] = useState('');
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  if (auth.loading) {
    return (
      <div className="flex min-h-screen items-center justify-center">
        <Spinner label="Checking session…" />
      </div>
    );
  }

  if (auth.mode === 'dev-token') {
    return <>{children}</>;
  }

  if (auth.mfaRequired) {
    return (
      <div className="flex min-h-screen items-center justify-center bg-slate-50 px-4">
        <Card className="w-full max-w-md" title="Verify MFA">
          <MfaForm
            busy={busy}
            error={error}
            mfaCode={mfaCode}
            setMfaCode={setMfaCode}
            onVerify={() => {
              setBusy(true);
              auth.verifyMfa(mfaCode).then((err) => {
                setBusy(false);
                if (err) setError(err);
              });
            }}
          />
        </Card>
      </div>
    );
  }

  if (auth.session && !isAdminSession(auth.session, auth.mode)) {
    return (
      <div className="flex min-h-screen items-center justify-center bg-slate-50 px-4">
        <Card className="w-full max-w-md" title="Access denied">
          <AccessDenied
            {...(auth.session.user.email ? { email: auth.session.user.email } : {})}
            onSignOut={() => auth.signOut().catch(console.error)}
          />
        </Card>
      </div>
    );
  }

  if (!auth.session || !isAdminSession(auth.session, auth.mode)) {
    return (
      <div className="flex min-h-screen items-center justify-center bg-slate-50 px-4">
        <Card className="w-full max-w-md" title="Lumen Admin sign-in">
          <SignInForm auth={auth} busy={busy} error={error} setBusy={setBusy} setError={setError} />
        </Card>
      </div>
    );
  }

  return <>{children}</>;
}

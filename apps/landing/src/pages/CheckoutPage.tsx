import { useEffect, useState } from 'react';
import { Link, useNavigate, useSearchParams } from 'react-router-dom';
import { PageMain } from '../components/PageMain.js';
import { SiteHeader } from '../components/SiteHeader.js';
import { claimTrial, fetchCheckoutConfig, syncCheckout } from '../lib/api.js';
import { useAuth } from '../lib/auth.js';
import { readCheckoutAuth, stashCheckoutAuth, stashPendingTxn } from '../lib/checkout-pending.js';
import { checkoutPlanStatus } from '../lib/checkout-plan.js';
import { applyDocumentHead } from '../lib/document-head.js';
import { CHECKOUT_META } from '../lib/landing-content.js';
import {
  type PaddleCheckoutEvent,
  formatPaddleEvent,
  loadPaddleScript,
  openPaddleCheckout,
  setPaddleEventHandler,
} from '../lib/paddle.js';

function missingPriceMessage(planSlug: string, revisionId?: string): string {
  if (planSlug === 'trial') {
    return 'The free trial does not use Paddle checkout. Use “Claim free trial” below instead.';
  }
  const revisionHint = revisionId ? ` (${revisionId})` : ` (e.g. rev_${planSlug}_1)`;
  return `No Paddle price mapped for plan “${planSlug}”. Checkout uses the product slug (?plan=${planSlug}), not a revision id. In the admin dashboard open Plans → edit the latest public revision${revisionHint} and paste the Paddle price id (pri_…). LUMEN_PADDLE_PRICES_JSON is optional fallback keyed by revision id, e.g. {"rev_starter_1":"pri_…"}.`;
}

export function CheckoutPage() {
  useEffect(() => applyDocumentHead(CHECKOUT_META), []);
  const navigate = useNavigate();
  const {
    session,
    loading: authLoading,
    accessToken,
    userId,
    email: sessionEmail,
    signIn,
    signUp,
    signInWithOAuth,
    configured,
  } = useAuth();
  const isLoggedIn = Boolean(session && accessToken && userId);
  const [params] = useSearchParams();
  const planSlug = params.get('plan') ?? 'starter';
  const isTrial = planSlug === 'trial';
  const [email, setEmail] = useState('');
  const [password, setPassword] = useState('');
  const [authMode, setAuthMode] = useState<'signin' | 'signup'>('signin');
  const [error, setError] = useState<string | null>(null);
  const [success, setSuccess] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [config, setConfig] = useState<Awaited<ReturnType<typeof fetchCheckoutConfig>> | null>(
    null
  );
  const [paddleReady, setPaddleReady] = useState(false);
  const [paddleLog, setPaddleLog] = useState<PaddleCheckoutEvent[]>([]);

  useEffect(() => {
    if (isTrial) return;
    setPaddleEventHandler((event) => {
      setPaddleLog((prev) => [event, ...prev].slice(0, 12));
      if (
        event.name === 'checkout.error' ||
        event.name === 'checkout.payment.failed' ||
        event.name === 'checkout.payment.error'
      ) {
        setError(
          formatPaddleEvent(
            event,
            config?.defaultCheckoutUrl
              ? { defaultCheckoutUrl: config.defaultCheckoutUrl }
              : undefined
          )
        );
      }
      if (event.name === 'checkout.completed') {
        setSuccess('Payment complete — linking your plan…');
        setError(null);
        const txnId = event.data?.transaction_id;
        if (txnId) stashPendingTxn(txnId);
        void (async () => {
          const auth =
            readCheckoutAuth() ?? (accessToken && userId ? { accessToken, userId } : null);
          if (txnId && auth?.accessToken) {
            const synced = await syncCheckout(auth.accessToken, txnId);
            navigate(synced.ok ? '/account?activated=1' : '/account?pending=1', { replace: true });
            return;
          }
          navigate('/account?pending=1', { replace: true });
        })();
      }
    });
    return () => setPaddleEventHandler(undefined);
  }, [isTrial, config?.defaultCheckoutUrl, accessToken, userId, navigate]);

  useEffect(() => {
    if (isTrial) return;
    let cancelled = false;
    fetchCheckoutConfig()
      .then((c) => {
        if (!cancelled) setConfig(c);
      })
      .catch(console.error);
    loadPaddleScript()
      .then(() => {
        if (!cancelled) setPaddleReady(true);
      })
      .catch(console.error);
    return () => {
      cancelled = true;
    };
  }, [isTrial]);

  useEffect(() => {
    if (sessionEmail) setEmail(sessionEmail);
  }, [sessionEmail]);

  const signInOrUp = async (): Promise<{ userId: string; accessToken: string } | null> => {
    if (!configured) {
      setError('Supabase is not configured on the landing app (VITE_LUMEN_SUPABASE_*).');
      return null;
    }
    if (accessToken && userId) {
      return { userId, accessToken };
    }
    const result =
      authMode === 'signin' ? await signIn(email, password) : await signUp(email, password);
    if (result.error || !result.accessToken || !result.userId) {
      setError(
        result.error ?? (authMode === 'signin' ? 'Sign in failed' : 'Account creation failed')
      );
      return null;
    }
    return { userId: result.userId, accessToken: result.accessToken };
  };

  const claimFreeTrial = async () => {
    setBusy(true);
    setError(null);
    setSuccess(null);
    try {
      const auth = await signInOrUp();
      if (!auth) return;
      const result = await claimTrial(auth.accessToken);
      if (!result.ok) {
        const copy: Record<string, string> = {
          already_claimed: 'This account already used its free trial.',
          device_used: 'This device already claimed a trial.',
          has_subscription: 'You already have an active subscription.',
        };
        setError(copy[result.reason] ?? result.reason);
        return;
      }
      setSuccess(
        `Trial activated — ${result.minutes} minutes and ${result.aiCredits.toLocaleString()} AI credits. Open the Lumen desktop app and sign in with the same email.`
      );
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    } finally {
      setBusy(false);
    }
  };

  const checkout = async () => {
    setBusy(true);
    setError(null);
    setSuccess(null);
    try {
      if (!config?.paddleClientToken) {
        setError(
          'Paddle client token missing from the API. Add LUMEN_PADDLE_CLIENT_TOKEN to the repo root .env (not landing .env), restart pnpm dev:cloud, and confirm the API log shows “paddle checkout: test_…”.'
        );
        return;
      }
      if (!paddleReady) {
        setError('Paddle is still loading. Wait a moment and try again.');
        return;
      }
      const price = config.prices.find((p) => p.planSlug === planSlug);
      if (!price?.paddlePriceId) {
        setError(missingPriceMessage(planSlug, price?.revisionId));
        return;
      }

      const auth = await signInOrUp();
      if (!auth) return;

      stashCheckoutAuth(auth);

      openPaddleCheckout({
        token: config.paddleClientToken,
        environment: config.paddleEnvironment,
        priceId: price.paddlePriceId,
        customData: { user_id: auth.userId, plan_revision_id: price.revisionId },
        customerEmail: sessionEmail ?? email,
      });
      if (import.meta.env.DEV) {
        console.info('[lumen checkout]', {
          environment: config.paddleEnvironment,
          planSlug,
          revisionId: price.revisionId,
          priceId: price.paddlePriceId,
          userId: auth.userId,
        });
      }
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    } finally {
      setBusy(false);
    }
  };

  // Guard: the plan comes from `?plan=`, so a stale/typo'd link can request a plan that
  // doesn't exist. Once config has loaded and confirms the slug isn't a real plan, show a
  // clear "unknown plan" state instead of a "Checkout — <bogus>" form + pay button.
  if (checkoutPlanStatus(planSlug, config) === 'unknown') {
    return (
      <div className="min-h-screen bg-gray-50">
        <SiteHeader />
        <PageMain className="mx-auto max-w-lg px-6 py-16">
          <h1 className="text-2xl font-bold">Unknown plan</h1>
          <p className="mt-2 text-sm text-gray-600">
            “{planSlug}” isn’t a plan we offer. Pick a plan from the pricing page to continue.
          </p>
          <Link
            to="/#pricing"
            className="mt-6 inline-block rounded-lg bg-indigo-600 px-4 py-2 text-sm font-semibold text-white hover:bg-indigo-700"
          >
            See pricing
          </Link>
        </PageMain>
      </div>
    );
  }

  return (
    <div className="min-h-screen bg-gray-50">
      <SiteHeader />
      <PageMain className="mx-auto max-w-lg px-6 py-16">
        <Link to="/" className="text-sm text-indigo-600 hover:underline">
          ← Back to pricing
        </Link>
        <h1 className="mt-4 text-2xl font-bold">
          {isTrial ? 'Start free trial' : `Checkout — ${planSlug}`}
        </h1>
        <p className="mt-2 text-sm text-gray-600">
          {isTrial
            ? isLoggedIn
              ? 'Claim 60 free minutes on your account. No payment — trial is not sold through Paddle.'
              : 'Create an account to claim 60 free minutes. No payment — trial is not sold through Paddle.'
            : isLoggedIn
              ? 'You are signed in. Continue to Paddle to complete payment. Your subscription activates when the webhook lands.'
              : 'Sign in (or create an account) then complete payment via Paddle. Your subscription activates when the webhook lands.'}
        </p>
        {!isTrial && config?.paddleClientToken ? (
          <PaddleSetupCallout
            environment={config.paddleEnvironment}
            defaultCheckoutUrl={config.defaultCheckoutUrl}
          />
        ) : null}
        <div className="mt-6 space-y-3 rounded-xl border border-gray-200 bg-white p-6">
          {authLoading ? (
            <p className="text-sm text-gray-500">Checking sign-in…</p>
          ) : isLoggedIn ? (
            <div className="rounded-lg border border-indigo-100 bg-indigo-50 px-3 py-2 text-sm text-indigo-950">
              <p>
                Signed in as <span className="font-medium">{sessionEmail}</span>
              </p>
              <Link to="/account" className="mt-1 inline-block text-xs text-indigo-700 underline">
                View account
              </Link>
            </div>
          ) : (
            <>
              <button
                type="button"
                disabled={busy}
                onClick={async () => {
                  setBusy(true);
                  setError(null);
                  const err = await signInWithOAuth('google', `/checkout?plan=${planSlug}`);
                  if (err) {
                    setError(err);
                    setBusy(false);
                  }
                }}
                className="w-full rounded-lg border border-gray-200 px-3 py-2 text-sm font-semibold text-gray-800 hover:bg-gray-50 disabled:opacity-50"
              >
                Continue with Google
              </button>
              <p className="text-center text-xs text-gray-400">or use email</p>
              <div className="grid grid-cols-2 rounded-lg border border-gray-200 p-1 text-xs">
                <button
                  type="button"
                  className={`rounded-md px-2 py-1.5 ${
                    authMode === 'signin' ? 'bg-gray-900 text-white' : 'text-gray-600'
                  }`}
                  onClick={() => setAuthMode('signin')}
                >
                  Sign in
                </button>
                <button
                  type="button"
                  className={`rounded-md px-2 py-1.5 ${
                    authMode === 'signup' ? 'bg-gray-900 text-white' : 'text-gray-600'
                  }`}
                  onClick={() => setAuthMode('signup')}
                >
                  Create account
                </button>
              </div>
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
              <p className="text-xs text-gray-500">
                {authMode === 'signin'
                  ? 'Use the same account as the desktop app.'
                  : 'We will create your account before opening Paddle checkout.'}{' '}
                <Link
                  to="/login"
                  state={{ from: `/checkout?plan=${planSlug}` }}
                  className="text-indigo-600 underline"
                >
                  Full sign-in page
                </Link>
              </p>
            </>
          )}
          {error ? (
            <div className="rounded-lg border border-rose-200 bg-rose-50 px-3 py-2 text-sm text-rose-800">
              <p className="whitespace-pre-line">{error}</p>
              {error.includes('Default payment link') && config?.defaultCheckoutUrl ? (
                <button
                  type="button"
                  className="mt-2 text-xs font-medium text-rose-900 underline"
                  onClick={() => void navigator.clipboard.writeText(config.defaultCheckoutUrl)}
                >
                  Copy Default payment link URL
                </button>
              ) : null}
            </div>
          ) : null}
          {success ? <p className="text-sm text-emerald-700">{success}</p> : null}
          <button
            type="button"
            disabled={busy || authLoading}
            onClick={() => void (isTrial ? claimFreeTrial() : checkout())}
            className="w-full rounded-lg bg-indigo-600 px-4 py-2 text-sm font-semibold text-white hover:bg-indigo-500 disabled:opacity-50"
          >
            {busy
              ? isTrial
                ? 'Claiming trial…'
                : 'Opening checkout…'
              : isTrial
                ? 'Claim free trial'
                : 'Continue to payment'}
          </button>
        </div>

        {!isTrial && import.meta.env.DEV && config ? (
          <details className="mt-6 rounded-lg border border-dashed border-gray-300 bg-gray-50 p-4 text-xs text-gray-600">
            <summary className="cursor-pointer font-medium text-gray-800">
              Paddle debug (dev)
            </summary>
            <dl className="mt-3 space-y-1 font-mono">
              <div>
                <dt className="inline text-gray-500">environment: </dt>
                <dd className="inline">{config.paddleEnvironment}</dd>
              </div>
              <div>
                <dt className="inline text-gray-500">token: </dt>
                <dd className="inline">{config.paddleClientToken?.slice(0, 12)}…</dd>
              </div>
              <div>
                <dt className="inline text-gray-500">defaultCheckoutUrl: </dt>
                <dd className="inline break-all">{config.defaultCheckoutUrl}</dd>
              </div>
              {config.prices
                .filter((p) => p.planSlug === planSlug)
                .map((p) => (
                  <div key={p.revisionId}>
                    <dt className="inline text-gray-500">checkout row: </dt>
                    <dd className="inline">
                      {p.planSlug} → {p.revisionId} → {p.paddlePriceId ?? 'missing'}
                    </dd>
                  </div>
                ))}
            </dl>
            <p className="mt-3 text-gray-500">
              Open DevTools → Console and filter <code>[paddle]</code>. Errors also appear above the
              button. Common fixes: approved domain in Paddle, Default payment link set, matching
              sandbox/live token + price id.
            </p>
            {paddleLog.length > 0 ? (
              <ul className="mt-2 max-h-40 overflow-y-auto space-y-1">
                {paddleLog.map((e, i) => (
                  <li key={`${e.name}-${i}`} className="break-all">
                    <span className="text-gray-500">{e.name}</span>
                    {e.code ? ` · ${e.code}` : ''}
                    {e.detail ? ` — ${e.detail}` : ''}
                  </li>
                ))}
              </ul>
            ) : null}
          </details>
        ) : null}
      </PageMain>
    </div>
  );
}

function PaddleSetupCallout(props: {
  environment: 'sandbox' | 'production';
  defaultCheckoutUrl: string;
}) {
  const dashboard =
    props.environment === 'sandbox'
      ? 'https://sandbox-vendors.paddle.com/checkout-settings'
      : 'https://vendors.paddle.com/checkout-settings';
  return (
    <aside className="mt-6 rounded-xl border border-amber-200 bg-amber-50 px-4 py-3 text-sm text-amber-950">
      <p className="font-semibold">One-time Paddle setup required</p>
      <ol className="mt-2 list-decimal space-y-1 pl-5 text-xs leading-relaxed">
        <li>
          Open{' '}
          <a className="underline" href={dashboard} target="_blank" rel="noreferrer">
            Checkout settings
          </a>{' '}
          ({props.environment} dashboard).
        </li>
        <li>
          Set <strong>Default payment link</strong> to:
          <code className="mt-1 block break-all rounded bg-white/80 px-2 py-1 text-[11px]">
            {props.defaultCheckoutUrl}
          </code>
        </li>
        {props.environment === 'sandbox' ? (
          <li>
            <strong>Skip Website approval</strong> in Sandbox — it only accepts real domains (not{' '}
            <code>localhost</code> or <code>127.0.0.1</code>). Sandbox checkouts work without it.
          </li>
        ) : (
          <li>
            Under <strong>Website approval</strong>, add your production domain only (e.g.{' '}
            <code>lumen.app</code> — no <code>https://</code> or paths).
          </li>
        )}
      </ol>
      <button
        type="button"
        className="mt-3 text-xs font-medium underline"
        onClick={() => void navigator.clipboard.writeText(props.defaultCheckoutUrl)}
      >
        Copy Default payment link
      </button>
    </aside>
  );
}

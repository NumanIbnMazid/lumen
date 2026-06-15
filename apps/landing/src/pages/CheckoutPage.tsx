import { createClient } from '@supabase/supabase-js';
import { useEffect, useState } from 'react';
import { Link, useSearchParams } from 'react-router-dom';
import { claimTrial, fetchCheckoutConfig } from '../lib/api.js';
import {
  type PaddleCheckoutEvent,
  formatPaddleEvent,
  loadPaddleScript,
  openPaddleCheckout,
  setPaddleEventHandler,
} from '../lib/paddle.js';

const SUPABASE_URL = import.meta.env.VITE_LUMEN_SUPABASE_URL ?? '';
const SUPABASE_ANON = import.meta.env.VITE_LUMEN_SUPABASE_ANON_KEY ?? '';

function missingPriceMessage(planSlug: string, revisionId?: string): string {
  if (planSlug === 'trial') {
    return 'The free trial does not use Paddle checkout. Use “Claim free trial” below instead.';
  }
  const revisionHint = revisionId ? ` (${revisionId})` : ` (e.g. rev_${planSlug}_1)`;
  return `No Paddle price mapped for plan “${planSlug}”. Checkout uses the product slug (?plan=${planSlug}), not a revision id. In the admin dashboard open Plans → edit the latest public revision${revisionHint} and paste the Paddle price id (pri_…). LUMEN_PADDLE_PRICES_JSON is optional fallback keyed by revision id, e.g. {"rev_starter_1":"pri_…"}.`;
}

export function CheckoutPage() {
  const [params] = useSearchParams();
  const planSlug = params.get('plan') ?? 'starter';
  const isTrial = planSlug === 'trial';
  const [email, setEmail] = useState('');
  const [password, setPassword] = useState('');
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
      if (event.name === 'checkout.error' || event.name === 'checkout.payment.failed') {
        setError(formatPaddleEvent(event));
      }
    });
    return () => setPaddleEventHandler(undefined);
  }, [isTrial]);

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

  const signInOrUp = async (): Promise<{ userId: string; accessToken: string } | null> => {
    if (!SUPABASE_URL || !SUPABASE_ANON) {
      setError('Supabase is not configured on the landing app (VITE_LUMEN_SUPABASE_*).');
      return null;
    }
    const supabase = createClient(SUPABASE_URL, SUPABASE_ANON);
    const { data, error: signErr } = await supabase.auth.signInWithPassword({ email, password });
    if (!signErr && data.session) {
      return { userId: data.user.id, accessToken: data.session.access_token };
    }
    const signUp = await supabase.auth.signUp({ email, password });
    if (signUp.error) {
      setError(signUp.error.message);
      return null;
    }
    if (!signUp.data.session) {
      setError('Check your email to confirm your account, then sign in again.');
      return null;
    }
    return {
      userId: signUp.data.user?.id ?? 'guest',
      accessToken: signUp.data.session.access_token,
    };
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

      openPaddleCheckout({
        token: config.paddleClientToken,
        environment: config.paddleEnvironment,
        priceId: price.paddlePriceId,
        customData: { user_id: auth.userId, plan_revision_id: price.revisionId },
        customerEmail: email,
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

  return (
    <main className="mx-auto max-w-lg px-6 py-16">
      <Link to="/" className="text-sm text-indigo-600 hover:underline">
        ← Back to pricing
      </Link>
      <h1 className="mt-4 text-2xl font-bold">
        {isTrial ? 'Start free trial' : `Checkout — ${planSlug}`}
      </h1>
      <p className="mt-2 text-sm text-gray-600">
        {isTrial
          ? 'Create an account to claim 60 free minutes. No payment — trial is not sold through Paddle.'
          : 'Sign in (or create an account) then complete payment via Paddle. Your subscription activates when the webhook lands.'}
      </p>
      <div className="mt-6 space-y-3 rounded-xl border border-gray-200 bg-white p-6">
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
        {error ? <p className="text-sm text-rose-600">{error}</p> : null}
        {success ? <p className="text-sm text-emerald-700">{success}</p> : null}
        <button
          type="button"
          disabled={busy}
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
          <summary className="cursor-pointer font-medium text-gray-800">Paddle debug (dev)</summary>
          <dl className="mt-3 space-y-1 font-mono">
            <div>
              <dt className="inline text-gray-500">environment: </dt>
              <dd className="inline">{config.paddleEnvironment}</dd>
            </div>
            <div>
              <dt className="inline text-gray-500">token: </dt>
              <dd className="inline">{config.paddleClientToken?.slice(0, 12)}…</dd>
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
    </main>
  );
}

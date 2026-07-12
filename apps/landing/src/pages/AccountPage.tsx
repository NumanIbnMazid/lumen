import type { AccountSummaryResponse, PortalSessionRequest } from '@lumen/shared-contracts';
import { useCallback, useEffect, useState } from 'react';
import { Link, useSearchParams } from 'react-router-dom';
import { AuthGate } from '../components/AuthGate.js';
import { PageMain } from '../components/PageMain.js';
import { SiteHeader } from '../components/SiteHeader.js';
import {
  createPortalSession,
  fetchAccount,
  fetchBillingStatus,
  fetchMyExport,
  syncCheckout,
} from '../lib/api.js';
import { useAuth } from '../lib/auth.js';
import { clearCheckoutPending, readPendingTxn } from '../lib/checkout-pending.js';
import { applyDocumentHead } from '../lib/document-head.js';
import { ACCOUNT_META } from '../lib/landing-content.js';

function formatDate(ms: number): string {
  return new Date(ms).toLocaleDateString(undefined, {
    year: 'numeric',
    month: 'short',
    day: 'numeric',
  });
}

function formatStatus(status: string): string {
  return status.replace('_', ' ');
}

function activationFailureMessage(reason: string | null): string {
  switch (reason) {
    case 'paddle_api_not_configured':
      return 'The API server is missing LUMEN_PADDLE_API_KEY, so Lumen cannot pull your subscription from Paddle after checkout. Add it to the repo root .env, restart the API, then click Refresh.';
    case 'subscription_pending':
      return 'Paddle is still creating your subscription. Wait a moment and click Refresh, or open the billing portal below to confirm payment went through.';
    case 'missing_plan_revision':
      return 'Checkout did not include a plan revision id. Try checkout again from the pricing page; if this persists, contact support.';
    case 'forbidden':
      return 'This purchase is linked to a different account. Sign in with the same email you used at checkout.';
    case 'transaction_not_found':
      return 'Could not find the Paddle transaction. Open the billing portal below to confirm your subscription, or try checkout again.';
    default:
      return 'Payment went through but your plan is not active yet. Click Refresh, or open the billing portal below. Local dev needs LUMEN_PADDLE_API_KEY and a restarted API.';
  }
}

function UsageBar(props: { label: string; used: number; total: number; unit: string }) {
  const pct = props.total > 0 ? Math.min(100, Math.round((props.used / props.total) * 100)) : 0;
  return (
    <div>
      <div className="flex justify-between text-sm">
        <span className="font-medium text-gray-700">{props.label}</span>
        <span className="text-gray-500">
          {props.used.toLocaleString()} / {props.total.toLocaleString()} {props.unit}
        </span>
      </div>
      <div className="mt-1 h-2 overflow-hidden rounded-full bg-gray-100">
        <div className="h-full rounded-full bg-indigo-500" style={{ width: `${pct}%` }} />
      </div>
    </div>
  );
}

function AccountContent() {
  const { accessToken, email } = useAuth();
  const [params, setParams] = useSearchParams();
  const [account, setAccount] = useState<AccountSummaryResponse | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [loading, setLoading] = useState(true);
  const [portalBusy, setPortalBusy] = useState<PortalSessionRequest['intent'] | null>(null);
  const [exporting, setExporting] = useState(false);
  const [activating, setActivating] = useState(
    () =>
      params.get('activated') === '1' ||
      params.get('pending') === '1' ||
      params.get('checkout') === 'complete'
  );
  const [activationError, setActivationError] = useState<string | null>(null);

  const reload = useCallback(
    (opts?: { silent?: boolean }) => {
      if (!accessToken) return;
      if (!opts?.silent) setLoading(true);
      return fetchAccount(accessToken)
        .then(setAccount)
        .catch((e) => setError(e instanceof Error ? e.message : String(e)))
        .finally(() => {
          if (!opts?.silent) setLoading(false);
        });
    },
    [accessToken]
  );

  useEffect(() => {
    void reload();
  }, [reload]);

  useEffect(() => {
    if (!accessToken || !activating) return;
    let cancelled = false;
    let attempts = 0;
    const pendingTxn = readPendingTxn();

    const poll = async () => {
      attempts += 1;
      try {
        if (pendingTxn) {
          const synced = await syncCheckout(accessToken, pendingTxn);
          if (!synced.ok && synced.reason !== 'subscription_pending') {
            if (cancelled) return;
            setActivationError(synced.reason);
          }
        }
        await reload({ silent: true });
        const status = await fetchBillingStatus(accessToken);
        if (cancelled) return;
        if (status.active) {
          clearCheckoutPending();
          setActivating(false);
          setActivationError(null);
          setParams({}, { replace: true });
          return;
        }
        if (attempts < 20) {
          window.setTimeout(() => void poll(), 2000);
        } else {
          setActivating(false);
          setActivationError((prev) => prev ?? 'activation_timeout');
        }
      } catch {
        if (!cancelled && attempts < 20) window.setTimeout(() => void poll(), 2000);
        else if (!cancelled) {
          setActivating(false);
          setActivationError((prev) => prev ?? 'activation_timeout');
        }
      }
    };

    void poll();
    return () => {
      cancelled = true;
    };
  }, [accessToken, activating, reload, setParams]);

  const openPortal = async (intent: PortalSessionRequest['intent']) => {
    if (!accessToken) return;
    setPortalBusy(intent);
    setError(null);
    try {
      const { url } = await createPortalSession(accessToken, intent);
      window.location.assign(url);
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    } finally {
      setPortalBusy(null);
    }
  };

  // GDPR data portability (LUM-0041): fetch the caller's redacted cloud export
  // and save it as a JSON file. Transcripts/audio stay on-device (exported there).
  const downloadMyData = async () => {
    if (!accessToken) return;
    setExporting(true);
    setError(null);
    try {
      const data = await fetchMyExport(accessToken);
      const blob = new Blob([JSON.stringify(data, null, 2)], { type: 'application/json' });
      const url = URL.createObjectURL(blob);
      const a = document.createElement('a');
      a.href = url;
      a.download = 'lumen-data-export.json';
      a.click();
      URL.revokeObjectURL(url);
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    } finally {
      setExporting(false);
    }
  };

  if (loading) {
    return (
      <PageMain className="mx-auto max-w-4xl px-6 py-16 text-center text-sm text-gray-500">
        Loading your account…
      </PageMain>
    );
  }

  if (!account) {
    return (
      <PageMain className="mx-auto max-w-4xl px-6 py-16">
        <p className="text-sm text-rose-700">{error ?? 'Could not load account.'}</p>
      </PageMain>
    );
  }

  const { entitlement, subscription, trial, paymentMethods, planOptions, billing } = account;
  const hasActivePlan =
    entitlement.planSlug !== 'none' &&
    (entitlement.status === 'active' || entitlement.status === 'trialing');
  const cardSavedNoPlan = paymentMethods.length > 0 && !hasActivePlan;

  const currentPlan =
    subscription?.plan ??
    planOptions.find((p) => p.isCurrent)?.plan ??
    planOptions.find((p) => p.plan.planSlug === entitlement.planSlug)?.plan;

  return (
    <PageMain className="mx-auto max-w-4xl px-6 py-10">
      <div className="flex flex-wrap items-end justify-between gap-4">
        <div>
          <h1 className="text-2xl font-bold text-gray-900">Account</h1>
          <p className="mt-1 text-sm text-gray-600">{email}</p>
        </div>
        <div className="flex items-center gap-4">
          <button
            type="button"
            onClick={() => void downloadMyData()}
            disabled={exporting}
            className="text-sm text-indigo-600 hover:underline disabled:opacity-50"
          >
            {exporting ? 'Preparing…' : 'Download my data'}
          </button>
          <button
            type="button"
            onClick={() => reload()}
            className="text-sm text-indigo-600 hover:underline"
          >
            Refresh
          </button>
        </div>
      </div>

      {error ? (
        <p className="mt-4 rounded-lg border border-rose-200 bg-rose-50 px-3 py-2 text-sm text-rose-800">
          {error}
        </p>
      ) : null}

      {hasActivePlan ? (
        <p className="mt-4 rounded-lg border border-emerald-200 bg-emerald-50 px-4 py-3 text-sm text-emerald-900">
          Your <strong>{currentPlan?.displayName ?? entitlement.planSlug}</strong> plan is active.
          Open the Lumen desktop app and sign in with the same email to use your quota.
        </p>
      ) : activating ? (
        <p className="mt-4 rounded-lg border border-indigo-200 bg-indigo-50 px-4 py-3 text-sm text-indigo-950">
          Payment received — activating your plan… This usually takes a few seconds.
        </p>
      ) : activationError ? (
        <p className="mt-4 rounded-lg border border-amber-200 bg-amber-50 px-4 py-3 text-sm text-amber-950">
          {activationFailureMessage(activationError)}
        </p>
      ) : cardSavedNoPlan ? (
        <p className="mt-4 rounded-lg border border-amber-200 bg-amber-50 px-4 py-3 text-sm text-amber-950">
          Paddle saved your card (you may have got a “payment details saved” email), but Lumen does
          not show an active plan yet. Click <strong>Refresh</strong> above, or open{' '}
          <strong>Billing portal</strong> below to confirm the subscription. Local dev also needs{' '}
          <code className="text-xs">LUMEN_PADDLE_API_KEY</code> in the repo root{' '}
          <code className="text-xs">.env</code> so checkout can link your purchase.
        </p>
      ) : null}

      <section className="mt-8 grid gap-6 lg:grid-cols-2">
        <div className="rounded-xl border border-gray-200 bg-white p-6 shadow-sm">
          <h2 className="text-lg font-semibold text-gray-900">Current plan</h2>
          <dl className="mt-4 space-y-2 text-sm">
            <div className="flex justify-between gap-4">
              <dt className="text-gray-500">Plan</dt>
              <dd className="font-medium text-gray-900">
                {activating && !hasActivePlan
                  ? 'Activating…'
                  : (currentPlan?.displayName ?? entitlement.planSlug)}
              </dd>
            </div>
            <div className="flex justify-between gap-4">
              <dt className="text-gray-500">Status</dt>
              <dd className="capitalize text-gray-900">
                {activating && !hasActivePlan ? 'pending' : formatStatus(entitlement.status)}
              </dd>
            </div>
            <div className="flex justify-between gap-4">
              <dt className="text-gray-500">Revision</dt>
              <dd className="font-mono text-xs text-gray-700">{entitlement.planRevisionId}</dd>
            </div>
            <div className="flex justify-between gap-4">
              <dt className="text-gray-500">Period ends</dt>
              <dd className="text-gray-900">{formatDate(entitlement.periodEnd)}</dd>
            </div>
            {subscription?.subscription.canceledAt ? (
              <div className="flex justify-between gap-4">
                <dt className="text-gray-500">Canceled</dt>
                <dd className="text-gray-900">
                  {formatDate(subscription.subscription.canceledAt)}
                </dd>
              </div>
            ) : null}
            {currentPlan && currentPlan.priceUsd > 0 ? (
              <div className="flex justify-between gap-4">
                <dt className="text-gray-500">Price</dt>
                <dd className="text-gray-900">
                  ${currentPlan.priceUsd}/{currentPlan.billingInterval}
                </dd>
              </div>
            ) : null}
          </dl>
          {trial ? (
            <p className="mt-4 rounded-lg bg-indigo-50 px-3 py-2 text-xs text-indigo-900">
              Free trial claimed {formatDate(trial.claimedAt)} — {trial.minutes} min,{' '}
              {trial.aiCredits.toLocaleString()} AI credits.
            </p>
          ) : null}
        </div>

        <div className="rounded-xl border border-gray-200 bg-white p-6 shadow-sm">
          <h2 className="text-lg font-semibold text-gray-900">Usage this period</h2>
          <div className="mt-4 space-y-4">
            <UsageBar
              label="Transcription"
              used={entitlement.minutesUsed}
              total={entitlement.includedMinutes}
              unit="min"
            />
            <UsageBar
              label="AI credits"
              used={entitlement.aiCreditsUsed}
              total={entitlement.aiCredits}
              unit="credits"
            />
          </div>
          <p className="mt-4 text-xs text-gray-500">
            Open the Lumen desktop app while signed in to use your quota. Entitlements refresh
            automatically.
          </p>
        </div>
      </section>

      <section className="mt-8 rounded-xl border border-gray-200 bg-white p-6 shadow-sm">
        <div className="flex flex-wrap items-center justify-between gap-3">
          <h2 className="text-lg font-semibold text-gray-900">Saved payment methods</h2>
          {billing.portalAvailable ? (
            <button
              type="button"
              disabled={portalBusy !== null}
              onClick={() => void openPortal('update_payment')}
              className="rounded-lg border border-gray-300 px-3 py-1.5 text-sm font-medium text-gray-700 hover:bg-gray-50 disabled:opacity-50"
            >
              {portalBusy === 'update_payment' ? 'Opening…' : 'Add / update card'}
            </button>
          ) : null}
        </div>
        {paymentMethods.length === 0 ? (
          <p className="mt-4 text-sm text-gray-600">
            {billing.message ?? 'No saved cards yet. Complete checkout to save a payment method.'}
          </p>
        ) : (
          <ul className="mt-4 divide-y divide-gray-100">
            {paymentMethods.map((pm) => (
              <li key={pm.id} className="flex items-center justify-between py-3 text-sm">
                <span className="font-medium capitalize text-gray-900">
                  {pm.cardBrand ?? pm.type}
                  {pm.last4 ? ` •••• ${pm.last4}` : ''}
                </span>
                <span className="text-gray-500">
                  {pm.expiryMonth && pm.expiryYear
                    ? `Exp ${String(pm.expiryMonth).padStart(2, '0')}/${pm.expiryYear}`
                    : ''}
                </span>
              </li>
            ))}
          </ul>
        )}
      </section>

      <section className="mt-8 rounded-xl border border-gray-200 bg-white p-6 shadow-sm">
        <h2 className="text-lg font-semibold text-gray-900">Plans</h2>
        <p className="mt-1 text-sm text-gray-600">
          Your pinned revision stays active until you change plans. Upgrades open secure Paddle
          checkout.
        </p>
        <ul className="mt-4 space-y-3">
          {planOptions.map(({ plan, isCurrent, paddlePriceId }) => (
            <li
              key={plan.id}
              className={`flex flex-wrap items-center justify-between gap-3 rounded-lg border px-4 py-3 ${
                isCurrent ? 'border-indigo-300 bg-indigo-50' : 'border-gray-200'
              }`}
            >
              <div>
                <p className="font-medium text-gray-900">
                  {plan.displayName}
                  {isCurrent ? (
                    <span className="ml-2 rounded-full bg-indigo-600 px-2 py-0.5 text-xs text-white">
                      Current
                    </span>
                  ) : null}
                </p>
                <p className="text-xs text-gray-500">
                  {plan.includedMinutes.toLocaleString()} min · {plan.aiCredits.toLocaleString()} AI
                  credits · ${plan.priceUsd}/{plan.billingInterval}
                </p>
              </div>
              {!isCurrent && subscription ? (
                <button
                  type="button"
                  disabled={!billing.portalAvailable || portalBusy !== null}
                  onClick={() => void openPortal('overview')}
                  className="rounded-lg bg-gray-900 px-3 py-1.5 text-sm font-medium text-white hover:bg-gray-700 disabled:opacity-50"
                >
                  Change in portal
                </button>
              ) : !isCurrent && paddlePriceId ? (
                <Link
                  to={`/checkout?plan=${encodeURIComponent(plan.planSlug)}`}
                  className="rounded-lg bg-gray-900 px-3 py-1.5 text-sm font-medium text-white hover:bg-gray-700"
                >
                  Switch
                </Link>
              ) : null}
            </li>
          ))}
        </ul>
        {!trial && entitlement.status === 'canceled' && entitlement.planSlug === 'none' ? (
          <Link
            to="/checkout?plan=trial"
            className="mt-4 inline-block text-sm font-medium text-indigo-600 hover:underline"
          >
            Claim free trial →
          </Link>
        ) : null}
      </section>

      <section className="mt-8 rounded-xl border border-gray-200 bg-white p-6 shadow-sm">
        <h2 className="text-lg font-semibold text-gray-900">Billing & invoices</h2>
        <p className="mt-1 text-sm text-gray-600">
          View transaction history, download invoices, and manage your subscription in Paddle&apos;s
          secure portal.
        </p>
        {billing.message && !billing.portalAvailable ? (
          <p className="mt-3 text-sm text-amber-800">{billing.message}</p>
        ) : null}
        <div className="mt-4 flex flex-wrap gap-3">
          <button
            type="button"
            disabled={!billing.portalAvailable || portalBusy !== null}
            onClick={() => void openPortal('overview')}
            className="rounded-lg bg-indigo-600 px-4 py-2 text-sm font-semibold text-white hover:bg-indigo-500 disabled:opacity-50"
          >
            {portalBusy === 'overview' ? 'Opening…' : 'Billing portal'}
          </button>
          <button
            type="button"
            disabled={!billing.portalAvailable || portalBusy !== null}
            onClick={() => void openPortal('cancel')}
            className="rounded-lg border border-gray-300 px-4 py-2 text-sm font-medium text-gray-700 hover:bg-gray-50 disabled:opacity-50"
          >
            {portalBusy === 'cancel' ? 'Opening…' : 'Cancel subscription'}
          </button>
        </div>
      </section>
    </PageMain>
  );
}

export function AccountPage() {
  useEffect(() => applyDocumentHead(ACCOUNT_META), []);
  return (
    <div className="min-h-screen bg-gray-50">
      <SiteHeader />
      <AuthGate>
        <AccountContent />
      </AuthGate>
    </div>
  );
}

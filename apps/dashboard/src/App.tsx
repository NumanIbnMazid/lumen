import {
  DEFAULT_PLAN_REVISIONS,
  type DetectedDrift,
  SEED_RATE_CARDS,
  detectDrift,
} from '@lumen/billing-core';
import {
  type AdminMarginRowVM,
  buildAdminMarginRows,
  formatUsd,
} from '@lumen/pricing-presentation';
import { type ReactNode, useMemo, useState } from 'react';

// Production wires these to `/admin/plans` and `/admin/rate-cards` (admin JWT +
// MFA). Bundling the catalogue keeps the shell usable while the API is stubbed.
const marginRows = buildAdminMarginRows(DEFAULT_PLAN_REVISIONS, SEED_RATE_CARDS);

const HEALTH_STYLE: Record<AdminMarginRowVM['health'], string> = {
  good: 'bg-emerald-100 text-emerald-700',
  thin: 'bg-amber-100 text-amber-700',
  loss: 'bg-rose-100 text-rose-700',
};

function MarginTable() {
  return (
    <table className="w-full border-collapse text-sm">
      <thead>
        <tr className="border-b border-gray-200 text-left text-gray-500">
          <th className="py-2">Plan</th>
          <th>Price</th>
          <th>COGS @ full use</th>
          <th>Net revenue</th>
          <th>Gross margin</th>
          <th>Break-even</th>
          <th>Health</th>
        </tr>
      </thead>
      <tbody>
        {marginRows.map((row) => (
          <tr key={row.revisionId} className="border-b border-gray-100">
            <td className="py-2 font-medium text-gray-900">{row.name}</td>
            <td>{row.priceLabel}</td>
            <td>{row.cogsAtFullUtilLabel}</td>
            <td>{row.netRevenueLabel}</td>
            <td>{row.grossMarginLabel}</td>
            <td>{row.breakEvenHoursLabel}</td>
            <td>
              <span
                className={`rounded-full px-2 py-1 text-xs font-semibold ${HEALTH_STYLE[row.health]}`}
              >
                {row.health}
              </span>
            </td>
          </tr>
        ))}
      </tbody>
    </table>
  );
}

function RateCardTable() {
  return (
    <table className="w-full border-collapse text-sm">
      <thead>
        <tr className="border-b border-gray-200 text-left text-gray-500">
          <th className="py-2">Provider</th>
          <th>SKU</th>
          <th>Unit</th>
          <th>Cost</th>
          <th>Source</th>
        </tr>
      </thead>
      <tbody>
        {SEED_RATE_CARDS.map((c) => (
          <tr key={c.id} className="border-b border-gray-100">
            <td className="py-2">{c.provider}</td>
            <td className="font-mono text-xs">{c.sku}</td>
            <td>{c.unit}</td>
            <td>{formatUsd(c.unitCostUsd, 4)}</td>
            <td className="text-gray-500">{c.source}</td>
          </tr>
        ))}
      </tbody>
    </table>
  );
}

function DriftChecker() {
  const skus = useMemo(
    () => SEED_RATE_CARDS.map((c) => ({ id: c.id, label: `${c.provider} / ${c.sku} (${c.unit})` })),
    []
  );
  const [cardId, setCardId] = useState(SEED_RATE_CARDS[0]?.id ?? '');
  const [observed, setObserved] = useState('0.56');
  const [result, setResult] = useState<DetectedDrift | null | 'none'>(null);

  function run() {
    const card = SEED_RATE_CARDS.find((c) => c.id === cardId);
    if (!card) return;
    const drift = detectDrift({ card, observedUnitCostUsd: Number.parseFloat(observed) || 0 });
    setResult(drift ?? 'none');
  }

  return (
    <div className="space-y-3">
      <div className="flex flex-wrap items-end gap-3">
        <label className="flex flex-col text-sm">
          <span className="text-gray-500">Rate card</span>
          <select
            value={cardId}
            onChange={(e) => setCardId(e.target.value)}
            className="mt-1 rounded border border-gray-300 px-2 py-1"
          >
            {skus.map((s) => (
              <option key={s.id} value={s.id}>
                {s.label}
              </option>
            ))}
          </select>
        </label>
        <label className="flex flex-col text-sm">
          <span className="text-gray-500">Observed unit cost (USD)</span>
          <input
            value={observed}
            onChange={(e) => setObserved(e.target.value)}
            className="mt-1 w-32 rounded border border-gray-300 px-2 py-1"
            inputMode="decimal"
          />
        </label>
        <button
          type="button"
          onClick={run}
          className="rounded-lg bg-gray-900 px-4 py-2 text-sm font-semibold text-white hover:bg-gray-700"
        >
          Check drift
        </button>
      </div>
      {result === 'none' && (
        <p className="text-sm text-emerald-700">No significant drift (under 5%).</p>
      )}
      {result && result !== 'none' && (
        <p className="text-sm text-rose-700">
          Drift detected: {result.previousUnitCostUsd} → {result.observedUnitCostUsd} (
          {(result.deltaFraction * 100).toFixed(1)}%). Propose a new plan revision for new
          subscribers; existing subscriptions stay grandfathered.
        </p>
      )}
    </div>
  );
}

function Section({ title, children }: { title: string; children: ReactNode }) {
  return (
    <section className="rounded-2xl border border-gray-200 bg-white p-6 shadow-sm">
      <h2 className="mb-4 text-lg font-semibold text-gray-900">{title}</h2>
      {children}
    </section>
  );
}

export function App() {
  return (
    <main className="min-h-screen bg-gray-50 text-gray-900">
      <header className="border-b border-gray-200 bg-white">
        <div className="mx-auto flex max-w-6xl items-center justify-between px-6 py-4">
          <h1 className="text-xl font-bold">Lumen Admin</h1>
          <span className="text-sm text-gray-500">Plans · Economics · Providers</span>
        </div>
      </header>
      <div className="mx-auto max-w-6xl space-y-6 px-6 py-8">
        <Section title="Plan economics (full-utilization margin)">
          <MarginTable />
        </Section>
        <Section title="Provider rate cards">
          <RateCardTable />
        </Section>
        <Section title="Vendor price-drift checker">
          <DriftChecker />
        </Section>
      </div>
    </main>
  );
}

import type { VendorUsagePeriodMode } from '@lumen/shared-contracts';
import { useMemo } from 'react';
import {
  VENDOR_PERIOD_OPTIONS,
  defaultCustomRange,
  epochToUtcDateInput,
  utcDateInputToEpoch,
} from '../../lib/vendor-period.js';
import { Button } from '../ui/Button.js';
import { FormField } from '../ui/FormField.js';

export type VendorPeriodState =
  | { mode: Exclude<VendorUsagePeriodMode, 'custom'> }
  | { mode: 'custom'; from: number; to: number };

export function VendorPeriodSelector({
  value,
  onChange,
  onApply,
  applying,
}: {
  value: VendorPeriodState;
  onChange: (next: VendorPeriodState) => void;
  onApply: () => void;
  applying?: boolean;
}) {
  const customFrom = value.mode === 'custom' ? epochToUtcDateInput(value.from) : '';
  const customTo = value.mode === 'custom' ? epochToUtcDateInput(value.to) : '';

  const customPreview = useMemo(() => {
    if (value.mode !== 'custom') return null;
    return `${customFrom} → ${customTo} UTC`;
  }, [value, customFrom, customTo]);

  return (
    <div className="rounded-xl border border-slate-200 bg-white p-4">
      <div className="mb-3 flex flex-wrap items-center justify-between gap-2">
        <div>
          <p className="text-sm font-semibold text-slate-900">Reporting period</p>
          <p className="text-xs text-slate-500">
            Internal ledger and reconciliation use the selected UTC window. Paddle billing cycles
            below are always current.
          </p>
        </div>
        <Button variant="secondary" onClick={onApply} disabled={applying}>
          {applying ? 'Loading…' : 'Apply period'}
        </Button>
      </div>

      <div className="flex flex-wrap gap-2">
        {VENDOR_PERIOD_OPTIONS.map((opt) => (
          <Button
            key={opt.mode}
            variant={value.mode === opt.mode ? 'primary' : 'secondary'}
            onClick={() => {
              if (opt.mode === 'custom') {
                const range = defaultCustomRange();
                onChange({ mode: 'custom', ...range });
              } else {
                onChange({ mode: opt.mode });
              }
            }}
          >
            {opt.label}
          </Button>
        ))}
      </div>

      <ul className="mt-3 grid gap-1 text-xs text-slate-500 sm:grid-cols-2">
        {VENDOR_PERIOD_OPTIONS.map((opt) => (
          <li key={`hint-${opt.mode}`}>
            <span className="font-medium text-slate-700">{opt.label}:</span> {opt.shortHint}
          </li>
        ))}
      </ul>

      {value.mode === 'custom' ? (
        <div className="mt-4 grid gap-4 border-t border-slate-100 pt-4 sm:grid-cols-2">
          <FormField label="From (UTC)" hint="Inclusive start date">
            <input
              type="date"
              className="w-full rounded-lg border border-slate-200 px-3 py-2 text-sm"
              value={customFrom}
              onChange={(e) => {
                const from = utcDateInputToEpoch(e.target.value);
                const to = value.mode === 'custom' ? value.to : from + 86_400_000;
                onChange({ mode: 'custom', from, to: Math.max(to, from + 86_400_000) });
              }}
            />
          </FormField>
          <FormField label="To (UTC)" hint="Exclusive end — first day after range">
            <input
              type="date"
              className="w-full rounded-lg border border-slate-200 px-3 py-2 text-sm"
              value={customTo}
              onChange={(e) => {
                const endDay = utcDateInputToEpoch(e.target.value);
                const to = endDay + 86_400_000;
                const from = value.mode === 'custom' ? value.from : endDay - 30 * 86_400_000;
                onChange({ mode: 'custom', from, to });
              }}
            />
          </FormField>
          {customPreview ? (
            <p className="text-xs text-slate-500 sm:col-span-2">Selected: {customPreview}</p>
          ) : null}
        </div>
      ) : null}
    </div>
  );
}

export function vendorPeriodToQuery(state: VendorPeriodState) {
  if (state.mode === 'custom') {
    return { period: 'custom' as const, from: state.from, to: state.to };
  }
  return { period: state.mode };
}

export function defaultVendorPeriodState(): VendorPeriodState {
  return { mode: 'speechmatics_prior_invoice' };
}

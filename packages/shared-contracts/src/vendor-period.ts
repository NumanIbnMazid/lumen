import { z } from 'zod';
import { EpochMs } from './primitives.js';

export const VENDOR_USAGE_PERIOD_MODES = [
  /** Current UTC calendar month (1st 00:00 UTC → next month 1st). */
  'calendar_mtd',
  /** Previous full UTC calendar month. */
  'calendar_last_month',
  /** Same window as last month — label matches Speechmatics portal “due” invoice row. */
  'speechmatics_prior_invoice',
  /** Same window as MTD — label matches Speechmatics portal “accruing” row. */
  'speechmatics_accruing',
  /** Explicit from/to (epoch ms, UTC). */
  'custom',
] as const;

export const VendorUsagePeriodMode = z.enum(VENDOR_USAGE_PERIOD_MODES);
export type VendorUsagePeriodMode = z.infer<typeof VendorUsagePeriodMode>;

export const VendorUsagePeriodQuery = z
  .object({
    period: VendorUsagePeriodMode.optional(),
    from: EpochMs.optional(),
    to: EpochMs.optional(),
  })
  .superRefine((data, ctx) => {
    if (data.period === 'custom') {
      if (data.from === undefined) {
        ctx.addIssue({
          code: 'custom',
          message: 'from required for custom period',
          path: ['from'],
        });
      }
      if (data.to === undefined) {
        ctx.addIssue({ code: 'custom', message: 'to required for custom period', path: ['to'] });
      }
      if (data.from !== undefined && data.to !== undefined && data.from >= data.to) {
        ctx.addIssue({ code: 'custom', message: 'from must be before to', path: ['from'] });
      }
    }
  });
export type VendorUsagePeriodQuery = z.infer<typeof VendorUsagePeriodQuery>;

export interface ResolvedVendorUsagePeriod {
  mode: VendorUsagePeriodMode;
  periodStart: number;
  periodEnd: number;
  label: string;
  description: string;
  speechmaticsPortalHint: string;
}

// @lumen/pricing-presentation — view-models shared by the landing pricing page
// and the admin dashboard. Pure: turns plan revisions + rate cards into
// display-ready structures. No React, no HTTP.

export { formatPercent, formatUsd, minutesLabel } from './format.js';
export {
  buildPricingCards,
  type FeatureRowVM,
  type PricingCardVM,
} from './pricing-cards.js';
export {
  type AdminMarginRowVM,
  buildAdminMarginRows,
} from './admin-margins.js';
export {
  formatRateCardLabel,
  formatRateCardUnit,
  formatRateCardUnitCost,
} from './rate-cards.js';

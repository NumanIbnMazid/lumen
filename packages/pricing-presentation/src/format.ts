/** Formatting helpers shared by the landing pricing page and the admin dashboard. */

export function formatUsd(amount: number, fractionDigits = 2): string {
  return `$${amount.toFixed(fractionDigits)}`;
}

export function formatPercent(fraction: number, fractionDigits = 1): string {
  return `${(fraction * 100).toFixed(fractionDigits)}%`;
}

/** Human label for an included-minutes allowance, preferring whole hours. */
export function minutesLabel(minutes: number): string {
  if (minutes < 60) return `${minutes} min`;
  const hours = minutes / 60;
  const rounded = Number.isInteger(hours) ? hours.toString() : hours.toFixed(1);
  return `${rounded} hr`;
}

export function formatWhen(ms: number | null): string {
  if (ms === null) return 'Never';
  return new Date(ms).toLocaleString();
}

export function formatUsd(amount: number): string {
  return new Intl.NumberFormat(undefined, {
    style: 'currency',
    currency: 'USD',
    minimumFractionDigits: 2,
    maximumFractionDigits: 2,
  }).format(amount);
}

export function formatMinutes(minutes: number): string {
  if (minutes >= 60) {
    const hrs = minutes / 60;
    return hrs % 1 === 0 ? `${hrs} hr` : `${hrs.toFixed(1)} hr`;
  }
  return `${minutes} min`;
}

export function formatPercentUsed(used: number, included: number): number {
  if (included <= 0) return used > 0 ? 100 : 0;
  return Math.min(100, Math.round((used / included) * 100));
}

export function progressClass(pct: number): 'normal' | 'warn' | 'danger' {
  if (pct >= 90) return 'danger';
  if (pct >= 75) return 'warn';
  return 'normal';
}

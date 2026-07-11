// Pure presentation helpers for the retention-status card (LUM-0041). Kept out of
// the component so the window/severity formatting is unit-testable.
import type { BadgeTone } from './health-view.js';

/** A retention window in days rendered as the largest whole unit (years/months/days). */
export function formatRetentionWindow(days: number): string {
  if (days > 0 && days % 365 === 0) {
    const y = days / 365;
    return `${y} year${y === 1 ? '' : 's'}`;
  }
  if (days > 0 && days % 30 === 0) {
    const m = days / 30;
    return `${m} month${m === 1 ? '' : 's'}`;
  }
  return `${days} days`;
}

/** How many rows are past retention, or an em dash when the category has no count yet. */
export function retentionCountLabel(expiredCount: number | null): string {
  return expiredCount === null ? '—' : expiredCount.toLocaleString();
}

/** Badge tone: amber when rows are past retention (debt), green when clean, neutral when uncounted. */
export function retentionTone(expiredCount: number | null): BadgeTone {
  if (expiredCount === null) return 'neutral';
  return expiredCount > 0 ? 'warn' : 'success';
}

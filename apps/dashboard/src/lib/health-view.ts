// Presentation helpers for the API `/health` readiness widget (LUM-0022).
// Pure mapping of health strings → Badge tones, kept out of the component so the
// status→colour policy is unit-testable.

export type BadgeTone = 'neutral' | 'success' | 'warn' | 'danger' | 'info';

/** Overall API status → tone. `ok` is green, `degraded` is red, unknown neutral. */
export function overallHealthTone(status: string): BadgeTone {
  if (status === 'ok') return 'success';
  if (status === 'degraded') return 'danger';
  return 'neutral';
}

/** Per-component status → tone. A hard failure is red, a missing optional is amber. */
export function componentTone(value: string): BadgeTone {
  switch (value) {
    case 'ok':
    case 'configured':
      return 'success';
    case 'error':
      return 'danger';
    case 'missing':
      return 'warn';
    default:
      return 'neutral';
  }
}

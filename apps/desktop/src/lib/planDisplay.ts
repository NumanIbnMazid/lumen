import type { EntitlementSnapshot } from '@lumen/shared-contracts';

const PLAN_LABELS: Record<string, string> = {
  none: 'No plan',
  trial: 'Free trial',
  starter: 'Starter',
  pro: 'Pro',
  team: 'Team',
};

export function formatPlanName(planSlug: string): string {
  const key = planSlug.trim().toLowerCase();
  if (PLAN_LABELS[key]) return PLAN_LABELS[key];
  if (!key || key === 'none') return 'No plan';
  return key.charAt(0).toUpperCase() + key.slice(1);
}

export function formatPlanStatus(status: string): string {
  return status.replace(/_/g, ' ');
}

export function planStatusPillClass(status: string): string {
  switch (status) {
    case 'active':
      return 'lumen-pill lumen-pill-success';
    case 'trialing':
      return 'lumen-pill lumen-pill-info';
    case 'past_due':
      return 'lumen-pill lumen-pill-warn';
    case 'canceled':
      return 'lumen-pill lumen-pill-neutral';
    default:
      return 'lumen-pill lumen-pill-neutral';
  }
}

export function formatPeriodEnd(ms: number): string {
  return new Date(ms).toLocaleDateString(undefined, {
    year: 'numeric',
    month: 'short',
    day: 'numeric',
  });
}

export function formatQuota(n: number, unit: string): string {
  return `${n.toLocaleString()} ${unit}`;
}

export function planFeatureSummary(features: EntitlementSnapshot['features']): string[] {
  const out: string[] = [];
  if (features.cloudSync) out.push('Cloud sync');
  if (features.aiAssistant) out.push('AI assistant');
  if (features.batchReprocess) out.push('Batch reprocess');
  if (features.export) out.push('Export');
  if (features.teamAdmin) out.push('Team admin');
  return out;
}

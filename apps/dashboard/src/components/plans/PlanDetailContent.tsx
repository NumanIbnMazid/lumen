import { formatUsd } from '@lumen/pricing-presentation';
import type { PlanRevision } from '@lumen/shared-contracts';
import { formatMinutes } from '../../lib/format.js';
import { Badge } from '../ui/Badge.js';
import { DetailGrid, DetailSection } from '../ui/DetailDrawer.js';

function featureList(plan: PlanRevision): string[] {
  const flags = plan.features;
  const out: string[] = [];
  if (flags.aiAssistant) out.push('AI assistant');
  if (flags.batchReprocess) out.push('Batch reprocess');
  if (flags.cloudSync) out.push('Cloud sync');
  if (flags.export) out.push('Export');
  if (flags.teamAdmin) out.push('Team admin');
  return out;
}

export function PlanDetailContent({
  plan,
  subscriberCount = 0,
}: {
  plan: PlanRevision;
  subscriberCount?: number;
}) {
  const features = featureList(plan);

  return (
    <>
      <DetailSection title="Pricing">
        <DetailGrid
          items={[
            {
              label: 'Price',
              value:
                plan.priceUsd === 0
                  ? 'Free'
                  : `${formatUsd(plan.priceUsd, 0)} / ${plan.billingInterval}`,
            },
            { label: 'Included minutes', value: formatMinutes(plan.includedMinutes) },
            { label: 'AI credits', value: plan.aiCredits.toLocaleString() },
            {
              label: 'Overage',
              value:
                plan.overageUsdPerHour > 0 ? `${formatUsd(plan.overageUsdPerHour, 2)}/hr` : 'None',
            },
            { label: 'Concurrency', value: `${plan.concurrencyLimit} sessions` },
            {
              label: 'Visibility',
              value: (
                <Badge tone={plan.isPublic ? 'success' : 'neutral'}>
                  {plan.isPublic ? 'Public' : 'Hidden'}
                </Badge>
              ),
            },
            {
              label: 'Pinned subscribers',
              value:
                subscriberCount > 0 ? (
                  <Badge tone="warn">{subscriberCount} — pricing locked</Badge>
                ) : (
                  'None — editable in place'
                ),
            },
          ]}
        />
      </DetailSection>

      <DetailSection title="Paddle checkout">
        <DetailGrid
          items={[
            {
              label: 'Revision ID (custom_data)',
              value: <code className="text-xs">{plan.id}</code>,
            },
            {
              label: 'Paddle price ID',
              value: plan.paddlePriceId ? (
                <code className="text-xs text-indigo-700">{plan.paddlePriceId}</code>
              ) : (
                <span className="text-amber-700">Not mapped — checkout will fail</span>
              ),
            },
          ]}
        />
        <p className="mt-3 text-xs text-slate-500">
          In Paddle, create a price for this plan and paste the price id here. Checkout passes{' '}
          <code className="text-xs">plan_revision_id={plan.id}</code> in custom data so webhooks pin
          the correct revision.
        </p>
      </DetailSection>

      <DetailSection title="Identity">
        <DetailGrid
          items={[
            { label: 'Revision ID', value: <code className="text-xs">{plan.id}</code> },
            { label: 'Plan slug', value: plan.planSlug },
            { label: 'Version', value: `v${plan.version}` },
            {
              label: 'Effective from',
              value: new Date(plan.effectiveFrom).toLocaleString(),
            },
          ]}
        />
      </DetailSection>

      <DetailSection title="Technical profile">
        <DetailGrid
          items={[
            { label: 'Live STT', value: plan.technical.liveAccuracy.value },
            { label: 'Batch STT', value: plan.technical.batchAccuracy.value },
            { label: 'Transcript mode', value: plan.technical.transcriptLatency.value },
            { label: 'Recap model', value: plan.technical.recapModel },
            { label: 'Chat model', value: plan.technical.chatModel },
            { label: 'Max speakers', value: plan.technical.maxSpeakers },
            { label: 'Speaker threshold', value: plan.technical.speakerThreshold },
            { label: 'Acoustic match threshold', value: plan.technical.acousticMatchThreshold },
            { label: 'Local context advance', value: `${plan.technical.localContextAdvanceMs} ms` },
            {
              label: 'Soniox endpoints',
              value: plan.technical.sonioxEndpointing.enabled
                ? `Level ${plan.technical.sonioxEndpointing.latencyAdjustmentLevel} · ${plan.technical.sonioxEndpointing.maxDelayMs} ms max`
                : 'Off',
            },
            { label: 'Region', value: plan.technical.region.value },
            {
              label: 'Post-meeting batch',
              value: plan.technical.postMeetingBatchEnabled ? 'Enabled' : 'Off',
            },
          ]}
        />
      </DetailSection>

      <DetailSection title="Features">
        <div className="flex flex-wrap gap-1.5">
          {features.length === 0 ? (
            <span className="text-sm text-slate-500">No feature flags enabled</span>
          ) : (
            features.map((f) => (
              <Badge key={f} tone="info">
                {f}
              </Badge>
            ))
          )}
        </div>
      </DetailSection>
    </>
  );
}

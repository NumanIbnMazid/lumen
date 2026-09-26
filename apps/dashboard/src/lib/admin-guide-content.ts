export type AdminGuideId =
  | 'managed-config'
  | 'config-rollouts'
  | 'bulk-config'
  | 'vendor-ops'
  | 'plan-studio'
  | 'finance'
  | 'pricing-inbox';

export interface AdminGuideSection {
  title: string;
  body: string[];
  /** Optional ordered steps */
  steps?: string[];
}

export interface AdminGuideContent {
  id: AdminGuideId;
  title: string;
  summary: string;
  sections: AdminGuideSection[];
}

export const ADMIN_GUIDES: Record<AdminGuideId, AdminGuideContent> = {
  'managed-config': {
    id: 'managed-config',
    title: 'Managed config — admin guide',
    summary:
      'Org-wide defaults that layer with plan technical profiles and per-user overrides. Nothing “conflicts” — the merge picks one effective value per field.',
    sections: [
      {
        title: 'How settings combine (precedence)',
        body: [
          'Every desktop client receives one effective managed config. Scalars (models, max speakers, batch toggle) resolve in this order:',
          'Per-user override → Global defaults (this page) → Plan revision technical profile.',
          'If global recap model is set, it applies to all users who do not have a per-user override — even when their plan specifies a different model. Use global for org-wide rollouts; use Plans for tier-specific baselines; use Users for exceptions.',
          'Policy fields (live/batch accuracy, region, transcript latency) live on the plan with lock/allowed rules. Users can only change unlocked fields within the allowed set.',
        ],
      },
      {
        title: 'Why the same fields appear on Plans and Users',
        body: [
          'Plans define the commercial baseline (what Pro vs Starter subscribers get by default).',
          'Global defaults (here) override plan scalars when set — useful for a single model swap across every plan without editing each revision.',
          'Per-user overrides (Users drawer) win over both — for enterprise commitments or support tickets.',
          'Config rollouts apply per-user overrides gradually (canary) instead of all at once.',
        ],
      },
      {
        title: 'Speaker diarization and saved identities',
        body: [
          'Speaker diarization chooses who separates voices: the local acoustic engine or the speech provider. Select the transcription service independently under Vendors. The provider must support live diarization to supply labels.',
          'Both modes use the same saved voice profiles and confirmed names. A provider label is temporary evidence for one connection, never a permanent person identifier. Reconnecting or changing providers must not give a new voice an earlier speaker’s name.',
          'Changes apply to new recordings. They do not rename old transcripts or replace stored voice profiles. Short, noisy or overlapping speech can remain unidentified when the evidence is insufficient.',
          'AssemblyAI and Meta Muse use server-held credentials. AssemblyAI live Bengali is unsupported. Muse supplies approximate turn timing, so a turn with mixed or incomplete speaker evidence may remain unidentified.',
        ],
      },
      {
        title: 'Max speakers (2–20)',
        body: [
          'This caps Speechmatics speaker diarization (`max_speakers`). The vendor floor is 2; 20 is the upper bound we enforce to keep diarization stable and avoid excessive cluster fan-out on large calls.',
          'Typical meetings need far fewer labels — set per plan tier or globally based on expected meeting size, not the technical maximum.',
        ],
      },
      {
        title: 'When to use this page',
        body: [
          'Set org-wide LLM defaults before new plan revisions inherit them.',
          'Temporarily point every subscriber at a new recap/chat model without bulk user edits.',
          'Leave fields empty / reset to stop overriding plan values for that scalar.',
        ],
      },
    ],
  },
  'config-rollouts': {
    id: 'config-rollouts',
    title: 'Config rollouts — admin guide',
    summary:
      'Safely change managed settings for many subscribers at once by applying overrides to a small slice first, then promoting to everyone.',
    sections: [
      {
        title: 'What this page is for',
        body: [
          'Bulk config on Users applies changes immediately to everyone in the target group. Config rollouts do the same override, but in stages — so you can validate on a subset before full promotion.',
          'Use rollouts for model swaps, accuracy changes, or any per-user override field when a mistake would affect many paying customers.',
        ],
      },
      {
        title: 'What is a cohort?',
        body: [
          'The cohort is the full list of user IDs that match your target (today: all active subscribers on a plan revision).',
          'Example: every user with an active subscription pinned to `rev_pro_1` forms the cohort. The job stores that list when created.',
          'The table column “Cohort” shows applied ÷ total (e.g. 2 / 10 = two users have received the override so far).',
        ],
      },
      {
        title: 'Initial canary fraction',
        body: [
          'The percentage of the cohort that receives the override on the first Advance action.',
          'Users are chosen in stable alphabetical order by user ID — the same users stay in the canary slice across advances unless you increase the fraction.',
          'At least one user always receives the canary, even at low percentages. Example: 10% of 25 users → 3 users (ceil).',
        ],
      },
      {
        title: 'Workflow',
        body: [],
        steps: [
          'Create draft — pick plan revision + override fields + initial canary %.',
          'Advance — apply the override to the current canary slice (does not remove overrides from users already in the slice).',
          'Promote all — apply to every remaining cohort member and mark complete.',
          'Cancel — stop the job; users already overridden keep their settings.',
        ],
      },
      {
        title: 'Rollout vs bulk config vs global vs plan',
        body: [
          'Rollouts write per-user overrides (same storage as Users → Config override).',
          'They do not change plan revisions or global defaults.',
          'After promotion, effective config = override ∪ plan ∪ global (override wins for set fields).',
        ],
      },
    ],
  },
  'bulk-config': {
    id: 'bulk-config',
    title: 'Bulk config override — admin guide',
    summary:
      'Apply managed-config changes to many users in one action. Immediate — no canary staging.',
    sections: [
      {
        title: 'What is a cohort?',
        body: [
          '“Cohort” here means the set of users your targeting mode resolves to:',
          'By revision — every user with a subscription on that plan revision ID.',
          'By plan slug — every user on any revision of that slug (e.g. all Pro revisions).',
          'By user IDs — explicit list (from table selection or pasted IDs).',
          'Modes can be combined (e.g. selected users plus everyone on a revision).',
        ],
      },
      {
        title: 'Merge vs replace',
        body: [
          'Default: new fields merge into each user’s existing override; unset fields in the form are left unchanged.',
          'Replace: wipes the user’s override and stores only what you set in this form.',
        ],
      },
      {
        title: 'Bulk vs config rollouts',
        body: [
          'Bulk applies to the entire cohort immediately (up to 500 users).',
          'Use Config rollouts when you want a canary percentage first, then gradual promotion.',
        ],
      },
    ],
  },
  'vendor-ops': {
    id: 'vendor-ops',
    title: 'Vendor ops — admin guide',
    summary:
      'Reconcile internal usage ledger estimates against vendor-reported spend. Pick a reporting period that matches your Speechmatics portal row.',
    sections: [
      {
        title: 'Reporting period modes',
        body: [
          'This month — current UTC calendar month (same window as Speechmatics “accruing” when periods are calendar-based).',
          'Last month — previous full UTC calendar month.',
          'Speechmatics — prior invoice — aligns with the portal row that becomes due on the 1st (e.g. 1 Jun – 1 Jul when viewing in July). Use this to reconcile your ~$6.51 June invoice against internal ledger.',
          'Speechmatics — accruing — usage building toward next invoice (e.g. 1 Jul – 1 Aug while in July).',
          'Custom range — any UTC from/to dates for ad-hoc investigation.',
        ],
      },
      {
        title: 'Internal ledger vs vendor reported',
        body: [
          'Spend by provider/kind comes from Lumen’s usage ingest (authoritative for quota enforcement).',
          'Reconciliation compares that estimate to vendor snapshots for the same period — useful before paying invoices, not for billing customers.',
          'Speechmatics sync uses the usage API + rate-card estimate, not the portal invoice total (minimum fees and tier mix may differ).',
        ],
      },
      {
        title: 'Who pays the vendors',
        body: [
          'End users pay Lumen via Paddle (sandbox = fake money in dev).',
          'You (the operator) pay Speechmatics and AssemblyAI on the API keys configured on the server. All managed-mode STT/LLM usage accrues to your vendor accounts.',
        ],
      },
      {
        title: 'Speechmatics sync',
        body: [
          'Pulls batch usage from the Speechmatics API for the selected period (excludes the current UTC day).',
          'Requires LUMEN_SPEECHMATICS_API_KEY on the API.',
        ],
      },
      {
        title: 'AssemblyAI manual snapshot',
        body: [
          'AssemblyAI has no public billing API. Enter spend from their dashboard for the selected period.',
        ],
      },
    ],
  },
  'plan-studio': {
    id: 'plan-studio',
    title: 'Plan studio — admin guide',
    summary:
      'Unit economics, suggested pricing, and utilization sensitivity before forking plan revisions.',
    sections: [
      {
        title: 'Target margin slider',
        body: [
          'Sets the gross margin goal for suggested minimum prices. Uses stored rate cards + Paddle fee assumptions.',
        ],
      },
      {
        title: 'Utilization margin bands (P50 / P95 / 100%)',
        body: [
          'Simulates COGS if subscribers use 50%, 95%, or 100% of included minutes and AI credits — not live telemetry yet.',
          'Full utilization is the worst case for margin; P50 shows typical under-use economics.',
          'Use before changing included quotas or technical profile on a revision.',
        ],
      },
      {
        title: 'Forking revisions',
        body: [
          'Click a plan row to open the revision wizard with suggested price pre-filled.',
          'Technical profile (STT accuracy, models) is edited in the same modal — margin preview updates live.',
        ],
      },
    ],
  },
  finance: {
    id: 'finance',
    title: 'Finance — admin guide',
    summary: 'Read-only margin table at full included-quota utilization per plan revision.',
    sections: [
      {
        title: 'How this differs from Plan studio',
        body: [
          'Finance shows current revision economics at 100% utilization only.',
          'Plan studio adds suggestions, vendor catalogue reference, and P50/P95 bands.',
          'Neither page changes billing — edit Plans or Paddle catalog to ship price changes.',
        ],
      },
    ],
  },
  'pricing-inbox': {
    id: 'pricing-inbox',
    title: 'Pricing inbox — admin guide',
    summary:
      'Vendor list-price drift detected against the official reference catalogue in rate cards.',
    sections: [
      {
        title: 'Drift monitor',
        body: [
          'Compares stored COGS (`rate_card`) to Speechmatics / AssemblyAI reference prices.',
          'Approve an alert to update the dashboard rate card — Plan studio and margin math use those cards on the next request.',
        ],
      },
    ],
  },
};

export function getAdminGuide(id: AdminGuideId): AdminGuideContent {
  return ADMIN_GUIDES[id];
}

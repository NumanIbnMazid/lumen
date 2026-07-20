import recapBuiltinManifest from '../../meeting-intelligence/recap_builtin_manifest.json';
import type { SummaryCustomTemplate } from '../hooks/useSettings.js';
import { APP_NAME } from './brand.js';

export type TemplateCategory = 'default' | 'personal';

export const TEMPLATE_LIBRARY_CATEGORIES = [
  'general',
  'team-delivery',
  'product-research',
  'revenue-clients',
  'people-learning',
  'operations-leadership',
] as const;

export type TemplateLibraryCategory = (typeof TEMPLATE_LIBRARY_CATEGORIES)[number];

/** Stored rows that are not user-owned personal templates (UUIDs). */
const STORED_NON_PERSONAL_TEMPLATE_PREFIXES = ['sys-', 'default-edit:'] as const;

/** Whether `id` in `summaryCustomTemplates` should appear as its own row in recap/dropdowns (user template). */
export function isStandalonePersonalStoredTemplate(id: string): boolean {
  const t = id.trim();
  if (!t) return false;
  if (STORED_NON_PERSONAL_TEMPLATE_PREFIXES.some((p) => t.startsWith(p))) return false;
  if (isBuiltinRecapTemplateId(t)) return false;
  return true;
}

export type TemplateIconOption = { id: string; emoji: string; label: string };

export const TEMPLATE_ICON_OPTIONS: TemplateIconOption[] = [
  { id: 'document-text', emoji: '📄', label: 'Document' },
  { id: 'briefcase', emoji: '💼', label: 'Business' },
  { id: 'users', emoji: '👥', label: 'People' },
  { id: 'chat', emoji: '💬', label: 'Conversation' },
  { id: 'wrench', emoji: '🛠️', label: 'Technical' },
  { id: 'rocket', emoji: '🚀', label: 'Launch' },
  { id: 'target', emoji: '🎯', label: 'Goal' },
  { id: 'idea', emoji: '💡', label: 'Idea' },
  { id: 'code', emoji: '💻', label: 'Code' },
  { id: 'bug', emoji: '🐞', label: 'Issue' },
  { id: 'shield', emoji: '🛡️', label: 'Risk' },
  { id: 'chart', emoji: '📊', label: 'Metrics' },
  { id: 'money', emoji: '💰', label: 'Revenue' },
  { id: 'handshake', emoji: '🤝', label: 'Partnership' },
  { id: 'phone', emoji: '📞', label: 'Call' },
  { id: 'calendar', emoji: '📅', label: 'Planning' },
  { id: 'clipboard', emoji: '📋', label: 'Checklist' },
  { id: 'flag', emoji: '🚩', label: 'Milestone' },
  { id: 'graduation', emoji: '🎓', label: 'Learning' },
  { id: 'microphone', emoji: '🎤', label: 'Interview' },
  { id: 'megaphone', emoji: '📣', label: 'Announcement' },
  { id: 'shopping', emoji: '🛒', label: 'Commerce' },
  { id: 'star', emoji: '⭐', label: 'Priority' },
  { id: 'heart', emoji: '❤️', label: 'Relationship' },
  { id: 'globe', emoji: '🌍', label: 'Global' },
  { id: 'book', emoji: '📚', label: 'Knowledge' },
  { id: 'gear', emoji: '⚙️', label: 'Operations' },
  { id: 'hammer', emoji: '🔨', label: 'Build' },
  { id: 'compass', emoji: '🧭', label: 'Strategy' },
  { id: 'sparkles', emoji: '✨', label: 'Creative' },
];

const TEMPLATE_ICON_IDS = new Set(TEMPLATE_ICON_OPTIONS.map((o) => o.id));

/** Merge stored default-edit icon with catalog default; ignore bogus placeholder `document-text` on non-general templates. */
function mergeDefaultTemplateIcon(baseIcon: string, storedIcon: string | undefined): string {
  const s = (storedIcon ?? '').trim();
  if (!s) return baseIcon;
  if (!TEMPLATE_ICON_IDS.has(s)) return baseIcon;
  if (s === 'document-text' && baseIcon !== 'document-text') return baseIcon;
  return s;
}

export type SummaryTemplateRecord = SummaryCustomTemplate & {
  category: TemplateCategory;
  version: number;
  description: string;
  libraryCategory: TemplateLibraryCategory;
  facets: string[];
  intendedFor: string;
  unsuitableFor: string[];
  guardrails: string[];
  privacyDefault: 'standard' | 'private' | 'sensitive';
  audience: string;
  voice: string;
  languagePolicy: string;
  sectionContracts: Array<{
    sectionId: string;
    required: boolean;
    maxWords: number;
    evidencePolicy: 'consequential-claims' | 'all-factual-claims';
    emptyBehavior: 'empty-string' | 'not-discussed';
  }>;
  examplePreview: string;
};

function operationalMetadata(
  sections: SummaryCustomTemplate['sections'],
  libraryCategory: TemplateLibraryCategory
): Pick<
  SummaryTemplateRecord,
  'audience' | 'voice' | 'languagePolicy' | 'sectionContracts' | 'examplePreview'
> {
  const audienceByCategory: Record<TemplateLibraryCategory, string> = {
    general: 'Meeting participants and absent stakeholders',
    'team-delivery': 'Delivery teams, managers, and project stakeholders',
    'product-research': 'Product, design, engineering, and research teams',
    'revenue-clients': 'Account teams and customer-facing stakeholders',
    'people-learning': 'Interviewers, managers, learners, and facilitators',
    'operations-leadership': 'Operators, incident teams, and executive readers',
  };
  const sectionContracts = sections.map((section, index) => {
    const detail = section.details.toLowerCase();
    return {
      sectionId: section.id,
      required: true,
      maxWords: index === 0 ? 120 : 220,
      evidencePolicy: 'all-factual-claims' as const,
      emptyBehavior:
        detail.includes('not discussed') || detail.includes('not recorded')
          ? ('not-discussed' as const)
          : ('empty-string' as const),
    };
  });
  const examplePreview = sections
    .slice(0, 3)
    .map(
      (section) =>
        `## ${section.title}\n\n[${section.details || 'Evidence-backed meeting content appears here.'}]`
    )
    .join('\n\n');
  return {
    audience: audienceByCategory[libraryCategory],
    voice: 'Direct, neutral, professional, and easy to scan',
    languagePolicy:
      'Use the requested recap language while preserving names, numbers, quoted wording, and domain terms.',
    sectionContracts,
    examplePreview,
  };
}

/** Grouped section instructions for custom templates — keep aligned with Rust `build_instructions_from_custom_template` and `apps/desktop/fixtures/recap-template-contract-fixtures.json`. */
export function buildInstructions(
  sessionContext: string,
  sections: SummaryCustomTemplate['sections']
): string {
  const lines: string[] = [];
  const context = sessionContext.trim();
  if (context) lines.push(`Session context:\n${context}`);

  const titled = sections
    .map((s) => ({
      title: s.title.trim(),
      details: s.details.trim(),
      group: (s.group ?? '').trim(),
    }))
    .filter((s) => s.title);

  if (titled.length === 0) {
    return lines.join('\n\n').trim();
  }

  lines.push('Sections to include (preserve order within each group; groups are listed in order):');

  const groupOrder: string[] = [];
  const byGroup = new Map<string, typeof titled>();
  for (const s of titled) {
    const key = s.group || 'General';
    if (!byGroup.has(key)) {
      groupOrder.push(key);
      byGroup.set(key, []);
    }
    const bucket = byGroup.get(key);
    if (bucket) bucket.push(s);
  }

  let n = 1;
  for (const g of groupOrder) {
    lines.push('');
    lines.push(`${g}:`);
    for (const s of byGroup.get(g) ?? []) {
      lines.push(`${n}. ${s.title}${s.details ? ` — ${s.details}` : ''}`);
      n += 1;
    }
  }
  return lines.join('\n').trim();
}

const ADDITIONAL_GUIDANCE_MARKER = '\n\nAdditional author guidance:\n';

/** Returns only the author-written portion of a custom template's stored prompt. */
export function customAuthorGuidance(instructions: string): string {
  const markerIndex = instructions.indexOf(ADDITIONAL_GUIDANCE_MARKER);
  if (markerIndex >= 0) {
    return instructions.slice(markerIndex + ADDITIONAL_GUIDANCE_MARKER.length).trim();
  }
  const trimmed = instructions.trim();
  if (
    trimmed.startsWith('Session context:') ||
    trimmed.startsWith('Sections to include (preserve order')
  ) {
    return '';
  }
  // Preserve pre-redesign imported templates whose instructions were free-form.
  return trimmed;
}

function storedCustomInstructions(
  sessionContext: string,
  sections: SummaryCustomTemplate['sections'],
  instructions: string
): string {
  const structured = buildInstructions(sessionContext, sections);
  const authorGuidance = customAuthorGuidance(instructions);
  if (!authorGuidance) return structured;
  return `${structured}${ADDITIONAL_GUIDANCE_MARKER}${authorGuidance}`.trim();
}

type BuiltinTemplateMetadata = {
  description: string;
  libraryCategory: TemplateLibraryCategory;
  facets: string[];
  intendedFor: string;
  unsuitableFor: string[];
  guardrails: string[];
  privacyDefault?: SummaryTemplateRecord['privacyDefault'];
};

const BUILTIN_TEMPLATE_METADATA: Record<string, BuiltinTemplateMetadata> = {
  smart_recap: {
    description:
      'A concise, evidence-backed record of the outcome, commitments, and unresolved work.',
    libraryCategory: 'general',
    facets: ['universal', 'decisions', 'actions'],
    intendedFor: 'Use for general meetings when no specialist framework is needed.',
    unsuitableFor: ['formal minutes', 'regulated decisions'],
    guardrails: ['Omit empty optional blocks.', 'Never infer a decision, owner, or deadline.'],
  },
  meeting_minutes: {
    description:
      'A formal chronological record of agenda topics, motions, decisions, and follow-through.',
    libraryCategory: 'general',
    facets: ['formal', 'governance', 'chronological'],
    intendedFor: 'Use when attendees need a durable formal record.',
    unsuitableFor: ['informal catch-ups', 'private coaching'],
    guardrails: [
      'Never infer attendance, a vote, approval, or quorum.',
      'Show required empty fields as not recorded.',
    ],
  },
  one_on_one: {
    description: 'A private record of themes, feedback, growth, support, and mutual commitments.',
    libraryCategory: 'team-delivery',
    facets: ['people', 'coaching', 'private'],
    intendedFor: 'Use for recurring manager, peer, mentor, or coaching conversations.',
    unsuitableFor: ['performance diagnosis', 'team-wide sharing'],
    guardrails: [
      'Avoid sentiment, health, and performance diagnosis.',
      'Preserve the speaker of feedback.',
    ],
    privacyDefault: 'sensitive',
  },
  team_sync: {
    description:
      'A fast operational view of progress, next work, blockers, dependencies, and owners.',
    libraryCategory: 'team-delivery',
    facets: ['stand-up', 'weekly', 'execution'],
    intendedFor: 'Use for stand-ups, weekly syncs, and execution check-ins.',
    unsuitableFor: ['performance evaluation', 'deep design review'],
    guardrails: [
      'Do not judge individual performance.',
      'Keep work grouped by person or workstream.',
    ],
  },
  project_review: {
    description:
      'A status-and-change record covering workstreams, milestones, dependencies, risks, and actions.',
    libraryCategory: 'team-delivery',
    facets: ['project', 'status', 'milestones'],
    intendedFor: 'Use for delivery reviews and project steering meetings.',
    unsuitableFor: ['daily stand-ups', 'unstructured ideation'],
    guardrails: [
      'Separate stated status from inferred risk.',
      'Keep conditional milestones conditional.',
    ],
  },
  retrospective: {
    description:
      'A blame-free learning record of wins, friction, causes raised, and owned experiments.',
    libraryCategory: 'team-delivery',
    facets: ['retro', 'learning', 'process'],
    intendedFor: 'Use for sprint, project, or incident retrospectives.',
    unsuitableFor: ['individual performance review', 'incident timeline'],
    guardrails: ['Distinguish participant views from consensus.', 'Use blame-free language.'],
    privacyDefault: 'private',
  },
  brainstorm_workshop: {
    description:
      'A structured map of ideas, themes, constraints, convergence, and next experiments.',
    libraryCategory: 'product-research',
    facets: ['ideation', 'workshop', 'options'],
    intendedFor: 'Use for brainstorming, framing, and collaborative workshops.',
    unsuitableFor: ['formal approval records', 'status reporting'],
    guardrails: [
      'Preserve rejected ideas when rationale matters.',
      'Do not turn suggestions into decisions.',
    ],
  },
  customer_discovery: {
    description:
      'An evidence-led view of customer context, jobs, pains, workarounds, and desired outcomes.',
    libraryCategory: 'product-research',
    facets: ['customer', 'discovery', 'quotes'],
    intendedFor: 'Use for exploratory customer and problem interviews.',
    unsuitableFor: ['sales qualification', 'market-wide conclusions'],
    guardrails: [
      'Do not invent urgency, budget, or consensus.',
      'Keep customer evidence separate from interpretation.',
    ],
  },
  user_research: {
    description:
      'A research-ready record of observed behavior, needs, counterexamples, evidence, and hypotheses.',
    libraryCategory: 'product-research',
    facets: ['research', 'interview', 'evidence'],
    intendedFor: 'Use for usability studies and qualitative user interviews.',
    unsuitableFor: ['candidate interviews', 'generalizing one participant'],
    guardrails: ['Preserve counterexamples.', 'Never generalize one interview to all users.'],
    privacyDefault: 'private',
  },
  design_engineering_review: {
    description:
      'A technical decision record of constraints, options, trade-offs, dissent, and owners.',
    libraryCategory: 'product-research',
    facets: ['design', 'engineering', 'trade-offs'],
    intendedFor: 'Use for architecture, product design, and engineering reviews.',
    unsuitableFor: ['routine status sync', 'customer discovery'],
    guardrails: [
      'Preserve dissent and conditional decisions.',
      'Do not manufacture technical rationale.',
    ],
  },
  sales_discovery: {
    description:
      'A grounded qualification record of needs, impact, stakeholders, objections, and mutual next steps.',
    libraryCategory: 'revenue-clients',
    facets: ['sales', 'qualification', 'next-step'],
    intendedFor: 'Use for discovery and qualification conversations.',
    unsuitableFor: ['customer research', 'pipeline forecasting from one call'],
    guardrails: [
      'Mark framework fields not discussed instead of guessing.',
      'Do not infer budget, authority, or urgency.',
    ],
  },
  client_call: {
    description:
      'A client-facing record of goals, demonstrated work, reactions, questions, and commitments.',
    libraryCategory: 'revenue-clients',
    facets: ['client', 'demo', 'follow-up'],
    intendedFor: 'Use for demos, client reviews, and stakeholder calls.',
    unsuitableFor: ['pure sales discovery', 'internal design review'],
    guardrails: [
      'Separate client voice from seller interpretation.',
      'Do not convert interest into commitment.',
    ],
  },
  candidate_interview: {
    description:
      'A fair, evidence-by-competency interview record with candidate questions and follow-up checks.',
    libraryCategory: 'people-learning',
    facets: ['hiring', 'competencies', 'fairness'],
    intendedFor: 'Use for structured candidate interviews.',
    unsuitableFor: ['protected-trait inference', 'automatic hiring decision'],
    guardrails: [
      'Never infer protected traits.',
      'Separate quotes and evidence from evaluator judgement.',
    ],
    privacyDefault: 'sensitive',
  },
  training_lecture: {
    description:
      'A study-ready record of objectives, concepts, examples, questions, exercises, and resources.',
    libraryCategory: 'people-learning',
    facets: ['training', 'lecture', 'learning'],
    intendedFor: 'Use for training sessions, lectures, and educational workshops.',
    unsuitableFor: ['verified factual reference without review', 'meeting minutes'],
    guardrails: [
      'Distinguish instructor statements from verified facts.',
      'Preserve examples and questions.',
    ],
  },
  incident_postmortem: {
    description:
      'A blame-free operational record of impact, timeline, response, contributing factors, and actions.',
    libraryCategory: 'operations-leadership',
    facets: ['incident', 'timeline', 'reliability'],
    intendedFor: 'Use for incident review and postmortem meetings.',
    unsuitableFor: ['assigning blame', 'unsupported root-cause claims'],
    guardrails: ['Make no causal claim without evidence.', 'Keep the language blame-free.'],
    privacyDefault: 'private',
  },
  executive_review: {
    description:
      'A governance-grade brief of performance, material risks, approvals, strategic questions, and actions.',
    libraryCategory: 'operations-leadership',
    facets: ['board', 'executive', 'governance'],
    intendedFor: 'Use for board, leadership, and executive operating reviews.',
    unsuitableFor: ['informal team sync', 'unconfirmed formal approval'],
    guardrails: [
      'Formal decisions need explicit evidence.',
      'Never infer attendee confirmation or approval.',
    ],
    privacyDefault: 'sensitive',
  },
};

function mkDefault(
  id: string,
  name: string,
  icon: string,
  sessionContext: string,
  sections: Array<{ title: string; details?: string; group?: string }>
): SummaryTemplateRecord {
  const metadata = BUILTIN_TEMPLATE_METADATA[id];
  if (!metadata) throw new Error(`Missing built-in template metadata for ${id}`);
  const manifestSections = (
    recapBuiltinManifest as Record<
      string,
      Array<{ title: string; details?: string; group?: string }>
    >
  )[id];
  const canonicalSections = manifestSections ?? sections;
  const sectionRows = canonicalSections.map((s, i) => ({
    id: `${id}-s${i + 1}`,
    title: s.title,
    details: s.details ?? '',
    group: s.group ?? '',
  }));
  const operations = operationalMetadata(sectionRows, metadata.libraryCategory);
  return {
    id,
    name,
    icon,
    createdBy: 'lumen',
    category: 'default',
    version: 1,
    description: metadata.description,
    libraryCategory: metadata.libraryCategory,
    facets: metadata.facets,
    intendedFor: metadata.intendedFor,
    unsuitableFor: metadata.unsuitableFor,
    guardrails: metadata.guardrails,
    privacyDefault: metadata.privacyDefault ?? 'standard',
    ...operations,
    sessionContext,
    sections: sectionRows,
    instructions: buildInstructions(sessionContext, sectionRows),
  };
}

/** Resolved template (built-in + optional `default-edit:` override, or personal `custom:`). */
export function resolvedRecapTemplate(
  templateId: string,
  customs: SummaryCustomTemplate[]
): SummaryTemplateRecord | null {
  const requestedId = (templateId ?? '').trim();
  const id = normalizeRecapTemplateId(templateId);
  if (id.startsWith('custom:')) {
    const rest = id.slice('custom:'.length).trim();
    const t = customs.find((x) => x.id === rest);
    return t ? asTemplateRecord(t, 'personal') : null;
  }
  const base = DEFAULT_SUMMARY_TEMPLATES.find((t) => t.id === id);
  if (!base) return null;
  const storedBare = customs.find((x) => x.id === requestedId) ?? customs.find((x) => x.id === id);
  const ovLegacy =
    customs.find((x) => x.id === `default-edit:${requestedId}`) ??
    customs.find((x) => x.id === `default-edit:${id}`);
  const ov = storedBare ?? ovLegacy;
  if (!ov) return base;
  return mergeBuiltinDefaultWithStoredOverride(base, ov);
}

/** Group labels from the recap template, aligned by section index (empty string if unknown). */
export function sectionGroupsAlignedWithSummary(
  templateId: string,
  customs: SummaryCustomTemplate[],
  sectionCount: number
): string[] {
  const rec = resolvedRecapTemplate(templateId, customs);
  if (!rec) return Array.from({ length: sectionCount }, () => '');
  return Array.from({ length: sectionCount }, (_, i) => (rec.sections[i]?.group ?? '').trim());
}

export function mergeBuiltinDefaultWithStoredOverride(
  base: SummaryTemplateRecord,
  stored: SummaryCustomTemplate
): SummaryTemplateRecord {
  const titledInStored = (stored.sections ?? []).filter((s) => (s.title ?? '').trim().length > 0);
  const sections =
    titledInStored.length > 0
      ? (stored.sections ?? []).map((s, idx) => ({
          id: (s.id ?? '').trim() || `${base.id}-s${idx + 1}`,
          title: (s.title ?? '').trim(),
          details: (s.details ?? '').trim(),
          group: (s.group ?? '').trim(),
        }))
      : base.sections.map((s) => ({ ...s }));

  const sessionContext =
    (stored.sessionContext ?? '').trim().length > 0
      ? (stored.sessionContext ?? '').trim()
      : base.sessionContext;

  const name = (stored.name ?? '').trim().length > 0 ? (stored.name ?? '').trim() : base.name;

  const icon = mergeDefaultTemplateIcon(base.icon, stored.icon);

  const instrStored = (stored.instructions ?? '').trim();
  const instructions =
    instrStored.length > 0 ? instrStored : buildInstructions(sessionContext, sections);

  return {
    ...base,
    id: base.id,
    category: 'default',
    createdBy: 'lumen',
    name,
    icon,
    sessionContext,
    sections,
    instructions,
  };
}

const UNORDERED_DEFAULT_SUMMARY_TEMPLATES: SummaryTemplateRecord[] = [
  mkDefault(
    'smart_recap',
    'Smart Recap',
    'document-text',
    `General collaboration session. Produce a concise, high-signal recap for busy readers at ${APP_NAME}.`,
    [
      {
        title: 'Executive Summary',
        details: '2-4 bullets covering outcomes and current status.',
        group: 'Overview & snapshot',
      },
      {
        title: 'Key Discussion Topics',
        details: 'Main topics and important context only.',
        group: 'Discussion & analysis',
      },
      {
        title: 'Decisions Made',
        details: 'Decision, rationale, and owner if known.',
        group: 'Decisions & commitments',
      },
      {
        title: 'Action Items',
        details: 'Owner + due date if mentioned.',
        group: 'Decisions & commitments',
      },
      {
        title: 'Risks & Open Questions',
        details: 'Unresolved items that may block progress.',
        group: 'Risks & follow-through',
      },
    ]
  ),
  mkDefault(
    'design_engineering_review',
    'Design / Engineering Review',
    'code',
    'Cross-functional product + engineering meeting focused on tradeoffs, delivery, and metrics.',
    [
      {
        title: 'Product Goal & Scope',
        details: 'What problem and scope were discussed.',
        group: 'Overview & snapshot',
      },
      {
        title: 'Technical Constraints',
        details: 'Architecture limits, dependencies, and risks.',
        group: 'Discussion & analysis',
      },
      {
        title: 'Decisions & Tradeoffs',
        details: 'Decision and alternatives considered.',
        group: 'Decisions & commitments',
      },
      {
        title: 'Delivery Plan',
        details: 'Milestones, owners, dates.',
        group: 'Follow-through',
      },
      {
        title: 'Follow-ups',
        details: 'Concrete next actions with ownership.',
        group: 'Follow-through',
      },
    ]
  ),
  mkDefault(
    'client_call',
    'Product Demo / Client Call',
    'handshake',
    'Customer/stakeholder conversation to capture needs, concerns, and commitments.',
    [
      {
        title: 'Client Objectives',
        details: 'What they are trying to achieve.',
        group: 'Overview & snapshot',
      },
      {
        title: 'Pain Points & Feedback',
        details: 'Verbatim concerns and impact if available.',
        group: 'Discussion & analysis',
      },
      {
        title: 'Proposed Solutions',
        details: 'What was offered and why.',
        group: 'Discussion & analysis',
      },
      {
        title: 'Agreements & Commitments',
        details: 'What each side agreed to do.',
        group: 'Decisions & commitments',
      },
      {
        title: 'Next Checkpoint',
        details: 'Follow-up date and expected deliverables.',
        group: 'Follow-through',
      },
    ]
  ),
  mkDefault(
    'project_review',
    'Project Review',
    'target',
    'Product strategy/planning session focused on priorities and user outcomes.',
    [
      {
        title: 'User Problems',
        details: 'Who is affected and why it matters.',
        group: 'Overview & snapshot',
      },
      {
        title: 'Prioritized Opportunities',
        details: 'Items ranked by impact/effort.',
        group: 'Discussion & analysis',
      },
      {
        title: 'Decisions',
        details: 'Scope, sequencing, and rationale.',
        group: 'Decisions & commitments',
      },
      {
        title: 'Success Metrics',
        details: 'KPIs and measurement windows.',
        group: 'Discussion & analysis',
      },
      {
        title: 'Execution Tasks',
        details: 'Owner + timeline.',
        group: 'Follow-through',
      },
    ]
  ),
  mkDefault(
    'candidate_interview',
    'Candidate Interview',
    'microphone',
    'Hiring interview summary with emphasis on evidence-backed assessment.',
    [
      {
        title: 'Candidate Snapshot',
        details: 'Background and role fit summary.',
        group: 'Overview & snapshot',
      },
      {
        title: 'Strengths',
        details: 'Specific observed examples.',
        group: 'Discussion & analysis',
      },
      {
        title: 'Concerns',
        details: 'Risks and missing evidence.',
        group: 'Risks & follow-through',
      },
      {
        title: 'Signal by Competency',
        details: 'Communication, ownership, technical depth, etc.',
        group: 'Discussion & analysis',
      },
      {
        title: 'Recommendation',
        details: 'Hire/no-hire/next round with rationale.',
        group: 'Decisions & commitments',
      },
    ]
  ),
  mkDefault(
    'sales_discovery',
    'Sales Discovery',
    'money',
    'Discovery call to uncover pain, urgency, fit, and buying process.',
    [
      {
        title: 'Account Context',
        details: 'Company, role, and current setup.',
        group: 'Overview & snapshot',
      },
      {
        title: 'Pain & Impact',
        details: 'Problems and quantified consequences.',
        group: 'Discussion & analysis',
      },
      {
        title: 'Buying Signals',
        details: 'Budget, authority, timeline, urgency.',
        group: 'Discussion & analysis',
      },
      {
        title: 'Objections & Risks',
        details: 'Concerns and blockers.',
        group: 'Risks & follow-through',
      },
      {
        title: 'Next Step Plan',
        details: 'Mutual action plan with dates.',
        group: 'Follow-through',
      },
    ]
  ),
  mkDefault(
    'customer_discovery',
    'Customer Discovery',
    'sparkles',
    'Demo call summary focused on reactions, objections, and follow-through.',
    [
      {
        title: 'Demo Flow Covered',
        details: 'What was shown in sequence.',
        group: 'Overview & snapshot',
      },
      {
        title: 'Stakeholder Reactions',
        details: 'Positive signals and hesitation points.',
        group: 'Discussion & analysis',
      },
      {
        title: 'Feature Requests',
        details: 'Requested capabilities and use cases.',
        group: 'Discussion & analysis',
      },
      {
        title: 'Objections',
        details: 'Concerns raised and responses.',
        group: 'Risks & follow-through',
      },
      {
        title: 'Post-Demo Actions',
        details: 'Owners and deadlines.',
        group: 'Follow-through',
      },
    ]
  ),
  mkDefault(
    'team_sync',
    'Team Sync / Stand-up',
    'calendar',
    'Short daily sync focused on progress and blockers.',
    [
      {
        title: 'Yesterday',
        details: 'Completed work per person/team.',
        group: 'Discussion & analysis',
      },
      {
        title: 'Today',
        details: 'Planned work per person/team.',
        group: 'Discussion & analysis',
      },
      {
        title: 'Blockers',
        details: 'Dependencies and needed help.',
        group: 'Risks & follow-through',
      },
      {
        title: 'Cross-team Asks',
        details: 'Requests that require coordination.',
        group: 'Discussion & analysis',
      },
      {
        title: 'Immediate Next Actions',
        details: 'What happens right after standup.',
        group: 'Follow-through',
      },
    ]
  ),
  mkDefault(
    'one_on_one',
    '1:1',
    'heart',
    'Manager-coaching conversation with focus on growth, commitments, and support.',
    [
      {
        title: 'Current Themes',
        details: 'What matters most to the coachee right now.',
        group: 'Overview & snapshot',
      },
      {
        title: 'Wins & Progress',
        details: 'Concrete achievements and momentum.',
        group: 'Discussion & analysis',
      },
      {
        title: 'Challenges',
        details: 'Obstacles, root causes, and context.',
        group: 'Discussion & analysis',
      },
      {
        title: 'Coaching Guidance',
        details: 'Advice, frameworks, and agreed support.',
        group: 'Decisions & commitments',
      },
      {
        title: 'Commitments',
        details: 'Who will do what by when.',
        group: 'Follow-through',
      },
    ]
  ),
  mkDefault(
    'meeting_minutes',
    'Meeting Minutes',
    'clipboard',
    'Formal meeting record. Record only attendance, agenda, motions, decisions, and dates explicitly supported by the source.',
    [
      {
        title: 'Meeting record',
        details: 'Date, purpose, and attendance only when known.',
        group: 'Record',
      },
      {
        title: 'Agenda & discussion',
        details: 'Topics in meeting order with concise context.',
        group: 'Record',
      },
      {
        title: 'Motions & decisions',
        details: 'Exact status, rationale, and evidence; say not recorded when required.',
        group: 'Commitments',
      },
      {
        title: 'Actions',
        details: 'Task, owner, due date, condition, and evidence when stated.',
        group: 'Commitments',
      },
      {
        title: 'Next meeting',
        details: 'Date, agenda, or preparation only when explicitly stated.',
        group: 'Follow-through',
      },
    ]
  ),
  mkDefault(
    'retrospective',
    'Retrospective',
    'compass',
    'Blame-free process review. Preserve individual viewpoints and distinguish suggestions from agreed experiments.',
    [
      {
        title: 'Outcome',
        details: 'What period or event was reviewed and the overall result.',
        group: 'At a glance',
      },
      {
        title: 'What worked',
        details: 'Evidence-backed strengths and helpful practices.',
        group: 'Learning',
      },
      {
        title: 'What created friction',
        details: 'Problems and impact without assigning blame.',
        group: 'Learning',
      },
      {
        title: 'Causes raised',
        details: 'Participant hypotheses labelled as claims unless confirmed.',
        group: 'Learning',
      },
      {
        title: 'Experiments & owners',
        details: 'Agreed changes, owners, review date, and evidence.',
        group: 'Commitments',
      },
    ]
  ),
  mkDefault(
    'brainstorm_workshop',
    'Brainstorm / Workshop',
    'idea',
    'Collaborative ideation session. Preserve the breadth of meaningful options while making convergence and next tests clear.',
    [
      {
        title: 'Goal & constraints',
        details: 'Problem, success criteria, and constraints stated by participants.',
        group: 'At a glance',
      },
      {
        title: 'Ideas explored',
        details: 'Distinct ideas grouped by theme without converting them into commitments.',
        group: 'Exploration',
      },
      {
        title: 'Shortlisted options',
        details: 'Options that received explicit support and why.',
        group: 'Convergence',
      },
      {
        title: 'Decisions & open questions',
        details: 'Final decisions, unresolved choices, dissent, and evidence.',
        group: 'Commitments',
      },
      {
        title: 'Next experiments',
        details: 'Tests, owners, conditions, and dates only when stated.',
        group: 'Follow-through',
      },
    ]
  ),
  mkDefault(
    'user_research',
    'User Interview / Research',
    'microphone',
    'Qualitative research session. Keep participant evidence, researcher interpretation, and unresolved hypotheses separate.',
    [
      {
        title: 'Participant context',
        details: 'Relevant context stated in the session; avoid demographic inference.',
        group: 'Context',
      },
      {
        title: 'Behaviors & needs',
        details: 'Observed or described behavior, jobs, needs, and circumstances.',
        group: 'Evidence',
      },
      {
        title: 'Pain points & counterexamples',
        details: 'Friction, exceptions, and contradictory evidence.',
        group: 'Evidence',
      },
      {
        title: 'Verbatim evidence',
        details: 'Short attributed excerpts with transcript citations.',
        group: 'Evidence',
      },
      {
        title: 'Hypotheses & follow-ups',
        details: 'Researcher hypotheses labelled as such and next questions.',
        group: 'Synthesis',
      },
    ]
  ),
  mkDefault(
    'training_lecture',
    'Training / Lecture',
    'graduation',
    'Learning session. Organize the material for recall while distinguishing instruction from independently verified fact.',
    [
      {
        title: 'Objectives',
        details: 'What learners should understand or be able to do.',
        group: 'At a glance',
      },
      {
        title: 'Core concepts',
        details: 'Main concepts and definitions in a coherent order.',
        group: 'Learning',
      },
      {
        title: 'Examples & demonstrations',
        details: 'Examples, walkthroughs, and caveats used by the instructor.',
        group: 'Learning',
      },
      {
        title: 'Questions & answers',
        details: 'Participant questions and the answers actually given.',
        group: 'Learning',
      },
      {
        title: 'Practice & resources',
        details: 'Exercises, references, takeaways, and follow-up work.',
        group: 'Follow-through',
      },
    ]
  ),
  mkDefault(
    'incident_postmortem',
    'Incident / Postmortem',
    'shield',
    'Operational incident review. Reconstruct the supported timeline and contributing factors in blame-free language.',
    [
      {
        title: 'Impact & current state',
        details: 'Affected users/systems, duration, severity, and recovery state when stated.',
        group: 'At a glance',
      },
      {
        title: 'Timeline',
        details: 'Detection, response, decisions, and recovery in chronological order.',
        group: 'Evidence',
      },
      {
        title: 'Contributing factors',
        details: 'Supported factors; do not promote hypotheses to root causes.',
        group: 'Learning',
      },
      {
        title: 'What helped / hindered',
        details: 'Response strengths and gaps without assigning blame.',
        group: 'Learning',
      },
      {
        title: 'Corrective actions',
        details: 'Action, owner, priority, due date, and evidence only when stated.',
        group: 'Commitments',
      },
    ]
  ),
  mkDefault(
    'executive_review',
    'Board / Executive Review',
    'chart',
    'Leadership and governance review. Surface material performance, risks, approvals, and strategic questions with strict evidence.',
    [
      {
        title: 'Executive headline',
        details: 'Outcome and material change in a few sentences.',
        group: 'At a glance',
      },
      {
        title: 'Performance & material risks',
        details: 'Reported metrics, trends, risks, and exact qualifiers.',
        group: 'Review',
      },
      {
        title: 'Decisions & approvals',
        details: 'Formal status, conditions, dissent, and evidence; never infer approval.',
        group: 'Governance',
      },
      {
        title: 'Strategic questions',
        details: 'Open questions, alternatives, and requested analysis.',
        group: 'Governance',
      },
      {
        title: 'Actions & owners',
        details: 'Owned follow-through with dates and conditions when stated.',
        group: 'Commitments',
      },
    ]
  ),
];

/** Product-research order; do not sort alphabetically because the picker leads with broad jobs. */
export const DEFAULT_SUMMARY_TEMPLATES: SummaryTemplateRecord[] = Object.keys(
  BUILTIN_TEMPLATE_METADATA
).map((id) => {
  const template = UNORDERED_DEFAULT_SUMMARY_TEMPLATES.find((candidate) => candidate.id === id);
  if (!template) throw new Error(`Missing built-in template definition for ${id}`);
  return template;
});

/** Built-in recap template ids from the desktop catalog (also stored per user in SQLite/Turso). */
export const BUILTIN_RECAP_TEMPLATE_IDS = new Set(DEFAULT_SUMMARY_TEMPLATES.map((t) => t.id));

const LEGACY_TEMPLATE_ALIASES: Record<string, string> = {
  meeting: 'smart_recap',
  weekly_sync: 'team_sync',
  standup: 'team_sync',
  daily_standup: 'team_sync',
  '1on1': 'one_on_one',
  coaching: 'one_on_one',
  client: 'client_call',
  client_meeting: 'client_call',
  product_demo: 'client_call',
  product: 'design_engineering_review',
  product_meeting: 'design_engineering_review',
  engineering: 'design_engineering_review',
  technical_product_meeting: 'design_engineering_review',
  sales: 'sales_discovery',
  interview: 'candidate_interview',
  brainstorm: 'brainstorm_workshop',
  lecture: 'training_lecture',
};

export function canonicalBuiltinTemplateId(id: string): string {
  const trimmed = id.trim();
  if (!trimmed || trimmed.startsWith('custom:') || trimmed.startsWith('default-edit:')) {
    return trimmed;
  }
  return LEGACY_TEMPLATE_ALIASES[trimmed.toLocaleLowerCase()] ?? trimmed;
}

export function isUserEditedLegacyBuiltinTemplate(template: SummaryCustomTemplate): boolean {
  const id = template.id.trim();
  return (
    template.createdBy === 'you' &&
    isBuiltinRecapTemplateId(id) &&
    canonicalBuiltinTemplateId(id) !== id
  );
}

export function isBuiltinRecapTemplateId(id: string): boolean {
  const t = id.trim();
  if (!t || t.startsWith('default-edit:')) return false;
  return BUILTIN_RECAP_TEMPLATE_IDS.has(canonicalBuiltinTemplateId(t));
}

/** Options for recap template dropdowns (session toolbar + Settings). */
export type RecapTemplateDropdownOption = {
  id: string;
  label: string;
  valid: boolean;
  category: TemplateCategory;
  icon: string;
  description: string;
  libraryCategory: TemplateLibraryCategory;
  facets: string[];
};

export function buildRecapTemplateDropdownOptions(
  customs: SummaryCustomTemplate[]
): RecapTemplateDropdownOption[] {
  const defaults = DEFAULT_SUMMARY_TEMPLATES.map((t) => ({
    id: t.id,
    label: t.name,
    category: 'default' as const,
    icon: t.icon,
    description: t.description,
    libraryCategory: t.libraryCategory,
    facets: t.facets,
  }));
  const seenCustomIds = new Set<string>();
  const customOpts = customs
    .filter((t) => {
      const rawId = typeof t.id === 'string' ? t.id.trim() : '';
      const isUserEditedLegacyBuiltin = isUserEditedLegacyBuiltinTemplate(t);
      if (!isStandalonePersonalStoredTemplate(rawId) && !isUserEditedLegacyBuiltin) return false;
      if (seenCustomIds.has(rawId)) return false;
      seenCustomIds.add(rawId);
      return true;
    })
    .map((t) => ({
      id: `custom:${t.id.trim()}`,
      label: t.name.trim() || 'Custom template',
      valid: isTemplateValid(t),
      category: 'personal' as const,
      icon: t.icon ?? 'document-text',
      description: t.sessionContext.trim() || 'A personal recap template.',
      libraryCategory: 'general' as const,
      facets: ['personal'],
    }));
  return [
    ...defaults.map((d) => ({ ...d, valid: true })),
    ...customOpts.map((c) => ({ ...c, label: c.valid ? c.label : `${c.label} (incomplete)` })),
  ];
}

export function asTemplateRecord(
  t: SummaryCustomTemplate,
  category: TemplateCategory
): SummaryTemplateRecord {
  const operations = operationalMetadata(t.sections, 'general');
  return {
    ...t,
    category,
    version: 1,
    description: 'A personal recap template.',
    libraryCategory: 'general',
    facets: ['personal'],
    intendedFor: t.sessionContext || 'Use when its custom guidance matches the meeting.',
    unsuitableFor: ['meetings outside its stated context'],
    guardrails: ['Only include claims supported by the meeting source.'],
    privacyDefault: 'standard',
    ...operations,
  };
}

export function templateIconEmoji(iconId: string): string {
  return TEMPLATE_ICON_OPTIONS.find((x) => x.id === iconId)?.emoji ?? '📄';
}

export function toStoredTemplate(t: SummaryTemplateRecord): SummaryCustomTemplate {
  const sections = t.sections.map((s, i) => ({
    id: s.id || `${t.id}-s${i + 1}`,
    title: s.title,
    details: s.details,
    group: s.group ?? '',
  }));
  return {
    id: t.id,
    name: t.name,
    icon: t.icon,
    createdBy: t.createdBy,
    sessionContext: t.sessionContext,
    sections,
    instructions: storedCustomInstructions(t.sessionContext, sections, t.instructions),
  };
}

export function validateTemplate(t: SummaryCustomTemplate): string[] {
  const errs: string[] = [];
  if (!t.name.trim()) errs.push('Template title is required.');
  if (!t.sessionContext.trim()) errs.push('Session context is required.');
  const titledSections = (t.sections ?? []).filter((s) => s.title.trim().length > 0);
  if (titledSections.length === 0) errs.push('Add at least one section title.');
  if (!t.instructions.trim()) errs.push('Template guidance is empty.');
  return errs;
}

export function isTemplateValid(t: SummaryCustomTemplate): boolean {
  return validateTemplate(t).length === 0;
}

/** Heal mistaken `summary.template` / settings values (provider slugs, etc.). */
export function normalizeRecapTemplateId(id: string | null | undefined): string {
  const t = (id ?? '').trim();
  if (!t) return 'smart_recap';
  const lower = t.toLowerCase();
  if (
    lower === 'speechmatics' ||
    lower === 'speechmatics-batch' ||
    lower === 'speechmatics_batch' ||
    lower === 'unknown' ||
    lower === 'voxtral' ||
    lower === 'deepgram' ||
    lower === 'whisper'
  ) {
    return 'smart_recap';
  }
  return canonicalBuiltinTemplateId(t);
}

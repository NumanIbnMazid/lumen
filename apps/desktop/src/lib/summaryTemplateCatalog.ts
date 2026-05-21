import type { SummaryCustomTemplate } from '../hooks/useSettings.js';
import { APP_NAME } from './brand.js';

export type TemplateCategory = 'default' | 'personal';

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
};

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

function mkDefault(
  id: string,
  name: string,
  icon: string,
  sessionContext: string,
  sections: Array<{ title: string; details?: string; group?: string }>
): SummaryTemplateRecord {
  const sectionRows = sections.map((s, i) => ({
    id: `${id}-s${i + 1}`,
    title: s.title,
    details: s.details ?? '',
    group: s.group ?? '',
  }));
  return {
    id,
    name,
    icon,
    createdBy: 'lumen',
    category: 'default',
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
  const id = normalizeRecapTemplateId(templateId);
  if (id.startsWith('custom:')) {
    const rest = id.slice('custom:'.length).trim();
    const t = customs.find((x) => x.id === rest);
    return t ? asTemplateRecord(t, 'personal') : null;
  }
  const base = DEFAULT_SUMMARY_TEMPLATES.find((t) => t.id === id);
  if (!base) return null;
  const storedBare = customs.find((x) => x.id === id);
  const ovLegacy = customs.find((x) => x.id === `default-edit:${id}`);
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

export const DEFAULT_SUMMARY_TEMPLATES: SummaryTemplateRecord[] = [
  mkDefault(
    'meeting',
    'General Meeting',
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
    'technical_product_meeting',
    'Technical Product Meeting',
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
    'client_meeting',
    'Client Meeting',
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
    'product_meeting',
    'Product Meeting',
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
    'interview',
    'Interview',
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
    'product_demo',
    'Product Demo',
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
    'daily_standup',
    'Daily Standup',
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
    'coaching',
    'Coaching / 1:1',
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
];

/** Built-in recap template ids from the desktop catalog (also stored per user in SQLite/Turso). */
export const BUILTIN_RECAP_TEMPLATE_IDS = new Set(DEFAULT_SUMMARY_TEMPLATES.map((t) => t.id));

export function isBuiltinRecapTemplateId(id: string): boolean {
  const t = id.trim();
  if (!t || t.startsWith('default-edit:')) return false;
  return BUILTIN_RECAP_TEMPLATE_IDS.has(t);
}

/** Options for recap template dropdowns (session toolbar + Settings). */
export type RecapTemplateDropdownOption = {
  id: string;
  label: string;
  valid: boolean;
  category: TemplateCategory;
  icon: string;
};

export function buildRecapTemplateDropdownOptions(
  customs: SummaryCustomTemplate[]
): RecapTemplateDropdownOption[] {
  const defaults = DEFAULT_SUMMARY_TEMPLATES.map((t) => ({
    id: t.id,
    label: t.name,
    category: 'default' as const,
    icon: t.icon,
  }));
  const seenCustomIds = new Set<string>();
  const customOpts = customs
    .filter((t) => {
      const rawId = typeof t.id === 'string' ? t.id.trim() : '';
      if (!isStandalonePersonalStoredTemplate(rawId)) return false;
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
  return { ...t, category };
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
    instructions: buildInstructions(t.sessionContext, sections),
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
  if (!t) return 'meeting';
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
    return 'meeting';
  }
  return t;
}

import type { SummaryCustomTemplate } from '../hooks/useSettings.js';
import { APP_NAME } from './brand.js';

export type TemplateCategory = 'default' | 'personal';

/** Stored rows that are not user-owned personal templates (UUIDs). */
const STORED_NON_PERSONAL_TEMPLATE_PREFIXES = ['sys-', 'default-edit:'] as const;

/** Whether `id` in `summaryCustomTemplates` should appear as its own row in recap/dropdowns (user template). */
export function isStandalonePersonalStoredTemplate(id: string): boolean {
  const t = id.trim();
  if (!t) return false;
  return !STORED_NON_PERSONAL_TEMPLATE_PREFIXES.some((p) => t.startsWith(p));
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

export function buildInstructions(
  sessionContext: string,
  sections: SummaryCustomTemplate['sections']
): string {
  const lines: string[] = [];
  const context = sessionContext.trim();
  if (context) lines.push(`Session context:\n${context}`);
  const validSections = sections.map((s) => ({
    title: s.title.trim(),
    details: s.details.trim(),
  }));
  if (validSections.some((s) => s.title)) {
    lines.push('Sections to include (in order):');
    validSections.forEach((s, idx) => {
      if (!s.title) return;
      lines.push(`${idx + 1}. ${s.title}${s.details ? ` — ${s.details}` : ''}`);
    });
  }
  return lines.join('\n\n').trim();
}

function mkDefault(
  id: string,
  name: string,
  icon: string,
  sessionContext: string,
  sections: Array<{ title: string; details?: string }>
): SummaryTemplateRecord {
  const sectionRows = sections.map((s, i) => ({
    id: `${id}-s${i + 1}`,
    title: s.title,
    details: s.details ?? '',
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

/** When a `default-edit:*` row in settings is an autosave shell (no section titles), keep built-in sections. */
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
      { title: 'Executive Summary', details: '2-4 bullets covering outcomes and current status.' },
      { title: 'Key Discussion Topics', details: 'Main topics and important context only.' },
      { title: 'Decisions Made', details: 'Decision, rationale, and owner if known.' },
      { title: 'Action Items', details: 'Owner + due date if mentioned.' },
      { title: 'Risks & Open Questions', details: 'Unresolved items that may block progress.' },
    ]
  ),
  mkDefault(
    'technical_product_meeting',
    'Technical Product Meeting',
    'code',
    'Cross-functional product + engineering meeting focused on tradeoffs, delivery, and metrics.',
    [
      { title: 'Product Goal & Scope', details: 'What problem and scope were discussed.' },
      { title: 'Technical Constraints', details: 'Architecture limits, dependencies, and risks.' },
      { title: 'Decisions & Tradeoffs', details: 'Decision and alternatives considered.' },
      { title: 'Delivery Plan', details: 'Milestones, owners, dates.' },
      { title: 'Follow-ups', details: 'Concrete next actions with ownership.' },
    ]
  ),
  mkDefault(
    'client_meeting',
    'Client Meeting',
    'handshake',
    'Customer/stakeholder conversation to capture needs, concerns, and commitments.',
    [
      { title: 'Client Objectives', details: 'What they are trying to achieve.' },
      { title: 'Pain Points & Feedback', details: 'Verbatim concerns and impact if available.' },
      { title: 'Proposed Solutions', details: 'What was offered and why.' },
      { title: 'Agreements & Commitments', details: 'What each side agreed to do.' },
      { title: 'Next Checkpoint', details: 'Follow-up date and expected deliverables.' },
    ]
  ),
  mkDefault(
    'product_meeting',
    'Product Meeting',
    'target',
    'Product strategy/planning session focused on priorities and user outcomes.',
    [
      { title: 'User Problems', details: 'Who is affected and why it matters.' },
      { title: 'Prioritized Opportunities', details: 'Items ranked by impact/effort.' },
      { title: 'Decisions', details: 'Scope, sequencing, and rationale.' },
      { title: 'Success Metrics', details: 'KPIs and measurement windows.' },
      { title: 'Execution Tasks', details: 'Owner + timeline.' },
    ]
  ),
  mkDefault(
    'interview',
    'Interview',
    'microphone',
    'Hiring interview summary with emphasis on evidence-backed assessment.',
    [
      { title: 'Candidate Snapshot', details: 'Background and role fit summary.' },
      { title: 'Strengths', details: 'Specific observed examples.' },
      { title: 'Concerns', details: 'Risks and missing evidence.' },
      { title: 'Signal by Competency', details: 'Communication, ownership, technical depth, etc.' },
      { title: 'Recommendation', details: 'Hire/no-hire/next round with rationale.' },
    ]
  ),
  mkDefault(
    'sales_discovery',
    'Sales Discovery',
    'money',
    'Discovery call to uncover pain, urgency, fit, and buying process.',
    [
      { title: 'Account Context', details: 'Company, role, and current setup.' },
      { title: 'Pain & Impact', details: 'Problems and quantified consequences.' },
      { title: 'Buying Signals', details: 'Budget, authority, timeline, urgency.' },
      { title: 'Objections & Risks', details: 'Concerns and blockers.' },
      { title: 'Next Step Plan', details: 'Mutual action plan with dates.' },
    ]
  ),
  mkDefault(
    'product_demo',
    'Product Demo',
    'sparkles',
    'Demo call summary focused on reactions, objections, and follow-through.',
    [
      { title: 'Demo Flow Covered', details: 'What was shown in sequence.' },
      { title: 'Stakeholder Reactions', details: 'Positive signals and hesitation points.' },
      { title: 'Feature Requests', details: 'Requested capabilities and use cases.' },
      { title: 'Objections', details: 'Concerns raised and responses.' },
      { title: 'Post-Demo Actions', details: 'Owners and deadlines.' },
    ]
  ),
  mkDefault(
    'daily_standup',
    'Daily Standup',
    'calendar',
    'Short daily sync focused on progress and blockers.',
    [
      { title: 'Yesterday', details: 'Completed work per person/team.' },
      { title: 'Today', details: 'Planned work per person/team.' },
      { title: 'Blockers', details: 'Dependencies and needed help.' },
      { title: 'Cross-team Asks', details: 'Requests that require coordination.' },
      { title: 'Immediate Next Actions', details: 'What happens right after standup.' },
    ]
  ),
  mkDefault(
    'coaching',
    'Coaching / 1:1',
    'heart',
    'Manager-coaching conversation with focus on growth, commitments, and support.',
    [
      { title: 'Current Themes', details: 'What matters most to the coachee right now.' },
      { title: 'Wins & Progress', details: 'Concrete achievements and momentum.' },
      { title: 'Challenges', details: 'Obstacles, root causes, and context.' },
      { title: 'Coaching Guidance', details: 'Advice, frameworks, and agreed support.' },
      { title: 'Commitments', details: 'Who will do what by when.' },
    ]
  ),
];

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

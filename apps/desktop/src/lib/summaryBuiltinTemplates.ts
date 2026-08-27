/** Desktop default recap template ids (not `custom:*`). */

export interface SummaryBuiltinTemplateOption {
  id: string;
  label: string;
}

/**
 * Opt in to per-meeting selection (LUM-0250). Every other id here is applied to
 * every meeting; this one asks each meeting's own content which to use, and
 * falls back to Smart Recap whenever the content does not clearly say.
 *
 * Deliberately not the default: choosing wrongly reads as a broken summary
 * rather than a wrong setting, and the selection has not yet been measured
 * against hand-labelled meetings.
 */
export const SUMMARY_TEMPLATE_AUTO_ID = 'auto';

export const SUMMARY_BUILTIN_TEMPLATE_OPTIONS: SummaryBuiltinTemplateOption[] = [
  { id: SUMMARY_TEMPLATE_AUTO_ID, label: 'Choose automatically per meeting' },
  { id: 'smart_recap', label: 'Smart Recap' },
  { id: 'meeting_minutes', label: 'Meeting Minutes' },
  { id: 'one_on_one', label: '1:1' },
  { id: 'team_sync', label: 'Team Sync / Stand-up' },
  { id: 'project_review', label: 'Project Review' },
  { id: 'retrospective', label: 'Retrospective' },
  { id: 'brainstorm_workshop', label: 'Brainstorm / Workshop' },
  { id: 'customer_discovery', label: 'Customer Discovery' },
  { id: 'user_research', label: 'User Interview / Research' },
  { id: 'design_engineering_review', label: 'Design / Engineering Review' },
  { id: 'sales_discovery', label: 'Sales Discovery' },
  { id: 'client_call', label: 'Product Demo / Client Call' },
  { id: 'candidate_interview', label: 'Candidate Interview' },
  { id: 'training_lecture', label: 'Training / Lecture' },
  { id: 'incident_postmortem', label: 'Incident / Postmortem' },
  { id: 'executive_review', label: 'Board / Executive Review' },
];

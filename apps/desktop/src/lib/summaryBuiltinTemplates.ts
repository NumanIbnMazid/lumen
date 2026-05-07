/** Matches sidecar VALID_TEMPLATES / desktop default recap shapes (not `custom:*`). */

export interface SummaryBuiltinTemplateOption {
  id: string;
  label: string;
}

export const SUMMARY_BUILTIN_TEMPLATE_OPTIONS: SummaryBuiltinTemplateOption[] = [
  { id: 'meeting', label: 'General meeting' },
  { id: 'client', label: 'Client / stakeholder' },
  { id: 'product', label: 'Product' },
  { id: 'sales', label: 'Sales' },
  { id: 'engineering', label: 'Engineering' },
  { id: 'weekly_sync', label: 'Weekly sync' },
  { id: 'interview', label: 'Interview' },
  { id: '1on1', label: 'One-on-one' },
  { id: 'standup', label: 'Stand-up' },
  { id: 'brainstorm', label: 'Brainstorm' },
  { id: 'lecture', label: 'Lecture / training' },
];

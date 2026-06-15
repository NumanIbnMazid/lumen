export type NavId =
  | 'overview'
  | 'plans'
  | 'plan-studio'
  | 'users'
  | 'finance'
  | 'rate-cards'
  | 'pricing'
  | 'config'
  | 'audit';

export interface NavItem {
  id: NavId;
  label: string;
  description: string;
  badge?: number;
}

export const NAV_ITEMS: Omit<NavItem, 'badge'>[] = [
  { id: 'overview', label: 'Overview', description: 'Platform snapshot' },
  { id: 'plans', label: 'Plans', description: 'Revision ladder' },
  { id: 'plan-studio', label: 'Plan studio', description: 'Economics & suggestions' },
  { id: 'users', label: 'Users', description: 'Subscriptions & usage' },
  { id: 'finance', label: 'Finance', description: 'Margins & economics' },
  { id: 'rate-cards', label: 'Rate cards', description: 'Vendor COGS' },
  { id: 'pricing', label: 'Pricing inbox', description: 'Drift monitor' },
  { id: 'config', label: 'Managed config', description: 'Global defaults' },
  { id: 'audit', label: 'Audit log', description: 'Operator actions' },
];

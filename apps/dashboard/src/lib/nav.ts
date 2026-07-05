export type NavId =
  | 'overview'
  | 'plans'
  | 'plan-studio'
  | 'users'
  | 'transactions'
  | 'revenue'
  | 'finance'
  | 'rate-cards'
  | 'pricing'
  | 'vendor-ops'
  | 'vendor-routing'
  | 'api-logs'
  | 'config-rollouts'
  | 'config'
  | 'audit';

export interface NavItem {
  id: NavId;
  path: string;
  label: string;
  description: string;
  badge?: number;
}

export const NAV_ITEMS: Omit<NavItem, 'badge'>[] = [
  { id: 'overview', path: '/', label: 'Overview', description: 'Platform snapshot' },
  { id: 'plans', path: '/plans', label: 'Plans', description: 'Revision ladder' },
  {
    id: 'plan-studio',
    path: '/plan-studio',
    label: 'Plan studio',
    description: 'Economics & suggestions',
  },
  { id: 'users', path: '/users', label: 'Users', description: 'Subscriptions & usage' },
  {
    id: 'transactions',
    path: '/transactions',
    label: 'Transactions',
    description: 'Payments & checkout',
  },
  { id: 'revenue', path: '/revenue', label: 'Revenue', description: 'Income & adjustments' },
  { id: 'finance', path: '/finance', label: 'Finance', description: 'Margins & economics' },
  { id: 'rate-cards', path: '/rate-cards', label: 'Rate cards', description: 'Vendor COGS' },
  { id: 'pricing', path: '/pricing', label: 'Pricing inbox', description: 'Drift monitor' },
  {
    id: 'vendor-ops',
    path: '/vendor-ops',
    label: 'Vendor ops',
    description: 'Usage & billing cycles',
  },
  {
    id: 'vendor-routing',
    path: '/vendor-routing',
    label: 'Vendor routing',
    description: 'Capability → vendor policy',
  },
  {
    id: 'api-logs',
    path: '/api-logs',
    label: 'API logs',
    description: 'Desktop proxy call trace',
  },
  {
    id: 'config-rollouts',
    path: '/config-rollouts',
    label: 'Config rollouts',
    description: 'Canary config jobs',
  },
  { id: 'config', path: '/config', label: 'Managed config', description: 'Global defaults' },
  { id: 'audit', path: '/audit', label: 'Audit log', description: 'Operator actions' },
];

const NAV_IDS = new Set<NavId>(NAV_ITEMS.map((item) => item.id));

export function isNavId(value: string): value is NavId {
  return NAV_IDS.has(value as NavId);
}

/** Resolve sidebar highlight from the current URL (survives browser refresh). */
export function navIdFromPath(pathname: string): NavId {
  const normalized = pathname.replace(/\/+$/, '') || '/';
  const item = NAV_ITEMS.find((entry) => entry.path === normalized);
  return item?.id ?? 'overview';
}

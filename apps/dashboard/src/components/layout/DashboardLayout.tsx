import type { ReactNode } from 'react';
import type { NavId } from '../../lib/nav.js';
import { Sidebar } from './Sidebar.js';
import { TopBar } from './TopBar.js';

export function DashboardLayout({
  activeNav,
  onNavigate,
  pendingAlerts,
  lastRefresh,
  onRefresh,
  refreshing,
  children,
}: {
  activeNav: NavId;
  onNavigate: (id: NavId) => void;
  pendingAlerts: number;
  lastRefresh: number | null;
  onRefresh: () => void;
  refreshing: boolean;
  children: ReactNode;
}) {
  return (
    <div className="flex h-screen overflow-hidden">
      <Sidebar active={activeNav} onNavigate={onNavigate} pendingAlerts={pendingAlerts} />
      <div className="flex min-h-0 min-w-0 flex-1 flex-col">
        <TopBar lastRefresh={lastRefresh} onRefresh={onRefresh} refreshing={refreshing} />
        <main className="min-h-0 flex-1 overflow-y-auto px-6 py-6 lg:px-8">{children}</main>
      </div>
    </div>
  );
}

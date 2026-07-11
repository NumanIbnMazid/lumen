import type { ReactNode } from 'react';
import { CommandPalette } from '../CommandPalette.js';
import { Sidebar } from './Sidebar.js';
import { TopBar } from './TopBar.js';

export function DashboardLayout({
  pendingAlerts,
  lastRefresh,
  onRefresh,
  refreshing,
  children,
}: {
  pendingAlerts: number;
  lastRefresh: number | null;
  onRefresh: () => void;
  refreshing: boolean;
  children: ReactNode;
}) {
  return (
    <div className="flex h-screen overflow-hidden">
      <Sidebar pendingAlerts={pendingAlerts} />
      <div className="flex min-h-0 min-w-0 flex-1 flex-col">
        <TopBar lastRefresh={lastRefresh} onRefresh={onRefresh} refreshing={refreshing} />
        <main className="min-h-0 flex-1 overflow-y-auto px-6 py-6 lg:px-8">{children}</main>
      </div>
      <CommandPalette />
    </div>
  );
}

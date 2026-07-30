import type { ReactNode } from 'react';
import { CommandPalette } from '../CommandPalette.js';
import { Sidebar } from './Sidebar.js';
import { TopBar } from './TopBar.js';

export function DashboardLayout({
  pendingAlerts,
  storeBackend,
  lastRefresh,
  onRefresh,
  refreshing,
  children,
}: {
  pendingAlerts: number;
  storeBackend: 'postgres' | 'memory' | 'unknown';
  lastRefresh: number | null;
  onRefresh: () => void;
  refreshing: boolean;
  children: ReactNode;
}) {
  return (
    <div className="flex h-screen overflow-hidden">
      {/* WCAG 2.4.1 Bypass Blocks: first focusable element, off-screen until
          focused, then jumps operators past the sidebar to the page content. */}
      <a
        href="#main"
        className="absolute -top-16 left-4 z-50 rounded-lg bg-indigo-600 px-4 py-2 text-sm font-semibold text-white transition-all focus:top-4"
      >
        Skip to content
      </a>
      <Sidebar pendingAlerts={pendingAlerts} storeBackend={storeBackend} />
      <div className="flex min-h-0 min-w-0 flex-1 flex-col">
        <TopBar lastRefresh={lastRefresh} onRefresh={onRefresh} refreshing={refreshing} />
        <main
          id="main"
          tabIndex={-1}
          className="min-h-0 flex-1 overflow-y-auto px-6 py-6 focus:outline-none lg:px-8"
        >
          {children}
        </main>
      </div>
      <CommandPalette />
    </div>
  );
}

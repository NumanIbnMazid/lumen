import { Outlet } from 'react-router-dom';
import { Sidebar } from '../components/Sidebar.js';
import { useKeyboardShortcuts } from '../hooks/useKeyboardShortcuts.js';

export function Main() {
  useKeyboardShortcuts();

  return (
    <div
      className="app-bg flex h-screen overflow-hidden"
      style={{ color: 'var(--lumen-text-primary)' }}
    >
      <Sidebar />
      <main className="relative flex flex-1 flex-col overflow-hidden">
        <Outlet />
      </main>
    </div>
  );
}

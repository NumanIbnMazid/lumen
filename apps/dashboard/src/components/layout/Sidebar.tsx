import { NavLink } from 'react-router-dom';
import { useAuth } from '../../lib/auth.js';
import { NAV_ITEMS } from '../../lib/nav.js';
import { Button } from '../ui/Button.js';

function navLinkClass(isActive: boolean): string {
  return `flex w-full items-center justify-between rounded-lg px-3 py-2.5 text-left text-sm transition ${
    isActive
      ? 'bg-[var(--dash-sidebar-active)] text-white'
      : 'text-slate-300 hover:bg-[var(--dash-sidebar-hover)] hover:text-white'
  }`;
}

export type StoreBackend = 'postgres' | 'memory' | 'unknown';

export function storeBackendLabel(backend: StoreBackend): string {
  switch (backend) {
    case 'postgres':
      return 'PostgreSQL store';
    case 'memory':
      return 'Temporary in-memory store';
    default:
      return 'Storage status unavailable';
  }
}

export function Sidebar({
  pendingAlerts,
  storeBackend,
}: {
  pendingAlerts: number;
  storeBackend: StoreBackend;
}) {
  const auth = useAuth();
  const signedInEmail = auth.mode === 'supabase' ? auth.session?.user.email : null;

  return (
    <aside className="flex h-screen w-60 shrink-0 flex-col overflow-hidden border-r border-slate-800 bg-[var(--dash-sidebar)] text-slate-200">
      <div className="border-b border-slate-800 px-5 py-5">
        <div className="flex items-center gap-2">
          <div
            className="flex h-8 w-8 items-center justify-center rounded-lg bg-indigo-500 text-sm font-bold text-white"
            aria-hidden
          >
            L
          </div>
          <div>
            <p className="text-sm font-semibold text-white">Lumen Cloud</p>
            <p className="text-xs text-slate-400">Admin console</p>
          </div>
        </div>
      </div>
      <nav className="min-h-0 flex-1 overflow-y-auto px-3 py-4" aria-label="Admin">
        <ul className="space-y-0.5">
          {NAV_ITEMS.map((item) => {
            const badge = item.id === 'pricing' && pendingAlerts > 0 ? pendingAlerts : undefined;
            return (
              <li key={item.id}>
                <NavLink
                  to={item.path}
                  end={item.path === '/'}
                  className={({ isActive }) => navLinkClass(isActive)}
                >
                  <span className="font-medium">{item.label}</span>
                  {badge ? (
                    <span className="rounded-full bg-amber-500 px-2 py-0.5 text-xs font-bold text-white">
                      {badge}
                    </span>
                  ) : null}
                </NavLink>
              </li>
            );
          })}
        </ul>
      </nav>
      <div className="border-t border-slate-800 px-5 py-4 text-xs text-slate-500">
        {signedInEmail ? (
          <div className="space-y-2">
            <p className="truncate text-slate-400">{signedInEmail}</p>
            <Button
              variant="ghost"
              className="w-full justify-start px-0 text-slate-400 hover:text-white"
              onClick={() => auth.signOut().catch(console.error)}
            >
              Sign out
            </Button>
          </div>
        ) : (
          <p className="text-slate-400">Local admin session</p>
        )}
        <p className={signedInEmail ? 'mt-2' : 'mt-1'}>{storeBackendLabel(storeBackend)}</p>
      </div>
    </aside>
  );
}

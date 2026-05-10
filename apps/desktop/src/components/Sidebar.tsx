import { useEffect, useState } from 'react';
import { NavLink, useLocation } from 'react-router-dom';
import { APP_NAME } from '../lib/brand.js';
import { RecordingInputControls } from './RecordingInputControls.js';
import { SparkButton } from './SparkButton.js';

interface NavItem {
  to: string;
  label: string;
  icon: React.ReactNode;
  exact?: boolean;
}

const NAV_ITEMS: NavItem[] = [
  {
    to: '/',
    label: 'Home',
    exact: true,
    icon: (
      <svg viewBox="0 0 20 20" fill="currentColor" className="h-4.5 w-4.5" aria-hidden="true">
        <path
          fillRule="evenodd"
          d="M9.293 2.293a1 1 0 011.414 0l7 7A1 1 0 0117 11h-1v6a1 1 0 01-1 1h-2a1 1 0 01-1-1v-3a1 1 0 00-1-1H9a1 1 0 00-1 1v3a1 1 0 01-1 1H5a1 1 0 01-1-1v-6H3a1 1 0 01-.707-1.707l7-7z"
          clipRule="evenodd"
        />
      </svg>
    ),
  },
  {
    to: '/sessions',
    label: 'Sessions',
    icon: (
      <svg viewBox="0 0 20 20" fill="currentColor" className="h-4.5 w-4.5" aria-hidden="true">
        <path
          fillRule="evenodd"
          d="M2 4.75A.75.75 0 012.75 4h14.5a.75.75 0 010 1.5H2.75A.75.75 0 012 4.75zm0 10.5a.75.75 0 01.75-.75h7.5a.75.75 0 010 1.5h-7.5a.75.75 0 01-.75-.75zM2 10a.75.75 0 01.75-.75h14.5a.75.75 0 010 1.5H2.75A.75.75 0 012 10z"
          clipRule="evenodd"
        />
      </svg>
    ),
  },
  {
    to: '/trash',
    label: 'Trash',
    icon: (
      <svg viewBox="0 0 20 20" fill="currentColor" className="h-4.5 w-4.5" aria-hidden="true">
        {/* Classic bin silhouette (read clearly at 18px); centered from 16×16 artwork */}
        <g transform="translate(2 2)">
          <path d="M2.5 1a1 1 0 0 0-1 1v1a1 1 0 0 0 1 1H3v9a2 2 0 0 0 2 2h6a2 2 0 0 0 2-2V4h.5a1 1 0 0 0 1-1V2a1 1 0 0 0-1-1H10a1 1 0 0 0-1-1H7a1 1 0 0 0-1 1H2.5zm3 4a.5.5 0 0 1 .5.5v7a.5.5 0 0 1-1 0v-7a.5.5 0 0 1 .5-.5zM8 5a.5.5 0 0 1 .5.5v7a.5.5 0 0 1-1 0v-7A.5.5 0 0 1 8 5zm3 .5v7a.5.5 0 0 1-1 0v-7a.5.5 0 0 1 1 0z" />
        </g>
      </svg>
    ),
  },
  {
    to: '/settings',
    label: 'Settings',
    icon: (
      <svg viewBox="0 0 20 20" fill="currentColor" className="h-4.5 w-4.5" aria-hidden="true">
        <path
          fillRule="evenodd"
          d="M7.84 1.804A1 1 0 018.82 1h2.36a1 1 0 01.98.804l.331 1.652a6.993 6.993 0 011.929 1.115l1.598-.54a1 1 0 011.186.447l1.18 2.044a1 1 0 01-.205 1.251l-1.267 1.113a7.047 7.047 0 010 2.228l1.267 1.113a1 1 0 01.206 1.25l-1.18 2.045a1 1 0 01-1.187.447l-1.598-.54a6.993 6.993 0 01-1.929 1.115l-.33 1.652a1 1 0 01-.98.804H8.82a1 1 0 01-.98-.804l-.331-1.652a6.993 6.993 0 01-1.929-1.115l-1.598.54a1 1 0 01-1.186-.447l-1.18-2.044a1 1 0 01.205-1.251l1.267-1.114a7.05 7.05 0 010-2.227L1.821 7.773a1 1 0 01-.206-1.25l1.18-2.045a1 1 0 011.187-.447l1.598.54A6.993 6.993 0 017.51 3.456l.33-1.652zM10 13a3 3 0 100-6 3 3 0 000 6z"
          clipRule="evenodd"
        />
      </svg>
    ),
  },
];

const COLLAPSE_KEY = 'lumen:sidebar-collapsed';

export function Sidebar() {
  const [collapsed, setCollapsed] = useState(() => {
    const stored = localStorage.getItem(COLLAPSE_KEY);
    if (stored !== null) return stored === 'true';
    return window.innerWidth < 1024;
  });
  const location = useLocation();

  useEffect(() => {
    const handler = () => {
      if (window.innerWidth < 1024 && !collapsed) setCollapsed(true);
    };
    window.addEventListener('resize', handler);
    return () => window.removeEventListener('resize', handler);
  }, [collapsed]);

  const toggle = () => {
    setCollapsed((c) => {
      localStorage.setItem(COLLAPSE_KEY, String(!c));
      return !c;
    });
  };

  const width = collapsed ? 'w-16' : 'w-60';

  return (
    <aside
      className={[
        'glass-side relative z-30 flex shrink-0 flex-col overflow-visible transition-all duration-[220ms] ease-in-out',
        width,
      ].join(' ')}
      style={{ color: 'var(--lumen-text-secondary)' }}
    >
      {/* Header — logo + collapse toggle */}
      <div className="flex h-14 items-center justify-between px-3 shrink-0">
        {!collapsed && (
          <div className="flex items-center gap-2 overflow-hidden">
            <LumenLogo />
            <span
              className="text-sm font-semibold tracking-tight truncate"
              style={{ color: 'var(--lumen-text-primary)' }}
            >
              {APP_NAME}
            </span>
          </div>
        )}
        {collapsed && (
          <div className="mx-auto">
            <LumenLogo />
          </div>
        )}
        {!collapsed && (
          <button
            type="button"
            onClick={toggle}
            title="Collapse sidebar"
            className="lumen-interactive-hover rounded-lg p-1"
            style={{ color: 'var(--lumen-text-muted)' }}
          >
            <svg viewBox="0 0 20 20" fill="currentColor" className="h-4 w-4" aria-hidden="true">
              <path
                fillRule="evenodd"
                d="M12.79 5.23a.75.75 0 01-.02 1.06L8.832 10l3.938 3.71a.75.75 0 11-1.04 1.08l-4.5-4.25a.75.75 0 010-1.08l4.5-4.25a.75.75 0 011.06.02z"
                clipRule="evenodd"
              />
            </svg>
          </button>
        )}
        {collapsed && (
          <button
            type="button"
            onClick={toggle}
            title="Expand sidebar"
            className="lumen-interactive-hover absolute -right-3 top-14 z-30 flex h-6 w-6 items-center justify-center rounded-full border backdrop-blur-sm transition-colors"
            style={{
              borderColor: 'var(--lumen-glass-border)',
              background: 'var(--lumen-glass-fill-strong)',
              color: 'var(--lumen-text-muted)',
            }}
          >
            <svg viewBox="0 0 20 20" fill="currentColor" className="h-3 w-3" aria-hidden="true">
              <path
                fillRule="evenodd"
                d="M7.21 14.77a.75.75 0 01.02-1.06L11.168 10 7.23 6.29a.75.75 0 111.04-1.08l4.5 4.25a.75.75 0 010 1.08l-4.5 4.25a.75.75 0 01-1.06-.02z"
                clipRule="evenodd"
              />
            </svg>
          </button>
        )}
      </div>

      {/* Top action — single record control + input settings (same persisted values as Settings) */}
      <div
        className="shrink-0 border-t px-3 py-3 space-y-2"
        style={{ borderTopColor: 'var(--lumen-side-border)' }}
      >
        <SparkButton collapsed={collapsed} />
        {!collapsed && <RecordingInputControls />}
      </div>

      {/* Navigation */}
      <nav
        className="flex flex-1 flex-col gap-0.5 px-2 py-2 overflow-hidden border-t"
        style={{ borderTopColor: 'var(--lumen-side-border)' }}
      >
        {NAV_ITEMS.map((item) => (
          <SidebarLink
            key={item.to}
            item={item}
            collapsed={collapsed}
            active={
              item.exact ? location.pathname === item.to : location.pathname.startsWith(item.to)
            }
          />
        ))}
      </nav>
    </aside>
  );
}

function SidebarLink({
  item,
  collapsed,
  active,
}: {
  item: NavItem;
  collapsed: boolean;
  active: boolean;
}) {
  return (
    <NavLink
      to={item.to}
      end={item.exact ?? false}
      title={collapsed ? item.label : undefined}
      className={[
        'group relative flex items-center gap-3 rounded-xl px-2.5 py-2 text-sm font-medium transition-all',
        'focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-indigo-400',
        active ? '' : 'lumen-interactive-hover',
        collapsed ? 'justify-center' : '',
      ].join(' ')}
      style={
        active ? { color: 'var(--lumen-text-primary)' } : { color: 'var(--lumen-text-secondary)' }
      }
    >
      {/* Active background */}
      {active && (
        <span className="absolute inset-0 rounded-xl bg-gradient-to-r from-indigo-500/20 to-fuchsia-500/10" />
      )}
      {/* Icon with gradient fill when active */}
      <span
        className={[
          'relative z-10 shrink-0',
          active ? 'text-transparent [&>svg]:fill-[url(#sidebar-gradient)]' : 'text-current',
        ].join(' ')}
      >
        {active && (
          <svg width="0" height="0" className="absolute" aria-hidden="true">
            <defs>
              <linearGradient id="sidebar-gradient" x1="0" x2="1" y1="0" y2="0">
                <stop offset="0%" stopColor="#818cf8" />
                <stop offset="100%" stopColor="#d946ef" />
              </linearGradient>
            </defs>
          </svg>
        )}
        {item.icon}
      </span>
      {!collapsed && <span className="relative z-10 truncate">{item.label}</span>}

      {/* Tooltip for collapsed state */}
      {collapsed && (
        <span
          className="pointer-events-none absolute left-full ml-2 z-50 whitespace-nowrap rounded-lg px-2.5 py-1.5 text-xs font-medium opacity-0 transition-opacity group-hover:opacity-100 glass"
          style={{ color: 'var(--lumen-text-primary)' }}
        >
          {item.label}
        </span>
      )}
    </NavLink>
  );
}

function LumenLogo() {
  return (
    <div className="flex h-7 w-7 shrink-0 items-center justify-center rounded-lg bg-gradient-to-br from-indigo-400 to-fuchsia-500 shadow-lg shadow-indigo-500/30">
      <svg viewBox="0 0 24 24" fill="none" className="h-3.5 w-3.5 text-white" aria-hidden="true">
        <path
          d="M12 3v2m0 14v2m9-9h-2M5 12H3m15.364-6.364l-1.414 1.414M6.05 17.95l-1.414 1.414m0-13.728l1.414 1.414m11.314 11.314l1.414 1.414"
          stroke="currentColor"
          strokeWidth="2"
          strokeLinecap="round"
        />
      </svg>
    </div>
  );
}

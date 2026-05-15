import { invoke } from '@tauri-apps/api/core';
import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { NavLink, useLocation, useNavigate } from 'react-router-dom';

import { usePolling } from '../hooks/usePolling.js';
import { useProfileAvatar } from '../hooks/useProfileAvatar.js';
import { useSettings } from '../hooks/useSettings.js';
import { APP_NAME } from '../lib/brand.js';
import type { SupabaseAuthStatus } from '../lib/diagnosticsTypes.js';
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

function SidebarAccountSection({ collapsed }: { collapsed: boolean }) {
  const navigate = useNavigate();
  const location = useLocation();
  const { settings } = useSettings();
  const [auth, setAuth] = useState<SupabaseAuthStatus | undefined>(undefined);
  const [open, setOpen] = useState(false);
  const rootRef = useRef<HTMLDivElement>(null);

  const load = useCallback(async () => {
    try {
      const s = await invoke<SupabaseAuthStatus>('get_supabase_auth_status');
      setAuth(s);
    } catch {
      setAuth({ signedIn: false, userId: null, userEmail: null, supabaseUrlConfigured: false });
    }
  }, []);

  // Poll the Supabase auth status. Once the initial state is loaded we drop to
  // a slower cadence and pause while the window is hidden or offline.
  const pollInterval = auth === undefined ? 5000 : 30000;
  usePolling(load, true, pollInterval, { pauseWhenHidden: true, pauseWhenOffline: true });

  const name = useMemo(() => {
    if (auth?.signedIn) {
      return (
        settings?.cloudAccountProfile?.displayName?.trim() || auth.userEmail?.trim() || 'Signed in'
      );
    }
    return 'Account';
  }, [auth, settings?.cloudAccountProfile?.displayName]);

  const avatarFileName = auth?.signedIn ? settings?.cloudAccountProfile?.avatarFileName : null;
  const { src: avatarSrc } = useProfileAvatar(avatarFileName);

  // Close the account menu on route change so navigating elsewhere doesn't
  // leave a popover hanging open over the new page.
  // biome-ignore lint/correctness/useExhaustiveDependencies: intentionally re-run when `pathname` changes
  useEffect(() => {
    setOpen(false);
  }, [location.pathname]);

  useEffect(() => {
    const onDoc = (e: MouseEvent) => {
      if (!open) return;
      const el = rootRef.current;
      if (el && !el.contains(e.target as Node)) setOpen(false);
    };
    document.addEventListener('mousedown', onDoc);
    return () => document.removeEventListener('mousedown', onDoc);
  }, [open]);

  const onSignOut = async () => {
    setOpen(false);
    try {
      await invoke('supabase_sign_out');
      await load();
    } catch {
      /* ignore */
    }
  };

  if (!auth?.supabaseUrlConfigured) {
    return null;
  }

  return (
    <div ref={rootRef} className="relative z-20 px-2">
      <button
        type="button"
        onClick={() => setOpen((o) => !o)}
        title={collapsed ? name : 'Account menu'}
        className={[
          'group flex w-full items-center gap-3 rounded-xl px-2.5 py-2 text-left text-sm font-medium transition-colors lumen-interactive-hover',
          collapsed ? 'justify-center' : '',
        ].join(' ')}
        style={{ color: 'var(--lumen-text-secondary)' }}
        aria-expanded={open}
        aria-haspopup="menu"
      >
        <span
          className="relative z-10 flex h-8 w-8 shrink-0 items-center justify-center overflow-hidden rounded-lg border text-[10px] font-semibold"
          style={{
            borderColor: 'var(--lumen-glass-border)',
            backgroundColor: 'var(--lumen-input-fill)',
            color: 'var(--lumen-text-muted)',
          }}
        >
          {avatarSrc ? (
            <img
              src={avatarSrc}
              alt=""
              loading="lazy"
              decoding="async"
              className="h-full w-full object-cover"
            />
          ) : (
            <span className="uppercase tracking-tight" aria-hidden>
              {name.slice(0, 2).toUpperCase()}
            </span>
          )}
        </span>
        {!collapsed ? (
          <span
            className="relative z-10 min-w-0 flex-1 truncate"
            style={{ color: 'var(--lumen-text-primary)' }}
          >
            {name}
          </span>
        ) : null}
        {!collapsed ? (
          <svg
            viewBox="0 0 20 20"
            fill="currentColor"
            className="relative z-10 h-4 w-4 shrink-0"
            aria-hidden="true"
          >
            <path
              fillRule="evenodd"
              d="M5.23 7.21a.75.75 0 011.06.02L10 11.168l3.71-3.938a.75.75 0 111.08 1.04l-4.25 4.5a.75.75 0 01-1.08 0l-4.25-4.5a.75.75 0 01.02-1.06z"
              clipRule="evenodd"
            />
          </svg>
        ) : null}
      </button>

      {open ? (
        <div
          className="absolute bottom-full left-2 right-2 z-[120] mb-3 overflow-hidden rounded-xl border glass shadow-lg"
          style={{ borderColor: 'var(--lumen-glass-border)' }}
          role="menu"
        >
          <button
            type="button"
            role="menuitem"
            className="block w-full px-3 py-2.5 text-left text-sm lumen-interactive-hover"
            style={{ color: 'var(--lumen-text-primary)' }}
            onClick={() => {
              setOpen(false);
              navigate('/account');
            }}
          >
            Profile &amp; security
          </button>
          <button
            type="button"
            role="menuitem"
            className="block w-full px-3 py-2.5 text-left text-sm lumen-interactive-hover"
            style={{ color: 'var(--lumen-text-primary)' }}
            onClick={() => {
              setOpen(false);
              navigate('/sign-in');
            }}
          >
            {auth?.signedIn ? 'Switch account' : 'Sign in'}
          </button>
          {auth?.signedIn ? (
            <button
              type="button"
              role="menuitem"
              className="block w-full px-3 py-2.5 text-left text-sm lumen-danger-hover"
              style={{ color: 'var(--lumen-text-secondary)' }}
              onClick={() => void onSignOut()}
            >
              Sign out
            </button>
          ) : null}
        </div>
      ) : null}
    </div>
  );
}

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

      <div
        className="shrink-0 border-t px-3 py-3 space-y-2"
        style={{ borderTopColor: 'var(--lumen-side-border)' }}
      >
        <SparkButton collapsed={collapsed} />
        {!collapsed && <RecordingInputControls />}
      </div>

      <nav
        className="flex min-h-0 flex-1 flex-col gap-0.5 overflow-y-auto px-2 py-2 border-t"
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

      <div
        className="mt-auto shrink-0 border-t pb-3 pt-2"
        style={{ borderTopColor: 'var(--lumen-side-border)' }}
      >
        <div
          className="mx-3 mb-4 border-t border-dashed pt-1"
          style={{ borderTopColor: 'var(--lumen-glass-border)' }}
          aria-hidden
        />
        <SidebarAccountSection collapsed={collapsed} />
      </div>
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
        'focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[color-mix(in_srgb,var(--lumen-accent-from)_55%,transparent)]',
        active ? '' : 'lumen-interactive-hover',
        collapsed ? 'justify-center' : '',
      ].join(' ')}
      style={
        active
          ? {
              color: 'var(--lumen-text-primary)',
              backgroundColor: 'var(--lumen-hover-surface)',
              boxShadow: 'inset 0 0 0 1px var(--lumen-glass-border)',
            }
          : { color: 'var(--lumen-text-secondary)' }
      }
    >
      <span
        className="relative z-10 shrink-0"
        style={active ? { color: 'var(--lumen-accent-from)' } : undefined}
      >
        {item.icon}
      </span>
      {!collapsed && <span className="relative z-10 truncate">{item.label}</span>}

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
    <div
      className="flex h-7 w-7 shrink-0 items-center justify-center rounded-lg shadow-md"
      style={{
        background: 'linear-gradient(135deg, var(--lumen-accent-from), var(--lumen-accent-to))',
        boxShadow: '0 8px 20px -8px var(--lumen-accent-glow)',
      }}
    >
      <svg
        viewBox="0 0 24 24"
        fill="none"
        className="h-3.5 w-3.5"
        style={{ color: 'var(--lumen-text-primary)' }}
        aria-hidden="true"
      >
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

import { invoke } from '@tauri-apps/api/core';
import { useEffect, useMemo, useRef, useState } from 'react';
import { NavLink, useLocation, useNavigate } from 'react-router-dom';

import { useCloudEntitlements } from '../hooks/useCloudEntitlements.js';
import { useProfileAvatar } from '../hooks/useProfileAvatar.js';
import { useSettings } from '../hooks/useSettings.js';
import { useSupabaseAuth } from '../hooks/useSupabaseAuth.js';
import { APP_NAME } from '../lib/brand.js';
import { LumenMark } from './LumenMark.js';
import { PlanUsagePanel } from './PlanUsagePanel.js';
import { RecordingInputControls } from './RecordingInputControls.js';
import { SparkButton } from './SparkButton.js';

interface NavItem {
  to: string;
  label: string;
  icon: React.ReactNode;
  exact?: boolean;
}

/**
 * The five-surface IA (LUM-0034 phase C, design: desktop-ia-design.md). Pure
 * {to,label} pairs — exported so the IA is testable without rendering the whole
 * Sidebar (which pulls in Tauri hooks). Existing route paths are kept (Live=`/`,
 * Meetings=`/sessions`, Speakers=`/voices-library`) so deep links + the
 * recording-stopped navigation keep working; new-IA aliases resolve in App.tsx.
 */
export const NAV_DESTINATIONS: { to: string; label: string; exact?: boolean }[] = [
  { to: '/', label: 'Live', exact: true },
  { to: '/sessions', label: 'Meetings' },
  { to: '/chat', label: 'AI chat' },
  { to: '/voices-library', label: 'Speakers' },
  { to: '/automations', label: 'Automations' },
  { to: '/settings', label: 'Settings' },
];

const NAV_ICONS: Record<string, React.ReactNode> = {
  '/chat': (
    <svg
      viewBox="0 0 20 20"
      fill="none"
      stroke="currentColor"
      className="h-4.5 w-4.5"
      aria-hidden="true"
    >
      <path d="M3 3h14v10H8l-5 4V3Z" />
    </svg>
  ),
  '/': (
    <svg viewBox="0 0 20 20" fill="currentColor" className="h-4.5 w-4.5" aria-hidden="true">
      <path d="M10 3a4 4 0 00-4 4v3a4 4 0 008 0V7a4 4 0 00-4-4z" />
      <path d="M4 10a6 6 0 0012 0h-1.5a4.5 4.5 0 01-9 0H4zm5 6h2v2H9v-2z" />
    </svg>
  ),
  '/sessions': (
    <svg viewBox="0 0 20 20" fill="currentColor" className="h-4.5 w-4.5" aria-hidden="true">
      <path
        fillRule="evenodd"
        d="M2 4.75A.75.75 0 012.75 4h14.5a.75.75 0 010 1.5H2.75A.75.75 0 012 4.75zm0 10.5a.75.75 0 01.75-.75h7.5a.75.75 0 010 1.5h-7.5a.75.75 0 01-.75-.75zM2 10a.75.75 0 01.75-.75h14.5a.75.75 0 010 1.5H2.75A.75.75 0 012 10z"
        clipRule="evenodd"
      />
    </svg>
  ),
  '/voices-library': (
    <svg viewBox="0 0 20 20" fill="currentColor" className="h-4.5 w-4.5" aria-hidden="true">
      <path d="M7 4a3 3 0 116 0 3 3 0 01-6 0zm-3 12a6 6 0 0112 0v.5a.5.5 0 01-.5.5h-11a.5.5 0 01-.5-.5V16z" />
    </svg>
  ),
  '/automations': (
    <svg viewBox="0 0 20 20" fill="currentColor" className="h-4.5 w-4.5" aria-hidden="true">
      <path
        fillRule="evenodd"
        d="M11.3 1.046a1 1 0 01.7 1.19l-1.06 4.264h3.56a1 1 0 01.78 1.626l-7 8.75a1 1 0 01-1.76-.86l1.06-4.264H4.02a1 1 0 01-.78-1.626l7-8.75a1 1 0 011.06-.32z"
        clipRule="evenodd"
      />
    </svg>
  ),
  '/settings': (
    <svg viewBox="0 0 20 20" fill="currentColor" className="h-4.5 w-4.5" aria-hidden="true">
      <path
        fillRule="evenodd"
        d="M7.84 1.804A1 1 0 018.82 1h2.36a1 1 0 01.98.804l.331 1.652a6.993 6.993 0 011.929 1.115l1.598-.54a1 1 0 011.186.447l1.18 2.044a1 1 0 01-.205 1.251l-1.267 1.113a7.047 7.047 0 010 2.228l1.267 1.113a1 1 0 01.206 1.25l-1.18 2.045a1 1 0 01-1.187.447l-1.598-.54a6.993 6.993 0 01-1.929 1.115l-.33 1.652a1 1 0 01-.98.804H8.82a1 1 0 01-.98-.804l-.331-1.652a6.993 6.993 0 01-1.929-1.115l-1.598.54a1 1 0 01-1.186-.447l-1.18-2.044a1 1 0 01.205-1.251l1.267-1.114a7.05 7.05 0 010-2.227L1.821 7.773a1 1 0 01-.206-1.25l1.18-2.045a1 1 0 011.187-.447l1.598.54A6.993 6.993 0 017.51 3.456l.33-1.652zM10 13a3 3 0 100-6 3 3 0 000 6z"
        clipRule="evenodd"
      />
    </svg>
  ),
};

const NAV_ITEMS: NavItem[] = NAV_DESTINATIONS.map((d) => ({
  to: d.to,
  label: d.label,
  icon: NAV_ICONS[d.to],
  ...(d.exact ? { exact: true } : {}),
}));

const COLLAPSE_KEY = 'lumen:sidebar-collapsed';

function SidebarAccountSection({ collapsed }: { collapsed: boolean }) {
  const navigate = useNavigate();
  const location = useLocation();
  const { settings } = useSettings();
  const auth = useSupabaseAuth();
  const [open, setOpen] = useState(false);
  const rootRef = useRef<HTMLDivElement>(null);
  // Warm the shared entitlements store as soon as the sidebar mounts (not when the menu opens).
  useCloudEntitlements();

  const name = useMemo((): string => {
    if (auth?.signedIn) {
      const display = settings?.cloudAccountProfile?.displayName?.trim();
      const email = auth.userEmail?.trim();
      if (display) return display;
      if (email) {
        const local = email.split('@')[0] ?? '';
        return local.length > 0 ? local : email;
      }
      return 'Signed in';
    }
    if (auth === undefined) return 'Account';
    return auth.supabaseUrlConfigured ? 'Sign in' : 'Personal workspace';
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
    } catch {
      /* ignore */
    }
  };

  if (auth === undefined) {
    return null;
  }

  return (
    <div ref={rootRef} className="relative z-20 px-2">
      <button
        type="button"
        onClick={() => setOpen((o) => !o)}
        title={collapsed ? name : 'Account menu'}
        className={[
          'group flex w-full items-center gap-3 rounded-xl px-2.5 py-2 text-left text-sm font-medium transition-[background-color,color,box-shadow] duration-200 lumen-interactive-hover',
          collapsed ? 'justify-center' : '',
        ].join(' ')}
        style={
          open
            ? {
                color: 'var(--lumen-text-primary)',
                backgroundColor: 'var(--lumen-active-surface)',
                boxShadow: 'inset 0 0 0 1px var(--lumen-popover-border)',
              }
            : { color: 'var(--lumen-text-secondary)' }
        }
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
            className={[
              'relative z-10 h-4 w-4 shrink-0 transition-transform duration-200',
              open ? 'rotate-180' : '',
            ].join(' ')}
            style={{ color: open ? 'var(--lumen-text-primary)' : 'var(--lumen-text-muted)' }}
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
          className="absolute bottom-full left-2 right-2 z-[120] mb-3 overflow-hidden rounded-xl lumen-popover-panel"
          role="menu"
        >
          {auth?.signedIn ? (
            <>
              <div
                className="flex items-center gap-3 border-b px-3.5 py-3"
                style={{ borderColor: 'var(--lumen-popover-border)' }}
              >
                <span
                  className="flex h-9 w-9 shrink-0 items-center justify-center overflow-hidden rounded-lg border text-[10px] font-semibold uppercase"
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
                      className="h-full w-full object-cover"
                      loading="lazy"
                      decoding="async"
                    />
                  ) : (
                    name.slice(0, 2)
                  )}
                </span>
                <div className="min-w-0 flex-1">
                  <p
                    className="truncate text-sm font-medium"
                    style={{ color: 'var(--lumen-text-primary)' }}
                  >
                    {name}
                  </p>
                  {auth.userEmail ? (
                    <p className="truncate text-xs" style={{ color: 'var(--lumen-text-muted)' }}>
                      {auth.userEmail}
                    </p>
                  ) : null}
                </div>
              </div>
              <div className="px-3.5 pb-2">
                <PlanUsagePanel variant="compact" />
              </div>
              <button
                type="button"
                role="menuitem"
                className="flex w-full items-center gap-2 px-3.5 py-2.5 text-left text-sm lumen-interactive-hover"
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
                className="flex w-full items-center gap-2 px-3.5 py-2.5 text-left text-sm lumen-danger-hover"
                style={{ color: 'var(--lumen-text-secondary)' }}
                onClick={() => void onSignOut()}
              >
                Sign out
              </button>
            </>
          ) : (
            <>
              <div className="px-3.5 py-3">
                <p className="text-sm font-medium" style={{ color: 'var(--lumen-text-primary)' }}>
                  {auth?.supabaseUrlConfigured ? 'Cloud backup' : 'Personal workspace'}
                </p>
                <p
                  className="mt-1 text-xs leading-relaxed"
                  style={{ color: 'var(--lumen-text-secondary)' }}
                >
                  {auth?.supabaseUrlConfigured
                    ? 'Sign in to sync transcripts and recaps across your devices.'
                    : 'Your library stays on this device. Set up portable backups to your own storage.'}
                </p>
              </div>
              <button
                type="button"
                role="menuitem"
                className="mx-2 mb-2 flex w-[calc(100%-1rem)] items-center justify-center rounded-lg px-3 py-2.5 text-sm font-semibold text-white"
                style={{
                  background:
                    'linear-gradient(135deg, var(--lumen-accent-from), var(--lumen-accent-via) 52%, var(--lumen-accent-to))',
                  boxShadow: '0 8px 20px -10px var(--lumen-accent-glow)',
                }}
                onClick={() => {
                  setOpen(false);
                  navigate(auth?.supabaseUrlConfigured ? '/sign-in' : '/settings?tab=cloudSync');
                }}
              >
                {auth?.supabaseUrlConfigured ? 'Sign in' : 'Storage & backup'}
              </button>
            </>
          )}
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
        'glass relative z-30 flex shrink-0 flex-col overflow-visible rounded-[20px] transition-all duration-[220ms] ease-in-out',
        width,
      ].join(' ')}
      style={{ color: 'var(--lumen-text-secondary)' }}
    >
      <div className="flex h-14 items-center justify-between px-3 shrink-0">
        {!collapsed && (
          <div className="flex items-center gap-2 overflow-hidden">
            <LumenMark size="sm" />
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
            <LumenMark size="sm" />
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

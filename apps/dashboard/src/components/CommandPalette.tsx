import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { useNavigate } from 'react-router-dom';
import { filterCommands, pushRecent } from '../lib/command-palette.js';

const RECENTS_KEY = 'lumen.palette.recents';

function loadRecents(): string[] {
  try {
    const raw = globalThis.localStorage?.getItem(RECENTS_KEY);
    const parsed = raw ? JSON.parse(raw) : [];
    return Array.isArray(parsed) ? parsed.filter((p): p is string => typeof p === 'string') : [];
  } catch {
    return [];
  }
}

/**
 * Operator command palette (LUM-0037). ⌘K / Ctrl+K opens a fuzzy jump-to across
 * every dashboard destination — the professional-SaaS nav affordance. Ranking is
 * the pure filterCommands (unit-tested); this component is just the shell +
 * keyboard wiring. Recently-visited pages surface first on an empty query.
 * Mounted once in DashboardLayout so it works on every page.
 */
export function CommandPalette() {
  const navigate = useNavigate();
  const [open, setOpen] = useState(false);
  const [query, setQuery] = useState('');
  const [active, setActive] = useState(0);
  const [recents, setRecents] = useState<string[]>(loadRecents);
  const inputRef = useRef<HTMLInputElement>(null);

  const matches = useMemo(() => filterCommands(query, undefined, recents), [query, recents]);

  const close = useCallback(() => {
    setOpen(false);
    setQuery('');
    setActive(0);
  }, []);

  // Global ⌘K / Ctrl+K toggle.
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === 'k') {
        e.preventDefault();
        setOpen((v) => !v);
      }
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, []);

  // Focus the input whenever the palette opens.
  useEffect(() => {
    if (open) inputRef.current?.focus();
  }, [open]);

  // Keep the active row in range as the result set shrinks.
  useEffect(() => {
    setActive((a) => Math.min(a, Math.max(0, matches.length - 1)));
  }, [matches.length]);

  if (!open) return null;

  const go = (path: string) => {
    const next = pushRecent(recents, path);
    setRecents(next);
    try {
      globalThis.localStorage?.setItem(RECENTS_KEY, JSON.stringify(next));
    } catch {
      // Non-fatal: recency is a convenience, not correctness.
    }
    navigate(path);
    close();
  };

  const onInputKey = (e: React.KeyboardEvent<HTMLInputElement>) => {
    if (e.key === 'ArrowDown') {
      e.preventDefault();
      setActive((a) => Math.min(a + 1, matches.length - 1));
    } else if (e.key === 'ArrowUp') {
      e.preventDefault();
      setActive((a) => Math.max(a - 1, 0));
    } else if (e.key === 'Enter') {
      e.preventDefault();
      const hit = matches[active];
      if (hit) go(hit.command.path);
    } else if (e.key === 'Escape') {
      e.preventDefault();
      close();
    }
  };

  return (
    <div
      className="fixed inset-0 z-50 flex items-start justify-center bg-slate-900/40 p-4 pt-[12vh]"
      onMouseDown={close}
      role="presentation"
    >
      {/* biome-ignore lint/a11y/useSemanticElements: custom overlay layout; native dialog styling is inconsistent */}
      <div
        role="dialog"
        aria-modal="true"
        aria-label="Command palette"
        className="w-full max-w-lg overflow-hidden rounded-xl border border-slate-200 bg-white shadow-2xl"
        onMouseDown={(e) => e.stopPropagation()}
      >
        <input
          ref={inputRef}
          value={query}
          onChange={(e) => {
            setQuery(e.target.value);
            setActive(0);
          }}
          onKeyDown={onInputKey}
          placeholder="Jump to…"
          aria-label="Jump to a page"
          className="w-full border-b border-slate-100 px-4 py-3 text-sm text-slate-900 outline-none placeholder:text-slate-400"
        />
        <ul className="max-h-80 overflow-y-auto py-1">
          {matches.length === 0 ? (
            <li className="px-4 py-6 text-center text-sm text-slate-400">No matches</li>
          ) : (
            matches.map((m, i) => (
              <li key={m.command.path}>
                <button
                  type="button"
                  onMouseEnter={() => setActive(i)}
                  onClick={() => go(m.command.path)}
                  aria-selected={i === active}
                  className={`flex w-full items-baseline justify-between gap-3 px-4 py-2 text-left text-sm ${
                    i === active ? 'bg-indigo-50 text-indigo-900' : 'text-slate-700'
                  }`}
                >
                  <span className="font-medium">{m.command.label}</span>
                  <span className="truncate text-xs text-slate-400">{m.command.description}</span>
                </button>
              </li>
            ))
          )}
        </ul>
      </div>
    </div>
  );
}

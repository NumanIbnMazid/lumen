import { isTauri } from '@tauri-apps/api/core';
import { getCurrent, onOpenUrl } from '@tauri-apps/plugin-deep-link';
import { useEffect, useLayoutEffect, useRef, useState } from 'react';
import { useNavigate } from 'react-router-dom';
import { lumenSourceRoute } from '../lib/lumenSourceLink.js';

/** Mounted only in the main app, after first-run setup is complete. */
export function LumenSourceLinks() {
  const navigate = useNavigate();
  const navigateRef = useRef(navigate);
  useLayoutEffect(() => {
    navigateRef.current = navigate;
  }, [navigate]);
  const [error, setError] = useState<'invalid' | 'unavailable' | null>(null);
  useEffect(() => {
    let active = true;
    let stop: (() => void) | undefined;
    let received = false;
    const open = (urls: string[]) => {
      if (!active) return;
      const route = urls.length === 1 ? lumenSourceRoute(urls[0]) : null;
      setError(route === null ? 'invalid' : null);
      if (route) navigateRef.current(route);
    };
    // Subscribe before reading the startup value so a warm link cannot be lost
    // between the two operations or replaced by an older startup request.
    void onOpenUrl((urls) => {
      received = true;
      open(urls);
    })
      .then(async (unlisten) => {
        if (!active) {
          unlisten();
          return;
        }
        stop = unlisten;
        const initial = await getCurrent();
        if (!received && initial?.length) open(initial);
      })
      .catch(() => {
        if (active && isTauri()) setError('unavailable');
      });
    return () => {
      active = false;
      stop?.();
    };
  }, []);
  if (!error) return null;
  return (
    <div
      role="alert"
      className="glass fixed left-1/2 top-4 z-50 max-w-lg -translate-x-1/2 rounded-xl p-4 text-sm"
      style={{ color: 'var(--lumen-text-primary)' }}
    >
      <p>
        {error === 'invalid'
          ? 'This meeting link is invalid. Open the meeting from your library instead.'
          : 'Meeting links are unavailable. Reopen Lumen and try again, or open the meeting from your library.'}
      </p>
      <button
        type="button"
        className="lumen-interactive-hover mt-2 rounded px-2 py-1"
        onClick={() => setError(null)}
      >
        Dismiss
      </button>
    </div>
  );
}

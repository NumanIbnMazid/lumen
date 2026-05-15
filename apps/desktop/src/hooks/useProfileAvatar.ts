import { convertFileSrc, invoke } from '@tauri-apps/api/core';
import { useCallback, useEffect, useState } from 'react';

/**
 * Shared cache + subscription for the local profile avatar. Both the sidebar
 * avatar pill and the Account Profile page consume the same filename, so we
 * resolve the absolute path via `resolve_profile_avatar_path` once and reuse
 * the converted `file://` URL across both call sites.
 *
 * `reload()` invalidates the entry for the current filename and re-fetches it,
 * notifying every subscribed component. Used by AccountProfilePage after the
 * avatar is replaced / removed so the sidebar updates without a full reload.
 */

type CacheEntry = { src: string | null; loaded: boolean };

// Module-level cache; lives for the lifetime of the renderer process.
const cache = new Map<string, CacheEntry>();
const inflight = new Map<string, Promise<void>>();
const subscribers = new Set<() => void>();

function emit() {
  for (const fn of subscribers) {
    try {
      fn();
    } catch {
      /* ignore subscriber errors */
    }
  }
}

async function resolve(fileName: string): Promise<void> {
  if (inflight.has(fileName)) {
    await inflight.get(fileName);
    return;
  }
  const p = (async () => {
    try {
      const path = await invoke<string | null>('resolve_profile_avatar_path', {
        avatarFileName: fileName,
      });
      cache.set(fileName, { src: path ? convertFileSrc(path) : null, loaded: true });
    } catch {
      cache.set(fileName, { src: null, loaded: true });
    } finally {
      emit();
    }
  })();
  inflight.set(fileName, p);
  try {
    await p;
  } finally {
    inflight.delete(fileName);
  }
}

export interface UseProfileAvatarResult {
  src: string | null;
  loaded: boolean;
  /** Drop the cache entry for the current filename and re-fetch. */
  reload: () => void;
}

export function useProfileAvatar(fileName: string | null | undefined): UseProfileAvatarResult {
  const key = typeof fileName === 'string' ? fileName.trim() : '';
  const [, force] = useState(0);

  useEffect(() => {
    const onChange = () => force((n) => (n + 1) & 0xffff);
    subscribers.add(onChange);
    return () => {
      subscribers.delete(onChange);
    };
  }, []);

  useEffect(() => {
    if (!key) return;
    if (cache.has(key)) return;
    void resolve(key);
  }, [key]);

  const reload = useCallback(() => {
    if (!key) {
      emit();
      return;
    }
    cache.delete(key);
    void resolve(key);
  }, [key]);

  if (!key) {
    return { src: null, loaded: true, reload };
  }
  const entry = cache.get(key);
  if (!entry) {
    return { src: null, loaded: false, reload };
  }
  return { src: entry.src, loaded: entry.loaded, reload };
}

/** Test/utility hook — wipe the module cache entirely. */
export function __clearProfileAvatarCache(): void {
  cache.clear();
  inflight.clear();
  emit();
}

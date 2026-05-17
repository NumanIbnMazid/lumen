import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { useSyncExternalStore } from 'react';

import type { SupabaseAuthStatus } from '../lib/diagnosticsTypes.js';
import { isTauriRuntime } from '../lib/tauriRuntime.js';

const FALLBACK: SupabaseAuthStatus = {
  signedIn: false,
  userId: null,
  userEmail: null,
  supabaseUrlConfigured: false,
};

let current: SupabaseAuthStatus | undefined;
const subscribers = new Set<() => void>();
let subscriberCount = 0;
let eventListenerReady = false;

function emit() {
  for (const cb of subscribers) cb();
}

async function loadAuth(): Promise<void> {
  try {
    current = await invoke<SupabaseAuthStatus>('get_supabase_auth_status');
  } catch {
    current = FALLBACK;
  }
  emit();
}

function subscribe(cb: () => void): () => void {
  subscribers.add(cb);
  subscriberCount += 1;
  if (subscriberCount === 1) {
    void loadAuth();
    if (!eventListenerReady && isTauriRuntime()) {
      eventListenerReady = true;
      void listen<SupabaseAuthStatus>('supabase-auth-changed', ({ payload }) => {
        current = payload;
        emit();
      });
    }
  }
  return () => {
    subscribers.delete(cb);
    subscriberCount = Math.max(0, subscriberCount - 1);
  };
}

function getSnapshot(): SupabaseAuthStatus | undefined {
  return current;
}

/** Singleton Supabase session store — updates immediately on sign-in/out events. */
export function useSupabaseAuth(): SupabaseAuthStatus | undefined {
  return useSyncExternalStore(subscribe, getSnapshot, getSnapshot);
}

/** Force-refresh auth state (e.g. after a command that does not emit yet). */
export function refreshSupabaseAuth(): Promise<void> {
  return loadAuth();
}

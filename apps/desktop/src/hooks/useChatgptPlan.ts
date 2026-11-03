import { invoke } from '@tauri-apps/api/core';
import { useCallback, useEffect, useRef, useState } from 'react';
import { type UserFacingError, describeUnknownError } from '../lib/userFacingError.js';

export type ChatgptAccount = {
  id: string;
  label: string;
  signedIn: boolean;
  planEnabled: boolean;
};
export type ChatgptPlanStatus = {
  available: boolean;
  activeAccountId: string | null;
  accounts: ChatgptAccount[];
  pending: boolean;
  error?: string | null;
  notice?: string | null;
};

const changed = 'lumen:chatgpt-plan-changed';

/** Native account metadata only. OAuth credentials never cross this boundary. */
export function useChatgptPlan(enabled: boolean) {
  const [status, setStatus] = useState<ChatgptPlanStatus | null>(null);
  const [error, setError] = useState<UserFacingError | null>(null);
  const [loading, setLoading] = useState(enabled);
  const generation = useRef(0);
  const refresh = useCallback(async () => {
    const current = ++generation.current;
    if (!enabled) return;
    setLoading(true);
    try {
      const value = await invoke<ChatgptPlanStatus>('get_chatgpt_plan_status');
      if (current === generation.current) {
        setStatus(value);
        setError(
          value.error
            ? describeUnknownError(value.error, { command: 'get_chatgpt_plan_status' })
            : null
        );
      }
    } catch (reason) {
      if (current === generation.current) {
        setStatus(null);
        setError(describeUnknownError(reason, { command: 'get_chatgpt_plan_status' }));
      }
    } finally {
      if (current === generation.current) setLoading(false);
    }
  }, [enabled]);

  useEffect(() => {
    setStatus(null);
    setError(null);
    setLoading(enabled);
    if (enabled) void refresh();
    const onChange = () => {
      if (enabled) void refresh();
    };
    window.addEventListener(changed, onChange);
    window.addEventListener('focus', onChange);
    return () => {
      generation.current++;
      window.removeEventListener(changed, onChange);
      window.removeEventListener('focus', onChange);
    };
  }, [enabled, refresh]);

  useEffect(() => {
    if (!enabled || !status?.pending) return;
    const timer = window.setTimeout(() => void refresh(), 750);
    return () => window.clearTimeout(timer);
  }, [enabled, status, refresh]);

  const account = status?.accounts.find((item) => item.id === status.activeAccountId);
  return {
    status,
    error,
    loading,
    account,
    connected: !loading && !!(status?.available && account?.signedIn && account.planEnabled),
    refresh,
  };
}

export function notifyChatgptPlanChanged() {
  window.dispatchEvent(new Event(changed));
}

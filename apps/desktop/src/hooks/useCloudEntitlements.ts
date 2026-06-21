import { WARN_FRACTION, isSnapshotUsable } from '@lumen/billing-core';
import type { EntitlementSnapshot } from '@lumen/shared-contracts';
import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { useCallback, useEffect, useRef, useState } from 'react';
import {
  PLAN_REFRESH_FEEDBACK_MS,
  PLAN_REFRESH_IDLE,
  PLAN_REFRESH_MIN_MS,
  type PlanRefreshStatus,
  invokeErrorMessage,
  withMinDuration,
} from './planRefreshStatus.js';

export type { PlanRefreshPhase, PlanRefreshStatus } from './planRefreshStatus.js';
export { formatPlanRefreshTime } from './planRefreshStatus.js';

export interface EffectiveManagedConfig {
  region: { value: string; locked: boolean };
  liveAccuracy: { value: string; locked: boolean };
  batchAccuracy: { value: string; locked: boolean };
  transcriptLatency: { value: string; locked: boolean };
  recapModel: string;
  chatModel: string;
  maxSpeakers: number;
  speakerThreshold: number;
}

export interface CloudStatus {
  managedMode: boolean;
  entitlement: EntitlementSnapshot | null;
  config: EffectiveManagedConfig | null;
  snapshotUsable: boolean;
  apiBase: string | null;
  accountPortalUrl: string | null;
}

const EMPTY: CloudStatus = {
  managedMode: false,
  entitlement: null,
  config: null,
  snapshotUsable: false,
  apiBase: null,
  accountPortalUrl: null,
};

export function useCloudEntitlements() {
  const [status, setStatus] = useState<CloudStatus>(EMPTY);
  const [loading, setLoading] = useState(true);
  const [refreshStatus, setRefreshStatus] = useState<PlanRefreshStatus>(PLAN_REFRESH_IDLE);
  const feedbackTimerRef = useRef<number | null>(null);

  const clearFeedbackTimer = useCallback(() => {
    if (feedbackTimerRef.current !== null) {
      window.clearTimeout(feedbackTimerRef.current);
      feedbackTimerRef.current = null;
    }
  }, []);

  const scheduleFeedbackReset = useCallback(() => {
    clearFeedbackTimer();
    feedbackTimerRef.current = window.setTimeout(() => {
      setRefreshStatus(PLAN_REFRESH_IDLE);
      feedbackTimerRef.current = null;
    }, PLAN_REFRESH_FEEDBACK_MS);
  }, [clearFeedbackTimer]);

  const reload = useCallback(async () => {
    try {
      const raw = await invoke<{
        managedMode: boolean;
        entitlement?: EntitlementSnapshot | null;
        config?: EffectiveManagedConfig | null;
        snapshotUsable: boolean;
        apiBase?: string | null;
        accountPortalUrl?: string | null;
      }>('cloud_get_status');
      setStatus({
        managedMode: raw.managedMode,
        entitlement: raw.entitlement ?? null,
        config: raw.config ?? null,
        snapshotUsable: raw.snapshotUsable,
        apiBase: raw.apiBase ?? null,
        accountPortalUrl: raw.accountPortalUrl ?? null,
      });
    } catch {
      setStatus(EMPTY);
    } finally {
      setLoading(false);
    }
  }, []);

  const refresh = useCallback(
    async (opts?: { silent?: boolean }) => {
      const silent = opts?.silent ?? false;
      if (refreshStatus.phase === 'running') return;

      clearFeedbackTimer();
      if (!silent) {
        setRefreshStatus({
          phase: 'running',
          message: 'Syncing plan, usage, and managed settings with Lumen cloud…',
          finishedAt: null,
        });
      }

      const applyStatus = (raw: {
        managedMode: boolean;
        entitlement?: EntitlementSnapshot | null;
        config?: EffectiveManagedConfig | null;
        snapshotUsable: boolean;
        apiBase?: string | null;
        accountPortalUrl?: string | null;
      }) => {
        setStatus({
          managedMode: raw.managedMode,
          entitlement: raw.entitlement ?? null,
          config: raw.config ?? null,
          snapshotUsable: raw.snapshotUsable,
          apiBase: raw.apiBase ?? null,
          accountPortalUrl: raw.accountPortalUrl ?? null,
        });
      };

      const run = async () => {
        const raw = await invoke<{
          managedMode: boolean;
          entitlement?: EntitlementSnapshot | null;
          config?: EffectiveManagedConfig | null;
          snapshotUsable: boolean;
          apiBase?: string | null;
          accountPortalUrl?: string | null;
        }>('cloud_refresh_platform');
        applyStatus(raw);
      };

      try {
        if (silent) {
          await run();
        } else {
          await withMinDuration(PLAN_REFRESH_MIN_MS, run);
          const finishedAt = Date.now();
          setRefreshStatus({
            phase: 'success',
            message: 'Plan and usage updated from Lumen cloud.',
            finishedAt,
          });
          scheduleFeedbackReset();
        }
      } catch (e) {
        console.error('[lumen] cloud refresh failed', e);
        await reload();
        if (!silent) {
          const finishedAt = Date.now();
          setRefreshStatus({
            phase: 'error',
            message: invokeErrorMessage(e),
            finishedAt,
          });
          scheduleFeedbackReset();
        }
      } finally {
        setLoading(false);
      }
    },
    [clearFeedbackTimer, refreshStatus.phase, reload, scheduleFeedbackReset]
  );

  useEffect(() => () => clearFeedbackTimer(), [clearFeedbackTimer]);

  useEffect(() => {
    reload().catch(console.error);
    const unlistenAuth = listen('supabase-auth-changed', () => {
      refresh({ silent: true }).catch(console.error);
    });
    const unlistenUsage = listen('cloud-usage-updated', () => {
      refresh({ silent: true }).catch(console.error);
    });
    return () => {
      unlistenAuth.then((fn) => fn()).catch(() => {});
      unlistenUsage.then((fn) => fn()).catch(() => {});
    };
  }, [reload, refresh]);

  const entitlement = status.entitlement;
  const now = Date.now();
  const usable = entitlement ? isSnapshotUsable(entitlement, now) : false;
  const minutesPct =
    entitlement && entitlement.includedMinutes > 0
      ? entitlement.minutesUsed / entitlement.includedMinutes
      : 0;
  const creditsPct =
    entitlement && entitlement.aiCredits > 0
      ? entitlement.aiCreditsUsed / entitlement.aiCredits
      : 0;
  const warnMinutes = minutesPct >= WARN_FRACTION;
  const warnCredits = creditsPct >= WARN_FRACTION;

  return {
    status,
    loading,
    refreshStatus,
    refreshing: refreshStatus.phase === 'running',
    reload,
    refresh,
    entitlement,
    usable,
    warnMinutes,
    warnCredits,
    minutesPct,
    creditsPct,
  };
}

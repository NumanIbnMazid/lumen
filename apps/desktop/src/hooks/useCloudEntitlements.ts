import { WARN_FRACTION, isSnapshotUsable } from '@lumen/billing-core';
import type { EntitlementSnapshot } from '@lumen/shared-contracts';
import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { useCallback, useEffect, useState } from 'react';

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
}

const EMPTY: CloudStatus = {
  managedMode: false,
  entitlement: null,
  config: null,
  snapshotUsable: false,
  apiBase: null,
};

export function useCloudEntitlements() {
  const [status, setStatus] = useState<CloudStatus>(EMPTY);
  const [loading, setLoading] = useState(true);

  const reload = useCallback(async () => {
    try {
      const raw = await invoke<{
        managedMode: boolean;
        entitlement?: EntitlementSnapshot | null;
        config?: EffectiveManagedConfig | null;
        snapshotUsable: boolean;
        apiBase?: string | null;
      }>('cloud_get_status');
      setStatus({
        managedMode: raw.managedMode,
        entitlement: raw.entitlement ?? null,
        config: raw.config ?? null,
        snapshotUsable: raw.snapshotUsable,
        apiBase: raw.apiBase ?? null,
      });
    } catch {
      setStatus(EMPTY);
    } finally {
      setLoading(false);
    }
  }, []);

  const refresh = useCallback(async () => {
    setLoading(true);
    try {
      const raw = await invoke<{
        managedMode: boolean;
        entitlement?: EntitlementSnapshot | null;
        config?: EffectiveManagedConfig | null;
        snapshotUsable: boolean;
        apiBase?: string | null;
      }>('cloud_refresh_platform');
      setStatus({
        managedMode: raw.managedMode,
        entitlement: raw.entitlement ?? null,
        config: raw.config ?? null,
        snapshotUsable: raw.snapshotUsable,
        apiBase: raw.apiBase ?? null,
      });
    } catch (e) {
      console.error('[lumen] cloud refresh failed', e);
      await reload();
    } finally {
      setLoading(false);
    }
  }, [reload]);

  useEffect(() => {
    reload().catch(console.error);
    const unlisten = listen('supabase-auth-changed', () => {
      refresh().catch(console.error);
    });
    return () => {
      unlisten.then((fn) => fn()).catch(() => {});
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

import { WARN_FRACTION, isSnapshotUsable } from '@lumen/billing-core';
import type { EntitlementSnapshot } from '@lumen/shared-contracts';
import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { useCallback, useSyncExternalStore } from 'react';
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
  postMeetingBatchEnabled: boolean;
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

interface StoreSnapshot {
  status: CloudStatus;
  loading: boolean;
  refreshStatus: PlanRefreshStatus;
}

const INITIAL: StoreSnapshot = {
  status: EMPTY,
  loading: true,
  refreshStatus: PLAN_REFRESH_IDLE,
};

let snapshot = INITIAL;
const subscribers = new Set<() => void>();
let activeSubscribers = 0;
let listenersStarted = false;
let bootRefreshDone = false;
let feedbackTimer: number | null = null;

function emit() {
  for (const cb of subscribers) cb();
}

function setSnapshot(patch: Partial<StoreSnapshot>) {
  snapshot = { ...snapshot, ...patch };
  emit();
}

function clearFeedbackTimer() {
  if (feedbackTimer !== null) {
    window.clearTimeout(feedbackTimer);
    feedbackTimer = null;
  }
}

function scheduleFeedbackReset() {
  clearFeedbackTimer();
  feedbackTimer = window.setTimeout(() => {
    setSnapshot({ refreshStatus: PLAN_REFRESH_IDLE });
    feedbackTimer = null;
  }, PLAN_REFRESH_FEEDBACK_MS);
}

async function reloadFromCache() {
  try {
    const raw = await invoke<{
      managedMode: boolean;
      entitlement?: EntitlementSnapshot | null;
      config?: EffectiveManagedConfig | null;
      snapshotUsable: boolean;
      apiBase?: string | null;
      accountPortalUrl?: string | null;
    } | null>('cloud_get_status');
    if (!raw) {
      setSnapshot({ status: EMPTY, loading: false });
      return;
    }
    setSnapshot({
      status: {
        managedMode: raw.managedMode,
        entitlement: raw.entitlement ?? null,
        config: raw.config ?? null,
        snapshotUsable: raw.snapshotUsable,
        apiBase: raw.apiBase ?? null,
        accountPortalUrl: raw.accountPortalUrl ?? null,
      },
      loading: false,
    });
  } catch {
    setSnapshot({ status: EMPTY, loading: false });
  }
}

async function refreshFromCloud(opts?: { silent?: boolean }) {
  const silent = opts?.silent ?? false;
  if (snapshot.refreshStatus.phase === 'running') return;

  clearFeedbackTimer();
  if (!silent) {
    setSnapshot({
      refreshStatus: {
        phase: 'running',
        message: 'Syncing plan, usage, and managed settings with Lumen cloud…',
        finishedAt: null,
      },
    });
  }

  const applyStatus = (
    raw: {
      managedMode: boolean;
      entitlement?: EntitlementSnapshot | null;
      config?: EffectiveManagedConfig | null;
      snapshotUsable: boolean;
      apiBase?: string | null;
      accountPortalUrl?: string | null;
    } | null
  ) => {
    // `cloud_refresh_platform` returns null when the cloud status is absent
    // (offline, or the command yields None). Reading `.managedMode` off null
    // threw an uncaught TypeError that surfaced the global "Something went wrong"
    // modal on every load; treat null as "no managed status yet".
    if (!raw) {
      setSnapshot({ status: EMPTY, loading: false });
      return;
    }
    setSnapshot({
      status: {
        managedMode: raw.managedMode,
        entitlement: raw.entitlement ?? null,
        config: raw.config ?? null,
        snapshotUsable: raw.snapshotUsable,
        apiBase: raw.apiBase ?? null,
        accountPortalUrl: raw.accountPortalUrl ?? null,
      },
      loading: false,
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
    } | null>('cloud_refresh_platform');
    applyStatus(raw);
  };

  try {
    if (silent) {
      await run();
    } else {
      await withMinDuration(PLAN_REFRESH_MIN_MS, run);
      setSnapshot({
        refreshStatus: {
          phase: 'success',
          message: 'Plan and usage updated from Lumen cloud.',
          finishedAt: Date.now(),
        },
      });
      scheduleFeedbackReset();
    }
  } catch (e) {
    console.error('[lumen] cloud refresh failed', e);
    await reloadFromCache();
    if (!silent) {
      setSnapshot({
        refreshStatus: {
          phase: 'error',
          message: invokeErrorMessage(e),
          finishedAt: Date.now(),
        },
      });
      scheduleFeedbackReset();
    }
  } finally {
    setSnapshot({ loading: false });
  }
}

async function bootstrap() {
  await reloadFromCache();
  if (!bootRefreshDone) {
    bootRefreshDone = true;
    await refreshFromCloud({ silent: true }).catch(() => reloadFromCache());
  }
}

let unlistenAuth: (() => void) | null = null;
let unlistenUsage: (() => void) | null = null;
let unlistenFinalized: (() => void) | null = null;

function startGlobalListeners() {
  if (listenersStarted) return;
  listenersStarted = true;

  void bootstrap();

  void listen('supabase-auth-changed', () => {
    void refreshFromCloud({ silent: true });
  }).then((fn) => {
    unlistenAuth = fn;
  });
  void listen('cloud-usage-updated', () => {
    void reloadFromCache();
  }).then((fn) => {
    unlistenUsage = fn;
  });
  void listen<string>('recording-finalized', () => {
    void reloadFromCache();
  }).then((fn) => {
    unlistenFinalized = fn;
  });
}

function stopGlobalListeners() {
  listenersStarted = false;
  unlistenAuth?.();
  unlistenAuth = null;
  unlistenUsage?.();
  unlistenUsage = null;
  unlistenFinalized?.();
  unlistenFinalized = null;
  clearFeedbackTimer();
}

function subscribe(cb: () => void): () => void {
  subscribers.add(cb);
  activeSubscribers++;
  if (activeSubscribers === 1) startGlobalListeners();
  return () => {
    subscribers.delete(cb);
    activeSubscribers--;
    if (activeSubscribers === 0) stopGlobalListeners();
  };
}

function getSnapshot(): StoreSnapshot {
  return snapshot;
}

export function useCloudEntitlements() {
  const store = useSyncExternalStore(subscribe, getSnapshot, getSnapshot);

  const reload = useCallback(() => reloadFromCache(), []);
  const refresh = useCallback((opts?: { silent?: boolean }) => refreshFromCloud(opts), []);

  const entitlement = store.status.entitlement;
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
    status: store.status,
    loading: store.loading,
    refreshStatus: store.refreshStatus,
    refreshing: store.refreshStatus.phase === 'running',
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

import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { useCallback, useEffect, useRef, useState } from 'react';
import { reportAppError } from '../lib/globalErrorHandlers.js';
import type { RecordingPhase } from '../lib/recordingPresentation.js';
import type { SessionSortMode } from '../lib/sessionSort.js';
import type { UserFacingError } from '../lib/userFacingError.js';
import { useRecordingStable } from './useRecording.js';

export interface SessionRow {
  id: string;
  title: string | null;
  status: string;
  /** Latest recording state; separate from recap/transcription processing. */
  recordingStatus?: string | null;
  createdAt: number;
  startedAt: number | null;
  endedAt: number | null;
  durationMs: number | null;
  segmentCount: number;
  /** Distinct diarized voices in this meeting, including unnamed "Speaker N"
   * clusters (LUM-0034). 0 for meetings with no speaker rows yet. */
  speakerCount?: number;
  /** Unix ms when moved to trash; omitted or null when active. */
  deletedAt?: number | null;
  /** Latest recording `origin_device_id`, when set. */
  audioOriginDeviceId?: string | null;
  audioDeviceLabel?: string | null;
  audioDevicePlatform?: string | null;
  /** True when `audioOriginDeviceId` matches this install (brief 0014 §E). */
  audioOnThisInstall?: boolean;
  /** Language the user selected for this meeting — an ISO code or `auto`. Omitted for
   * meetings recorded before per-meeting language tracking (LUM-0054). */
  declaredLanguage?: string | null;
  /** Language auto-detection resolved to when `declaredLanguage` was `auto`; omitted otherwise. */
  detectedLanguage?: string | null;
}

interface UseSessionsReturn {
  sessions: SessionRow[];
  totalCount: number;
  unfilteredTotalCount: number;
  availableLanguages: string[];
  page: number;
  pageSize: number;
  loading: boolean;
  loadError: UserFacingError | null;
  activeMeetingId: string | null;
  reload: () => Promise<void>;
}

export interface SessionsFilter {
  query?: string;
  fromMs?: number | null;
  toMs?: number | null;
  language?: string;
  sort?: SessionSortMode;
  /** Narrow to one folder / one tag (LUM-0258). Empty means no filter. */
  folderId?: string;
  tagId?: string;
  page?: number;
  pageSize?: number;
}

interface SessionsPageResponse {
  items: SessionRow[];
  total: number;
  unfilteredTotal: number;
  availableLanguages: string[];
  page: number;
  pageSize: number;
}

export function useSessions(filter: SessionsFilter = {}): UseSessionsReturn {
  const [sessions, setSessions] = useState<SessionRow[]>([]);
  const [totalCount, setTotalCount] = useState(0);
  const [unfilteredTotalCount, setUnfilteredTotalCount] = useState(0);
  const [availableLanguages, setAvailableLanguages] = useState<string[]>([]);
  const [resolvedPage, setResolvedPage] = useState(1);
  const [resolvedPageSize, setResolvedPageSize] = useState(20);
  const [loading, setLoading] = useState(true);
  const [loadError, setLoadError] = useState<UserFacingError | null>(null);
  const requestEpochRef = useRef(0);
  const { meetingId: activeMeetingId, status } = useRecordingStable();
  const previousRecordingStatusRef = useRef(status);
  const previousActiveMeetingIdRef = useRef(activeMeetingId);
  const query = filter.query?.trim() ?? '';
  const fromMs = filter.fromMs ?? null;
  const toMs = filter.toMs ?? null;
  const language = filter.language?.trim() ?? '';
  const sort = filter.sort ?? 'newest';
  const folderId = filter.folderId ?? '';
  const tagId = filter.tagId ?? '';
  const page = Math.max(1, Math.trunc(filter.page ?? 1));
  const pageSize = Math.max(1, Math.trunc(filter.pageSize ?? 20));

  const reload = useCallback(async () => {
    const requestEpoch = ++requestEpochRef.current;
    setLoading(true);
    try {
      const response = await invoke<SessionsPageResponse>('search_meetings_page', {
        query: query.length ? query : null,
        from_ms: fromMs,
        fromMs,
        to_ms: toMs,
        toMs,
        language: language.length ? language : null,
        folder_id: folderId.length ? folderId : null,
        folderId: folderId.length ? folderId : null,
        tag_id: tagId.length ? tagId : null,
        tagId: tagId.length ? tagId : null,
        sort,
        page,
        page_size: pageSize,
        pageSize,
      });
      if (requestEpoch !== requestEpochRef.current) return;
      setLoadError(null);
      setSessions(response?.items ?? []);
      setTotalCount(Math.max(0, response?.total ?? 0));
      setUnfilteredTotalCount(Math.max(0, response?.unfilteredTotal ?? 0));
      setAvailableLanguages(response?.availableLanguages ?? []);
      setResolvedPage(Math.max(1, response?.page ?? page));
      setResolvedPageSize(Math.max(1, response?.pageSize ?? pageSize));
    } catch (error) {
      if (requestEpoch === requestEpochRef.current) {
        setLoadError(reportAppError(error, { command: 'search_meetings_page' }));
      }
    } finally {
      if (requestEpoch === requestEpochRef.current) setLoading(false);
    }
  }, [folderId, fromMs, language, page, pageSize, query, sort, tagId, toMs]);

  useEffect(() => {
    void reload();
  }, [reload]);

  // Reload list when a recording finishes
  useEffect(() => {
    const previousStatus = previousRecordingStatusRef.current;
    previousRecordingStatusRef.current = status;
    const wasRecording = previousStatus !== 'stopped' && previousStatus !== 'idle';
    const isFinished = status === 'stopped' || status === 'idle';
    if (wasRecording && isFinished) {
      void reload();
    }
  }, [status, reload]);

  // Ensure a newly started meeting appears immediately in Sessions.
  useEffect(() => {
    const previousMeetingId = previousActiveMeetingIdRef.current;
    previousActiveMeetingIdRef.current = activeMeetingId;
    if (activeMeetingId && activeMeetingId !== previousMeetingId) {
      void reload();
    }
  }, [activeMeetingId, reload]);

  useEffect(() => {
    let disposed = false;
    let unlisten: (() => void) | undefined;
    void listen<{ meetingId: string }>('recording-finalized', () => {
      if (!disposed) void reload();
    }).then((fn) => {
      if (disposed) fn();
      else unlisten = fn;
    });
    return () => {
      disposed = true;
      unlisten?.();
    };
  }, [reload]);

  // Segment count is intentionally hidden in UI for now, so we skip
  // per-segment live updates here to avoid unnecessary state churn.

  return {
    sessions,
    totalCount,
    unfilteredTotalCount,
    availableLanguages,
    page: resolvedPage,
    pageSize: resolvedPageSize,
    loading,
    loadError,
    activeMeetingId,
    reload,
  };
}

export interface UseSessionOptions {
  /** Session row from the list/details link — skips the loading spinner until `get_meeting` returns. */
  seed?: SessionRow | null;
}

export function useSession(id: string | undefined, options?: UseSessionOptions) {
  const seed = options?.seed;
  const [session, setSession] = useState<SessionRow | null>(null);
  const [loading, setLoading] = useState(true);
  const [loadError, setLoadError] = useState<UserFacingError | null>(null);

  const epoch = useRef(0);
  const { meetingId: activeId, status: captureStatus } = useRecordingStable();
  const [terminal, setTerminal] = useState<{
    id: string;
    phase: 'finalizing' | 'saved' | 'failed';
    error?: string;
  } | null>(null);
  const load = useCallback(async () => {
    const request = ++epoch.current;
    if (!id) return;
    try {
      const row = await invoke<SessionRow | null>('get_meeting', { id });
      if (request === epoch.current) {
        setSession(row);
        setLoadError(null);
      }
    } catch (error) {
      if (request === epoch.current)
        setLoadError(reportAppError(error, { command: 'get_meeting' }));
    } finally {
      if (request === epoch.current) setLoading(false);
    }
  }, [id]);

  useEffect(() => {
    let disposed = false;
    const unlisteners: Array<() => void> = [];
    setSession(seed?.id === id ? (seed ?? null) : null);
    setLoading(seed?.id !== id);
    setTerminal(null);
    setLoadError(null);
    if (!id) {
      setLoading(false);
      return () => {
        ++epoch.current;
      };
    }
    const subscribe = <T>(name: string, handler: (payload: T) => void) =>
      listen<T>(name, ({ payload }) => {
        if (!disposed) handler(payload);
      }).then((fn) => {
        if (disposed) fn();
        else unlisteners.push(fn);
      });
    // Register before reading: an event between registration and the initial
    // response must invalidate that older response, not disappear behind it.
    void Promise.allSettled([
      subscribe<string>('recording-stopped', (meetingId) => {
        if (meetingId !== id) return;
        setTerminal((previous) =>
          previous?.id === id && previous.phase !== 'finalizing'
            ? previous
            : { id: meetingId, phase: 'finalizing' }
        );
      }),
      subscribe<{ meetingId: string }>('recording-finalized', (payload) => {
        if (payload.meetingId !== id) return;
        setTerminal({ id: payload.meetingId, phase: 'saved' });
        void load().catch(() => {});
      }),
      subscribe<{ meetingId: string; message: string }>('recording-finalize-failed', (payload) => {
        if (payload.meetingId !== id) return;
        setTerminal((previous) =>
          previous?.id === id && previous.phase === 'saved'
            ? previous
            : { id: payload.meetingId, phase: 'failed', error: payload.message }
        );
      }),
    ]).then(() => {
      if (!disposed) void load().catch(() => {});
    });
    return () => {
      disposed = true;
      ++epoch.current;
      for (const unlisten of unlisteners) unlisten();
    };
  }, [id, seed, load]);

  const scopedTerminal = terminal?.id === id ? terminal : null;
  const currentSession = session?.id === id ? session : null;
  const persistedRecordingFailed =
    currentSession?.recordingStatus === 'failed' ||
    currentSession?.recordingStatus === 'interrupted';
  const persistedRecordingSaved = currentSession?.recordingStatus
    ? currentSession.recordingStatus === 'done'
    : currentSession?.status === 'done';
  const recordingPhase: RecordingPhase =
    scopedTerminal?.phase === 'saved' || currentSession?.recordingStatus === 'done'
      ? 'saved'
      : scopedTerminal?.phase === 'failed' || persistedRecordingFailed
        ? 'failed'
        : persistedRecordingSaved
          ? 'saved'
          : scopedTerminal?.phase === 'finalizing'
            ? 'finalizing'
            : activeId === id && (captureStatus === 'recording' || captureStatus === 'paused')
              ? captureStatus
              : activeId === id && captureStatus === 'stopping'
                ? 'finalizing'
                : currentSession?.recordingStatus === 'recording' ||
                    (!currentSession?.recordingStatus && currentSession?.status === 'recording')
                  ? 'finalizing'
                  : 'saved';

  // A reopened webview can miss the finalization event. Only the persisted
  // recording state needs reconciliation; recap/transcription jobs do not.
  useEffect(() => {
    if (recordingPhase !== 'finalizing') return;
    let disposed = false;
    let timer: ReturnType<typeof setTimeout>;
    const reconcile = async () => {
      await load().catch(() => {});
      if (!disposed) timer = setTimeout(reconcile, 1500);
    };
    timer = setTimeout(reconcile, 1500);
    return () => {
      disposed = true;
      clearTimeout(timer);
    };
  }, [recordingPhase, load]);

  // Persisted completion also repairs a missed success event after Stop.
  useEffect(() => {
    if (
      !persistedRecordingFailed &&
      persistedRecordingSaved &&
      scopedTerminal?.phase === 'finalizing' &&
      id
    )
      setTerminal({ id, phase: 'saved' });
  }, [persistedRecordingSaved, persistedRecordingFailed, scopedTerminal?.phase, id]);

  return {
    session: currentSession,
    loading,
    loadError,
    reload: load,
    recordingPhase,
    finalizationError: recordingPhase === 'failed' ? (scopedTerminal?.error ?? null) : null,
  };
}

interface UseTrashedSessionsReturn {
  sessions: SessionRow[];
  loading: boolean;
  loadError: UserFacingError | null;
  reload: () => Promise<void>;
}

export function useTrashedSessions(): UseTrashedSessionsReturn {
  const [sessions, setSessions] = useState<SessionRow[]>([]);
  const [loading, setLoading] = useState(true);
  const [loadError, setLoadError] = useState<UserFacingError | null>(null);

  const reload = useCallback(async () => {
    setLoading(true);
    try {
      const rows = await invoke<SessionRow[]>('list_trashed_meetings');
      setSessions(rows);
      setLoadError(null);
    } catch (error) {
      setLoadError(reportAppError(error, { command: 'list_trashed_meetings' }));
    } finally {
      setLoading(false);
    }
  }, []);

  useEffect(() => {
    void reload();
  }, [reload]);

  return { sessions, loading, loadError, reload };
}

// Pure formatters live in `lib/sessionFormat`; re-exported here so the pages that
// import them from this hook keep working unchanged.
export { formatDuration, formatSessionDate } from '../lib/sessionFormat.js';

import { invoke } from '@tauri-apps/api/core';
import { useCallback, useEffect, useRef, useState } from 'react';
import type { SessionSortMode } from '../lib/sessionSort.js';
import { useRecordingStable } from './useRecording.js';

export interface SessionRow {
  id: string;
  title: string | null;
  status: string;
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
      setSessions(response?.items ?? []);
      setTotalCount(Math.max(0, response?.total ?? 0));
      setUnfilteredTotalCount(Math.max(0, response?.unfilteredTotal ?? 0));
      setAvailableLanguages(response?.availableLanguages ?? []);
      setResolvedPage(Math.max(1, response?.page ?? page));
      setResolvedPageSize(Math.max(1, response?.pageSize ?? pageSize));
    } catch {
      // ignore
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

  // `isActive` guards against a stale resolution overwriting a newer session: on a
  // fast A→B→A switch the slower `get_meeting` could otherwise win and set the wrong
  // row (the page shell is driven by this hook and is NOT remounted between sessions).
  // Defaults to always-apply so external `reload()` callers behave as before.
  const load = useCallback(
    async (isActive: () => boolean = () => true) => {
      if (!id) {
        setSession(null);
        setLoading(false);
        return;
      }
      const seeded = seed?.id === id;
      if (seeded && seed) {
        setSession(seed);
        setLoading(false);
      } else {
        setSession(null);
        setLoading(true);
      }
      try {
        const row = await invoke<SessionRow | null>('get_meeting', { id });
        if (!isActive()) return;
        setSession(row);
      } catch {
        if (!isActive()) return;
        if (!seeded) {
          setSession(null);
        }
      } finally {
        if (isActive()) setLoading(false);
      }
    },
    [id, seed]
  );

  useEffect(() => {
    let active = true;
    void load(() => active);
    return () => {
      active = false;
    };
  }, [load]);

  // Segment count is intentionally hidden in UI for now, so we skip
  // per-segment live updates here to avoid unnecessary state churn.

  return { session, loading, reload: load };
}

interface UseTrashedSessionsReturn {
  sessions: SessionRow[];
  loading: boolean;
  reload: () => Promise<void>;
}

export function useTrashedSessions(): UseTrashedSessionsReturn {
  const [sessions, setSessions] = useState<SessionRow[]>([]);
  const [loading, setLoading] = useState(true);

  const reload = useCallback(async () => {
    setLoading(true);
    try {
      const rows = await invoke<SessionRow[]>('list_trashed_meetings');
      setSessions(rows);
    } catch {
      setSessions([]);
    } finally {
      setLoading(false);
    }
  }, []);

  useEffect(() => {
    void reload();
  }, [reload]);

  return { sessions, loading, reload };
}

// Pure formatters live in `lib/sessionFormat`; re-exported here so the pages that
// import them from this hook keep working unchanged.
export { formatDuration, formatSessionDate } from '../lib/sessionFormat.js';

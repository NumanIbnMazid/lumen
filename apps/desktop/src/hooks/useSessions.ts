import { invoke } from '@tauri-apps/api/core';
import { useCallback, useEffect, useState } from 'react';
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
  loading: boolean;
  activeMeetingId: string | null;
  reload: () => Promise<void>;
}

export interface SessionsFilter {
  query?: string;
  fromMs?: number | null;
  toMs?: number | null;
}

export function useSessions(filter: SessionsFilter = {}): UseSessionsReturn {
  const [sessions, setSessions] = useState<SessionRow[]>([]);
  const [loading, setLoading] = useState(true);
  const { meetingId: activeMeetingId, status } = useRecordingStable();
  const query = filter.query?.trim() ?? '';
  const fromMs = filter.fromMs ?? null;
  const toMs = filter.toMs ?? null;

  const reload = useCallback(async () => {
    setLoading(true);
    try {
      const rows = await invoke<SessionRow[]>('search_meetings', {
        query: query.length ? query : null,
        from_ms: fromMs,
        fromMs,
        to_ms: toMs,
        toMs,
      });
      setSessions(rows ?? []);
    } catch {
      // ignore
    } finally {
      setLoading(false);
    }
  }, [fromMs, query, toMs]);

  useEffect(() => {
    void reload();
  }, [reload]);

  // Reload list when a recording finishes
  useEffect(() => {
    if (status === 'stopped' || status === 'idle') {
      void reload();
    }
  }, [status, reload]);

  // Ensure a newly started meeting appears immediately in Sessions.
  useEffect(() => {
    if (activeMeetingId) {
      void reload();
    }
  }, [activeMeetingId, reload]);

  // Segment count is intentionally hidden in UI for now, so we skip
  // per-segment live updates here to avoid unnecessary state churn.

  return { sessions, loading, activeMeetingId, reload };
}

export interface UseSessionOptions {
  /** Session row from the list/details link — skips the loading spinner until `get_meeting` returns. */
  seed?: SessionRow | null;
}

export function useSession(id: string | undefined, options?: UseSessionOptions) {
  const seed = options?.seed;
  const [session, setSession] = useState<SessionRow | null>(null);
  const [loading, setLoading] = useState(true);

  const load = useCallback(async () => {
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
      setSession(row);
    } catch {
      if (!seeded) {
        setSession(null);
      }
    } finally {
      setLoading(false);
    }
  }, [id, seed]);

  useEffect(() => {
    void load();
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

export function formatDuration(ms: number | null | undefined): string {
  if (!ms) return '—';
  const totalSecs = Math.floor(ms / 1000);
  const mins = Math.floor(totalSecs / 60);
  const secs = totalSecs % 60;
  if (mins >= 60) {
    const hrs = Math.floor(mins / 60);
    return `${hrs}h ${mins % 60}m`;
  }
  return `${mins}:${secs.toString().padStart(2, '0')}`;
}

export function formatSessionDate(ms: number): string {
  const d = new Date(ms);
  const now = new Date();
  const diffDays = Math.floor((now.getTime() - d.getTime()) / 86400000);
  if (diffDays === 0)
    return `Today ${d.toLocaleTimeString([], { hour: '2-digit', minute: '2-digit' })}`;
  if (diffDays === 1)
    return `Yesterday ${d.toLocaleTimeString([], { hour: '2-digit', minute: '2-digit' })}`;
  return d.toLocaleDateString([], { month: 'short', day: 'numeric' });
}

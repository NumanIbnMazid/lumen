import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { useCallback, useEffect, useRef, useState } from 'react';

import type { MeetingRecoveryStatus } from '../lib/meetingRecovery.js';

/**
 * `meeting_recovery_status` for one meeting, refreshed when a post-processing
 * pass ends (LUM-0151 / LUM-0152).
 *
 * Extracted so the **Recap** tab can answer two questions the recovery button
 * already knew the answers to but kept to itself:
 *
 * 1. Does this session have a transcript? A zero-segment session must not be
 *    offered "Create recap" — that CTA calls `generate_summary`, which fails at
 *    `post_meeting.rs`'s "Transcription produced no usable lines" every time.
 * 2. **Why** does it have none? `captureFailure` is the durable record written
 *    by `post_meeting::capture_failure` at the moment the pass failed, and it is
 *    the only carrier that survives a restart — the live `live-captions-blocked`
 *    reason dies with the recording store.
 *
 * A failed probe resolves to `null`, never to a thrown error: the surface it
 * guards is already a failure state, and raising a dialog on top of it would be
 * noise. `null` makes the caller fall back to its normal rendering.
 */
export function useMeetingRecoveryStatus(meetingId: string | null | undefined): {
  status: MeetingRecoveryStatus | null;
  /** False until the first probe settles, so callers can avoid a copy flash. */
  loaded: boolean;
  refresh: () => Promise<void>;
} {
  const [status, setStatus] = useState<MeetingRecoveryStatus | null>(null);
  const [loaded, setLoaded] = useState(false);
  const activeMeetingRef = useRef(meetingId);
  activeMeetingRef.current = meetingId;

  const refresh = useCallback(async () => {
    if (!meetingId) {
      setStatus(null);
      setLoaded(true);
      return;
    }
    try {
      const next = await invoke<MeetingRecoveryStatus>('meeting_recovery_status', {
        meeting_id: meetingId,
        meetingId,
      });
      if (activeMeetingRef.current === meetingId) setStatus(next);
    } catch {
      if (activeMeetingRef.current === meetingId) setStatus(null);
    } finally {
      if (activeMeetingRef.current === meetingId) setLoaded(true);
    }
  }, [meetingId]);

  useEffect(() => {
    setStatus(null);
    setLoaded(false);
    void refresh();
  }, [refresh]);

  useEffect(() => {
    if (!meetingId) return;
    const sameMeeting = (payload: unknown) =>
      typeof payload === 'object' &&
      payload !== null &&
      (payload as { meetingId?: unknown }).meetingId === meetingId;

    const subs = ['summary-complete', 'summary-error', 'post-processing-cancelled'].map((event) =>
      listen<{ meetingId?: string }>(event, ({ payload }) => {
        if (!sameMeeting(payload)) return;
        void refresh();
      })
    );
    return () => {
      for (const s of subs) void s.then((un) => un());
    };
  }, [meetingId, refresh]);

  return { status, loaded, refresh };
}

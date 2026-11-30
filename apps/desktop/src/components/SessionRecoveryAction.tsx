import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { useCallback, useEffect, useRef, useState } from 'react';

import { recoveryFailureMessage } from '../lib/captureFailure.js';
import { invokeWithFeedback } from '../lib/invokeWithFeedback.js';
import {
  type MeetingRecoveryStatus,
  type RecoveryOffer,
  recoveryOffer,
} from '../lib/meetingRecovery.js';

/**
 * The user-facing half of the transcript recovery path (LUM-0151).
 *
 * `retranscribe_meeting` and `meeting_recovery_status` shipped in
 * `src-tauri/src/ipc/recovery.rs` with **zero frontend callers**, so a session
 * whose audio was safely on disk showed a bare "No transcript available" and the
 * recording was unreachable from the product. This is the control that reaches
 * them.
 *
 * Deliberately self-contained: it owns its own status fetch and its own
 * lifecycle listeners rather than threading state through `LiveTranscript`,
 * because the empty state is the only place it renders and the recap pipeline
 * already broadcasts everything it needs. The recovery run reuses the ordinary
 * summary lifecycle (`summarization-started` / `summary-complete` /
 * `summary-error`), so `SessionRecapTab` lights up unchanged and this component
 * only has to know when to stop showing "working".
 */
export function SessionRecoveryAction({
  meetingId,
  hasTranscript,
  onRecovered,
}: {
  meetingId: string;
  /** Suppresses the *reprocess* variant; a 0-line session always keeps its offer. */
  hasTranscript?: boolean;
  onRecovered?: () => void;
}) {
  const [status, setStatus] = useState<MeetingRecoveryStatus | null>(null);
  const [busy, setBusy] = useState(false);
  const [confirming, setConfirming] = useState(false);
  const [failure, setFailure] = useState<string | null>(null);
  // Survives unmount/remount of the tab so a slow pass cannot resurrect a stale
  // "working" state on a different session.
  const activeMeetingRef = useRef(meetingId);
  activeMeetingRef.current = meetingId;

  const refresh = useCallback(async () => {
    if (!meetingId) return;
    try {
      const next = await invoke<MeetingRecoveryStatus>('meeting_recovery_status', {
        meeting_id: meetingId,
        meetingId,
      });
      if (activeMeetingRef.current === meetingId) setStatus(next);
    } catch {
      // A status probe that fails must not raise a dialog — the surface it
      // guards is already an error state. Staying hidden is the honest result.
      if (activeMeetingRef.current === meetingId) setStatus(null);
    }
  }, [meetingId]);

  useEffect(() => {
    setStatus(null);
    setBusy(false);
    setConfirming(false);
    setFailure(null);
    void refresh();
  }, [refresh]);

  useEffect(() => {
    const sameMeeting = (payload: unknown) =>
      typeof payload === 'object' &&
      payload !== null &&
      (payload as { meetingId?: unknown }).meetingId === meetingId;

    const subs = [
      listen<{ meetingId?: string }>('summary-complete', ({ payload }) => {
        if (!sameMeeting(payload)) return;
        setBusy(false);
        void refresh();
        onRecovered?.();
      }),
      listen<{ meetingId?: string; message?: string; code?: string; reason?: string }>(
        'summary-error',
        ({ payload }) => {
          if (!sameMeeting(payload)) return;
          setBusy(false);
          // LUM-0152: this used to read "See the Recap tab for details" — and the
          // Recap tab only said "An unexpected problem occurred", so the user was
          // redirected to a dead end. The reason travels on the event now, so say
          // it here.
          setFailure(recoveryFailureMessage(payload?.code, payload?.reason, payload?.message));
          void refresh();
        }
      ),
      listen<{ meetingId?: string }>('post-processing-cancelled', ({ payload }) => {
        if (!sameMeeting(payload)) return;
        setBusy(false);
        void refresh();
      }),
    ];
    return () => {
      for (const s of subs) void s.then((un) => un());
    };
  }, [meetingId, refresh, onRecovered]);

  const offer: RecoveryOffer = recoveryOffer(status, { hasTranscript: hasTranscript ?? false });

  const start = useCallback(
    async (confirmReprocess: boolean) => {
      setBusy(true);
      setFailure(null);
      setConfirming(false);
      const res = await invokeWithFeedback('retranscribe_meeting', {
        meeting_id: meetingId,
        meetingId,
        confirm_reprocess: confirmReprocess,
        confirmReprocess,
        restore_from_trash: status?.inTrash ?? false,
        restoreFromTrash: status?.inTrash ?? false,
      });
      if (!res.ok) {
        setBusy(false);
        void refresh();
      }
    },
    [meetingId, refresh, status?.inTrash]
  );

  if (offer.kind === 'hidden') return null;

  const working = busy || offer.kind === 'running';

  return (
    <div className="mt-3 flex max-w-sm flex-col items-center gap-2 text-center">
      {working ? (
        <output
          className="text-[11px]"
          style={{ color: 'var(--lumen-text-secondary)' }}
          aria-live="polite"
        >
          {offer.kind === 'running'
            ? offer.detail
            : 'Transcribing from the saved audio. This can take a few minutes.'}
        </output>
      ) : offer.kind === 'blocked' ? (
        // `--lumen-text-muted` measures 3.8:1 on the dark glass surface (white
        // 0.40 over #07070b + 0.04 white) — below the 4.5:1 body-text minimum,
        // and this is 11px. `--lumen-text-secondary` measures 7.2:1. LUM-0152.
        <p className="text-[11px]" style={{ color: 'var(--lumen-text-secondary)' }}>
          {offer.detail}
        </p>
      ) : (
        <>
          <p className="text-[11px]" style={{ color: 'var(--lumen-text-secondary)' }}>
            {offer.detail}
          </p>
          {confirming ? (
            <div className="flex items-center gap-2">
              <button
                type="button"
                className="rounded-md px-3 py-1.5 text-xs font-medium text-white transition-all hover:opacity-95"
                style={{
                  background:
                    'linear-gradient(135deg, var(--lumen-accent-from), var(--lumen-accent-via) 52%, var(--lumen-accent-to))',
                  boxShadow: '0 8px 22px -10px var(--lumen-accent-glow)',
                }}
                onClick={() => void start(true)}
              >
                Replace transcript
              </button>
              <button
                type="button"
                className="rounded-md px-3 py-1.5 text-xs font-medium"
                style={{
                  background: 'var(--lumen-hover-surface)',
                  color: 'var(--lumen-text-secondary)',
                }}
                onClick={() => setConfirming(false)}
              >
                Cancel
              </button>
            </div>
          ) : (
            <button
              type="button"
              className="rounded-md px-3 py-1.5 text-xs font-medium text-white transition-all hover:opacity-95"
              style={{
                background:
                  'linear-gradient(135deg, var(--lumen-accent-from), var(--lumen-accent-via) 52%, var(--lumen-accent-to))',
                boxShadow: '0 8px 22px -10px var(--lumen-accent-glow)',
              }}
              onClick={() => (offer.requiresConfirmation ? setConfirming(true) : void start(false))}
            >
              {offer.label}
            </button>
          )}
        </>
      )}
      {failure ? (
        // A result of the user's own action, so it must be announced rather than
        // silently appearing. `<output>` over `role="status"` per Biome's
        // `useSemanticElements`.
        <output
          className="text-[11px]"
          style={{ color: 'var(--lumen-text-secondary)' }}
          aria-live="polite"
        >
          {failure}
        </output>
      ) : null}
    </div>
  );
}

import { useState } from 'react';

import { invokeWithFeedback } from '../lib/invokeWithFeedback.js';

/**
 * LUM-0270 — the banner that says a meeting is being recorded with the
 * microphone alone.
 *
 * The backend has always detected this precisely: `audio/system.rs` preflights
 * the macOS Screen Recording permission and hands back a sentence naming the
 * exact System Settings pane, and `useRecording` has always carried it into
 * state as `systemAudioWarning`. Nothing rendered it. A 39-minute meeting was
 * recorded from the microphone only, six rows came out, and the app said
 * nothing at any point — including when the owner tried to fix it from the
 * "Capture system audio" checkbox, which failed with the same error and stayed
 * ticked.
 *
 * So the headline here is the consequence, not the cause. "Screen Recording
 * permission" is a macOS noun; "the other people in this meeting are not being
 * transcribed" is what actually went wrong, and it is what the reader needs in
 * the first line. The backend's sentence follows as the detail, because it is
 * the one that names the pane to open.
 *
 * The restart line appears only after the button is pressed. macOS genuinely
 * requires a relaunch before a newly-granted capture permission reaches a
 * running process, but saying so before the reader has granted anything is
 * noise about a step they have not reached.
 */
export const SYSTEM_AUDIO_LIVE_HEADLINE =
  'Only your microphone is being recorded. Other people in this meeting will not be transcribed.';

export const SYSTEM_AUDIO_PREFLIGHT_HEADLINE =
  'Lumen cannot capture system audio yet, so a meeting recorded now would hear only your microphone.';

export function SystemAudioNotice({
  headline = SYSTEM_AUDIO_LIVE_HEADLINE,
  reason,
  onDismiss,
}: {
  /** Defaults to the live-session wording; pass the preflight one before a recording exists. */
  headline?: string;
  /** The backend's own sentence naming the System Settings pane, when there is one. */
  reason?: string | null;
  onDismiss: () => void;
}) {
  const [requested, setRequested] = useState(false);

  const openSystemSettings = async () => {
    // Returns true when the permission is already held. Either way the reader
    // has to relaunch for it to reach this process, so both answers lead to
    // the same hint; a false return additionally opens the Settings pane.
    await invokeWithFeedback<boolean>('request_screen_recording_permission');
    setRequested(true);
  };

  return (
    <div
      className="flex items-start gap-2 rounded-lg px-3 py-2 text-xs"
      style={{
        background: 'var(--lumen-status-warn-bg)',
        border: '1px solid var(--lumen-status-warn-border)',
        color: 'var(--lumen-status-warn-text)',
      }}
      data-testid="system-audio-notice"
    >
      <div className="flex-1 leading-relaxed">
        <p className="m-0 font-medium">{headline}</p>
        {reason ? <p className="m-0 mt-1 opacity-90">{reason}</p> : null}
        <button
          type="button"
          onClick={() => void openSystemSettings()}
          className="lumen-interactive-hover mt-1.5 block rounded-md px-2 py-1 text-xs font-medium"
          style={{
            color: 'var(--lumen-text-primary)',
            border: '1px solid var(--lumen-glass-border)',
          }}
        >
          Open System Settings
        </button>
        {requested ? (
          <p className="m-0 mt-1.5 opacity-90" data-testid="system-audio-notice-restart">
            After you allow Lumen, quit and reopen the app — macOS only applies the new permission
            to a fresh launch.
          </p>
        ) : null}
      </div>
      <button
        type="button"
        onClick={onDismiss}
        className="shrink-0 opacity-70 hover:opacity-100 transition-opacity lumen-interactive-hover rounded-md"
        aria-label="Dismiss system audio notice"
      >
        ✕
      </button>
    </div>
  );
}

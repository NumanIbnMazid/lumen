import { invoke } from '@tauri-apps/api/core';

import { LogicalSize } from '@tauri-apps/api/dpi';
import { listen } from '@tauri-apps/api/event';
import { getCurrentWindow } from '@tauri-apps/api/window';
import { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from 'react';
import { flushSync } from 'react-dom';
import { CaptureAnnouncer } from '../components/CaptureAnnouncer.js';
import { PulseCaptureProgress } from '../components/PulseCaptureProgress.js';
import { PulsePlanNotice } from '../components/PulsePlanNotice.js';
import { SystemAudioNotice } from '../components/SystemAudioNotice.js';
import { vendorLabel } from '../components/VendorIndicator.js';
import { useCloudEntitlements } from '../hooks/useCloudEntitlements.js';
import { useRecording, useRecordingStable } from '../hooks/useRecording.js';
import { useSettings } from '../hooks/useSettings.js';
import { useTranscriptFinals } from '../hooks/useTranscript.js';
import { CAPTURE_AUDIBLE_LEVEL } from '../lib/captureProgress.js';
import { OPEN_CLOUD_SYNC_SETTINGS_COMMAND } from '../lib/crossWindowEvents.js';
import { invokeWithFeedback } from '../lib/invokeWithFeedback.js';
import {
  PULSE_DEFAULT_DISCLOSURE,
  type PulseDisclosure,
  resolvePulseMeetingId,
  shouldResetPulseDisclosure,
} from '../lib/pulseMeetingIdentity.js';
import { readPinPreference, writePinPreference } from '../lib/pulsePinPreference.js';
import {
  TRANSCRIPTION_LANGUAGE_AUTO_HINT,
  TRANSCRIPTION_LANGUAGE_OPTIONS,
} from '../lib/transcriptionLanguageOptions.js';
import { userMessageForQuotaReason } from '../lib/userFacingError.js';
import { PulseTranscriptPanel } from './PulseTranscriptPanel.js';

const WAVE_BARS = 40;
/** Full chrome + expanded transcript panel (fixed — panel uses flex-1). */
const BOTH_VISIBLE_H = 620;
/** Compact upper area + expanded transcript panel (approx.; compact chrome includes timer row). */
const COMPACT_WITH_TRANSCRIPT_H = 500;
/**
 * Min window height when transcript is collapsed and full recording chrome is shown — guards low
 * layout reads. Not the first-paint height: that is `build_pulse_window`'s `inner_size` in
 * `recording.rs`, which tracks `PULSE_DEFAULT_DISCLOSURE` and so is `COMPACT_WITH_TRANSCRIPT_H`.
 */
const PULSE_COLLAPSED_FLOOR_FULL_CHROME_H = 320;
/** Min height when transcript collapsed + compact chrome — keep in sync with `resize_pulse_window` min (Rust). */
const PULSE_COLLAPSED_FLOOR_COMPACT_H = 140;
/** Shrink OS window before measuring compact chrome — avoids shell laying out to the old tall webview. */
const PULSE_COMPACT_PRIMING_H = 140;
/** If compact UI still measures taller than this after priming, prime again (shell was stuck). */
const PULSE_COMPACT_STUCK_THRESHOLD_H = 260;

/** Prefer summing direct children — shell `getBoundingClientRect` can match the webview while it’s still tall. */
function collapsedShellContentHeight(shell: HTMLElement): number {
  let n = 0;
  for (let i = 0; i < shell.children.length; i++) {
    n += (shell.children[i] as HTMLElement).offsetHeight;
  }
  return Math.ceil(n);
}

function pulseExpandedWindowHeight(fullRecordingChrome: boolean): number {
  return fullRecordingChrome ? BOTH_VISIBLE_H : COMPACT_WITH_TRANSCRIPT_H;
}

export function Pulse() {
  const {
    status,
    elapsedMs,
    audioLevel,
    pause,
    resume,
    stop,
    error,
    liveCaptionsWarning,
    liveCaptionsBlockedReason,
    liveCaptionsWarningDismissed,
    systemAudioWarning,
    dismissError,
    dismissLiveCaptionsWarning,
    dismissSystemAudioWarning,
    transcriptionBackend,
  } = useRecording();
  const { meetingId: recordingMeetingId, status: recordingStatus } = useRecordingStable();
  const { entitlement } = useCloudEntitlements();
  const { settings, save, saving } = useSettings();
  const [muted, setMuted] = useState(false);
  const [bars, setBars] = useState<number[]>(Array(WAVE_BARS).fill(0));
  const [showTranscript, setShowTranscript] = useState(PULSE_DEFAULT_DISCLOSURE.showTranscript);
  /** Full header / waveform / capture summary vs compact (transport + system-audio only). */
  const [showRecordingChrome, setShowRecordingChrome] = useState(
    PULSE_DEFAULT_DISCLOSURE.showRecordingChrome
  );
  /**
   * Sticky "we have picked up audio at least once this session" latch (LUM-0134).
   * `audioLevel` is instantaneous and falls to ~0 between words, so the collapsed
   * capture strip must not key its copy on it directly or it flaps per syllable.
   */
  const [heardAudio, setHeardAudio] = useState(false);
  const hasSeenActiveRef = useRef(false);
  const shellRef = useRef<HTMLElement>(null);
  // Latest disclosure reset, held in a ref because the `pulse-set-meeting-id`
  // listener is registered once and must not close over a stale callback.
  const resetDisclosureRef = useRef<(() => void) | null>(null);

  // Pulse is preloaded hidden at app startup with no meetingId, then the main
  // process emits `pulse-set-meeting-id` when a recording actually starts so
  // this window binds to the right session. Initial URL param is kept as a
  // fallback for the on-demand build path (preload failure).
  const initialMeetingId = useMemo(
    () => new URLSearchParams(window.location.search).get('meetingId'),
    []
  );
  const [eventMeetingId, setEventMeetingId] = useState<string | null>(initialMeetingId);
  /** Session this shell was last bound to, so a rebind is detectable outside render. */
  const boundMeetingIdRef = useRef<string | null>(initialMeetingId);
  /** The event is a fast hint; the recording singleton is authoritative once populated. */
  const meetingId = resolvePulseMeetingId(recordingMeetingId, eventMeetingId);

  const transcriptPlanNotice = useMemo(() => {
    if (liveCaptionsWarning) return liveCaptionsWarning;
    const recording = recordingStatus === 'recording' || recordingStatus === 'paused';
    if (recording && entitlement && entitlement.minutesRemaining <= 0) {
      return userMessageForQuotaReason('minutes_exhausted');
    }
    return null;
  }, [liveCaptionsWarning, recordingStatus, entitlement]);

  /**
   * The typed cause behind `transcriptPlanNotice` (LUM-0236 review finding 4),
   * mirroring its branches one-to-one: the client-computed `minutes_exhausted`
   * branch has no backend `reason` to carry, so it names its own — it is
   * never the sign-in precondition either way.
   */
  const transcriptPlanNoticeReason = useMemo(() => {
    if (liveCaptionsWarning) return liveCaptionsBlockedReason;
    const recording = recordingStatus === 'recording' || recordingStatus === 'paused';
    if (recording && entitlement && entitlement.minutesRemaining <= 0) {
      return 'minutes_exhausted';
    }
    return null;
  }, [liveCaptionsWarning, liveCaptionsBlockedReason, recordingStatus, entitlement]);

  // Keep the shared transcript store subscribed while the panel is collapsed so
  // finals accumulate and event listeners stay attached (finals-only — no partial re-renders).
  // The count also feeds the collapsed capture strip; partials stay out of this
  // shell on purpose (they re-render at 3–10 Hz on the audio-capture thread).
  const finalSegments = useTranscriptFinals(meetingId, { isActive: Boolean(meetingId) });

  // Recover if `pulse-set-meeting-id` was emitted before this webview subscribed.
  useEffect(() => {
    let cancelled = false;
    void invoke<boolean>('is_recording_active')
      .then((active) => {
        if (!active || cancelled) return null;
        return invoke<string | null>('get_active_meeting_id');
      })
      .then((id) => {
        if (cancelled || !id) return;
        setEventMeetingId((prev) => (prev === id ? prev : id));
      })
      .catch(() => {});
    return () => {
      cancelled = true;
    };
  }, []);

  useEffect(() => {
    if (!recordingMeetingId) return;
    setEventMeetingId((prev) => (prev === recordingMeetingId ? prev : recordingMeetingId));
  }, [recordingMeetingId]);

  useEffect(() => {
    let cancelled = false;
    let unlisten: (() => void) | null = null;
    listen<string>('pulse-set-meeting-id', ({ payload }) => {
      if (cancelled) return;
      const next = (payload ?? '').trim() || null;
      // LUM-0134: this shell is built once and only hidden, so the disclosure
      // state would otherwise be scoped to the app launch rather than the
      // recording — one native run opened with the transcript panel expanded
      // while the next two opened collapsed. Return both disclosures to their
      // documented defaults, and let `resizeThen` take the OS window height back
      // with them, whenever a genuinely different session binds. The comparison
      // uses a ref rather than the state updater: updaters must stay pure, and
      // React may invoke them more than once.
      if (shouldResetPulseDisclosure(boundMeetingIdRef.current, next)) {
        resetDisclosureRef.current?.();
      }
      boundMeetingIdRef.current = next;
      setEventMeetingId((prev) => (prev === next ? prev : next));
      // A new session starting on the preloaded shell: clear the "we have
      // seen an active recording" latch so the stop-cleanup effect does not
      // immediately hide this window.
      hasSeenActiveRef.current = false;
      setMuted(false);
      setHeardAudio(false);
    }).then((fn) => {
      if (cancelled) fn();
      else unlisten = fn;
    });
    return () => {
      cancelled = true;
      unlisten?.();
    };
  }, []);

  // Pulse is preloaded across sessions — keep mute UI aligned with the Rust recorder.
  useEffect(() => {
    let cancelled = false;
    let unlisten: (() => void) | null = null;
    void listen<{ muted: boolean }>('recording-state', ({ payload }) => {
      if (!cancelled) setMuted(payload.muted);
    }).then((fn) => {
      if (cancelled) fn();
      else unlisten = fn;
    });
    return () => {
      cancelled = true;
      unlisten?.();
    };
  }, []);

  useEffect(() => {
    if (status !== 'recording' && status !== 'paused') return;
    void invoke<boolean>('is_recording_muted')
      .then((m) => setMuted(m))
      .catch(() => setMuted(false));
  }, [status]);

  /*
   * LUM-0164 — give the window a starting focus position.
   *
   * Without an explicit target, no element in this webview carries
   * `AXFocused` — the
   * accessibility-tree signature of `document.activeElement === <body>`. A
   * keyboard or screen-reader user therefore had to Tab blind into an
   * unfamiliar window with no announced position.
   *
   * Keyed on the session going live rather than on mount, because Pulse is
   * PRELOADED HIDDEN at app startup (`ipc/recording.rs:566-567` builds it with
   * `visible=false`): a mount-time focus would fire into an invisible window
   * and then be lost. Guarded three ways so it can never steal focus:
   *   - only when this webview actually has OS focus,
   *   - only when nothing in this document is focused yet, and
   *   - once per live session (the ref latch), so a re-render mid-recording
   *     never yanks focus back off a control the user has Tabbed to.
   *
   * `preventScroll` matches the in-repo convention (`SpeakerQuickPicker`).
   */
  const focusedForSessionRef = useRef(false);
  useEffect(() => {
    if (status !== 'recording' && status !== 'paused') {
      focusedForSessionRef.current = false;
      return;
    }
    if (focusedForSessionRef.current) return;
    if (typeof document === 'undefined' || !document.hasFocus()) return;
    const active = document.activeElement;
    if (active && active !== document.body && active !== document.documentElement) return;
    focusedForSessionRef.current = true;
    shellRef.current?.focus({ preventScroll: true });
  }, [status]);

  const expandedWindowHeight = useMemo(
    () => pulseExpandedWindowHeight(showRecordingChrome),
    [showRecordingChrome]
  );

  // LUM-0249: the window the user can already open now stays above other
  // applications on request, which is what "not hampering other workflow" on a
  // single screen actually needs. Re-applied on mount because a rebuilt Pulse
  // webview starts unpinned.
  const [pinned, setPinned] = useState(() =>
    readPinPreference(typeof localStorage === 'undefined' ? null : localStorage)
  );

  useEffect(() => {
    if (!pinned) return;
    void invoke<void>('set_pulse_always_on_top', { pinned: true }).catch(() => {});
  }, [pinned]);

  const togglePinned = useCallback(async () => {
    const next = !pinned;
    try {
      await invoke<void>('set_pulse_always_on_top', { pinned: next });
    } catch {
      return; // the window is gone; leave the toggle where it was
    }
    setPinned(next);
    writePinPreference(typeof localStorage === 'undefined' ? null : localStorage, next);
  }, [pinned]);

  // Owner report: `open_overlay_window` / `show_overlay_window` existed with
  // nothing in the UI that ever called them — the always-on-top caption
  // overlay was unreachable. Pulse is the live-recording surface, so this is
  // where a reader would look for it. `open_overlay_window` always tears down
  // any existing overlay window and rebuilds it, so this is a plain "open",
  // not a toggle — closing is the window's own titlebar control.
  const openCaptionsOverlay = useCallback(async () => {
    if (!meetingId) return;
    await invokeWithFeedback<void>('open_overlay_window', { meetingId });
  }, [meetingId]);

  /** Serialized so overlapping invokes (expand transcript vs collapse) finish in order — last wins. */
  const resizeChainRef = useRef(Promise.resolve());

  const minimizeAndFocusMain = useCallback(async () => {
    let mOk = true;
    let fOk = true;
    try {
      await invoke<void>('minimize_pulse_window');
    } catch {
      mOk = false;
    }
    try {
      await invoke<void>('focus_main_window');
    } catch {
      fOk = false;
    }
    if (!mOk || !fOk) {
      try {
        await getCurrentWindow().minimize();
      } catch {
        /* ignore */
      }
    }
  }, []);

  /** See `src/lib/crossWindowEvents.ts` for the cross-window contract this is one half of (LUM-0236). */
  const openCloudSyncSettings = useCallback(() => {
    invoke<void>(OPEN_CLOUD_SYNC_SETTINGS_COMMAND).catch((err) => {
      // Never a silent inert button: an unregistered/erroring command must
      // leave a trail, the same discipline `applyPulseSize` below already
      // follows for crossing a window boundary that can fail.
      console.warn(`[pulse] ${OPEN_CLOUD_SYNC_SETTINGS_COMMAND} failed`, err);
    });
  }, []);

  const applyPulseSize = useCallback(async (height: number) => {
    resizeChainRef.current = resizeChainRef.current.then(async () => {
      try {
        // Preserve the owner's chosen width when revealing details/captions.
        await invoke('resize_pulse_window', { width: 0, height });
      } catch (err) {
        console.warn('[pulse] resize_pulse_window failed', err);
        try {
          const win = getCurrentWindow();
          await win.setMinSize(new LogicalSize(320, PULSE_COLLAPSED_FLOOR_COMPACT_H));
          const size = await win.innerSize();
          const scale = await win.scaleFactor();
          await win.setSize(new LogicalSize(Math.max(320, size.width / scale), height));
        } catch (fallback) {
          console.warn('[pulse] fallback window.resize failed', fallback);
        }
      }
    });
    return resizeChainRef.current;
  }, []);

  // Transcript expanded: fixed heights so the scroll panel’s flex-1 region is predictable.
  useEffect(() => {
    if (!showTranscript) return;
    let cancelled = false;
    const run = async () => {
      await applyPulseSize(expandedWindowHeight);
      await new Promise<void>((r) => requestAnimationFrame(() => r()));
      if (!cancelled) await applyPulseSize(expandedWindowHeight);
    };
    void run();
    return () => {
      cancelled = true;
    };
  }, [showTranscript, expandedWindowHeight, applyPulseSize]);

  // Transcript collapsed: keep native window height matched to the shell (errors / settings can reflow).
  useLayoutEffect(() => {
    if (showTranscript) return;
    const el = shellRef.current;
    if (!el) return;
    const sync = () => {
      void el.offsetHeight;
      const h = collapsedShellContentHeight(el);
      if (h < 120) return;
      const floor = showRecordingChrome
        ? PULSE_COLLAPSED_FLOOR_FULL_CHROME_H
        : PULSE_COLLAPSED_FLOOR_COMPACT_H;
      // Compact chrome while the webview is still tall often measures as the old height; prime down first.
      if (!showRecordingChrome && !showTranscript && h > PULSE_COMPACT_STUCK_THRESHOLD_H) {
        void applyPulseSize(PULSE_COMPACT_PRIMING_H);
        requestAnimationFrame(() => requestAnimationFrame(() => sync()));
        return;
      }
      void applyPulseSize(Math.max(floor, h));
    };
    requestAnimationFrame(() => requestAnimationFrame(sync));
    const ro = new ResizeObserver(() => requestAnimationFrame(() => requestAnimationFrame(sync)));
    ro.observe(el);
    return () => ro.disconnect();
  }, [showTranscript, showRecordingChrome, applyPulseSize]);

  const resizeThen = useCallback(
    async (next: Readonly<PulseDisclosure>, applyState: () => void) => {
      if (next.showTranscript) {
        await applyPulseSize(pulseExpandedWindowHeight(next.showRecordingChrome));
      }
      flushSync(() => {
        applyState();
      });
      if (!next.showTranscript) {
        if (!next.showRecordingChrome) {
          await applyPulseSize(PULSE_COMPACT_PRIMING_H);
        }
        await new Promise<void>((r) =>
          requestAnimationFrame(() => requestAnimationFrame(() => r()))
        );
        const el = shellRef.current;
        if (!el) return;
        void el.offsetHeight;
        let h = collapsedShellContentHeight(el);
        if (!next.showRecordingChrome && h > PULSE_COMPACT_STUCK_THRESHOLD_H) {
          await applyPulseSize(PULSE_COMPACT_PRIMING_H);
          await new Promise<void>((r) =>
            requestAnimationFrame(() => requestAnimationFrame(() => r()))
          );
          void el.offsetHeight;
          h = collapsedShellContentHeight(el);
        }
        if (h < 120) return;
        const floor = next.showRecordingChrome
          ? PULSE_COLLAPSED_FLOOR_FULL_CHROME_H
          : PULSE_COLLAPSED_FLOOR_COMPACT_H;
        await applyPulseSize(Math.max(floor, h));
      }
    },
    [applyPulseSize]
  );

  // Keep the session-rebind reset pointing at the current `resizeThen` closure.
  useEffect(() => {
    resetDisclosureRef.current = () => {
      void resizeThen(PULSE_DEFAULT_DISCLOSURE, () => {
        setShowRecordingChrome(PULSE_DEFAULT_DISCLOSURE.showRecordingChrome);
        setShowTranscript(PULSE_DEFAULT_DISCLOSURE.showTranscript);
      });
    };
  }, [resizeThen]);

  // Latch the first audible frame of the session. One state flip, then the
  // effect is inert — the guard keeps the ~10 Hz heartbeat from re-rendering.
  useEffect(() => {
    if (heardAudio || status !== 'recording') return;
    if (audioLevel >= CAPTURE_AUDIBLE_LEVEL) setHeardAudio(true);
  }, [heardAudio, status, audioLevel]);

  // Accumulate waveform history
  useEffect(() => {
    setBars((prev) => {
      // Keep heartbeat/waveform truthful to incoming audio activity.
      // Mute should affect output/capture behavior, not hide live signal motion.
      const level = Math.min(1, audioLevel * 3);
      return [...prev.slice(1), level];
    });
  }, [audioLevel]);

  // Auto-hide once recording finishes (but not on initial idle mount). We hide
  // rather than close so the preloaded webview survives for the next session;
  // re-creating the WebView2 on demand was the source of the Windows blank-
  // shell hang.
  useEffect(() => {
    if (status === 'recording' || status === 'paused') hasSeenActiveRef.current = true;
    if (hasSeenActiveRef.current && (status === 'stopped' || status === 'idle')) {
      // This webview is reused. Never let the next recording briefly bind to
      // the previous meeting and inherit its sticky Speaker N order.
      setEventMeetingId(null);
      setHeardAudio(false);
      void invoke<void>('hide_pulse_window').catch(() => {});
    }
  }, [status]);

  // Hide orphaned Pulse window: if recording-stopped fires but we never saw
  // an active recording, this window was left visible from a previous failed
  // session. Hide instead of close to keep the preload around.
  useEffect(() => {
    let unlistenFn: (() => void) | null = null;
    listen<string>('recording-stopped', () => {
      if (!hasSeenActiveRef.current) void invoke<void>('hide_pulse_window').catch(() => {});
    }).then((fn) => {
      unlistenFn = fn;
    });
    return () => {
      unlistenFn?.();
    };
  }, []);

  const mins = Math.floor(elapsedMs / 60000)
    .toString()
    .padStart(2, '0');
  const secs = Math.floor((elapsedMs % 60000) / 1000)
    .toString()
    .padStart(2, '0');

  const isPaused = status === 'paused';
  const isStopping = status === 'stopping';
  const isIdle = status === 'idle';
  const transcriptionBackendLabel = transcriptionBackend ? vendorLabel(transcriptionBackend) : '—';

  const spokenLanguageLabel = useMemo(() => {
    const v = settings?.transcriptionLanguage ?? 'auto';
    return TRANSCRIPTION_LANGUAGE_OPTIONS.find((o) => o.value === v)?.label ?? v;
  }, [settings?.transcriptionLanguage]);

  const micSummary = settings?.micDevice?.trim() ? settings.micDevice : 'System default';

  const liveSession = status === 'recording' || status === 'paused';

  // LUM-0270: the OS can refuse this, and the refusal used to go nowhere —
  // invoked as `<void>`, the returned status discarded, so a toggle that had
  // just failed looked exactly like one that worked. The recorder answers with
  // what it actually managed to do and also emits `system-audio-live-changed`,
  // which `useRecording` turns into `systemAudioWarning`; that is what the
  // banner above reads. The stored preference deliberately stays on: it means
  // "capture system audio whenever the OS allows it", and quietly switching it
  // off here would leave the next meeting mic-only even after the permission
  // was granted.
  const setCaptureSystemAudio = async (enabled: boolean) => {
    if (!settings) return;
    const prev = settings.captureSystemAudio;
    await save({ ...settings, captureSystemAudio: enabled });
    if (enabled === prev || !liveSession) return;
    await invokeWithFeedback<{
      systemAudioActive: boolean;
      systemAudioWarning: string | null;
    }>('set_capture_system_audio_live', { enabled });
  };

  const setMeetingMutePrivacy = async (enabled: boolean) => {
    if (!settings) return;
    await save({ ...settings, meetingMutePrivacyEnabled: enabled });
  };

  const toggleMute = async () => {
    const next = !muted;
    setMuted(next); // optimistic — the ~100ms recording-state heartbeat confirms it
    const r = await invokeWithFeedback<void>('mute_audio', { muted: next });
    // If the IPC failed, the recorder never changed state, so revert the
    // optimistic flip — otherwise a mute privacy control can read "muted" while
    // audio is still captured. The heartbeat re-syncs during recording, but not
    // in the start/stop gaps where it isn't ticking; the guard avoids clobbering
    // a newer heartbeat/toggle that already moved `muted` past our value.
    if (!r.ok) setMuted((cur) => (cur === next ? !next : cur));
  };

  return (
    /*
     * LUM-0164 — Pulse is a separate Tauri webview, so it is a separate DOCUMENT
     * with, until now, no landmark, no heading, and nothing focused: a
     * screen-reader user arriving here was at `<body>` with no announced
     * position and no way to know which window they were in.
     *
     * `<main>` rather than `role="main"` per biome `useSemanticElements`.
     * `tabIndex={-1}` makes it programmatically focusable WITHOUT adding a tab
     * stop, and the global focus baseline (`index.css:341+`) is scoped to
     * `:focus-visible`, which a programmatic focus on a container does not
     * match — so this orients a screen reader without painting a ring around
     * the whole HUD.
     *
     * The label states what the window is. It deliberately does NOT report
     * capture state: this component has no capture-health input, and the
     * status region that does is owned elsewhere.
     */
    <main
      ref={shellRef}
      tabIndex={-1}
      aria-label="Lumen recording controls"
      className={`pulse-shell-bg flex min-h-0 w-full flex-col overflow-hidden select-none self-start ${showTranscript ? 'h-full' : 'h-fit'}`}
      style={{ color: 'var(--lumen-text-primary)' }}
    >
      <>
        {/*
          LUM-0164 / WCAG 4.1.3. Mounted unconditionally — before any recording,
          and kept mounted across every disclosure state — so the region exists
          in the accessibility tree before content lands in it. A live region
          created in the same tick as its first message announces nothing, even
          when another strip below carries `aria-live`.

          Renders no visible output and stays silent unless a genuine capture
          state transition happens. It is `sr-only`, i.e. 1 px of out-of-flow
          box: `collapsedShellContentHeight` sums direct children, so this takes
          the collapsed-compact budget from 132 px to 133 px, still under the
          140 px `PULSE_COLLAPSED_FLOOR_COMPACT_H` floor — no window resize.
        */}
        <CaptureAnnouncer
          status={status}
          elapsedMs={Math.floor(elapsedMs / 1000) * 1000}
          captionCount={finalSegments.length}
          heardAudio={heardAudio}
          blockedMessage={transcriptPlanNotice}
        />

        {/* The transport HUD is invariant: expanding Details/Captions never replaces it. */}
        <div className="pulse-hud shrink-0">
          <div className="flex h-[68px] min-w-0 items-center gap-2 px-3">
            <div className="flex min-w-0 flex-1 items-center gap-2.5">
              <StatusDot
                status={
                  isStopping ? 'stopping' : isIdle ? 'idle' : isPaused ? 'paused' : 'recording'
                }
              />
              <div className="min-w-0">
                <div className="flex min-w-0 items-baseline gap-2">
                  <span className="pulse-hud-status truncate text-xs font-semibold tracking-tight">
                    {isStopping ? 'Stopping…' : isIdle ? 'Idle' : isPaused ? 'Paused' : 'Recording'}
                  </span>
                  <span
                    className="font-mono text-[17px] font-semibold tabular-nums leading-none"
                    style={{ color: 'var(--lumen-text-primary)' }}
                  >
                    {mins}:{secs}
                  </span>
                </div>
                <span
                  className="pulse-hud-provider mt-1 block max-w-28 truncate text-[9px] font-semibold uppercase tracking-[0.13em]"
                  style={{ color: 'var(--lumen-text-muted)' }}
                >
                  {transcriptionBackendLabel}
                </span>
              </div>
            </div>

            <div className="flex shrink-0 items-center gap-1">
              <CompactCtrlButton
                onClick={() => void toggleMute()}
                ariaLabel={muted ? 'Unmute microphone' : 'Mute microphone'}
                active={muted}
                disabled={isStopping}
              >
                {muted ? <MutedIcon /> : <MicIcon />}
              </CompactCtrlButton>
              <CompactCtrlButton
                onClick={() => void (isPaused ? resume() : pause())}
                ariaLabel={isPaused ? 'Resume recording' : 'Pause recording'}
                disabled={isStopping || isIdle}
              >
                {isPaused ? <PlayIcon /> : <PauseIcon />}
              </CompactCtrlButton>
              <CompactCtrlButton
                onClick={() =>
                  void (isIdle ? invoke<void>('hide_pulse_window').catch(() => {}) : stop())
                }
                ariaLabel={isIdle ? 'Close Pulse' : 'Stop recording'}
                danger={!isIdle}
                disabled={isStopping}
              >
                {isIdle ? <CloseIcon /> : <StopIcon />}
              </CompactCtrlButton>
              <CompactCtrlButton
                onClick={() => void openCaptionsOverlay()}
                ariaLabel="Open captions overlay"
                disabled={!meetingId}
              >
                <CaptionsOverlayIcon />
              </CompactCtrlButton>
              <CompactCtrlButton
                onClick={() => void togglePinned()}
                ariaLabel={pinned ? 'Unpin from top' : 'Keep on top of other windows'}
              >
                <PinIcon pinned={pinned} />
              </CompactCtrlButton>
              <CompactCtrlButton
                onClick={() => void minimizeAndFocusMain()}
                ariaLabel="Minimize Pulse"
              >
                <MinimizeIcon />
              </CompactCtrlButton>
            </div>
          </div>
          <div className="pulse-signal-track" aria-hidden="true">
            <span
              style={{
                transform: `scaleX(${isPaused || isStopping || isIdle ? 0 : Math.max(0.04, Math.min(1, audioLevel * 3))})`,
              }}
            />
          </div>
        </div>

        {/*
          LUM-0134 — capture progress without expanding anything. The 28px strip
          has to stay inside `PULSE_COLLAPSED_FLOOR_COMPACT_H` (71px HUD + 28px +
          33px disclosure = 132px); expanded, it costs the transcript the same
          28px out of a 500–620px window.
          `elapsedMs` is quantised to whole seconds so the memoised leaf renders
          ~1 Hz instead of tracking the heartbeat.

          LUM-0174 removed the two conditions that used to gate this: collapsed
          only, and only when no plan notice was up. Both hid the honest capture
          state exactly when the news mattered, and the second one also let the
          surface fall back to "Listening…" the moment the banner was dismissed.
          It now renders whenever capture is live, and `blockedMessage` gives it
          the refusal to report instead of a promise.

          LUM-0164: this row is the *queryable* half only — `aria-live="off"`.
          Announcements come from `CaptureAnnouncer` above, which is always
          mounted and can therefore announce the first transition too. Two live
          regions in one realm would speak the same fact twice.
        */}
        <PulseCaptureProgress
          status={status}
          elapsedMs={Math.floor(elapsedMs / 1000) * 1000}
          captionCount={finalSegments.length}
          heardAudio={heardAudio}
          blockedMessage={transcriptPlanNotice}
          captionsVisible={showTranscript}
        />

        {showRecordingChrome ? (
          <div className="shrink-0">
            {/* ── Waveform ── */}
            <div className="px-5 pt-3 pb-3">
              <div
                className="flex items-end gap-[2px] h-14 w-full rounded-xl px-2 py-1.5"
                style={{
                  background: 'var(--lumen-glass-fill)',
                  border: '1px solid var(--lumen-glass-border)',
                }}
              >
                {bars.map((bar, i) => (
                  <div
                    // biome-ignore lint/suspicious/noArrayIndexKey: fixed-length decorative bars
                    key={i}
                    className="flex-1 rounded-sm transition-[height] duration-75"
                    style={{
                      height: `${Math.max(6, bar * 92)}%`,
                      opacity: 0.2 + (i / WAVE_BARS) * 0.8,
                      background: muted
                        ? 'var(--lumen-text-muted)'
                        : isPaused
                          ? 'var(--lumen-text-tertiary)'
                          : isStopping || isIdle
                            ? 'var(--lumen-text-muted)'
                            : 'linear-gradient(to top, var(--lumen-accent-from), var(--lumen-accent-via), var(--lumen-accent-to))',
                    }}
                  />
                ))}
              </div>
            </div>

            {/* Saved prefs from the sidebar (system audio may change mid-session) */}
            <div
              className="mx-5 mb-2 rounded-lg px-3 py-2 space-y-1"
              style={{
                background: 'var(--lumen-glass-fill)',
                border: '1px solid var(--lumen-glass-border)',
              }}
            >
              <p
                className="text-[9px] font-semibold uppercase tracking-[0.14em]"
                style={{ color: 'var(--lumen-text-tertiary)' }}
              >
                Capture settings
              </p>
              <dl className="space-y-0.5 text-[11px] leading-snug">
                <div className="flex justify-between gap-x-3">
                  <dt style={{ color: 'var(--lumen-text-muted)' }} className="shrink-0">
                    Input
                  </dt>
                  <dd
                    className="min-w-0 text-right font-medium truncate"
                    style={{ color: 'var(--lumen-text-secondary)' }}
                    title={micSummary}
                  >
                    {micSummary}
                  </dd>
                </div>
                <div className="flex justify-between gap-x-3">
                  <dt style={{ color: 'var(--lumen-text-muted)' }} className="shrink-0">
                    Language
                  </dt>
                  <dd
                    className="min-w-0 text-right font-medium truncate"
                    style={{ color: 'var(--lumen-text-secondary)' }}
                    title={spokenLanguageLabel}
                  >
                    {spokenLanguageLabel}
                  </dd>
                </div>
                <div className="flex items-center justify-between gap-x-3 pt-0.5">
                  <dt style={{ color: 'var(--lumen-text-muted)' }} className="shrink-0 text-[11px]">
                    System audio
                  </dt>
                  <dd className="m-0">
                    <input
                      type="checkbox"
                      checked={settings?.captureSystemAudio ?? false}
                      onChange={(e) => void setCaptureSystemAudio(e.target.checked)}
                      disabled={!settings || saving}
                      className="h-4 w-4 cursor-pointer accent-[color:var(--lumen-accent-from)] disabled:cursor-not-allowed disabled:opacity-40"
                      aria-label="Capture system audio"
                    />
                  </dd>
                </div>
                {settings?.captureSystemAudio ? (
                  <div className="flex items-start justify-between gap-x-3 pt-1">
                    <dt
                      style={{ color: 'var(--lumen-text-muted)' }}
                      className="max-w-[11rem] shrink text-[10px] leading-snug"
                    >
                      Start Lumen mic muted when capturing system audio
                    </dt>
                    <dd className="m-0">
                      <input
                        type="checkbox"
                        checked={settings.meetingMutePrivacyEnabled}
                        onChange={(e) => void setMeetingMutePrivacy(e.target.checked)}
                        disabled={!settings || saving}
                        className="h-4 w-4 cursor-pointer accent-[color:var(--lumen-accent-from)] disabled:cursor-not-allowed disabled:opacity-40"
                        aria-label="Start Lumen mic muted when capturing system audio"
                      />
                    </dd>
                  </div>
                ) : null}
              </dl>
              {(settings?.transcriptionLanguage ?? 'auto').toLowerCase() === 'auto' ? (
                <p
                  className="mt-1.5 text-[9px] leading-snug"
                  style={{ color: 'var(--lumen-text-muted)' }}
                >
                  {TRANSCRIPTION_LANGUAGE_AUTO_HINT}
                </p>
              ) : null}
            </div>
          </div>
        ) : null}

        {/* LUM-0174: this used to live inside the `Details` disclosure, which is
            collapsed by default — so "Sign in under Settings → Cloud & sync…",
            a failed session-token mint, and a stuck-streamer give-up were all
            shown to nobody. Errors during a recording are never a detail. */}
        {error ? (
          <div className="px-5 pt-3">
            <div
              className="flex items-start gap-2 rounded-lg px-3 py-2 text-xs"
              style={{
                background: 'var(--lumen-status-live-bg)',
                border: '1px solid var(--lumen-status-live-border)',
                color: 'var(--lumen-status-live-text)',
              }}
            >
              <span className="flex-1 leading-relaxed">{error}</span>
              <button
                type="button"
                onClick={dismissError}
                className="shrink-0 opacity-70 hover:opacity-100 transition-opacity lumen-interactive-hover rounded-md"
                aria-label="Dismiss error"
              >
                ✕
              </button>
            </div>
          </div>
        ) : null}

        {/* Dismissing this hides the verbose block only. The capture-status strip
            above and the caption panel below keep reporting the refusal — the
            reason is the backend's, not the user's to delete (LUM-0174). */}
        {liveCaptionsWarning && !liveCaptionsWarningDismissed ? (
          <PulsePlanNotice
            message={liveCaptionsWarning}
            reason={liveCaptionsBlockedReason}
            onDismiss={dismissLiveCaptionsWarning}
            onGoToCloudSync={openCloudSyncSettings}
          />
        ) : null}

        {/* LUM-0270: the same rule as the error above — a recording that cannot
            hear anyone but you is never a detail. */}
        {systemAudioWarning ? (
          <div className="px-5 pt-3">
            <SystemAudioNotice reason={systemAudioWarning} onDismiss={dismissSystemAudioWarning} />
          </div>
        ) : null}

        {/* Progressive disclosure: the recording transport above never disappears. */}
        <div
          className="flex shrink-0 divide-x border-t"
          style={{
            borderColor: 'var(--lumen-glass-border)',
            background: 'var(--lumen-glass-fill)',
          }}
        >
          <button
            type="button"
            onClick={() => {
              const next = !showRecordingChrome;
              void resizeThen({ showRecordingChrome: next, showTranscript }, () =>
                setShowRecordingChrome(next)
              );
            }}
            aria-expanded={showRecordingChrome}
            data-active={showRecordingChrome}
            className="pulse-disclosure lumen-interactive-hover flex flex-1 items-center justify-center gap-1.5 py-2 text-[11px] font-medium"
          >
            {showRecordingChrome ? (
              <ChevronUpIcon className="h-3.5 w-3.5 shrink-0 opacity-90" />
            ) : (
              <ChevronDownIcon className="h-3.5 w-3.5 shrink-0 opacity-90" />
            )}
            <span>Details</span>
          </button>
          <button
            type="button"
            onClick={() => {
              if (showTranscript) {
                void resizeThen({ showRecordingChrome, showTranscript: false }, () =>
                  setShowTranscript(false)
                );
              } else {
                void resizeThen({ showRecordingChrome, showTranscript: true }, () => {
                  setShowTranscript(true);
                });
              }
            }}
            aria-expanded={showTranscript}
            data-active={showTranscript}
            className="pulse-disclosure lumen-interactive-hover flex flex-1 items-center justify-center gap-1.5 py-2 text-[11px] font-medium"
          >
            <span>Captions</span>
            {showTranscript ? (
              <ChevronUpIcon className="h-3.5 w-3.5 shrink-0 opacity-90" />
            ) : (
              <ChevronDownIcon className="h-3.5 w-3.5 shrink-0 opacity-90" />
            )}
          </button>
        </div>
      </>

      {showTranscript && meetingId ? (
        <PulseTranscriptPanel
          meetingId={meetingId}
          showRecordingChrome={showRecordingChrome}
          expandedWindowHeight={expandedWindowHeight}
          planNotice={transcriptPlanNotice}
          planNoticeReason={transcriptPlanNoticeReason}
          onGoToCloudSync={openCloudSyncSettings}
          {...(!showRecordingChrome ? { onMinimize: minimizeAndFocusMain } : {})}
        />
      ) : null}
    </main>
  );
}

// ── Sub-components ────────────────────────────────────────────────────────────

function StatusDot({ status }: { status: 'recording' | 'paused' | 'stopping' | 'idle' }) {
  if (status === 'recording') {
    return (
      <span className="relative flex h-2.5 w-2.5 shrink-0">
        <span
          className="absolute inset-0 animate-ping rounded-full opacity-75"
          style={{ backgroundColor: 'var(--lumen-status-live-text)' }}
        />
        <span
          className="relative h-2.5 w-2.5 rounded-full"
          style={{ backgroundColor: 'var(--lumen-status-live-text)' }}
        />
      </span>
    );
  }
  if (status === 'paused')
    return (
      <span
        className="h-2.5 w-2.5 rounded-full shrink-0"
        style={{ backgroundColor: 'var(--lumen-status-warn-text)' }}
      />
    );
  return (
    <span
      className="h-2.5 w-2.5 rounded-full shrink-0"
      style={{ background: 'var(--lumen-text-muted)' }}
    />
  );
}

function CompactCtrlButton({
  onClick,
  ariaLabel,
  active,
  danger,
  disabled,
  children,
}: {
  onClick: () => void;
  ariaLabel: string;
  active?: boolean;
  danger?: boolean;
  disabled?: boolean;
  children: React.ReactNode;
}) {
  return (
    <button
      type="button"
      onClick={onClick}
      aria-label={ariaLabel}
      title={ariaLabel}
      disabled={disabled}
      className={`pulse-compact-control lumen-interactive-hover flex h-9 w-9 shrink-0 items-center justify-center rounded-lg ${
        disabled ? 'opacity-35' : ''
      }`}
      data-active={active || undefined}
      data-danger={danger || undefined}
    >
      {children}
    </button>
  );
}

// ── Icons ─────────────────────────────────────────────────────────────────────

/** Points down: reveal / expand the **lower** section, or hide the lower section. */
function ChevronDownIcon({ className }: { className?: string }) {
  return (
    <svg className={className} viewBox="0 0 20 20" fill="currentColor" aria-hidden="true">
      <path
        fillRule="evenodd"
        d="M10 3a.75.75 0 0 1 .75.75v10.638l3.96-4.158a.75.75 0 1 1 1.08 1.04l-5.25 5.5a.75.75 0 0 1-1.08 0l-5.25-5.5a.75.75 0 1 1 1.08-1.04l3.96 4.158V3.75A.75.75 0 0 1 10 3Z"
        clipRule="evenodd"
      />
    </svg>
  );
}

/** Points up: reveal / expand the **upper** section, or hide the upper section. */
function ChevronUpIcon({ className }: { className?: string }) {
  return (
    <svg className={className} viewBox="0 0 20 20" fill="currentColor" aria-hidden="true">
      <path
        fillRule="evenodd"
        d="M10 17a.75.75 0 0 1-.75-.75V5.612l-3.96 4.158a.75.75 0 1 1-1.08-1.04l5.25-5.5a.75.75 0 0 1 1.08 0l5.25 5.5a.75.75 0 1 1-1.08 1.04l-3.96-4.158V16.25A.75.75 0 0 1 10 17Z"
        clipRule="evenodd"
      />
    </svg>
  );
}

function MicIcon() {
  return (
    <svg
      viewBox="0 0 20 20"
      fill="currentColor"
      className="h-3.5 w-3.5 shrink-0"
      aria-hidden="true"
    >
      <path d="M7 4a3 3 0 016 0v6a3 3 0 11-6 0V4z" />
      <path d="M5.5 9.643a.75.75 0 00-1.5 0V10c0 3.06 2.29 5.585 5.25 5.954V17.5h-1.5a.75.75 0 000 1.5h4.5a.75.75 0 000-1.5H10.5v-1.546A6.001 6.001 0 0016 10v-.357a.75.75 0 00-1.5 0V10a4.5 4.5 0 01-9 0v-.357z" />
    </svg>
  );
}

function MutedIcon() {
  return (
    <svg
      viewBox="0 0 20 20"
      fill="currentColor"
      className="h-3.5 w-3.5 shrink-0"
      aria-hidden="true"
    >
      <path d="M3.28 2.22a.75.75 0 00-1.06 1.06l14.5 14.5a.75.75 0 101.06-1.06l-1.745-1.745a6.003 6.003 0 001.965-4.97.75.75 0 00-1.5.1A4.496 4.496 0 0114 13.69V10a4 4 0 00-4-4c-.76 0-1.47.212-2.075.582L3.28 2.22zM7 10.5v.5a3 3 0 005.854.88L7 10.5z" />
      <path d="M7 4a3 3 0 013-3 3 3 0 013 3v5.586L8.12 4.706A2.994 2.994 0 007 4z" />
    </svg>
  );
}

function PauseIcon() {
  return (
    <svg
      viewBox="0 0 20 20"
      fill="currentColor"
      className="h-3.5 w-3.5 shrink-0"
      aria-hidden="true"
    >
      <path d="M5.75 3a.75.75 0 00-.75.75v12.5c0 .414.336.75.75.75h1.5a.75.75 0 00.75-.75V3.75A.75.75 0 007.25 3h-1.5zM12.75 3a.75.75 0 00-.75.75v12.5c0 .414.336.75.75.75h1.5a.75.75 0 00.75-.75V3.75a.75.75 0 00-.75-.75h-1.5z" />
    </svg>
  );
}

function PlayIcon() {
  return (
    <svg
      viewBox="0 0 20 20"
      fill="currentColor"
      className="h-3.5 w-3.5 shrink-0"
      aria-hidden="true"
    >
      <path d="M6.3 2.841A1.5 1.5 0 004 4.11V15.89a1.5 1.5 0 002.3 1.269l9.344-5.89a1.5 1.5 0 000-2.538L6.3 2.84z" />
    </svg>
  );
}

function StopIcon() {
  return (
    <svg
      viewBox="0 0 20 20"
      fill="currentColor"
      className="h-3.5 w-3.5 shrink-0"
      aria-hidden="true"
    >
      <path d="M5.25 3A2.25 2.25 0 003 5.25v9.5A2.25 2.25 0 005.25 17h9.5A2.25 2.25 0 0017 14.75v-9.5A2.25 2.25 0 0014.75 3h-9.5z" />
    </svg>
  );
}

function CloseIcon() {
  return (
    <svg
      viewBox="0 0 20 20"
      fill="currentColor"
      className="h-3.5 w-3.5 shrink-0"
      aria-hidden="true"
    >
      <path d="M6.28 5.22a.75.75 0 0 0-1.06 1.06L8.94 10l-3.72 3.72a.75.75 0 1 0 1.06 1.06L10 11.06l3.72 3.72a.75.75 0 1 0 1.06-1.06L11.06 10l3.72-3.72a.75.75 0 0 0-1.06-1.06L10 8.94 6.28 5.22z" />
    </svg>
  );
}

/** A small captions/subtitle rectangle — opens the always-on-top overlay window. */
function CaptionsOverlayIcon() {
  return (
    <svg
      viewBox="0 0 20 20"
      fill="none"
      className="h-3.5 w-3.5 shrink-0"
      stroke="currentColor"
      strokeWidth="1.4"
      strokeLinecap="round"
      strokeLinejoin="round"
      aria-hidden="true"
    >
      <rect x="2.5" y="4.5" width="15" height="11" rx="1.8" />
      <path d="M5.5 9h4M5.5 11.5h7M12 9h2.5" />
    </svg>
  );
}

function PinIcon({ pinned }: { pinned: boolean }) {
  return (
    <svg
      viewBox="0 0 20 20"
      fill="currentColor"
      className="h-3.5 w-3.5 shrink-0"
      aria-hidden="true"
      style={{ opacity: pinned ? 1 : 0.55 }}
    >
      <path d="M12.2 2.4a1 1 0 0 1 1.42 0l4 4a1 1 0 0 1-.71 1.7h-1.3l-2.5 2.5.35 2.1a1 1 0 0 1-1.7.87l-2.4-2.4-3.5 3.5a.75.75 0 0 1-1.06-1.06l3.5-3.5-2.4-2.4a1 1 0 0 1 .87-1.7l2.1.35 2.5-2.5V2.4Z" />
    </svg>
  );
}

function MinimizeIcon() {
  return (
    <svg
      viewBox="0 0 20 20"
      fill="currentColor"
      className="h-3.5 w-3.5 shrink-0"
      aria-hidden="true"
    >
      <path d="M4 9.25a.75.75 0 0 0 0 1.5h12a.75.75 0 0 0 0-1.5H4Z" />
    </svg>
  );
}

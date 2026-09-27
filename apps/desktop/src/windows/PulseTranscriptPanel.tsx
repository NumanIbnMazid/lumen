import {
  type ReactNode,
  type RefObject,
  type WheelEvent,
  createContext,
  memo,
  useCallback,
  useContext,
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
} from 'react';
import { LiveCaptionsQuotaBanner } from '../components/LiveCaptionsQuotaBanner.js';
import { LiveTranscriptCaptionCore } from '../components/LiveTranscriptCaptionCore.js';
import { useTranscriptFinals, useTranscriptPartial } from '../hooks/useTranscript.js';
import { judgeLiveTailScroll, useLiveTailScrollSignals } from '../lib/liveTailPin.js';
import {
  SMOOTH_JUMP_SUPPRESS_MS,
  distanceFromBottom,
  followLiveTail,
  scheduleInstantScrollToBottom,
} from '../lib/liveTranscriptScroll.js';
import {
  type RecordingPhase,
  recordingPhaseHint,
  recordingPhaseLabel,
} from '../lib/recordingPresentation.js';
import { formatRecordingClock as formatTime } from '../lib/sessionFormat.js';

const CaptionPhase = createContext<RecordingPhase>('recording');

interface PulseTranscriptPanelProps {
  recordingPhase?: RecordingPhase;
  meetingId: string;
  showRecordingChrome: boolean;
  expandedWindowHeight: number;
  planNotice?: string | null;
  /** The typed cause behind `planNotice` — see `LiveCaptionsQuotaBanner`'s doc comment. */
  planNoticeReason?: string | null;
  /** LUM-0236: routes the sign-in precondition to Settings → Cloud & sync — see `LiveCaptionsQuotaBanner`. */
  onGoToCloudSync?: () => void;
  onMinimize?: () => void;
}

function PulsePlanBlockedPlaceholder({
  message,
  reason,
  onGoToCloudSync,
}: {
  message: string;
  reason?: string | null;
  onGoToCloudSync?: () => void;
}) {
  return (
    <div className="flex flex-col items-center justify-center gap-3 px-6 py-10 text-center">
      <LiveCaptionsQuotaBanner
        message={message}
        reason={reason ?? null}
        compact
        {...(onGoToCloudSync ? { onGoToCloudSync } : {})}
      />
    </div>
  );
}

/**
 * `blocked` is not decoration. The dot and the pill were unconditional until
 * LUM-0174, so this header showed a green dot and a `Live` badge over a stream
 * the backend had already refused — the single most reassuring pair of pixels in
 * the product, sitting on top of a session that was capturing nothing.
 */
function PulseTranscriptHeader({
  showRecordingChrome,
  blocked,
  onMinimize,
}: {
  showRecordingChrome: boolean;
  blocked: boolean;
  onMinimize?: () => void;
}) {
  const phase = useContext(CaptionPhase);
  return (
    <div
      className="flex shrink-0 items-center gap-2 border-b px-4 py-2.5"
      style={{ borderColor: 'var(--lumen-glass-border)' }}
    >
      <span
        className="h-2 w-2 shrink-0 rounded-full"
        style={{
          backgroundColor:
            blocked || phase !== 'recording'
              ? 'var(--lumen-status-warn-text)'
              : 'var(--lumen-status-success-text)',
        }}
        aria-hidden
      />
      <span className="text-xs font-semibold" style={{ color: 'var(--lumen-text-secondary)' }}>
        Live captions
      </span>
      {blocked ? (
        <span className="lumen-pill lumen-pill-warn text-[9px]">Off</span>
      ) : (
        <span
          className={`lumen-pill ${phase === 'recording' ? 'lumen-pill-live' : 'lumen-pill-warn'} text-[9px]`}
        >
          {recordingPhaseLabel[phase]}
        </span>
      )}
      <span className="flex-1" />
      {!showRecordingChrome && onMinimize ? (
        <button
          type="button"
          onClick={onMinimize}
          aria-label="Minimize"
          className="flex h-6 w-6 shrink-0 items-center justify-center rounded-md transition-opacity hover:opacity-80 active:opacity-70"
          style={{ color: 'var(--lumen-text-muted)' }}
        >
          <svg viewBox="0 0 20 20" fill="currentColor" className="h-3.5 w-3.5" aria-hidden="true">
            <path d="M4 9.25a.75.75 0 0 0 0 1.5h12a.75.75 0 0 0 0-1.5H4Z" />
          </svg>
        </button>
      ) : null}
    </div>
  );
}

function PulseListeningPlaceholder() {
  const phase = useContext(CaptionPhase);
  return (
    <div className="flex flex-col items-center justify-center gap-2 py-10 text-center">
      <div
        className="mb-1 flex h-8 w-8 items-center justify-center rounded-full"
        style={{ background: 'var(--lumen-hover-surface)' }}
      >
        <svg
          viewBox="0 0 20 20"
          fill="currentColor"
          className="h-4 w-4"
          style={{ color: 'var(--lumen-text-muted)' }}
          aria-hidden="true"
        >
          <path d="M7 4a3 3 0 0 1 6 0v6a3 3 0 1 1-6 0V4Z" />
          <path d="M5.5 9.643a.75.75 0 0 0-1.5 0V10c0 3.06 2.29 5.585 5.25 5.954V17.5h-1.5a.75.75 0 0 0 0 1.5h4.5a.75.75 0 0 0 0-1.5h-1.5v-1.546A6.001 6.001 0 0 0 16 10v-.357a.75.75 0 0 0-1.5 0V10a4.5 4.5 0 0 1-9 0v-.357Z" />
        </svg>
      </div>
      <p className="text-xs font-medium" style={{ color: 'var(--lumen-text-secondary)' }}>
        {phase === 'recording' ? 'Listening…' : recordingPhaseLabel[phase]}
      </p>
      <p className="text-[11px]" style={{ color: 'var(--lumen-text-muted)' }}>
        {recordingPhaseHint[phase]}
      </p>
    </div>
  );
}

/** Subscribes to partials only until the first caption lands, then unmounts. */
const PulseCaptionsGateProbe = memo(function PulseCaptionsGateProbe({
  meetingId,
  onLatched,
  children,
}: {
  meetingId: string;
  onLatched: () => void;
  children: ReactNode;
}) {
  const finalSegments = useTranscriptFinals(meetingId, { isActive: true });
  const partialStructure = useTranscriptPartial(meetingId, { isActive: true });
  const hasSignal = finalSegments.length > 0 || partialStructure != null;

  useLayoutEffect(() => {
    if (hasSignal) onLatched();
  }, [hasSignal, onLatched]);

  if (!hasSignal) return <PulseListeningPlaceholder />;
  return children;
});

const PulseCaptionsGate = memo(function PulseCaptionsGate({
  meetingId,
  children,
}: {
  meetingId: string;
  children: ReactNode;
}) {
  const [latched, setLatched] = useState(false);
  const onLatched = useCallback(() => setLatched(true), []);

  if (latched) return children;

  return (
    <PulseCaptionsGateProbe meetingId={meetingId} onLatched={onLatched}>
      {children}
    </PulseCaptionsGateProbe>
  );
});

/** Caption subtree — stable props; no transcript hooks here (avoids duplicate re-renders). */
const PulseCaptionsBody = memo(function PulseCaptionsBody({
  meetingId,
  scrollRef,
  atBottomRef,
  suppressScrollHandlerUntilRef,
}: {
  meetingId: string;
  scrollRef: RefObject<HTMLDivElement | null>;
  atBottomRef: RefObject<boolean>;
  suppressScrollHandlerUntilRef: RefObject<number>;
}) {
  useLayoutEffect(() => {
    if (!atBottomRef.current) return;
    scheduleInstantScrollToBottom(
      scrollRef.current,
      suppressScrollHandlerUntilRef as { current: number }
    );
  }, [atBottomRef, scrollRef, suppressScrollHandlerUntilRef]);

  return (
    <LiveTranscriptCaptionCore
      meetingId={meetingId}
      isActive
      scrollRef={scrollRef}
      atBottomRef={atBottomRef}
      isLiveTailFollowMode
      stableSpeakerChrome
      assumeHasContent
      suppressScrollHandlerUntilRef={suppressScrollHandlerUntilRef}
      formatTime={formatTime}
      rowSize="sm"
    />
  );
});

/** When captions already landed, show quota banner above transcript — not a full-screen replacement. */
const PulseCaptionsWithOptionalNotice = memo(function PulseCaptionsWithOptionalNotice({
  meetingId,
  planNotice,
  planNoticeReason,
  onGoToCloudSync,
  scrollRef,
  atBottomRef,
  suppressScrollHandlerUntilRef,
}: {
  meetingId: string;
  planNotice?: string | null;
  planNoticeReason?: string | null;
  onGoToCloudSync?: () => void;
  scrollRef: RefObject<HTMLDivElement | null>;
  atBottomRef: RefObject<boolean>;
  suppressScrollHandlerUntilRef: RefObject<number>;
}) {
  const finalSegments = useTranscriptFinals(meetingId, { isActive: true });
  const hasTranscript = finalSegments.length > 0;

  if (planNotice && !hasTranscript) {
    return (
      <PulsePlanBlockedPlaceholder
        message={planNotice}
        reason={planNoticeReason ?? null}
        {...(onGoToCloudSync ? { onGoToCloudSync } : {})}
      />
    );
  }

  const body = (
    <PulseCaptionsBody
      meetingId={meetingId}
      scrollRef={scrollRef}
      atBottomRef={atBottomRef}
      suppressScrollHandlerUntilRef={suppressScrollHandlerUntilRef}
    />
  );

  return (
    <>
      {planNotice ? (
        <div className="mb-2">
          <LiveCaptionsQuotaBanner
            message={planNotice}
            reason={planNoticeReason ?? null}
            compact
            {...(onGoToCloudSync ? { onGoToCloudSync } : {})}
          />
        </div>
      ) : null}
      {hasTranscript ? body : <PulseCaptionsGate meetingId={meetingId}>{body}</PulseCaptionsGate>}
    </>
  );
});

export const PulseTranscriptPanel = memo(function PulseTranscriptPanel({
  recordingPhase = 'recording',
  meetingId,
  showRecordingChrome,
  expandedWindowHeight,
  planNotice,
  planNoticeReason,
  onGoToCloudSync,
  onMinimize,
}: PulseTranscriptPanelProps) {
  const atBottomRef = useRef(true);
  const suppressScrollHandlerUntilRef = useRef(0);
  const scrollRef = useRef<HTMLDivElement>(null);
  const scrollChromeRef = useRef<HTMLDivElement>(null);
  const scrollScrolledRef = useRef(false);
  const bottomRef = useRef<HTMLDivElement>(null);
  const jumpPillRef = useRef<HTMLButtonElement>(null);

  const syncScrollChrome = useCallback((scrollTop: number) => {
    const scrolled = scrollTop > 8;
    if (scrollScrolledRef.current === scrolled) return;
    scrollScrolledRef.current = scrolled;
    scrollChromeRef.current?.classList.toggle('transcript-scrolled', scrolled);
  }, []);

  const setJumpPillVisible = useCallback((visible: boolean) => {
    jumpPillRef.current?.classList.toggle('hidden', !visible);
  }, []);

  // biome-ignore lint/correctness/useExhaustiveDependencies: only re-pin on layout height changes
  useEffect(() => {
    if (!atBottomRef.current) return;
    scheduleInstantScrollToBottom(scrollRef.current, suppressScrollHandlerUntilRef);
  }, [expandedWindowHeight]);

  const listChangeFollowScheduledRef = useRef(false);
  const followListChange = useCallback(() => {
    if (!atBottomRef.current) return;
    followLiveTail(
      scrollRef.current,
      suppressScrollHandlerUntilRef,
      listChangeFollowScheduledRef,
      () => atBottomRef.current
    );
  }, []);
  const takeScrollSignals = useLiveTailScrollSignals(scrollRef, followListChange);
  const handleScroll = useCallback(() => {
    const el = scrollRef.current;
    if (!el) return;
    // Read on every event, our own scrolls included, so a list change is
    // charged to the scroll event that follows it and to no later one.
    const signals = takeScrollSignals();
    // Our own scroll is ignored for a moment after we make it; a reader's
    // scroll in that moment is not.
    if (!signals.readerActive && Date.now() < suppressScrollHandlerUntilRef.current) return;
    syncScrollChrome(el.scrollTop);
    const verdict = judgeLiveTailScroll(atBottomRef.current, {
      distancePx: distanceFromBottom(el),
      ...signals,
    });
    if (verdict.pinned !== atBottomRef.current) {
      atBottomRef.current = verdict.pinned;
      setJumpPillVisible(!verdict.pinned);
    }
    if (verdict.repin) scheduleInstantScrollToBottom(el, suppressScrollHandlerUntilRef);
  }, [syncScrollChrome, setJumpPillVisible, takeScrollSignals]);

  const scrollToBottom = useCallback(() => {
    suppressScrollHandlerUntilRef.current = Date.now() + SMOOTH_JUMP_SUPPRESS_MS;
    atBottomRef.current = true;
    setJumpPillVisible(false);
    bottomRef.current?.scrollIntoView({ behavior: 'smooth', block: 'end' });
  }, [setJumpPillVisible]);

  const handleWheel = useCallback(
    (e: WheelEvent<HTMLDivElement>) => {
      if (Date.now() < suppressScrollHandlerUntilRef.current) return;
      if (Math.abs(e.deltaY) < Math.abs(e.deltaX)) return;
      if (e.deltaY >= 0) return;
      const el = scrollRef.current;
      if (!el) return;
      if (distanceFromBottom(el) > 24) {
        atBottomRef.current = false;
        setJumpPillVisible(true);
      }
    },
    [setJumpPillVisible]
  );

  return (
    <CaptionPhase.Provider value={recordingPhase}>
      <div
        className="flex min-h-0 flex-1 flex-col overflow-hidden border-t"
        style={{
          borderColor: 'var(--lumen-glass-border)',
          background: 'var(--lumen-glass-fill)',
        }}
      >
        <PulseTranscriptHeader
          showRecordingChrome={showRecordingChrome}
          blocked={Boolean(planNotice)}
          {...(onMinimize ? { onMinimize } : {})}
        />

        <div ref={scrollChromeRef} className="relative flex-1 overflow-hidden">
          <div
            className="transcript-scroll-shadow-top pointer-events-none absolute inset-x-0 top-0 z-10 h-8"
            aria-hidden="true"
          />
          <div
            ref={scrollRef}
            onScroll={handleScroll}
            onWheel={handleWheel}
            className="pulse-live-captions lumen-live-transcript-scroll h-full space-y-0.5 overflow-y-auto px-3 py-2 pb-14"
          >
            {planNotice ? (
              <PulseCaptionsWithOptionalNotice
                meetingId={meetingId}
                planNotice={planNotice}
                planNoticeReason={planNoticeReason ?? null}
                {...(onGoToCloudSync ? { onGoToCloudSync } : {})}
                scrollRef={scrollRef}
                atBottomRef={atBottomRef}
                suppressScrollHandlerUntilRef={suppressScrollHandlerUntilRef}
              />
            ) : (
              <PulseCaptionsGate meetingId={meetingId}>
                <PulseCaptionsBody
                  meetingId={meetingId}
                  scrollRef={scrollRef}
                  atBottomRef={atBottomRef}
                  suppressScrollHandlerUntilRef={suppressScrollHandlerUntilRef}
                />
              </PulseCaptionsGate>
            )}
            <div ref={bottomRef} className="lumen-live-transcript-anchor" aria-hidden="true" />
          </div>

          <button
            ref={jumpPillRef}
            type="button"
            onClick={scrollToBottom}
            className="absolute bottom-3 left-1/2 hidden flex -translate-x-1/2 items-center justify-center gap-1.5 rounded-full px-3 py-1.5 text-[11px] font-medium shadow-lg transition-all hover:scale-105 active:scale-95"
            style={{
              background: 'var(--lumen-glass-fill-strong)',
              border: '1px solid var(--lumen-glass-border-strong)',
              color: 'var(--lumen-text-secondary)',
              backdropFilter: 'blur(12px)',
              WebkitBackdropFilter: 'blur(12px)',
            }}
          >
            <svg
              className="h-3 w-3 shrink-0"
              viewBox="0 0 20 20"
              fill="currentColor"
              aria-hidden="true"
            >
              <path
                fillRule="evenodd"
                d="M10 3a.75.75 0 0 1 .75.75v10.638l3.96-4.158a.75.75 0 1 1 1.08 1.04l-5.25 5.5a.75.75 0 0 1-1.08 0l-5.25-5.5a.75.75 0 1 1 1.08-1.04l3.96 4.158V3.75A.75.75 0 0 1 10 3Z"
                clipRule="evenodd"
              />
            </svg>
            Jump to bottom
          </button>
        </div>
      </div>
    </CaptionPhase.Provider>
  );
});

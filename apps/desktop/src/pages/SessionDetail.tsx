import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { memo, useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from 'react';
import { useLocation, useNavigate, useParams, useSearchParams } from 'react-router-dom';
import { AddSelectionToVocabulary } from '../components/AddSelectionToVocabulary.js';
import { AiConnectionSummary } from '../components/AiConnectionSummary.js';
import {
  ConversationAnalyticsPanel,
  conversationInsightSpeakerName,
} from '../components/ConversationAnalyticsPanel.js';
import { ErrorNotice } from '../components/ErrorNotice.js';
import { ExportMenu } from '../components/ExportMenu.js';
import { LanguageChip } from '../components/LanguageChip.js';
import { LiveCaptionsQuotaBanner } from '../components/LiveCaptionsQuotaBanner.js';
import { LiveTranscript } from '../components/LiveTranscript.js';
import { MeetingOrganisation } from '../components/MeetingOrganisation.js';
import { ParticipantAvatars } from '../components/ParticipantAvatars.js';
import { SessionAssistant } from '../components/SessionAssistant.js';
import { SessionRecapTab } from '../components/SessionRecapTab.js';
import { SpeakerManagementPanel } from '../components/SpeakerManagementPanel.js';
import { SyncConflictsBanner } from '../components/SyncConflictsBanner.js';
import { useCloudEntitlements } from '../hooks/useCloudEntitlements.js';
import { useHtmlMediaClock } from '../hooks/useHtmlMediaClock.js';
import { type NoteRow, useMargins } from '../hooks/useMargins.js';
import { useRecording, useRecordingStable } from '../hooks/useRecording.js';
import { type SessionRow, formatSessionDate, useSession } from '../hooks/useSessions.js';
import { useSpeakers } from '../hooks/useSpeakers.js';
import { useStickySpeakerNumbering } from '../hooks/useStickySpeakerNumbering.js';
import { useSyncStatus } from '../hooks/useSyncStatus.js';
import { useTranscript, useTranscriptFinals } from '../hooks/useTranscript.js';
import { actionErrorMessage } from '../lib/actionErrorMessage.js';
import { deriveConversationAnalytics } from '../lib/conversationAnalyticsAdapter.js';
import { displayDeviceLabel, formatDevicePlatform } from '../lib/deviceDisplay.js';
import { exportClipForRange, exportFullAudio } from '../lib/exportClip.js';
import { invokeWithFeedback } from '../lib/invokeWithFeedback.js';
import { fallbackMeetingTitle } from '../lib/meetingTitle.js';
import { resolveNoteAnchorMs } from '../lib/noteAnchor.js';
import {
  type MeetingPlaybackPathResponse,
  isWindowsPlaybackPlatform,
  mediaElementErrorMessage,
  playHtmlAudio,
  playbackFailureFromResponse,
  resolvePlaybackSrc,
  resolvePlaybackSrcBlob,
  revokePlaybackSrc,
} from '../lib/playbackPath.js';
import {
  PLAYBACK_RATES,
  audioSettings,
  readMuted,
  readRate,
  readVolume,
  writeMuted,
  writeRate,
  writeVolume,
} from '../lib/playbackPreferences.js';
import { buildChapterMarkers } from '../lib/playbackTranscriptHighlight.js';
import {
  type SessionDetailLocationState,
  locationStateWithoutRecapJump,
  readRecapJumpMsFromLocationState,
} from '../lib/recapJumpNavigation.js';
import {
  type RecordingPhase,
  recordingPhaseHint,
  recordingPhaseLabel,
} from '../lib/recordingPresentation.js';
import { clampSeekSeconds } from '../lib/seekClamp.js';
import { formatRecordingClock } from '../lib/sessionFormat.js';
import { boundedMeetingTitleInput } from '../lib/sessionNameCollation.js';
import { speakerNumberingOrder } from '../lib/speakerDisplay.js';
import { type Sentence, groupIntoSentences, speakerColor } from '../lib/transcript.js';
import { editTranscriptLineText } from '../lib/transcriptTextEdit.js';
import { userMessageForQuotaReason } from '../lib/userFacingError.js';

type Tab = 'summary' | 'transcript' | 'notes' | 'audioPlayback' | 'videoPlayback';
/** Decrypted WAV paths from Rust (`get_meeting_playback_path` / `playback-ready`). */
const playbackOsPathCache = new Map<string, string>();

const TAB_DEFINITIONS: ReadonlyArray<{ id: Tab; label: string }> = [
  { id: 'summary', label: 'Recap' },
  { id: 'transcript', label: 'Transcript' },
  { id: 'notes', label: 'Notes' },
  { id: 'audioPlayback', label: 'Audio Playback' },
  { id: 'videoPlayback', label: 'Video Playback' },
];

/**
/** One labelled cell in the session overview bar — a tiny eyebrow over its
 *  value, all values baseline-aligned to a shared height. */
/**
 * Live elapsed timer, isolated so only THIS node re-renders at the ~10 Hz
 * `elapsedMs` heartbeat cadence — not the whole SessionDetail page (see the
 * perf note on the page component). Mounted only while `isLive`.
 */
const LiveElapsed = memo(function LiveElapsed({
  meetingId,
  phase,
}: { meetingId: string; phase: RecordingPhase }) {
  const { elapsedMs, meetingId: activeId } = useRecording();
  const last = useRef<{ id: string; ms: number } | null>(null);
  if (activeId === meetingId && (phase === 'recording' || phase === 'paused')) {
    last.current = { id: meetingId, ms: elapsedMs };
  }
  return (
    <span className="lumen-tabular-nums" style={{ color: 'var(--lumen-status-live-text)' }}>
      {formatRecordingClock(last.current?.id === meetingId ? last.current.ms : null)}
    </span>
  );
});

/**
 * One fact about the meeting on the compact facts line (LUM-0302). The label is
 * read to assistive technology and shown as a tooltip; the value speaks for
 * itself on screen, so the facts take one line instead of a labelled strip.
 */
function OverviewStat({ label, children }: { label: string; children: React.ReactNode }) {
  return (
    <span className="inline-flex items-center gap-1.5" title={label}>
      <span className="sr-only">{label}: </span>
      {children}
    </span>
  );
}

/**
 * Memoised tab strip — re-renders only when `activeTab` or `setTab` changes.
 *
 * `SessionDetail` re-renders at ~10 Hz during live recording (the Rust
 * heartbeat drives `useRecording().elapsedMs` and we read it on the page).
 * Without this memo, the tab buttons reconcile on every heartbeat, which
 * on Windows WebView2 produces a subtle gray flicker as the dynamic
 * inline `style` props are re-applied every frame. We additionally drive
 * the visual state from a `data-active` attribute + `.lumen-tab-pill`
 * CSS rule (see `index.css`) instead of inline `style={{ ... }}`, so
 * WebView2 only repaints when the attribute toggles rather than on every
 * ancestor reconcile.
 */
const SessionDetailTabs = memo(function SessionDetailTabs({
  activeTab,
  onSelect,
}: {
  activeTab: Tab;
  onSelect: (tab: Tab) => void;
}) {
  return (
    <div
      className="flex gap-1 rounded-xl p-1 glass w-fit"
      role="tablist"
      aria-label="Session views"
    >
      {TAB_DEFINITIONS.map((tab) => (
        <button
          key={tab.id}
          type="button"
          role="tab"
          aria-selected={activeTab === tab.id}
          data-active={activeTab === tab.id ? 'true' : 'false'}
          onClick={() => onSelect(tab.id)}
          className="lumen-tab-pill"
        >
          {tab.label}
        </button>
      ))}
    </div>
  );
});

export function SessionDetail() {
  const { id } = useParams<{ id: string }>();
  const navigate = useNavigate();
  const location = useLocation();
  const sessionSeed = useMemo((): SessionRow | undefined => {
    const st = location.state as SessionDetailLocationState | null | undefined;
    const s = st?.session;
    return s?.id === id ? s : undefined;
  }, [location.state, id]);
  const { session, loading, loadError, reload, recordingPhase, finalizationError } = useSession(
    id,
    sessionSeed ? { seed: sessionSeed } : undefined
  );
  const syncSummary = useSyncStatus();
  const cloudLastSyncedAtUnixMs = syncSummary?.lastSyncedAtUnixMs ?? null;

  const path = location.pathname;
  const activeTab: Tab = path.endsWith('/video-playback')
    ? 'videoPlayback'
    : path.endsWith('/playback')
      ? 'audioPlayback'
      : path.endsWith('/echo')
        ? 'transcript'
        : path.endsWith('/margins')
          ? 'notes'
          : 'summary';

  // Stable callback so `SessionDetailTabs` memo holds across the 10 Hz
  // heartbeat re-renders of the parent.
  const setTab = useCallback(
    (tab: Tab) => {
      const base = `/sessions/${id}`;
      if (tab === 'summary') navigate(base);
      else if (tab === 'audioPlayback') navigate(`${base}/playback`);
      else if (tab === 'videoPlayback') navigate(`${base}/video-playback`);
      else if (tab === 'transcript') navigate(`${base}/echo`);
      else navigate(`${base}/margins`);
    },
    [id, navigate]
  );

  const isLive =
    recordingPhase === 'recording' ||
    recordingPhase === 'paused' ||
    recordingPhase === 'finalizing';

  // Recap (Summary) is the default tab during live capture, so the Echo tab —
  // and the only `LiveTranscript` subscriber on this page — is usually
  // unmounted. Hold a lightweight finals subscription open at the page level
  // while recording so the shared transcript store never goes idle (which would
  // detach its Tauri event listeners and freeze the transcript when the user
  // opens the Transcript tab). Finals-only: no partial re-renders.
  useTranscriptFinals(isLive ? (id ?? null) : null, { isActive: isLive });

  // `get_meeting_playback_path` decrypts to a new temp file each call; drop cached URLs whenever
  // a recording finishes or this session transitions out of live so playback never pins stale paths.
  useEffect(() => {
    let cancelled = false;
    let unlisten: (() => void) | null = null;
    listen<string>('recording-stopped', ({ payload }) => {
      playbackOsPathCache.delete(payload);
    }).then((fn) => {
      if (cancelled) fn();
      else unlisten = fn;
    });
    return () => {
      cancelled = true;
      unlisten?.();
    };
  }, []);

  const sessionIdForLiveRef = useRef<string | null>(null);
  const wasLiveForSessionRef = useRef(false);
  useEffect(() => {
    if (!id) return;
    if (sessionIdForLiveRef.current !== id) {
      sessionIdForLiveRef.current = id;
      wasLiveForSessionRef.current = isLive;
      return;
    }
    if (wasLiveForSessionRef.current && !isLive) playbackOsPathCache.delete(id);
    wasLiveForSessionRef.current = isLive;
  }, [id, isLive]);
  const [recapMountedForId, setRecapMountedForId] = useState<string | null>(null);
  const [showDeleteConfirm, setShowDeleteConfirm] = useState(false);
  const [isDeleting, setIsDeleting] = useState(false);
  const [renaming, setRenaming] = useState(false);
  const [renameValue, setRenameValue] = useState('');
  const [showAssistant, setShowAssistant] = useState(false);
  const [assistantAnimOut, setAssistantAnimOut] = useState(false);
  const assistantTimerRef = useRef<ReturnType<typeof setTimeout> | null>(null);
  const displayTitle = session?.title ?? fallbackMeetingTitle(session?.id ?? id ?? 'unknown');
  const inTrash = Boolean(session?.deletedAt);

  const closeAssistant = useCallback(() => {
    if (assistantTimerRef.current) clearTimeout(assistantTimerRef.current);
    setAssistantAnimOut(true);
    assistantTimerRef.current = setTimeout(() => {
      setShowAssistant(false);
      setAssistantAnimOut(false);
    }, 200);
  }, []);

  const openAssistant = useCallback(() => {
    if (assistantTimerRef.current) clearTimeout(assistantTimerRef.current);
    setAssistantAnimOut(false);
    setShowAssistant(true);
  }, []);

  const handleRestoreSession = useCallback(async () => {
    if (!id || isLive) return;
    const r = await invokeWithFeedback<void>('restore_meeting', { id });
    if (!r.ok) return;
    await reload();
    navigate('/sessions');
  }, [id, isLive, navigate, reload]);

  const handleDeleteSession = useCallback(async () => {
    if (!id || isDeleting || isLive) return;
    setIsDeleting(true);
    try {
      if (session?.deletedAt) {
        const r = await invokeWithFeedback<void>('permanently_delete_meeting', { id });
        if (r.ok) navigate('/trash');
      } else {
        const r = await invokeWithFeedback<void>('delete_meeting', { id });
        if (r.ok) navigate('/sessions');
      }
    } finally {
      setIsDeleting(false);
      setShowDeleteConfirm(false);
    }
  }, [id, isDeleting, isLive, navigate, session?.deletedAt]);

  useEffect(() => {
    if (!id) return;
    if (isLive) return;
    if (playbackOsPathCache.has(id)) return;
    let cancelled = false;
    let idleHandle: number | null = null;
    let timerHandle: ReturnType<typeof setTimeout> | null = null;

    const prefetch = () => {
      if (cancelled || playbackOsPathCache.has(id)) return;
      invoke<MeetingPlaybackPathResponse>('get_meeting_playback_path', {
        meeting_id: id,
        meetingId: id,
      })
        .then((result) => {
          if (cancelled) return;
          if (result.path) playbackOsPathCache.set(id, result.path);
        })
        .catch(() => {});
    };

    // Defer prefetch so opening a session stays instant. On the Summary tab, wait longer so
    // `get_summary` / first paint are not competing with an extra backend read the user may
    // never need (audio only loads from this path when they open Audio Playback).
    const delayMs = activeTab === 'summary' ? 5500 : activeTab === 'audioPlayback' ? 80 : 320;

    timerHandle = setTimeout(() => {
      if ('requestIdleCallback' in window) {
        idleHandle = window.requestIdleCallback(prefetch, {
          timeout: activeTab === 'audioPlayback' ? 900 : 2000,
        });
      } else {
        prefetch();
      }
    }, delayMs);

    return () => {
      cancelled = true;
      if (timerHandle) clearTimeout(timerHandle);
      if (idleHandle !== null && 'cancelIdleCallback' in window) {
        window.cancelIdleCallback(idleHandle);
      }
    };
  }, [id, activeTab, isLive]);

  useEffect(() => {
    if (renaming) return;
    setRenameValue(displayTitle);
  }, [displayTitle, renaming]);

  useLayoutEffect(() => {
    if (!id || activeTab !== 'summary') return;
    setRecapMountedForId((prev) => (prev === id ? prev : id));
  }, [id, activeTab]);

  const startRename = useCallback(() => {
    setRenameValue(displayTitle);
    setRenaming(true);
  }, [displayTitle]);

  const submitRename = useCallback(async () => {
    if (!id || !session) return;
    const next = renameValue.trim();
    if (!next || next === displayTitle) {
      setRenaming(false);
      return;
    }
    const r = await invokeWithFeedback<void>('rename_meeting', { id, title: next });
    setRenaming(false);
    if (r.ok) await reload();
  }, [id, session, renameValue, displayTitle, reload]);

  if (loading) {
    return (
      <div className="flex h-full items-center justify-center">
        <div className="relative h-8 w-8">
          <span className="lumen-spinner absolute inset-0 border-2" />
        </div>
      </div>
    );
  }

  if (!session && loadError) {
    return (
      <div className="mx-auto w-full max-w-xl p-8">
        <ErrorNotice
          key={loadError.reference}
          error={loadError}
          title="Could not load recording"
          onRetry={() => void reload()}
          retryLabel="Retry loading recording"
        />
      </div>
    );
  }

  if (!session) {
    return (
      <div className="flex h-full flex-col items-center justify-center gap-4">
        <p className="text-sm" style={{ color: 'var(--lumen-text-muted)' }}>
          Recording not found.
        </p>
        <button
          type="button"
          onClick={() => navigate('/sessions')}
          className="text-sm underline underline-offset-2"
          style={{ color: 'var(--lumen-text-secondary)' }}
        >
          Back to Recordings
        </button>
      </div>
    );
  }

  return (
    <div className="flex h-full min-h-0 flex-col overflow-hidden px-8 pt-5 pb-5">
      <div className="fade-up shrink-0 space-y-3">
        {loadError && (
          <ErrorNotice
            key={loadError.reference}
            error={loadError}
            title="Could not refresh recording"
            onRetry={() => void reload()}
            retryLabel="Retry loading recording"
          />
        )}
        {inTrash ? (
          <div
            className="glass mr-[min(13rem,40vw)] flex flex-wrap items-center justify-between gap-3 rounded-xl border px-4 py-3"
            style={{
              borderColor: 'var(--lumen-status-warn-border)',
              background: 'var(--lumen-status-warn-bg)',
            }}
          >
            <p className="text-sm leading-snug" style={{ color: 'var(--lumen-text-secondary)' }}>
              This session is in Trash. Sessions are removed permanently after 30 days unless you
              restore them.
            </p>
            <button
              type="button"
              onClick={() => void handleRestoreSession()}
              className="lumen-interactive-hover shrink-0 rounded-lg px-4 py-2 text-xs font-medium"
              style={{
                color: 'var(--lumen-text-primary)',
                backgroundColor: 'var(--lumen-hover-surface)',
                border: '1px solid var(--lumen-glass-border)',
              }}
            >
              Restore to Sessions
            </button>
          </div>
        ) : null}

        {/* Header — back, title and actions on one row, the meeting's facts and
            filing on the next (LUM-0302): the stacked back link, labelled
            facts strip and separate filing row used to take most of a small
            window before any tab content showed. */}
        <div className="space-y-2">
          {/* Right padding keeps a long title clear of the sync status pill
              pinned in the frame's top-right corner (CloudSyncActivityIndicator). */}
          <div className="flex items-center gap-2 pr-[min(13rem,40vw)]">
            <button
              type="button"
              onClick={() => navigate(inTrash ? '/trash' : '/sessions')}
              aria-label={inTrash ? 'Back to Trash' : 'Back to Sessions'}
              title={inTrash ? 'Back to Trash' : 'Back to Sessions'}
              className="inline-flex h-8 w-8 shrink-0 items-center justify-center rounded-lg transition-colors lumen-interactive-hover"
              style={{ color: 'var(--lumen-text-secondary)' }}
            >
              <svg
                viewBox="0 0 20 20"
                fill="currentColor"
                className="h-3.5 w-3.5"
                aria-hidden="true"
              >
                <path
                  fillRule="evenodd"
                  d="M17 10a.75.75 0 01-.75.75H5.612l4.158 3.96a.75.75 0 11-1.04 1.08l-5.5-5.25a.75.75 0 010-1.08l5.5-5.25a.75.75 0 111.04 1.08L5.612 9.25H16.25A.75.75 0 0117 10z"
                  clipRule="evenodd"
                />
              </svg>
            </button>
            {renaming ? (
              <input
                // biome-ignore lint/a11y/noAutofocus: user triggered inline rename, focus is expected
                autoFocus
                type="text"
                value={renameValue}
                onChange={(e) => setRenameValue(boundedMeetingTitleInput(e.target.value))}
                onBlur={() => void submitRename()}
                onKeyDown={(e) => {
                  if (e.key === 'Enter') void submitRename();
                  if (e.key === 'Escape') {
                    setRenaming(false);
                    setRenameValue(displayTitle);
                  }
                }}
                className="glass-input rounded-lg px-2.5 py-1 text-xl font-bold outline-none focus:glass-input-focus"
                style={{ color: 'var(--lumen-text-primary)' }}
              />
            ) : (
              <h1
                className="min-w-0 truncate text-xl font-bold"
                style={{ color: 'var(--lumen-text-primary)' }}
                title={displayTitle}
              >
                {displayTitle}
              </h1>
            )}
            {(isLive || recordingPhase === 'failed') && (
              <span
                className={`lumen-pill ${recordingPhase === 'recording' ? 'lumen-pill-live' : 'lumen-pill-warn'} gap-1.5 px-2.5 py-1 text-[11px]`}
                title={recordingPhaseHint[recordingPhase]}
              >
                {recordingPhaseLabel[recordingPhase]}
              </span>
            )}
            {!isLive && session.status === 'interrupted' && !inTrash ? (
              <span className="lumen-pill lumen-pill-warn px-2.5 py-1 text-[11px]">
                Interrupted
              </span>
            ) : null}
            <button
              type="button"
              onClick={startRename}
              title="Rename recording"
              className="inline-flex items-center gap-1.5 rounded-lg px-2 py-1.5 text-xs font-medium lumen-interactive-hover transition-colors"
              style={{ color: 'var(--lumen-text-tertiary)' }}
            >
              <svg viewBox="0 0 16 16" fill="none" className="h-3.5 w-3.5" aria-hidden="true">
                <path
                  d="M11.013 1.427a1.75 1.75 0 012.474 0l.086.086a1.75 1.75 0 010 2.474l-8.61 8.61a.75.75 0 01-.38.21l-3 .75a.75.75 0 01-.916-.915l.75-3a.75.75 0 01.21-.38l8.61-8.61z"
                  stroke="currentColor"
                  strokeWidth="1.2"
                  strokeLinecap="round"
                  strokeLinejoin="round"
                />
              </svg>
              Rename
            </button>
          </div>
          {recordingPhase === 'paused' ||
          recordingPhase === 'finalizing' ||
          recordingPhase === 'failed' ? (
            <output className="block text-xs" style={{ color: 'var(--lumen-text-secondary)' }}>
              {finalizationError || recordingPhaseHint[recordingPhase]}
            </output>
          ) : null}
          {/* The meeting's facts and its filing on one line. Filing lives in the
              header, not inside one tab, so it is reachable from every tab
              (LUM-0258); it shares the facts line so it costs no row of its
              own (LUM-0302). */}
          <div
            className="flex flex-wrap items-center gap-x-5 gap-y-2 text-xs"
            style={{ color: 'var(--lumen-text-secondary)' }}
          >
            <OverviewStat label={isLive ? 'Started' : 'Recorded'}>
              <span style={{ color: 'var(--lumen-text-secondary)' }}>
                {formatSessionDate(session.createdAt)}
              </span>
            </OverviewStat>
            {/* During live capture the persisted `durationMs` is stale/absent, so show
                the ticking elapsed timer instead of a frozen "Length". */}
            {isLive ? (
              <OverviewStat label="Elapsed">
                <LiveElapsed meetingId={id ?? ''} phase={recordingPhase} />
              </OverviewStat>
            ) : session.durationMs != null ? (
              <OverviewStat label="Length">
                <span
                  className="lumen-tabular-nums"
                  style={{ color: 'var(--lumen-text-secondary)' }}
                >
                  {formatRecordingClock(session.durationMs)}
                </span>
              </OverviewStat>
            ) : null}
            {/* Per-meeting spoken language (LUM-0054). Hidden for legacy meetings that
                predate language tracking (declaredLanguage absent). */}
            {session.declaredLanguage ? (
              <OverviewStat label="Language">
                <LanguageChip
                  selected={session.declaredLanguage}
                  detected={session.detectedLanguage ?? null}
                />
              </OverviewStat>
            ) : null}
            {!isLive ? (
              <OverviewStat label="Speakers">
                <ParticipantAvatars meetingId={id ?? null} />
              </OverviewStat>
            ) : null}
            <div className="ml-auto flex flex-wrap items-center gap-3">
              {id && !inTrash && <MeetingOrganisation meetingId={id} />}
              {!isLive && (
                <button
                  type="button"
                  onClick={() => setShowDeleteConfirm(true)}
                  aria-label={inTrash ? 'Delete permanently' : 'Move to Trash'}
                  title={inTrash ? 'Delete permanently' : 'Move to Trash'}
                  className="lumen-danger-hover inline-flex h-7 w-7 items-center justify-center rounded-lg"
                  style={{ color: 'var(--lumen-text-tertiary)' }}
                >
                  <svg
                    viewBox="0 0 16 16"
                    fill="currentColor"
                    className="h-3.5 w-3.5"
                    aria-hidden="true"
                  >
                    <path d="M6.5 1.75a.25.25 0 01.25-.25h2.5a.25.25 0 01.25.25V3h-3V1.75zm4.5 0V3h2.25a.75.75 0 010 1.5H2.75a.75.75 0 010-1.5H5V1.75C5 .784 5.784 0 6.75 0h2.5C10.216 0 11 .784 11 1.75zM4.496 6.675a.75.75 0 10-1.492.15l.66 6.6A1.75 1.75 0 005.41 15h5.178a1.75 1.75 0 001.746-1.577l.66-6.6a.75.75 0 00-1.492-.149l-.66 6.6a.25.25 0 01-.249.226H5.41a.25.25 0 01-.249-.226l-.66-6.6z" />
                  </svg>
                </button>
              )}
            </div>
          </div>
        </div>

        {/* Sync conflicts (Phase 6c) — hidden when nothing's pending. */}
        <SyncConflictsBanner meetingId={id ?? null} meetingTitle={displayTitle} />

        {/* Tabs + toolbar */}
        <div className="flex items-center justify-between gap-2 flex-wrap">
          <SessionDetailTabs activeTab={activeTab} onSelect={setTab} />
          <div className="flex items-center gap-2 flex-shrink-0">
            {id && !inTrash && <ExportMenu meetingId={id} sessionTitle={displayTitle} />}
            {id && !inTrash && (
              <button
                type="button"
                title="Open AI Assistant"
                aria-pressed={showAssistant}
                onClick={() => (showAssistant ? closeAssistant() : openAssistant())}
                className="lumen-interactive-hover inline-flex min-h-11 items-center gap-1.5 rounded-xl px-3 text-xs font-medium transition-colors"
                style={{
                  color: showAssistant ? 'var(--lumen-accent-from)' : 'var(--lumen-text-secondary)',
                  border: showAssistant
                    ? '1px solid var(--lumen-accent-from)'
                    : '1px solid var(--lumen-glass-border)',
                  backgroundColor: showAssistant ? 'var(--lumen-status-info-bg)' : 'transparent',
                }}
              >
                <svg
                  width="13"
                  height="13"
                  viewBox="0 0 13 13"
                  fill="none"
                  stroke="currentColor"
                  strokeWidth="1.6"
                  strokeLinecap="round"
                  strokeLinejoin="round"
                  aria-hidden="true"
                >
                  <path d="M2 9.5C2 10.3 2.7 11 3.5 11H10L12 13V3.5C12 2.7 11.3 2 10.5 2h-7C2.7 2 2 2.7 2 3.5V9.5z" />
                  <circle cx="5.5" cy="6.5" r="0.6" fill="currentColor" stroke="none" />
                  <circle cx="7.5" cy="6.5" r="0.6" fill="currentColor" stroke="none" />
                  <circle cx="9.5" cy="6.5" r="0.6" fill="currentColor" stroke="none" />
                </svg>
                AI Assistant
              </button>
            )}
          </div>
        </div>
      </div>

      <div className="mt-3 flex min-h-0 flex-1 gap-4 overflow-hidden">
        {/* Main tab content */}
        <div className="flex min-h-0 flex-1 flex-col overflow-hidden">
          {/* Tab content — recap stays mounted (hidden off-tab) so summary pipeline UI survives tab switches */}
          {id && (
            <div
              className={
                activeTab === 'summary' ? 'flex min-h-0 flex-1 flex-col overflow-y-auto' : 'hidden'
              }
              aria-hidden={activeTab !== 'summary'}
            >
              {/* Recap reads as a document — a generous reading column (LUM-0092:
                  widened from 3xl→5xl so it uses the horizontal space instead of
                  looking shrunk/padded to the middle) with a margin so body text
                  still isn't full-bleed edge-to-edge. */}
              <div className="mx-auto w-full max-w-5xl">
                {recapMountedForId === id ? (
                  <SessionRecapTab
                    key={id}
                    meetingId={id}
                    isLive={isLive}
                    onReloadSession={reload}
                  />
                ) : (
                  <div
                    className="glass rounded-2xl p-4 text-sm"
                    style={{ color: 'var(--lumen-text-muted)' }}
                  >
                    Preparing recap…
                  </div>
                )}
              </div>
            </div>
          )}
          {activeTab === 'transcript' && (
            <div className="flex min-h-0 flex-1 flex-col overflow-hidden">
              <EchoTab
                recordingPhase={recordingPhase}
                meetingId={id ?? null}
                isLive={isLive}
                sessionTitle={displayTitle}
                cloudLastSyncedAtUnixMs={cloudLastSyncedAtUnixMs ?? null}
                onSeek={(ms) => navigate(`/sessions/${id}/playback?t=${Math.floor(ms)}`)}
              />
            </div>
          )}
          {activeTab === 'notes' && (
            <div className="flex min-h-0 flex-1 flex-col overflow-y-auto">
              {/* Notes are a document too — same reading-column constraint. */}
              <div className="mx-auto w-full max-w-5xl">
                <MarginsTab
                  meetingId={id ?? null}
                  isCapturing={recordingPhase === 'recording' || recordingPhase === 'paused'}
                />
              </div>
            </div>
          )}
          {activeTab === 'audioPlayback' && (
            <div className="flex min-h-0 flex-1 flex-col overflow-hidden">
              <PlaybackTab
                recordingPhase={recordingPhase}
                meetingId={id ?? null}
                sessionTitle={displayTitle}
                isLive={isLive}
                cloudLastSyncedAtUnixMs={cloudLastSyncedAtUnixMs ?? null}
              />
            </div>
          )}
          {activeTab === 'videoPlayback' && (
            <div className="flex min-h-0 flex-1 flex-col overflow-y-auto">
              <VideoPlaybackTab />
            </div>
          )}
        </div>
        {/* end main tab content */}
        {(showAssistant || assistantAnimOut) && id ? (
          <aside
            aria-label="AI assistant"
            // A rail, not a takeover (LUM-0254). The whole complaint was that
            // asking a question hid the thing you were asking about, and a
            // centred modal would hide it just as thoroughly. Fixed width so
            // the transcript keeps the rest; below 640px there is no room for
            // two columns, so it becomes the overlay it always was there.
            className={`min-h-0 w-[380px] shrink-0 overflow-hidden rounded-2xl border max-[640px]:fixed max-[640px]:inset-2 max-[640px]:z-[200] max-[640px]:w-auto ${assistantAnimOut ? 'lumen-assistant-exit' : 'lumen-assistant-enter'}`}
            style={{
              background: 'var(--lumen-bg-deep)',
              borderColor: 'var(--lumen-glass-border)',
            }}
          >
            <SessionAssistant
              connectionControls={<AiConnectionSummary />}
              meetingId={id}
              isLive={isLive}
              captureDurationMs={session?.durationMs ?? null}
              onClose={closeAssistant}
              onJumpToTranscript={(startMs) => {
                const t = Math.max(0, Math.floor(startMs));
                const previousState =
                  location.state != null && typeof location.state === 'object'
                    ? { ...(location.state as Record<string, unknown>) }
                    : {};
                closeAssistant();
                navigate(`/sessions/${id}/echo?t=${t}`, {
                  state: { ...previousState, recapJumpMs: t },
                });
              }}
            />
          </aside>
        ) : null}
      </div>
      {showDeleteConfirm && (
        <dialog
          open
          className="fixed inset-0 z-[999] m-0 flex h-full w-full items-center justify-center px-4"
          style={{ background: 'var(--lumen-modal-scrim)' }}
          onClick={(e) => {
            if (e.target === e.currentTarget && !isDeleting) setShowDeleteConfirm(false);
          }}
          onKeyDown={(e) => {
            if (e.key === 'Escape' && !isDeleting) setShowDeleteConfirm(false);
          }}
          aria-label={inTrash ? 'Delete permanently confirmation' : 'Move to Trash confirmation'}
        >
          <div className="lumen-modal-panel max-w-md space-y-3 rounded-2xl">
            <h3>{inTrash ? 'Delete permanently?' : 'Move to Trash?'}</h3>
            <p style={{ color: 'var(--lumen-text-muted)' }}>
              {inTrash
                ? 'This permanently removes the recording, transcript, notes, and recap. This cannot be undone.'
                : 'The recording moves to Trash. You can restore it within 30 days; after that it is removed automatically.'}
            </p>
            <div className="flex justify-end gap-2">
              <button
                type="button"
                onClick={() => setShowDeleteConfirm(false)}
                disabled={isDeleting}
                className="lumen-interactive-hover rounded-lg px-3 py-1.5 text-xs font-medium disabled:opacity-50 disabled:cursor-not-allowed"
                style={{ color: 'var(--lumen-text-secondary)' }}
              >
                Cancel
              </button>
              <button
                type="button"
                onClick={() => void handleDeleteSession()}
                disabled={isDeleting}
                className="lumen-btn-danger rounded-lg px-3 py-1.5 text-xs font-medium"
              >
                {isDeleting ? 'Working…' : inTrash ? 'Delete forever' : 'Move to Trash'}
              </button>
            </div>
          </div>
        </dialog>
      )}
    </div>
  );
}

function EchoTab({
  recordingPhase,
  meetingId,
  isLive,
  sessionTitle,
  cloudLastSyncedAtUnixMs,
  onSeek,
}: {
  meetingId: string | null;
  isLive: boolean;
  recordingPhase: RecordingPhase;
  sessionTitle: string;
  cloudLastSyncedAtUnixMs?: number | null;
  onSeek: (ms: number) => void;
}) {
  const [searchParams] = useSearchParams();
  const location = useLocation();
  const navigate = useNavigate();
  // LUM-0120: per-row clip export — stable identity so memoized transcript
  // rows don't re-render; the row passes its own sentence back.
  const handleExportClip = useCallback(
    (sentence: Sentence) => {
      if (!meetingId) return;
      void exportClipForRange(meetingId, sessionTitle, sentence.startMs, sentence.endMs);
    },
    [meetingId, sessionTitle]
  );
  // LUM-0251/owner report: correct a mis-transcribed line's text in place.
  // Throws on backend refusal so the row's own inline editor stays open with
  // its error shown — `invokeWithFeedback` has already surfaced the reason
  // (e.g. "still recording") in the global error dialog.
  const handleEditText = useCallback(
    async (sentence: Sentence, nextText: string) => {
      if (!meetingId) return;
      const ok = await editTranscriptLineText(
        meetingId,
        sentence.startMs,
        sentence.endMs,
        nextText
      );
      if (!ok) throw new Error('Could not save transcript edit.');
    },
    [meetingId]
  );
  const anchorParam = searchParams.get('t');
  const transcriptAnchorMs = useMemo(() => {
    const fromState = readRecapJumpMsFromLocationState(location.state);
    if (fromState != null) return fromState;
    if (anchorParam != null && anchorParam !== '') {
      const n = Number(anchorParam);
      if (Number.isFinite(n) && n >= 0) return Math.floor(n);
    }
    return null;
  }, [location.state, anchorParam]);

  const transcriptJumpAnchorPending =
    anchorParam != null && anchorParam !== '' && transcriptAnchorMs == null;

  useEffect(() => {
    if (readRecapJumpMsFromLocationState(location.state) == null) return;
    const preserved = locationStateWithoutRecapJump(location.state);
    navigate(
      { pathname: location.pathname, search: location.search, hash: location.hash },
      { replace: true, state: preserved }
    );
  }, [location.pathname, location.search, location.hash, location.state, navigate]);

  const { speakers, speakerMap } = useSpeakers(meetingId);
  const { liveCaptionsWarning } = useRecordingStable();
  const { entitlement } = useCloudEntitlements();

  const liveQuotaNotice = useMemo(() => {
    if (!isLive) return null;
    if (liveCaptionsWarning) return liveCaptionsWarning;
    if (entitlement && entitlement.minutesRemaining <= 0) {
      return userMessageForQuotaReason('minutes_exhausted');
    }
    return null;
  }, [isLive, liveCaptionsWarning, entitlement]);

  // Conversation analytics (LUM-0052) — reuses the per-meeting shared transcript
  // store (no new subscription), shown only in review (not live, where turns churn).
  const { finalSegments } = useTranscript(meetingId, { isActive: isLive });
  // Sticky, so the post-meeting transcript keeps the numbering and colours the
  // live one established rather than re-deriving them from a resorted roster.
  const speakerOrder = useStickySpeakerNumbering(
    meetingId,
    useMemo(() => speakerNumberingOrder(speakers), [speakers])
  );
  const terminalVisibleSpeakerIds = useMemo(
    () => new Set(speakers.map((speaker) => speaker.id)),
    [speakers]
  );
  const analytics = useMemo(
    () => deriveConversationAnalytics(finalSegments, terminalVisibleSpeakerIds),
    [finalSegments, terminalVisibleSpeakerIds]
  );

  // The speakers, the insights and the line count share the transcript's own header row
  // (LUM-0302): three stacked rows left a 960×640 window two transcript lines. Compact on the
  // reading surface (LUM-0092): the full instructional hint and the "needs a name" repair block
  // belong in Speaker Studio; here one fixed-height nameable speaker rail stays put while
  // recognition changes, so the transcript never shifts during live capture.
  const toolbar =
    meetingId && (isLive || speakers.length > 0) ? (
      <div className="flex min-w-0 flex-1 items-center gap-2">
        <div className="min-w-0 flex-1">
          <SpeakerManagementPanel
            meetingId={meetingId}
            speakers={speakers}
            compact
            {...(!isLive ? { segments: finalSegments } : {})}
          />
        </div>
        {!isLive ? (
          <ConversationAnalyticsPanel
            analytics={analytics}
            nameFor={(sid) => conversationInsightSpeakerName(sid, speakerMap, speakerOrder)}
            colorFor={(sid) =>
              speakerColor(sid, speakerOrder).lineStyle.color ?? 'var(--lumen-text-tertiary)'
            }
          />
        ) : null}
      </div>
    ) : null;

  return (
    <div className="flex min-h-0 flex-1 flex-col gap-2 overflow-hidden">
      {liveQuotaNotice ? (
        <div className="shrink-0 px-1">
          <LiveCaptionsQuotaBanner message={liveQuotaNotice} />
        </div>
      ) : null}
      <section
        className="flex min-h-0 flex-1 flex-col overflow-hidden lumen-mount-rise"
        aria-label="Transcript content"
      >
        <LiveTranscript
          key={meetingId ?? 'echo-transcript'}
          meetingId={meetingId}
          onSeek={onSeek}
          {...(!isLive && meetingId ? { onExportClip: handleExportClip } : {})}
          {...(!isLive && meetingId ? { onEditText: handleEditText } : {})}
          activeMs={transcriptAnchorMs}
          transcriptJumpAnchorPending={transcriptJumpAnchorPending}
          isFollowingLiveRecording={isLive}
          recordingPhase={recordingPhase}
          layout="column-fill"
          isActive={isLive}
          cloudLastSyncedAtUnixMs={cloudLastSyncedAtUnixMs ?? null}
          enableLineSpeakerCorrection
          compactChrome
          toolbar={toolbar}
        />
      </section>
    </div>
  );
}

type DecryptStage = 'reading' | 'decrypting' | 'writing';

const DECRYPT_STAGE_LABEL: Record<DecryptStage, string> = {
  reading: 'Reading encrypted audio…',
  decrypting: 'Decrypting…',
  writing: 'Caching audio for playback…',
};

function PlaybackTab({
  recordingPhase,
  meetingId,
  sessionTitle,
  isLive,
  cloudLastSyncedAtUnixMs,
}: {
  meetingId: string | null;
  sessionTitle: string;
  isLive: boolean;
  recordingPhase: RecordingPhase;
  cloudLastSyncedAtUnixMs?: number | null;
}) {
  const location = useLocation();
  const navigate = useNavigate();
  const { finalSegments } = useTranscript(meetingId, {
    isActive: isLive,
    cloudLastSyncedAtUnixMs: cloudLastSyncedAtUnixMs ?? null,
  });
  // SessionDetail's downstream consumers (audio playback chapters, tape-clock
  // seek) read sentence start/end positions. The in-flight partial never has
  // stable timestamps anyway (Speechmatics finalises them only at commit), so
  // group finals only — the partial would just add a sub-second tail every
  // ~330 ms and trigger the whole memo chain on every partial event.
  const sentences = useMemo(() => groupIntoSentences(finalSegments), [finalSegments]);
  const [playbackOsPath, setPlaybackOsPath] = useState<string | null>(null);
  const [audioSrc, setAudioSrc] = useState<string | null>(null);
  /** WAV duration from Rust when WebView2 cannot read `HTMLMediaElement.duration`. */
  const [audioDurationFallbackMs, setAudioDurationFallbackMs] = useState(0);
  const [loading, setLoading] = useState(true);
  /** Decrypt progress for the "Preparing audio…" card. `null` while unknown. */
  const [decryptProgress, setDecryptProgress] = useState<{
    percent: number;
    stage: DecryptStage;
  } | null>(null);
  /**
   * Definitive playback-unavailable state — populated when the backend
   * tells us decryption can't be attempted (no recording file, missing
   * on disk, zero-byte, etc.) or decryption itself errored. Rendering
   * this instead of the loader is what stops the Audio Playback tab
   * from getting stuck on "Preparing audio…" after an interrupted
   * recording.
   */
  const [playbackUnavailable, setPlaybackUnavailable] = useState<{
    code: string;
    message: string;
    deviceLabel?: string;
    devicePlatform?: string;
  } | null>(null);
  const [showTranscript, setShowTranscript] = useState(true);
  /** Double-dispatch latch for the full-audio export (dialog + decrypt are async). */
  const [exportingAudio, setExportingAudio] = useState(false);
  const handleExportAudio = useCallback(() => {
    if (!meetingId || exportingAudio) return;
    setExportingAudio(true);
    void exportFullAudio(meetingId, sessionTitle).finally(() => setExportingAudio(false));
  }, [meetingId, exportingAudio, sessionTitle]);
  const [isPlaying, setIsPlaying] = useState(false);
  // LUM-0255: these describe how this person listens, not which recording is
  // playing, so they outlive the tab unmounting.
  const playbackStorage = typeof localStorage === 'undefined' ? null : localStorage;
  const [playbackRate, setPlaybackRate] = useState(() => readRate(playbackStorage));
  const [volume, setVolume] = useState(() => readVolume(playbackStorage));
  const [muted, setMuted] = useState(() => readMuted(playbackStorage));
  const playbackHotkeyScopeRef = useRef<HTMLDivElement | null>(null);
  /** Live DOM node behind the session tape — karaoke samples this directly (`useHtmlMediaClock`). */
  const [tapeAudioEl, setTapeAudioEl] = useState<HTMLAudioElement | null>(null);
  const audioRef = useRef<HTMLAudioElement | null>(null);
  const [searchParams] = useSearchParams();
  const urlAnchorSig = searchParams.get('t') ?? '';
  const urlAnchorMs = useMemo(() => {
    if (urlAnchorSig === '') return null;
    const n = Number(urlAnchorSig);
    if (!Number.isFinite(n) || n < 0) return null;
    return Math.floor(n);
  }, [urlAnchorSig]);

  const mergedPlaybackAnchorMs = useMemo(() => {
    if (!meetingId) return null;
    const fromState = readRecapJumpMsFromLocationState(location.state);
    if (fromState != null) return fromState;
    return urlAnchorMs;
  }, [meetingId, location.state, urlAnchorMs]);

  /**
   * Until `audio.seeked`, `tapeClock` can sit at 0 while `?t=` targets mid-file
   * — karaoke uses URL / navigation state as a playhead hint. Cleared after
   * seek settles so the clock drives highlights again.
   */
  const [playbackOverrideClearedBySeek, setPlaybackOverrideClearedBySeek] = useState(false);
  const playbackAnchorLatchKey = `${meetingId ?? 'none'}:${mergedPlaybackAnchorMs ?? 'na'}`;
  // biome-ignore lint/correctness/useExhaustiveDependencies: re-open seek latch when merged `?t=` anchor or meeting changes
  useLayoutEffect(() => {
    setPlaybackOverrideClearedBySeek(false);
  }, [playbackAnchorLatchKey]);

  const playbackHighlightMsOverride =
    !meetingId || playbackOverrideClearedBySeek ? null : mergedPlaybackAnchorMs;

  const livePlaybackTranscriptAnchorMs =
    isLive && !playbackOverrideClearedBySeek && mergedPlaybackAnchorMs != null
      ? mergedPlaybackAnchorMs
      : null;

  useEffect(() => {
    if (readRecapJumpMsFromLocationState(location.state) == null) return;
    const preserved = locationStateWithoutRecapJump(location.state);
    navigate(
      { pathname: location.pathname, search: location.search, hash: location.hash },
      { replace: true, state: preserved }
    );
  }, [location.pathname, location.search, location.hash, location.state, navigate]);

  const initialSeekAppliedRef = useRef<string | null>(null);
  const setTapeAudioRef = useCallback((node: HTMLAudioElement | null) => {
    audioRef.current = node;
    setTapeAudioEl(node);
  }, []);

  const transcriptDurationFallbackMs = useMemo(() => {
    if (sentences.length === 0) return 0;
    const last = sentences[sentences.length - 1];
    return last?.endMs ?? last?.startMs ?? 0;
  }, [sentences]);
  const playbackDurationFallbackMs =
    audioDurationFallbackMs > 0 ? audioDurationFallbackMs : transcriptDurationFallbackMs;

  const tapeClock = useHtmlMediaClock(tapeAudioEl, {
    durationFallbackMs: playbackDurationFallbackMs,
  });
  /** One automatic re-resolve after a decode/network error (e.g. temp path races before unique decrypt files). */
  const playbackErrorRetryRef = useRef(false);
  /** Windows: try in-memory blob URL once when asset:// fails (size-capped in Rust). */
  const playbackBlobFallbackRef = useRef(false);
  const playbackOsPathRef = useRef<string | null>(null);
  useEffect(() => {
    playbackOsPathRef.current = playbackOsPath;
    playbackBlobFallbackRef.current = false;
  }, [playbackOsPath]);

  const applyPlaybackPathResult = useCallback(
    (result: MeetingPlaybackPathResponse) => {
      if (!meetingId) return;
      const failure = playbackFailureFromResponse(result);
      if (failure) {
        playbackOsPathCache.delete(meetingId);
        setPlaybackOsPath(null);
        setLoading(false);
        setDecryptProgress(null);
        setPlaybackUnavailable({
          ...failure,
          message: safePlaybackFailureMessage(failure.code, failure.message),
        });
        return;
      }
      if (result.path) {
        playbackOsPathCache.set(meetingId, result.path);
        setPlaybackOsPath(result.path);
        setDecryptProgress(null);
        setPlaybackUnavailable(null);
        return;
      }
      // Background decrypt in flight — keep the loader until playback-ready / -failed.
      setLoading(true);
    },
    [meetingId]
  );

  // `get_meeting_playback_path` may return null on a cold open: the Rust side
  // performs the AES decrypt on a worker thread and emits `playback-ready`
  // when it completes. Subscribe once per `meetingId` so the audio appears as
  // soon as decryption finishes without blocking this effect. We also listen
  // for `playback-progress` to drive the loader's percentage ring, and for
  // `playback-failed` to render the "recording unavailable" state when
  // there is nothing to decrypt (interrupted recording, missing file,
  // zero-byte file, or decrypt error). Without the failure listener the
  // tab would sit on "Preparing audio…" forever.
  useEffect(() => {
    if (!meetingId) return;
    let cancelled = false;
    let unlistenReady: (() => void) | null = null;
    let unlistenProgress: (() => void) | null = null;
    let unlistenFailed: (() => void) | null = null;
    listen<{ meetingId: string; path: string }>('playback-ready', ({ payload }) => {
      if (cancelled || payload.meetingId !== meetingId) return;
      if (payload.path) {
        playbackOsPathCache.set(meetingId, payload.path);
        setPlaybackOsPath(payload.path);
      }
      setDecryptProgress(null);
      setPlaybackUnavailable(null);
    }).then((fn) => {
      if (cancelled) fn();
      else unlistenReady = fn;
    });
    listen<{ meetingId: string; percent: number; stage: DecryptStage }>(
      'playback-progress',
      ({ payload }) => {
        if (cancelled || payload.meetingId !== meetingId) return;
        // Defensive clamp; the Rust side already guarantees 0..=100.
        const percent = Math.max(0, Math.min(100, Math.floor(payload.percent)));
        setDecryptProgress((prev) =>
          prev && prev.percent === percent && prev.stage === payload.stage
            ? prev
            : { percent, stage: payload.stage }
        );
      }
    ).then((fn) => {
      if (cancelled) fn();
      else unlistenProgress = fn;
    });
    listen<{
      meetingId: string;
      code: string;
      message: string;
      deviceLabel?: string;
      devicePlatform?: string;
    }>('playback-failed', ({ payload }) => {
      if (cancelled || payload.meetingId !== meetingId) return;
      playbackOsPathCache.delete(meetingId);
      setPlaybackOsPath(null);
      setLoading(false);
      setDecryptProgress(null);
      setPlaybackUnavailable({
        code: payload.code ?? 'unknown',
        message: safePlaybackFailureMessage(payload.code, payload.message),
        ...(payload.deviceLabel != null ? { deviceLabel: payload.deviceLabel } : {}),
        ...(payload.devicePlatform != null ? { devicePlatform: payload.devicePlatform } : {}),
      });
    }).then((fn) => {
      if (cancelled) fn();
      else unlistenFailed = fn;
    });
    return () => {
      cancelled = true;
      unlistenReady?.();
      unlistenProgress?.();
      unlistenFailed?.();
    };
  }, [meetingId]);

  // Clear stale progress when the meeting changes or playback transitions out
  // of the "loading" state (cache hit, error, or live session).
  useEffect(() => {
    if (!loading) setDecryptProgress(null);
  }, [loading]);

  useEffect(() => {
    if (!playbackOsPath || isLive) {
      setIsPlaying(false);
      setAudioDurationFallbackMs(0);
      setAudioSrc((prev) => {
        revokePlaybackSrc(prev);
        return null;
      });
      return;
    }

    let cancelled = false;
    setIsPlaying(false);
    setLoading(true);
    void resolvePlaybackSrc(playbackOsPath)
      .then(({ src, durationMs }) => {
        if (cancelled) {
          revokePlaybackSrc(src);
          return;
        }
        setAudioDurationFallbackMs(durationMs);
        setAudioSrc((prev) => {
          revokePlaybackSrc(prev);
          return src;
        });
        setLoading(false);
        setPlaybackUnavailable(null);
      })
      .catch((err) => {
        if (cancelled) return;
        setAudioDurationFallbackMs(0);
        setAudioSrc((prev) => {
          revokePlaybackSrc(prev);
          return null;
        });
        setLoading(false);
        setPlaybackUnavailable({
          code: 'media_load_failed',
          message: actionErrorMessage(err, 'get_meeting_playback_path'),
        });
      });

    return () => {
      cancelled = true;
    };
  }, [playbackOsPath, isLive]);

  useEffect(() => {
    if (!meetingId) {
      playbackErrorRetryRef.current = false;
      setPlaybackOsPath(null);
      setIsPlaying(false);
      setLoading(false);
      setPlaybackUnavailable(null);
      return;
    }

    // While this session is still being recorded, there is no encrypted file yet — but we must
    // re-run this effect when recording ends (`isLive` → false) or playback never loads.
    if (isLive) {
      playbackErrorRetryRef.current = false;
      setPlaybackOsPath(null);
      setIsPlaying(false);
      setLoading(false);
      setPlaybackUnavailable(null);
      return;
    }

    playbackErrorRetryRef.current = false;
    setPlaybackUnavailable(null);
    const cached = playbackOsPathCache.get(meetingId);
    if (cached !== undefined) {
      setPlaybackOsPath(cached);
      return;
    }

    let cancelled = false;
    setLoading(true);
    setPlaybackOsPath(null);
    // Returns the path on cache hit (server-side cache) or null when the
    // Rust side either started a background decrypt OR determined that
    // the recording is unavailable. In either null case the Tauri event
    // listeners above (`playback-ready` / `playback-failed`) take over.
    invoke<MeetingPlaybackPathResponse>('get_meeting_playback_path', {
      meeting_id: meetingId,
      meetingId,
    })
      .then((result) => {
        if (!cancelled) applyPlaybackPathResult(result);
      })
      .catch((err) => {
        if (cancelled) return;
        setPlaybackOsPath(null);
        setLoading(false);
        setPlaybackUnavailable({
          code: 'invoke_failed',
          message: actionErrorMessage(err, 'get_meeting_playback_path'),
        });
      });
    return () => {
      cancelled = true;
    };
  }, [meetingId, isLive, applyPlaybackPathResult]);

  // If decrypt never completes (wedged worker, missed event), stop spinning forever.
  useEffect(() => {
    if (!loading || !meetingId || isLive) return;
    const timer = window.setTimeout(() => {
      setLoading((still) => {
        if (!still) return still;
        setPlaybackUnavailable(
          (prev) =>
            prev ?? {
              code: 'playback_timeout',
              message:
                'Audio preparation took too long. Try closing and reopening this session, or use Sync now in Settings.',
            }
        );
        return false;
      });
    }, 90_000);
    return () => window.clearTimeout(timer);
  }, [loading, meetingId, isLive]);

  const retryLoadPlaybackAfterError = useCallback(() => {
    if (!meetingId || isLive || playbackErrorRetryRef.current) return;
    playbackErrorRetryRef.current = true;
    playbackOsPathCache.delete(meetingId);
    setPlaybackOsPath(null);
    setLoading(true);
    invoke<MeetingPlaybackPathResponse>('get_meeting_playback_path', {
      meeting_id: meetingId,
      meetingId,
    })
      .then((result) => {
        applyPlaybackPathResult(result);
      })
      .catch((err) => {
        setPlaybackOsPath(null);
        setLoading(false);
        setPlaybackUnavailable({
          code: 'invoke_failed',
          message: actionErrorMessage(err, 'get_meeting_playback_path'),
        });
      });
  }, [meetingId, isLive, applyPlaybackPathResult]);

  useEffect(() => {
    if (!audioSrc) return;
    const rawT = searchParams.get('t');
    const seekToken = `${meetingId ?? 'none'}:${audioSrc}:${rawT ?? ''}`;
    if (initialSeekAppliedRef.current === seekToken) return;
    if (rawT == null || rawT === '') return;
    const t = Number(rawT);
    if (!Number.isFinite(t) || t < 0) return;
    const targetSec = Math.max(0, t / 1000);
    const targetMs = Math.floor(t);

    let innerDispose: (() => void) | null = null;
    let seekEffectCancelled = false;

    const timer = setTimeout(() => {
      if (seekEffectCancelled) return;
      const audio = audioRef.current;
      if (!audio) return;

      let fallbackTimer: number | undefined;
      let timeUpdateHandler: (() => void) | null = null;

      const dispose = () => {
        if (fallbackTimer !== undefined) {
          window.clearTimeout(fallbackTimer);
          fallbackTimer = undefined;
        }
        if (timeUpdateHandler) {
          audio.removeEventListener('timeupdate', timeUpdateHandler);
          timeUpdateHandler = null;
        }
      };

      innerDispose = dispose;

      const releaseLatch = () => {
        if (seekEffectCancelled) return;
        dispose();
        setPlaybackOverrideClearedBySeek(true);
      };

      /** `seeked` can fire before `currentTime` matches the target in some WebViews — keep URL override until we're close. */
      const tryReleaseLatch = () => {
        const el = audioRef.current;
        if (!el) return;
        const posMs = Math.round(el.currentTime * 1000);
        if (Math.abs(posMs - targetMs) <= 900) {
          requestAnimationFrame(() => {
            requestAnimationFrame(() => {
              if (seekEffectCancelled) return;
              releaseLatch();
            });
          });
        }
      };

      fallbackTimer = window.setTimeout(releaseLatch, 3500);

      const onSeeked = () => {
        tryReleaseLatch();
        const el = audioRef.current;
        if (!el) return;
        if (Math.abs(Math.round(el.currentTime * 1000) - targetMs) <= 900) return;
        if (timeUpdateHandler) return;
        timeUpdateHandler = () => {
          tryReleaseLatch();
        };
        el.addEventListener('timeupdate', timeUpdateHandler);
      };

      audio.addEventListener('seeked', onSeeked, { once: true });
      audio.currentTime = targetSec;
      queueMicrotask(() => {
        tryReleaseLatch();
      });
      void playHtmlAudio(audio).then((result) => {
        setIsPlaying(result.ok);
        if (!result.ok) {
          setPlaybackUnavailable({
            code: 'play_failed',
            message: actionErrorMessage(result.message, 'get_meeting_playback_path'),
          });
        }
      });
      initialSeekAppliedRef.current = seekToken;
    }, 150);

    return () => {
      seekEffectCancelled = true;
      window.clearTimeout(timer);
      innerDispose?.();
    };
  }, [audioSrc, meetingId, searchParams]);

  const seek = useCallback((ms: number, shouldPlay = true) => {
    const audio = audioRef.current;
    if (!audio) return;
    const target = Math.max(0, ms / 1000);
    audio.currentTime = target;
    if (shouldPlay) {
      void playHtmlAudio(audio).then((result) => {
        setIsPlaying(result.ok);
        if (!result.ok) {
          setPlaybackUnavailable({
            code: 'play_failed',
            message: actionErrorMessage(result.message, 'get_meeting_playback_path'),
          });
        }
      });
    } else {
      setIsPlaying(!audio.paused);
    }
  }, []);

  const togglePlay = useCallback(() => {
    const audio = audioRef.current;
    if (!audio) return;
    if (audio.paused) {
      void playHtmlAudio(audio).then((result) => {
        setIsPlaying(result.ok);
        if (!result.ok) {
          setPlaybackUnavailable({
            code: 'play_failed',
            message: actionErrorMessage(result.message, 'get_meeting_playback_path'),
          });
        } else {
          setPlaybackUnavailable(null);
        }
      });
    } else {
      audio.pause();
      setIsPlaying(false);
    }
  }, []);

  const tryBlobPlaybackFallback = useCallback(() => {
    const osPath = playbackOsPathRef.current;
    if (!osPath || !isWindowsPlaybackPlatform() || playbackBlobFallbackRef.current) {
      return false;
    }
    playbackBlobFallbackRef.current = true;
    setLoading(true);
    void resolvePlaybackSrcBlob(osPath)
      .then(({ src, durationMs }) => {
        setAudioDurationFallbackMs(durationMs);
        setAudioSrc((prev) => {
          revokePlaybackSrc(prev);
          return src;
        });
        setLoading(false);
        setPlaybackUnavailable(null);
      })
      .catch((err) => {
        setLoading(false);
        setPlaybackUnavailable({
          code: 'media_load_failed',
          message: actionErrorMessage(err, 'get_meeting_playback_path'),
        });
      });
    return true;
  }, []);

  const seekBy = useCallback(
    (deltaMs: number) => {
      const audio = audioRef.current;
      if (!audio) return;
      // `audio.duration` is NaN on WebView2 until metadata loads; capping against it
      // directly snapped every skip to 0:00. `clampSeekSeconds` falls back to the
      // finite tape-clock duration (see seekClamp.ts).
      const next = clampSeekSeconds(
        audio.currentTime,
        deltaMs / 1000,
        audio.duration,
        tapeClock.durationMs / 1000
      );
      seek(next * 1000, false);
    },
    [seek, tapeClock.durationMs]
  );

  const seekSentence = useCallback(
    (direction: -1 | 1) => {
      if (!sentences.length) return;
      const now = tapeClock.positionMs;
      let idx = sentences.findIndex((s) => s.startMs > now + 120);
      if (direction < 0) {
        if (idx <= 0) {
          const prev = [...sentences].reverse().find((s) => s.startMs < now - 120);
          if (!prev) return;
          seek(prev.startMs, false);
          return;
        }
        idx = Math.max(0, idx - 2);
      } else {
        if (idx < 0) idx = sentences.length - 1;
      }
      const target = sentences[idx];
      if (!target) return;
      seek(target.startMs, false);
    },
    [seek, sentences, tapeClock.positionMs]
  );

  useEffect(() => {
    const audio = audioRef.current;
    if (!audio) return;
    audio.playbackRate = playbackRate;
    writeRate(playbackStorage, playbackRate);
  }, [playbackRate, playbackStorage]);

  useEffect(() => {
    const audio = audioRef.current;
    if (!audio) return;
    const settings = audioSettings(volume, muted);
    audio.volume = settings.volume;
    audio.muted = settings.muted;
    writeVolume(playbackStorage, volume);
    writeMuted(playbackStorage, muted);
  }, [volume, muted, playbackStorage]);

  useEffect(() => {
    const scope = playbackHotkeyScopeRef.current;
    if (!scope) return;
    const onKeyDown = (e: KeyboardEvent) => {
      const target = e.target as HTMLElement | null;
      if (!target || !scope.contains(target)) return;
      if (
        target.tagName === 'INPUT' ||
        target.tagName === 'TEXTAREA' ||
        target.tagName === 'SELECT' ||
        target.isContentEditable ||
        target.closest('button,[role="button"],[role="textbox"],[contenteditable="true"]')
      ) {
        return;
      }
      if (e.key === ' ') {
        e.preventDefault();
        togglePlay();
      } else if (e.key === 'ArrowLeft') {
        e.preventDefault();
        seekBy(-5000);
      } else if (e.key === 'ArrowRight') {
        e.preventDefault();
        seekBy(5000);
      }
    };
    scope.addEventListener('keydown', onKeyDown);
    return () => scope.removeEventListener('keydown', onKeyDown);
  }, [seekBy, togglePlay]);

  const handleSlider = useCallback(
    (value: number) => {
      seek(value, false);
    },
    [seek]
  );

  const formatClock = formatRecordingClock;

  const durationMsUi = tapeClock.durationMs > 0 ? tapeClock.durationMs : 1;
  const positionMsUi =
    tapeClock.durationMs > 0
      ? Math.min(tapeClock.positionMs, tapeClock.durationMs)
      : tapeClock.positionMs;
  /**
   * Chapter markers laid across the playback seek bar.
   *
   * Delegated to `buildChapterMarkers` so the heuristics are unit-tested.
   * The helper covers the long-session "cluster at the start" regression
   * that the previous inline implementation produced when a fixed marker cap
   * silently clipped collection to the first N sentences chronologically.
   */
  const chapterMarkers = useMemo(
    () => buildChapterMarkers(sentences, tapeClock.durationMs),
    [sentences, tapeClock.durationMs]
  );

  return (
    <div className="flex min-h-0 flex-1 flex-col gap-2 overflow-hidden">
      <section className="shrink-0 space-y-4" aria-label="Session audio player">
        <div
          ref={playbackHotkeyScopeRef}
          className="glass rounded-2xl space-y-2 px-4 py-3 outline-none"
        >
          {/* One control row (LUM-0302): the tab already names the player and the shortcuts live in
              the buttons' tooltips, so the player spends two rows, not five, above its transcript. */}
          <h2 className="sr-only">Audio playback</h2>
          <div className="flex flex-wrap items-center gap-x-2 gap-y-1">
            {audioSrc && !playbackUnavailable && !loading ? (
              <div className="flex items-center gap-1">
                <button
                  type="button"
                  onClick={togglePlay}
                  title={`${isPlaying ? 'Pause' : 'Play'} (Space)`}
                  className="inline-flex items-center gap-1.5 rounded-xl px-3 py-1.5 text-xs font-medium lumen-interactive-hover"
                  style={{ color: 'var(--lumen-text-primary)' }}
                >
                  {isPlaying ? (
                    <svg
                      viewBox="0 0 20 20"
                      fill="currentColor"
                      className="h-3.5 w-3.5"
                      aria-hidden="true"
                    >
                      <path d="M5.75 4A1.75 1.75 0 004 5.75v8.5C4 15.216 4.784 16 5.75 16h.5A1.75 1.75 0 008 14.25v-8.5A1.75 1.75 0 006.25 4h-.5zm8 0A1.75 1.75 0 0012 5.75v8.5c0 .966.784 1.75 1.75 1.75h.5A1.75 1.75 0 0016 14.25v-8.5A1.75 1.75 0 0014.25 4h-.5z" />
                    </svg>
                  ) : (
                    <svg
                      viewBox="0 0 20 20"
                      fill="currentColor"
                      className="h-3.5 w-3.5"
                      aria-hidden="true"
                    >
                      <path d="M6.5 4.25A1.25 1.25 0 004.625 5.33v9.34A1.25 1.25 0 006.5 15.75l8-4.67a1.25 1.25 0 000-2.16l-8-4.67z" />
                    </svg>
                  )}
                  <span>{isPlaying ? 'Pause' : 'Play'}</span>
                </button>
                <button
                  type="button"
                  onClick={() => seekSentence(-1)}
                  className="inline-flex items-center rounded-lg px-2 py-1.5 lumen-interactive-hover"
                  style={{ color: 'var(--lumen-text-secondary)' }}
                  aria-label="Previous line"
                  title="Previous line"
                >
                  <svg
                    viewBox="0 0 20 20"
                    fill="currentColor"
                    className="h-3.5 w-3.5"
                    aria-hidden="true"
                  >
                    <path d="M4.75 4a.75.75 0 0 1 .75.75v10.5a.75.75 0 0 1-1.5 0V4.75A.75.75 0 0 1 4.75 4Zm10.5.9a.75.75 0 0 1 0 1.3L9.5 10l5.75 3.8a.75.75 0 0 1-.83 1.25l-6.69-4.42a.75.75 0 0 1 0-1.26l6.69-4.42a.75.75 0 0 1 .83-.05Z" />
                  </svg>
                </button>
                <button
                  type="button"
                  onClick={() => seekBy(-10000)}
                  title="Back 10 seconds"
                  className="inline-flex items-center gap-1.5 rounded-lg px-3 py-1.5 text-xs font-medium lumen-interactive-hover"
                  style={{ color: 'var(--lumen-text-secondary)' }}
                >
                  -10s
                </button>
                <button
                  type="button"
                  onClick={() => seekBy(10000)}
                  title="Forward 10 seconds"
                  className="inline-flex items-center gap-1.5 rounded-lg px-3 py-1.5 text-xs font-medium lumen-interactive-hover"
                  style={{ color: 'var(--lumen-text-secondary)' }}
                >
                  +10s
                </button>
                <button
                  type="button"
                  onClick={() => seekSentence(1)}
                  className="inline-flex items-center rounded-lg px-2 py-1.5 lumen-interactive-hover"
                  style={{ color: 'var(--lumen-text-secondary)' }}
                  aria-label="Next line"
                  title="Next line"
                >
                  <svg
                    viewBox="0 0 20 20"
                    fill="currentColor"
                    className="h-3.5 w-3.5"
                    aria-hidden="true"
                  >
                    <path d="M15.25 4a.75.75 0 0 0-.75.75v10.5a.75.75 0 0 0 1.5 0V4.75a.75.75 0 0 0-.75-.75ZM4.75 4.9a.75.75 0 0 0 0 1.3L10.5 10l-5.75 3.8a.75.75 0 0 0 .83 1.25l6.69-4.42a.75.75 0 0 0 0-1.26L5.58 4.95a.75.75 0 0 0-.83-.05Z" />
                  </svg>
                </button>
                <span
                  className="ml-1 text-xs tabular-nums"
                  style={{ color: 'var(--lumen-text-muted)' }}
                >
                  {formatClock(positionMsUi)} / {formatClock(tapeClock.durationMs)}
                </span>
              </div>
            ) : null}
            <div className="ml-auto flex items-center gap-2">
              <div className="flex items-center gap-1.5">
                <button
                  type="button"
                  onClick={() => setMuted((m) => !m)}
                  aria-label={muted ? 'Unmute' : 'Mute'}
                  aria-pressed={muted}
                  className="rounded-lg px-2 py-1 text-xs lumen-interactive-hover"
                  style={{ color: 'var(--lumen-text-secondary)' }}
                >
                  <SpeakerIcon muted={muted} level={volume} />
                </button>
                <input
                  type="range"
                  min={0}
                  max={1}
                  step={0.01}
                  value={muted ? 0 : volume}
                  onChange={(e) => {
                    const next = Number(e.target.value);
                    setVolume(next);
                    // Dragging the slider is an unambiguous request to hear
                    // something, so it lifts mute rather than moving a level
                    // the listener cannot hear.
                    if (next > 0 && muted) setMuted(false);
                  }}
                  aria-label="Volume"
                  aria-valuetext={`${Math.round((muted ? 0 : volume) * 100)}%`}
                  className="w-16 accent-current"
                  style={{ color: 'var(--lumen-text-secondary)' }}
                />
              </div>
              <select
                aria-label="Playback speed"
                value={String(playbackRate)}
                onChange={(e) => setPlaybackRate(Number(e.target.value))}
                className="rounded-lg px-2 py-1 text-xs glass-input"
                style={{ color: 'var(--lumen-text-secondary)' }}
              >
                {PLAYBACK_RATES.map((rate) => (
                  <option key={rate} value={String(rate)}>
                    {rate}x
                  </option>
                ))}
              </select>
              <button
                type="button"
                onClick={() => setShowTranscript((s) => !s)}
                aria-pressed={showTranscript}
                title={showTranscript ? 'Hide the transcript' : 'Show the transcript'}
                className="inline-flex items-center gap-1.5 rounded-lg px-3 py-1.5 text-xs font-medium lumen-interactive-hover"
                style={{ color: 'var(--lumen-text-secondary)' }}
              >
                <svg
                  viewBox="0 0 20 20"
                  fill="currentColor"
                  className="h-3.5 w-3.5"
                  aria-hidden="true"
                >
                  <path d="M3.5 4.75A1.75 1.75 0 015.25 3h9.5A1.75 1.75 0 0116.5 4.75v8.5A1.75 1.75 0 0114.75 15h-3.3l-2.92 2.5a.75.75 0 01-1.23-.57V15h-2.05A1.75 1.75 0 013.5 13.25v-8.5z" />
                </svg>
                Transcript
              </button>
              {!isLive && meetingId && (
                <button
                  type="button"
                  onClick={handleExportAudio}
                  disabled={exportingAudio}
                  title="Export the full session audio as a WAV file"
                  className="inline-flex items-center gap-1.5 rounded-lg px-3 py-1.5 text-xs font-medium lumen-interactive-hover disabled:opacity-50"
                  style={{ color: 'var(--lumen-text-secondary)' }}
                >
                  <svg
                    viewBox="0 0 16 16"
                    fill="none"
                    stroke="currentColor"
                    strokeWidth="1.6"
                    strokeLinecap="round"
                    strokeLinejoin="round"
                    className="h-3.5 w-3.5"
                    aria-hidden="true"
                  >
                    <path d="M8 2v8m0 0 3-3m-3 3L5 7M3 13h10" />
                  </svg>
                  {exportingAudio ? 'Exporting…' : 'Export audio'}
                </button>
              )}
            </div>
          </div>
          {playbackUnavailable ? (
            <PlaybackUnavailable
              code={playbackUnavailable.code}
              message={playbackUnavailable.message}
              {...(playbackUnavailable.code === 'playback_timeout' ||
              playbackUnavailable.code === 'invoke_failed'
                ? { onRetry: retryLoadPlaybackAfterError }
                : {})}
              {...(playbackUnavailable.deviceLabel != null
                ? { deviceLabel: playbackUnavailable.deviceLabel }
                : {})}
              {...(playbackUnavailable.devicePlatform != null
                ? { devicePlatform: playbackUnavailable.devicePlatform }
                : {})}
            />
          ) : loading ? (
            <PlaybackLoader progress={decryptProgress} />
          ) : audioSrc ? (
            <div className="space-y-1 lumen-mount-rise">
              {/* explicit autoPlay=false: WebViews must not resume/decoding-prime into audible playback */}
              {/* biome-ignore lint/a11y/useMediaCaption: session audio is raw recording; transcript lives on Transcript tab */}
              <audio
                key={audioSrc}
                ref={setTapeAudioRef}
                preload="auto"
                autoPlay={false}
                src={audioSrc}
                onPlay={() => setIsPlaying(true)}
                onPause={() => setIsPlaying(false)}
                onError={() => {
                  const el = audioRef.current;
                  setIsPlaying(false);
                  if (!playbackErrorRetryRef.current) {
                    retryLoadPlaybackAfterError();
                    return;
                  }
                  if (tryBlobPlaybackFallback()) return;
                  setPlaybackUnavailable({
                    code: 'media_decode_failed',
                    message: actionErrorMessage(
                      el ? mediaElementErrorMessage(el) : 'Audio playback failed.',
                      'get_meeting_playback_path'
                    ),
                  });
                }}
                onEnded={() => setIsPlaying(false)}
              />
              <input
                type="range"
                min={0}
                max={durationMsUi}
                value={Math.min(Math.max(positionMsUi, 0), durationMsUi)}
                onChange={(e) => handleSlider(Number(e.target.value))}
                className="w-full cursor-pointer"
              />
              {chapterMarkers.length > 1 && (
                <div className="mt-1">
                  <div
                    className="lumen-chapter-track relative h-4 w-full"
                    role="presentation"
                    aria-label="Transcript chapter markers"
                  >
                    {chapterMarkers.map((m) => {
                      const left = Math.min(100, Math.max(0, (m.ms / durationMsUi) * 100));
                      const tooltip = m.label
                        ? `${formatClock(m.ms)} — ${m.label}`
                        : `Jump to ${formatClock(m.ms)}`;
                      return (
                        <button
                          key={`marker-${m.sentenceIndex}-${m.ms}`}
                          type="button"
                          onClick={() => seek(m.ms)}
                          className="lumen-chapter-tick absolute top-1/2 -translate-x-1/2 -translate-y-1/2"
                          style={{ left: `${left}%` }}
                          title={tooltip}
                          aria-label={tooltip}
                        >
                          <span className="lumen-chapter-tick-pip" aria-hidden="true" />
                        </button>
                      );
                    })}
                  </div>
                </div>
              )}
            </div>
          ) : (
            <p className="text-sm" style={{ color: 'var(--lumen-text-muted)' }}>
              {isLive
                ? recordingPhase === 'finalizing'
                  ? recordingPhaseHint.finalizing
                  : 'Stop recording to play back this session’s audio.'
                : 'Recording file is not available for this recording yet.'}
            </p>
          )}
        </div>
      </section>
      {showTranscript && (
        <section
          className="flex min-h-0 flex-1 flex-col overflow-hidden border-t pt-1 lumen-mount-rise"
          style={{ borderColor: 'var(--lumen-glass-border)' }}
          aria-label="Playback transcript"
        >
          {/* LUM-0251: the moment a reader notices a wrong word is the moment
              they can fix it for next time. A vocabulary that can only be filled
              from a settings page stays empty. */}
          <div className="flex flex-wrap items-center gap-3">
            <AddSelectionToVocabulary />
          </div>
          <LiveTranscript
            meetingId={meetingId}
            onSeek={(ms) => seek(ms, true)}
            // Live recording: behave like the Echo tab — follow the bottom
            // of the transcript as new segments arrive. The playback clock
            // is meaningless during recording (audio isn't decrypted yet),
            // so we suppress it to unblock live-tail mode in
            // `LiveTranscript` (which gates live-tail on
            // `playbackClock == null && isFollowingLiveRecording`).
            // Post-recording: revert to file-playback sync so karaoke
            // highlighting tracks `tapeClock.positionMs`.
            playbackClock={isLive ? null : tapeClock}
            playbackHighlightMsOverride={isLive ? null : playbackHighlightMsOverride}
            playbackUrlAnchorMs={isLive ? null : urlAnchorMs}
            activeMs={livePlaybackTranscriptAnchorMs}
            transcriptJumpAnchorPending={
              isLive && urlAnchorSig !== '' && livePlaybackTranscriptAnchorMs == null
            }
            isFollowingLiveRecording={isLive}
            recordingPhase={recordingPhase}
            layout="column-fill"
            isActive={isLive}
            cloudLastSyncedAtUnixMs={cloudLastSyncedAtUnixMs ?? null}
          />
        </section>
      )}
    </div>
  );
}

/**
 * Renders the "Audio Playback is unavailable for this recording" panel.
 *
 * This is the explicit fallback when the backend reports that the
 * recording either has no audio file (interrupted recording, missing
 * encrypted source on disk, zero-byte file) or that decryption itself
 * errored out. The previous build had no equivalent UI — a failing
 * `get_meeting_playback_path` simply returned `null`, the frontend
 * waited for a `playback-ready` event that never arrived, and the
 * "Preparing audio…" loader stayed on screen forever.
 *
 * The body text comes verbatim from the Rust side for most failures
 * (missing file path, decrypt error, …). `code` selects tailored panels
 * (e.g. cross-device audio per brief 0014 §E).
 */
function safePlaybackFailureMessage(code: string, reason: unknown): string {
  if (code === 'audio_on_other_device') return 'Audio is on another device.';
  if (code === 'audio_file_lost')
    return 'The original audio file could not be found on this device. Reconnect the drive or restore a backup that includes audio.';
  return actionErrorMessage(reason, 'get_meeting_playback_path');
}

function PlaybackUnavailable({
  code,
  message,
  onRetry,
  deviceLabel,
  devicePlatform,
}: {
  code: string;
  message: string;
  onRetry?: () => void;
  deviceLabel?: string;
  devicePlatform?: string;
}) {
  if (code === 'audio_on_other_device') {
    const label = displayDeviceLabel(deviceLabel, devicePlatform);
    const plat = formatDevicePlatform(devicePlatform);
    const whereLine = plat.length > 0 ? `${label} (${plat})` : label;
    return (
      <section
        className="glass flex flex-col items-center justify-center gap-3 rounded-2xl px-6 py-10 text-center lumen-mount-rise"
        style={{ borderColor: 'var(--lumen-glass-border)' }}
        aria-live="polite"
      >
        <div
          className="flex h-12 w-12 items-center justify-center rounded-full"
          style={{
            background: 'var(--lumen-glass-fill-strong)',
            color: 'var(--lumen-text-secondary)',
          }}
          aria-hidden="true"
        >
          <svg viewBox="0 0 24 24" fill="none" className="h-6 w-6" aria-hidden="true">
            <path
              d="M4 6.75A2.25 2.25 0 016.25 4.5h11.5A2.25 2.25 0 0120 6.75v7.5a2.25 2.25 0 01-2.25 2.25H6.25A2.25 2.25 0 014 14.25v-7.5zM8 17.25h8M9 3v1.5M15 3v1.5"
              stroke="currentColor"
              strokeWidth="1.5"
              strokeLinecap="round"
              strokeLinejoin="round"
            />
          </svg>
        </div>
        <h3 className="text-sm font-semibold" style={{ color: 'var(--lumen-text-primary)' }}>
          Audio is on another device
        </h3>
        <p
          className="max-w-md text-xs leading-relaxed"
          style={{ color: 'var(--lumen-text-secondary)' }}
        >
          This recording was captured on {whereLine}. Open Lumen on that machine to listen to the
          audio.
        </p>
        <p
          className="max-w-md text-[10px] leading-relaxed"
          style={{ color: 'var(--lumen-text-muted)' }}
        >
          Transcript, recap, and notes remain available here. After cloud sync is enabled for your
          account, they follow you across devices.
        </p>
      </section>
    );
  }

  if (code === 'audio_file_lost') {
    return (
      <section
        className="glass flex flex-col items-center justify-center gap-3 rounded-2xl px-6 py-10 text-center lumen-mount-rise"
        style={{ borderColor: 'var(--lumen-glass-border)' }}
        aria-live="polite"
      >
        <div
          className="flex h-12 w-12 items-center justify-center rounded-full"
          style={{
            background: 'var(--lumen-status-warn-bg)',
            color: 'var(--lumen-status-warn-text)',
          }}
          aria-hidden="true"
        >
          <svg viewBox="0 0 24 24" fill="none" className="h-6 w-6" aria-hidden="true">
            <path
              d="M12 8.25v3.75m0 3v.01M4.5 19.25h15a1.5 1.5 0 0 0 1.3-2.247l-7.5-12.998a1.5 1.5 0 0 0-2.6 0L3.2 17.003a1.5 1.5 0 0 0 1.3 2.247Z"
              stroke="currentColor"
              strokeWidth="1.5"
              strokeLinecap="round"
              strokeLinejoin="round"
            />
          </svg>
        </div>
        <h3 className="text-sm font-semibold" style={{ color: 'var(--lumen-text-primary)' }}>
          Audio file no longer on this device
        </h3>
        <p
          className="max-w-md text-xs leading-relaxed"
          style={{ color: 'var(--lumen-text-secondary)' }}
        >
          {message}
        </p>
        <p className="text-[10px]" style={{ color: 'var(--lumen-text-muted)' }}>
          The transcript on the Transcript tab is still available if any speech was captured before
          the recording stopped.
        </p>
      </section>
    );
  }

  return (
    <section
      className="glass flex flex-col items-center justify-center gap-3 rounded-2xl px-6 py-10 text-center lumen-mount-rise"
      style={{ borderColor: 'var(--lumen-glass-border)' }}
      aria-live="polite"
    >
      <div
        className="flex h-12 w-12 items-center justify-center rounded-full"
        style={{
          background: 'var(--lumen-glass-fill-strong)',
          color: 'var(--lumen-text-secondary)',
        }}
        aria-hidden="true"
      >
        <svg viewBox="0 0 24 24" fill="none" className="h-6 w-6" aria-hidden="true">
          <path
            d="M12 8.25v3.75m0 3v.01M4.5 19.25h15a1.5 1.5 0 0 0 1.3-2.247l-7.5-12.998a1.5 1.5 0 0 0-2.6 0L3.2 17.003a1.5 1.5 0 0 0 1.3 2.247Z"
            stroke="currentColor"
            strokeWidth="1.5"
            strokeLinecap="round"
            strokeLinejoin="round"
          />
        </svg>
      </div>
      <h3 className="text-sm font-semibold" style={{ color: 'var(--lumen-text-primary)' }}>
        Audio playback unavailable
      </h3>
      <p
        className="max-w-md text-xs leading-relaxed"
        style={{ color: 'var(--lumen-text-secondary)' }}
      >
        {message}
      </p>
      <p className="text-[10px]" style={{ color: 'var(--lumen-text-muted)' }}>
        The transcript on the Transcript tab is still available if any speech was captured before
        the recording stopped.
      </p>
      {onRetry ? (
        <button
          type="button"
          onClick={onRetry}
          className="lumen-interactive-hover rounded-lg px-3 py-1.5 text-xs font-medium"
          style={{
            color: 'var(--lumen-text-primary)',
            border: '1px solid var(--lumen-glass-border-strong)',
            background: 'var(--lumen-hover-surface)',
          }}
        >
          Try again
        </button>
      ) : null}
    </section>
  );
}

function VideoPlaybackTab() {
  return (
    <div className="glass rounded-2xl p-8 text-center space-y-2">
      <p className="text-sm font-medium" style={{ color: 'var(--lumen-text-primary)' }}>
        Video playback coming soon
      </p>
      <p className="text-sm" style={{ color: 'var(--lumen-text-muted)' }}>
        Session video support will appear here once capture/export is available.
      </p>
    </div>
  );
}

/**
 * Loader card shown while a session's encrypted audio is being decrypted on
 * a Rust worker thread (see `playback-progress` event). Renders a circular
 * SVG ring whose fill follows the reported percent, plus a three-bar audio
 * "wave" heartbeat in the centre. When no progress has arrived yet (very
 * early ms after invoke) the ring is rendered empty with an indeterminate
 * spinner-like ambient pulse from the bars alone — still visually alive.
 *
 * The percent ring uses a smooth CSS transition (`stroke-dashoffset`) so the
 * value glides between Rust progress events rather than snapping.
 */
function PlaybackLoader({
  progress,
}: {
  progress: { percent: number; stage: DecryptStage } | null;
}) {
  const percent = progress?.percent ?? 0;
  const stage = progress?.stage ?? null;

  // SVG ring geometry. r = 28 → circumference ~ 175.93px.
  const RADIUS = 28;
  const STROKE = 4;
  const SIZE = (RADIUS + STROKE) * 2;
  const CIRC = 2 * Math.PI * RADIUS;
  const dashOffset = CIRC * (1 - percent / 100);

  // `decrypt_in_place` is a single blocking call — no intermediate callbacks
  // are possible. Instead of freezing the ring, rotate it continuously so the
  // UI stays visually alive. We keep `strokeDasharray` constant so that when
  // the spinner stops the ring is already at the correct filled position and
  // the CSS dashoffset transition can sweep smoothly to the write-phase %.
  const isDecrypting = stage === 'decrypting';

  const stageLabel = stage ? DECRYPT_STAGE_LABEL[stage] : 'Preparing audio…';

  return (
    <output
      className="flex flex-col items-center justify-center gap-4 py-2 lumen-mount-rise"
      aria-live="polite"
      aria-label={isDecrypting ? stageLabel : `${stageLabel} ${percent}%`}
    >
      <div
        className="relative flex items-center justify-center"
        style={{ width: SIZE, height: SIZE }}
      >
        <svg width={SIZE} height={SIZE} viewBox={`0 0 ${SIZE} ${SIZE}`} aria-hidden="true">
          <defs>
            <linearGradient id="lumen-playback-loader-gradient" x1="0%" y1="0%" x2="100%" y2="100%">
              <stop offset="0%" stopColor="var(--lumen-accent-from)" />
              <stop offset="100%" stopColor="var(--lumen-accent-to, var(--lumen-accent-from))" />
            </linearGradient>
          </defs>
          <circle
            className="lumen-playback-loader-ring-bg"
            cx={SIZE / 2}
            cy={SIZE / 2}
            r={RADIUS}
          />
          <circle
            className={`lumen-playback-loader-ring-fg${isDecrypting ? ' lumen-playback-loader-ring-fg--indeterminate' : ''}`}
            cx={SIZE / 2}
            cy={SIZE / 2}
            r={RADIUS}
            strokeDasharray={CIRC}
            strokeDashoffset={dashOffset}
          />
        </svg>
        <div className="absolute inset-0 flex items-end justify-center gap-1 pb-3">
          <span className="lumen-playback-loader-bar" />
          <span className="lumen-playback-loader-bar" />
          <span className="lumen-playback-loader-bar" />
        </div>
      </div>
      <div className="flex flex-col items-center gap-1">
        <p
          className="text-sm font-medium tabular-nums"
          style={{ color: 'var(--lumen-text-primary)' }}
        >
          {isDecrypting ? '…' : `${percent}%`}
        </p>
        <p className="text-xs" style={{ color: 'var(--lumen-text-muted)' }}>
          {stageLabel}
        </p>
      </div>
    </output>
  );
}

function MarginsTab({
  meetingId,
  isCapturing,
}: {
  meetingId: string | null;
  isCapturing: boolean;
}) {
  const { elapsedMs, meetingId: activeMeetingId, status } = useRecording();
  const canAnchor =
    isCapturing && meetingId === activeMeetingId && (status === 'recording' || status === 'paused');
  const { notes, loading, addNote, updateNote, deleteNote } = useMargins(meetingId);
  const [input, setInput] = useState('');
  const textareaRef = useRef<HTMLTextAreaElement>(null);
  const [editingId, setEditingId] = useState<string | null>(null);
  const [editValue, setEditValue] = useState('');

  const submit = useCallback(async () => {
    const text = input.trim();
    if (!text) return;
    setInput('');
    // `timestamp_ms` is a recording OFFSET, not wall-clock (LUM-0096 #3). Live
    // notes anchor to the elapsed position; completed-session notes carry the
    // explicit "no anchor" sentinel instead of Date.now() (which would sort/seek
    // ~54,000 years past the recording).
    await addNote(text, resolveNoteAnchorMs(canAnchor, elapsedMs));
    textareaRef.current?.focus();
  }, [input, canAnchor, elapsedMs, addNote]);

  const startEdit = useCallback((note: NoteRow) => {
    setEditingId(note.id);
    setEditValue(note.text);
  }, []);

  const submitEdit = useCallback(async () => {
    if (!editingId) return;
    if (editValue.trim()) {
      await updateNote(editingId, editValue.trim());
    }
    setEditingId(null);
  }, [editingId, editValue, updateNote]);

  return (
    <div className="space-y-4">
      {/* Section header */}
      <div className="flex items-center gap-2">
        <h2
          className="text-xs font-semibold uppercase tracking-wider"
          style={{ color: 'var(--lumen-text-tertiary)' }}
        >
          Notes
        </h2>
        {notes.length > 0 && (
          <span className="text-[10px]" style={{ color: 'var(--lumen-text-muted)' }}>
            · {notes.length} note{notes.length === 1 ? '' : 's'}
          </span>
        )}
        {canAnchor && (
          <span className="text-[10px] ml-auto" style={{ color: 'var(--lumen-text-muted)' }}>
            anchors to {formatRecordingClock(elapsedMs)}
          </span>
        )}
      </div>

      {/* Notes */}
      {loading ? (
        <div className="space-y-2">
          {[1, 2].map((i) => (
            <div key={i} className="glass rounded-2xl px-5 py-4 animate-pulse">
              <div
                className="h-3 w-48 rounded"
                style={{ background: 'var(--lumen-glass-border)' }}
              />
              <div
                className="mt-2 h-3 w-24 rounded"
                style={{ background: 'var(--lumen-glass-border)' }}
              />
            </div>
          ))}
        </div>
      ) : (
        <div className="space-y-2">
          {notes.map((note) => (
            <NoteCard
              key={note.id}
              note={note}
              isEditing={editingId === note.id}
              editValue={editValue}
              onStartEdit={() => startEdit(note)}
              onEditChange={setEditValue}
              onSubmitEdit={() => void submitEdit()}
              onCancelEdit={() => setEditingId(null)}
              onDelete={() => void deleteNote(note.id)}
            />
          ))}
        </div>
      )}

      {/* Compose area */}
      <div className="glass rounded-2xl p-4 space-y-3">
        <textarea
          ref={textareaRef}
          value={input}
          onChange={(e) => setInput(e.target.value)}
          onKeyDown={(e) => {
            if ((e.metaKey || e.ctrlKey) && e.key === 'Enter') {
              e.preventDefault();
              void submit();
            }
          }}
          placeholder="Add a private note… (⌘↵ to save)"
          rows={3}
          className="glass-input w-full rounded-lg px-3 py-2 text-sm resize-none outline-none focus:glass-input-focus"
          style={{ color: 'var(--lumen-text-primary)' }}
        />
        <div className="flex items-center justify-between">
          {/* This used to read "Private — never shared". Notes now reach the
              recap so the summary can reflect what you thought mattered
              (LUM-0256), which means they are sent to the recap model. Saying
              otherwise would be a promise the product no longer keeps. */}
          <span className="text-[11px]" style={{ color: 'var(--lumen-text-muted)' }}>
            Private to you — not shown to other participants. Used to write your recap.
          </span>
          <button
            type="button"
            onClick={() => void submit()}
            disabled={!input.trim()}
            className="rounded-xl px-4 py-1.5 text-sm font-medium transition-all disabled:opacity-40 disabled:cursor-not-allowed"
            style={{
              color: 'var(--lumen-status-info-text)',
              backgroundColor: 'var(--lumen-status-info-bg)',
              border: '1px solid var(--lumen-status-info-border)',
            }}
          >
            Save
          </button>
        </div>
      </div>
    </div>
  );
}

function NoteCard({
  note,
  isEditing,
  editValue,
  onStartEdit,
  onEditChange,
  onSubmitEdit,
  onCancelEdit,
  onDelete,
}: {
  note: NoteRow;
  isEditing: boolean;
  editValue: string;
  onStartEdit: () => void;
  onEditChange: (v: string) => void;
  onSubmitEdit: () => void;
  onCancelEdit: () => void;
  onDelete: () => void;
}) {
  const wasEdited = note.updatedAt - note.createdAt > 1000;

  return (
    <div className="group glass rounded-2xl px-5 py-4 space-y-2">
      {isEditing ? (
        <textarea
          // biome-ignore lint/a11y/noAutofocus: user triggered inline edit, focus is expected
          autoFocus
          value={editValue}
          onChange={(e) => onEditChange(e.target.value)}
          onBlur={() => onSubmitEdit()}
          onKeyDown={(e) => {
            if ((e.metaKey || e.ctrlKey) && e.key === 'Enter') onSubmitEdit();
            if (e.key === 'Escape') onCancelEdit();
          }}
          rows={3}
          className="glass-input w-full rounded-lg px-2 py-1 text-sm resize-none outline-none focus:glass-input-focus"
          style={{ color: 'var(--lumen-text-primary)' }}
        />
      ) : (
        <p className="text-sm whitespace-pre-wrap" style={{ color: 'var(--lumen-text-primary)' }}>
          {note.text}
        </p>
      )}

      <div className="flex items-center justify-between">
        <div
          className="flex items-center gap-2 text-[11px]"
          style={{ color: 'var(--lumen-text-muted)' }}
        >
          <span>{formatSessionDate(note.createdAt)}</span>
          {wasEdited && <span>· edited</span>}
        </div>
        {!isEditing && (
          <div className="flex items-center gap-1 opacity-0 group-hover:opacity-100 transition-opacity">
            <button
              type="button"
              onClick={onStartEdit}
              title="Edit note"
              className="rounded-lg p-1 lumen-interactive-hover"
              style={{ color: 'var(--lumen-text-tertiary)' }}
            >
              <svg viewBox="0 0 16 16" fill="none" className="h-3 w-3" aria-hidden="true">
                <path
                  d="M11.013 1.427a1.75 1.75 0 012.474 0l.086.086a1.75 1.75 0 010 2.474l-8.61 8.61a.75.75 0 01-.38.21l-3 .75a.75.75 0 01-.916-.915l.75-3a.75.75 0 01.21-.38l8.61-8.61z"
                  stroke="currentColor"
                  strokeWidth="1.2"
                  strokeLinecap="round"
                  strokeLinejoin="round"
                />
              </svg>
            </button>
            <button
              type="button"
              onClick={onDelete}
              title="Delete note"
              className="lumen-interactive-hover rounded-lg p-1 transition-colors"
              style={{ color: 'var(--lumen-danger-hover-text)' }}
            >
              <svg viewBox="0 0 16 16" fill="none" className="h-3 w-3" aria-hidden="true">
                <path
                  d="M6.5 1.75a.25.25 0 01.25-.25h2.5a.25.25 0 01.25.25V3h-3V1.75zm4.5 0V3h2.25a.75.75 0 010 1.5H2.75a.75.75 0 010-1.5H5V1.75C5 .784 5.784 0 6.75 0h2.5C10.216 0 11 .784 11 1.75zM4.496 6.675a.75.75 0 10-1.492.15l.66 6.6A1.75 1.75 0 005.41 15h5.178a1.75 1.75 0 001.746-1.577l.66-6.6a.75.75 0 00-1.492-.149l-.66 6.6a.25.25 0 01-.249.226H5.41a.25.25 0 01-.249-.226l-.66-6.6z"
                  fill="currentColor"
                />
              </svg>
            </button>
          </div>
        )}
      </div>
    </div>
  );
}

/**
 * Shows mute and rough level in one glyph, so the state is readable without
 * looking at the slider — and distinguishes "muted" from "turned all the way
 * down", which sound identical but mean different things.
 */
function SpeakerIcon({ muted, level }: { muted: boolean; level: number }) {
  const bars = muted || level === 0 ? 0 : level < 0.34 ? 1 : level < 0.67 ? 2 : 3;
  return (
    <svg viewBox="0 0 20 20" fill="currentColor" className="h-3.5 w-3.5" aria-hidden="true">
      <path d="M9.5 3.2a.6.6 0 0 1 .9.5v12.6a.6.6 0 0 1-.98.46L5.9 13.8H3.4a.9.9 0 0 1-.9-.9V7.1a.9.9 0 0 1 .9-.9h2.5l3.6-3z" />
      {muted ? (
        <path d="M13.3 7.5a.7.7 0 0 1 1 0L16 9.2l1.7-1.7a.7.7 0 1 1 1 1L17 10.2l1.7 1.7a.7.7 0 0 1-1 1L16 11.2l-1.7 1.7a.7.7 0 0 1-1-1l1.7-1.7-1.7-1.7a.7.7 0 0 1 0-1z" />
      ) : (
        <>
          {bars >= 1 && (
            <path d="M12.7 7.6a.6.6 0 0 1 .85.1 3.7 3.7 0 0 1 0 4.6.6.6 0 1 1-.95-.74 2.5 2.5 0 0 0 0-3.12.6.6 0 0 1 .1-.84z" />
          )}
          {bars >= 2 && (
            <path d="M14.7 5.7a.6.6 0 0 1 .84.12 6.2 6.2 0 0 1 0 8.36.6.6 0 1 1-.9-.8 5 5 0 0 0 0-6.76.6.6 0 0 1 .06-.92z" />
          )}
          {bars >= 3 && (
            <path d="M16.7 3.8a.6.6 0 0 1 .84.1 8.7 8.7 0 0 1 0 12.2.6.6 0 1 1-.88-.82 7.5 7.5 0 0 0 0-10.56.6.6 0 0 1 .04-.92z" />
          )}
        </>
      )}
    </svg>
  );
}

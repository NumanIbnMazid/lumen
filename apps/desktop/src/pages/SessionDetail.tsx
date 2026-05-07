import { convertFileSrc, invoke } from '@tauri-apps/api/core';
import { useCallback, useEffect, useRef, useState } from 'react';
import { useNavigate, useParams } from 'react-router-dom';
import { LiveTranscript } from '../components/LiveTranscript.js';
import { type NoteRow, useMargins } from '../hooks/useMargins.js';
import { useRecording } from '../hooks/useRecording.js';
import { formatDuration, formatSessionDate, useSession } from '../hooks/useSessions.js';
import { useTranscript } from '../hooks/useTranscript.js';

type Tab = 'summary' | 'transcript' | 'notes' | 'audioPlayback' | 'videoPlayback';

export function SessionDetail() {
  const { id } = useParams<{ id: string }>();
  const navigate = useNavigate();
  const { session, loading } = useSession(id);
  const { meetingId: activeMeetingId, elapsedMs } = useRecording();

  const path = window.location.pathname;
  const activeTab: Tab = path.endsWith('/video-playback')
    ? 'videoPlayback'
    : path.endsWith('/playback')
      ? 'audioPlayback'
      : path.endsWith('/echo')
        ? 'transcript'
        : path.endsWith('/margins')
          ? 'notes'
          : 'summary';

  const setTab = (tab: Tab) => {
    const base = `/sessions/${id}`;
    if (tab === 'summary') navigate(base);
    else if (tab === 'audioPlayback') navigate(`${base}/playback`);
    else if (tab === 'videoPlayback') navigate(`${base}/video-playback`);
    else if (tab === 'transcript') navigate(`${base}/echo`);
    else navigate(`${base}/margins`);
  };

  const isLive = id === activeMeetingId;

  if (loading) {
    return (
      <div className="flex h-full items-center justify-center">
        <div className="relative h-8 w-8">
          <span className="absolute inset-0 animate-spin rounded-full border-2 border-white/10 border-t-indigo-400" />
        </div>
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

  const displayTitle = session.title ?? `Recording ${session.id.slice(0, 6)}`;

  return (
    <div className="flex h-full flex-col px-8 py-8 overflow-y-auto">
      <div className="fade-up space-y-6">
        {/* Back */}
        <button
          type="button"
          onClick={() => navigate('/sessions')}
          className="flex items-center gap-1.5 text-xs transition-colors hover:underline"
          style={{ color: 'var(--lumen-text-tertiary)' }}
        >
          <svg viewBox="0 0 20 20" fill="currentColor" className="h-3 w-3" aria-hidden="true">
            <path
              fillRule="evenodd"
              d="M17 10a.75.75 0 01-.75.75H5.612l4.158 3.96a.75.75 0 11-1.04 1.08l-5.5-5.25a.75.75 0 010-1.08l5.5-5.25a.75.75 0 111.04 1.08L5.612 9.25H16.25A.75.75 0 0117 10z"
              clipRule="evenodd"
            />
          </svg>
          Recordings
        </button>

        {/* Header */}
        <div className="space-y-1.5">
          <div className="flex items-center gap-3">
            <h1 className="text-xl font-bold" style={{ color: 'var(--lumen-text-primary)' }}>
              {displayTitle}
            </h1>
            {isLive && (
              <span className="flex items-center gap-1.5 rounded-full bg-rose-500/15 px-2.5 py-1 text-[11px] font-medium text-rose-300">
                <span className="relative flex h-1.5 w-1.5">
                  <span className="absolute inset-0 animate-ping rounded-full bg-rose-400 opacity-75" />
                  <span className="relative h-1.5 w-1.5 rounded-full bg-rose-400" />
                </span>
                Live
              </span>
            )}
          </div>
          <div
            className="flex items-center gap-2.5 text-xs"
            style={{ color: 'var(--lumen-text-tertiary)' }}
          >
            <span>{formatSessionDate(session.createdAt)}</span>
            {session.durationMs != null && (
              <>
                <span>·</span>
                <span>{formatDuration(session.durationMs)}</span>
              </>
            )}
            {session.segmentCount > 0 && (
              <>
                <span>·</span>
                <span>{session.segmentCount} segments</span>
              </>
            )}
          </div>
        </div>

        {/* Tabs */}
        <div className="flex gap-1 rounded-xl p-1 glass w-fit">
          {(['summary', 'transcript', 'notes', 'audioPlayback', 'videoPlayback'] as const).map(
            (tab) => (
              <button
                key={tab}
                type="button"
                onClick={() => setTab(tab)}
                className={[
                  'rounded-lg px-4 py-1.5 text-sm font-medium transition-all',
                  activeTab === tab
                    ? 'bg-gradient-to-r from-indigo-500/30 to-fuchsia-500/20'
                    : 'hover:bg-white/[0.05]',
                ].join(' ')}
                style={{
                  color:
                    activeTab === tab ? 'var(--lumen-text-primary)' : 'var(--lumen-text-secondary)',
                }}
              >
                {tab === 'summary'
                  ? 'Summary'
                  : tab === 'transcript'
                    ? 'Transcript'
                    : tab === 'notes'
                      ? 'Notes'
                      : tab === 'audioPlayback'
                        ? 'Audio Playback'
                        : 'Video Playback'}
              </button>
            )
          )}
        </div>

        {/* Tab content */}
        {activeTab === 'summary' && <RecapTab />}
        {activeTab === 'transcript' && (
          <EchoTab
            meetingId={id ?? null}
            isLive={isLive}
            onSeek={(ms) => navigate(`/sessions/${id}/playback?t=${Math.floor(ms)}`)}
          />
        )}
        {activeTab === 'notes' && (
          <MarginsTab meetingId={id ?? null} isLive={isLive} elapsedMs={elapsedMs} />
        )}
        {activeTab === 'audioPlayback' && <PlaybackTab meetingId={id ?? null} />}
        {activeTab === 'videoPlayback' && <VideoPlaybackTab />}
      </div>
    </div>
  );
}

function RecapTab() {
  return (
    <div className="glass rounded-2xl p-8 text-center space-y-2">
      <div className="mx-auto flex h-10 w-10 items-center justify-center rounded-full bg-white/[0.06]">
        <svg
          viewBox="0 0 20 20"
          fill="currentColor"
          className="h-5 w-5"
          style={{ color: 'var(--lumen-text-tertiary)' }}
          aria-hidden="true"
        >
          <path
            fillRule="evenodd"
            d="M10 18a8 8 0 100-16 8 8 0 000 16zm.75-13a.75.75 0 00-1.5 0v5c0 .414.336.75.75.75h4a.75.75 0 000-1.5h-3.25V5z"
            clipRule="evenodd"
          />
        </svg>
      </div>
      <p className="text-sm font-medium" style={{ color: 'var(--lumen-text-primary)' }}>
        Summary coming soon
      </p>
      <p className="text-sm" style={{ color: 'var(--lumen-text-muted)' }}>
        Summary will appear here once transcription and analysis are complete.
      </p>
    </div>
  );
}

function EchoTab({
  meetingId,
  isLive,
  onSeek,
}: {
  meetingId: string | null;
  isLive: boolean;
  onSeek: (ms: number) => void;
}) {
  return (
    <div className="space-y-3">
      <div className="flex items-center gap-2">
        <h2
          className="text-xs font-semibold uppercase tracking-wider"
          style={{ color: 'var(--lumen-text-tertiary)' }}
        >
          Transcript
        </h2>
        {isLive && (
          <span className="text-[10px]" style={{ color: 'var(--lumen-text-muted)' }}>
            · streaming live
          </span>
        )}
      </div>
      <LiveTranscript meetingId={meetingId} onSeek={onSeek} />
    </div>
  );
}

function PlaybackTab({ meetingId }: { meetingId: string | null }) {
  const [audioSrc, setAudioSrc] = useState<string | null>(null);
  const [loading, setLoading] = useState(true);
  const [showTranscript, setShowTranscript] = useState(false);
  const [currentMs, setCurrentMs] = useState(0);
  const audioRef = useRef<HTMLAudioElement>(null);
  useTranscript(meetingId);

  useEffect(() => {
    if (!meetingId) {
      setAudioSrc(null);
      setLoading(false);
      return;
    }
    setLoading(true);
    invoke<string | null>('get_meeting_playback_path', { meeting_id: meetingId, meetingId })
      .then((path) => {
        setAudioSrc(path ? convertFileSrc(path) : null);
      })
      .catch(() => setAudioSrc(null))
      .finally(() => setLoading(false));
  }, [meetingId]);

  useEffect(() => {
    const query = new URLSearchParams(window.location.search);
    const t = Number(query.get('t') ?? '0');
    if (!Number.isFinite(t) || t <= 0) return;
    const targetSec = t / 1000;
    const timer = setTimeout(() => {
      if (!audioRef.current) return;
      audioRef.current.currentTime = targetSec;
    }, 150);
    return () => clearTimeout(timer);
  }, []);

  const seek = useCallback((ms: number) => {
    if (!audioRef.current) return;
    audioRef.current.currentTime = ms / 1000;
    audioRef.current.play().catch(() => {});
  }, []);

  return (
    <div className="space-y-4">
      <div className="glass rounded-2xl p-5 space-y-4">
        <div className="flex items-center justify-between">
          <h2 className="text-sm font-semibold" style={{ color: 'var(--lumen-text-primary)' }}>
            Recording Playback
          </h2>
          <button
            type="button"
            onClick={() => setShowTranscript((s) => !s)}
            className="rounded-lg px-3 py-1.5 text-xs font-medium hover:bg-white/[0.06]"
            style={{ color: 'var(--lumen-text-secondary)' }}
          >
            {showTranscript ? 'Hide Transcript' : 'Show Transcript'}
          </button>
        </div>
        {loading ? (
          <p className="text-sm" style={{ color: 'var(--lumen-text-muted)' }}>
            Preparing recording...
          </p>
        ) : audioSrc ? (
          <audio
            ref={audioRef}
            controls
            preload="metadata"
            src={audioSrc}
            className="w-full"
            onTimeUpdate={() => {
              if (audioRef.current) setCurrentMs(Math.floor(audioRef.current.currentTime * 1000));
            }}
          >
            <track kind="captions" label="Transcript captions" srcLang="en" />
          </audio>
        ) : (
          <p className="text-sm" style={{ color: 'var(--lumen-text-muted)' }}>
            Recording file is not available for this recording yet.
          </p>
        )}
      </div>
      {showTranscript && (
        <LiveTranscript meetingId={meetingId} onSeek={seek} activeMs={currentMs} />
      )}
    </div>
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

function MarginsTab({
  meetingId,
  isLive,
  elapsedMs,
}: {
  meetingId: string | null;
  isLive: boolean;
  elapsedMs: number;
}) {
  const { notes, loading, addNote, updateNote, deleteNote } = useMargins(meetingId);
  const [input, setInput] = useState('');
  const textareaRef = useRef<HTMLTextAreaElement>(null);
  const [editingId, setEditingId] = useState<string | null>(null);
  const [editValue, setEditValue] = useState('');

  const submit = useCallback(async () => {
    const text = input.trim();
    if (!text) return;
    setInput('');
    const ts = isLive ? elapsedMs : Date.now();
    await addNote(text, ts);
    textareaRef.current?.focus();
  }, [input, isLive, elapsedMs, addNote]);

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
        {isLive && (
          <span className="text-[10px] ml-auto" style={{ color: 'var(--lumen-text-muted)' }}>
            anchors to {formatDuration(elapsedMs)}
          </span>
        )}
      </div>

      {/* Notes */}
      {loading ? (
        <div className="space-y-2">
          {[1, 2].map((i) => (
            <div key={i} className="glass rounded-2xl px-5 py-4 animate-pulse">
              <div className="h-3 w-48 rounded bg-white/[0.06]" />
              <div className="mt-2 h-3 w-24 rounded bg-white/[0.04]" />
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
          <span className="text-[11px]" style={{ color: 'var(--lumen-text-muted)' }}>
            Private — never shared
          </span>
          <button
            type="button"
            onClick={() => void submit()}
            disabled={!input.trim()}
            className="rounded-xl px-4 py-1.5 text-sm font-medium transition-all bg-indigo-500/20 hover:bg-indigo-500/30 disabled:opacity-40 disabled:cursor-not-allowed"
            style={{ color: 'var(--lumen-text-primary)' }}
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
              className="rounded-lg p-1 hover:bg-white/[0.08]"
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
              className="rounded-lg p-1 hover:bg-rose-500/20 hover:text-rose-300 transition-colors"
              style={{ color: 'var(--lumen-text-tertiary)' }}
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

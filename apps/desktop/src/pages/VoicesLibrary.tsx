import { invoke } from '@tauri-apps/api/core';
import { useCallback, useEffect, useMemo, useState } from 'react';
import { useNavigate } from 'react-router-dom';
import { formatDuration, formatSessionDate } from '../hooks/useSessions.js';
import { fallbackMeetingTitle } from '../lib/meetingTitle.js';

interface VoiceLibraryProfile {
  id: string;
  name: string;
  sessionsAttended: number;
  totalSegments: number;
  totalSpeakingMs: number;
  firstSeenAt: number | null;
  lastSeenAt: number | null;
}

interface VoiceProfileSession {
  meetingId: string;
  title: string | null;
  createdAt: number;
  durationMs: number | null;
  speakingMs: number;
  segmentCount: number;
}

interface VoiceProfileSpeaker {
  speakerId: string;
  meetingId: string;
  title: string | null;
  speakerLabel: string;
  speakerName: string | null;
  speakingMs: number;
  segmentCount: number;
}

const PROFILES_PAGE_SIZE_DEFAULT = 10;
const DETAIL_PAGE_SIZE_DEFAULT = 8;

export function VoicesLibraryPage() {
  const navigate = useNavigate();
  const [profiles, setProfiles] = useState<VoiceLibraryProfile[]>([]);
  const [selectedId, setSelectedId] = useState<string | null>(null);
  const [sessions, setSessions] = useState<VoiceProfileSession[]>([]);
  const [speakers, setSpeakers] = useState<VoiceProfileSpeaker[]>([]);
  const [loading, setLoading] = useState(true);
  const [loadingSessions, setLoadingSessions] = useState(false);
  const [loadingSpeakers, setLoadingSpeakers] = useState(false);
  const [deleting, setDeleting] = useState(false);
  const [merging, setMerging] = useState(false);
  const [renaming, setRenaming] = useState(false);
  const [showDeleteConfirm, setShowDeleteConfirm] = useState(false);
  const [showMergeConfirm, setShowMergeConfirm] = useState(false);
  const [unlikingSpeakerId, setUnlinkingSpeakerId] = useState<string | null>(null);
  const [mergeTargetId, setMergeTargetId] = useState<string>('');
  const [mergeQuery, setMergeQuery] = useState('');
  const [draftName, setDraftName] = useState('');
  const [query, setQuery] = useState('');
  const [profilesPage, setProfilesPage] = useState(1);
  const [sessionsPage, setSessionsPage] = useState(1);
  const [speakersPage, setSpeakersPage] = useState(1);
  const [profilesPageSize, setProfilesPageSize] = useState(PROFILES_PAGE_SIZE_DEFAULT);
  const [sessionsPageSize, setSessionsPageSize] = useState(DETAIL_PAGE_SIZE_DEFAULT);
  const [speakersPageSize, setSpeakersPageSize] = useState(DETAIL_PAGE_SIZE_DEFAULT);
  const [actionMessage, setActionMessage] = useState<string | null>(null);
  const [actionError, setActionError] = useState<string | null>(null);

  const selected = useMemo(
    () => profiles.find((p) => p.id === selectedId) ?? null,
    [profiles, selectedId]
  );

  const filteredProfiles = useMemo(() => {
    const q = query.trim().toLowerCase();
    if (!q) return profiles;
    return profiles.filter((p) => p.name.toLowerCase().includes(q));
  }, [profiles, query]);

  const pagedProfiles = useMemo(() => {
    const totalPages = Math.max(1, Math.ceil(filteredProfiles.length / profilesPageSize));
    const page = Math.min(profilesPage, totalPages);
    const start = (page - 1) * profilesPageSize;
    return {
      page,
      totalPages,
      rows: filteredProfiles.slice(start, start + profilesPageSize),
    };
  }, [filteredProfiles, profilesPage, profilesPageSize]);

  const pagedSessions = useMemo(() => {
    const totalPages = Math.max(1, Math.ceil(sessions.length / sessionsPageSize));
    const page = Math.min(sessionsPage, totalPages);
    const start = (page - 1) * sessionsPageSize;
    return {
      page,
      totalPages,
      rows: sessions.slice(start, start + sessionsPageSize),
    };
  }, [sessions, sessionsPage, sessionsPageSize]);

  const pagedSpeakers = useMemo(() => {
    const totalPages = Math.max(1, Math.ceil(speakers.length / speakersPageSize));
    const page = Math.min(speakersPage, totalPages);
    const start = (page - 1) * speakersPageSize;
    return {
      page,
      totalPages,
      rows: speakers.slice(start, start + speakersPageSize),
    };
  }, [speakers, speakersPage, speakersPageSize]);

  const mergeCandidates = useMemo(() => {
    const q = mergeQuery.trim().toLowerCase();
    return profiles
      .filter((p) => p.id !== selected?.id)
      .filter((p) => (q ? p.name.toLowerCase().includes(q) : true))
      .slice(0, 8);
  }, [profiles, selected?.id, mergeQuery]);

  const overallStats = useMemo(() => {
    return {
      profiles: profiles.length,
      sessions: profiles.reduce((sum, p) => sum + p.sessionsAttended, 0),
      segments: profiles.reduce((sum, p) => sum + p.totalSegments, 0),
      speakingMs: profiles.reduce((sum, p) => sum + p.totalSpeakingMs, 0),
    };
  }, [profiles]);

  const loadProfileDetails = useCallback(async (profileId: string) => {
    const [sessionRows, speakerRows] = await Promise.all([
      invoke<VoiceProfileSession[]>('get_voice_profile_sessions', {
        voice_profile_id: profileId,
        voiceProfileId: profileId,
      }),
      invoke<VoiceProfileSpeaker[]>('get_voice_profile_speakers', {
        voice_profile_id: profileId,
        voiceProfileId: profileId,
      }),
    ]);
    setSessions(sessionRows);
    setSpeakers(speakerRows);
  }, []);

  const reloadProfiles = useCallback(() => {
    setLoading(true);
    invoke<VoiceLibraryProfile[]>('list_voice_library_profiles')
      .then((rows) => {
        setProfiles(rows);
        setSelectedId((prev) =>
          prev && rows.some((r) => r.id === prev) ? prev : (rows[0]?.id ?? null)
        );
      })
      .catch(() => setProfiles([]))
      .finally(() => setLoading(false));
  }, []);

  useEffect(() => {
    reloadProfiles();
  }, [reloadProfiles]);

  useEffect(() => {
    if (!selectedId) {
      setSessions([]);
      setSpeakers([]);
      return;
    }
    setLoadingSessions(true);
    setLoadingSpeakers(true);
    loadProfileDetails(selectedId)
      .catch(() => {
        setSessions([]);
        setSpeakers([]);
      })
      .finally(() => {
        setLoadingSessions(false);
        setLoadingSpeakers(false);
      });
  }, [selectedId, loadProfileDetails]);

  useEffect(() => {
    setDraftName(selected?.name ?? '');
    setMergeQuery('');
    setSessionsPage(1);
    setSpeakersPage(1);
  }, [selected?.name]);

  useEffect(() => {
    if (!selected || !profiles.some((p) => p.id === mergeTargetId && p.id !== selected.id)) {
      const fallback = profiles.find((p) => p.id !== selected?.id)?.id ?? '';
      setMergeTargetId(fallback);
    }
  }, [profiles, selected, mergeTargetId]);

  const renameSelected = async () => {
    if (!selected || renaming) return;
    const nextName = draftName.trim();
    if (!nextName || nextName === selected.name) return;
    setRenaming(true);
    setActionError(null);
    setActionMessage(null);
    try {
      await invoke('rename_voice_profile', {
        voiceProfileId: selected.id,
        name: nextName,
      });
      setProfiles((prev) => prev.map((p) => (p.id === selected.id ? { ...p, name: nextName } : p)));
      reloadProfiles();
      setActionMessage(`Renamed profile to "${nextName}".`);
    } catch (err) {
      const details = err instanceof Error ? err.message : String(err);
      setActionError(`Rename failed: ${details}`);
    } finally {
      setRenaming(false);
    }
  };

  const deleteSelected = async () => {
    if (!selected || deleting) return;
    setDeleting(true);
    setActionError(null);
    setActionMessage(null);
    const deletedId = selected.id;
    const deletedName = selected.name;
    try {
      await invoke('delete_voice_profile', {
        voiceProfileId: deletedId,
      });
      const next = profiles.filter((p) => p.id !== deletedId);
      setProfiles(next);
      setSelectedId(next[0]?.id ?? null);
      reloadProfiles();
      setSessions([]);
      setSpeakers([]);
      setActionMessage(`Deleted profile "${deletedName}".`);
    } catch (err) {
      const details = err instanceof Error ? err.message : String(err);
      setActionError(`Delete failed: ${details}`);
    } finally {
      setDeleting(false);
      setShowDeleteConfirm(false);
    }
  };

  const mergeSelectedIntoTarget = async () => {
    if (!selected || merging) return;
    if (!mergeTargetId || mergeTargetId === selected.id) {
      setActionError('Select a different target profile to merge into.');
      return;
    }
    const target = profiles.find((p) => p.id === mergeTargetId);
    if (!target) {
      setActionError('Selected merge target is no longer available. Please reselect.');
      return;
    }
    setMerging(true);
    setActionError(null);
    setActionMessage(null);
    const sourceId = selected.id;
    const targetId = target.id;
    const sourceName = selected.name;
    const targetName = target.name;
    try {
      await invoke('merge_voice_profiles', {
        sourceProfileId: sourceId,
        targetProfileId: targetId,
      });
      setProfiles((prev) => prev.filter((p) => p.id !== sourceId));
      setSelectedId(targetId);
      reloadProfiles();
      setSessions([]);
      setSpeakers([]);
      setActionMessage(`Merged "${sourceName}" into "${targetName}".`);
    } catch (err) {
      const details = err instanceof Error ? err.message : String(err);
      setActionError(`Merge failed: ${details}`);
    } finally {
      setMerging(false);
      setShowMergeConfirm(false);
    }
  };

  const unlinkSpeaker = async (speaker: VoiceProfileSpeaker) => {
    if (unlikingSpeakerId) return;
    const ok = window.confirm(
      `Remove "${speaker.speakerName ?? speaker.speakerLabel}" from this voice profile?\n\nThis speaker in that session will no longer be linked to this global profile.`
    );
    if (!ok) return;
    setUnlinkingSpeakerId(speaker.speakerId);
    setActionError(null);
    setActionMessage(null);
    try {
      await invoke('unlink_speaker_from_voice_profile', {
        speakerId: speaker.speakerId,
      });
      setSpeakers((prev) => prev.filter((sp) => sp.speakerId !== speaker.speakerId));
      reloadProfiles();
      if (selectedId) {
        await loadProfileDetails(selectedId);
      }
      setActionMessage(`Unlinked "${speaker.speakerName ?? speaker.speakerLabel}".`);
    } catch (err) {
      const details = err instanceof Error ? err.message : String(err);
      setActionError(`Unlink failed: ${details}`);
    } finally {
      setUnlinkingSpeakerId(null);
    }
  };

  return (
    <div className="h-full overflow-y-auto px-6 py-5">
      <div className="mx-auto max-w-6xl space-y-4">
        <div className="glass rounded-2xl p-4">
          <h1 className="text-xl font-semibold" style={{ color: 'var(--lumen-text-primary)' }}>
            Voices Library
          </h1>
          <p className="mt-1 text-sm" style={{ color: 'var(--lumen-text-secondary)' }}>
            Global speaker memory across sessions, with merge/split tools for cleanup.
          </p>
          <div className="mt-3 grid grid-cols-2 gap-2 md:grid-cols-4">
            <Stat label="Profiles" value={String(overallStats.profiles)} />
            <Stat label="Sessions linked" value={String(overallStats.sessions)} />
            <Stat label="Segments linked" value={String(overallStats.segments)} />
            <Stat label="Total speaking" value={formatDuration(overallStats.speakingMs)} />
          </div>
          {actionMessage && (
            <p className="mt-2 text-xs" style={{ color: 'var(--lumen-text-secondary)' }}>
              {actionMessage}
            </p>
          )}
          {actionError && (
            <p className="mt-2 text-xs" style={{ color: 'rgb(251 113 133)' }}>
              {actionError}
            </p>
          )}
        </div>

        <div className="grid grid-cols-1 gap-4 lg:grid-cols-[280px_minmax(0,1fr)]">
          <div className="glass rounded-2xl p-3">
            <input
              value={query}
              onChange={(e) => {
                setQuery(e.target.value);
                setProfilesPage(1);
              }}
              placeholder="Search speakers..."
              className="mb-2 w-full rounded-lg border border-white/[0.12] bg-transparent px-3 py-2 text-sm outline-none"
              style={{ color: 'var(--lumen-text-primary)' }}
            />
            {loading ? (
              <p className="text-xs" style={{ color: 'var(--lumen-text-muted)' }}>
                Loading profiles…
              </p>
            ) : filteredProfiles.length === 0 ? (
              <p className="text-xs" style={{ color: 'var(--lumen-text-muted)' }}>
                No matching profiles.
              </p>
            ) : (
              <div className="max-h-[60vh] space-y-1 overflow-y-auto pr-1">
                {pagedProfiles.rows.map((p) => (
                  <button
                    key={p.id}
                    type="button"
                    onClick={() => setSelectedId(p.id)}
                    className="w-full rounded-lg px-3 py-2 text-left hover:bg-white/[0.06]"
                    style={{
                      background:
                        selectedId === p.id ? 'var(--lumen-glass-fill-strong)' : 'transparent',
                    }}
                  >
                    <p className="truncate text-sm" style={{ color: 'var(--lumen-text-primary)' }}>
                      {p.name}
                    </p>
                    <p className="text-[11px]" style={{ color: 'var(--lumen-text-muted)' }}>
                      {p.sessionsAttended} sessions · {formatDuration(p.totalSpeakingMs)}
                    </p>
                  </button>
                ))}
              </div>
            )}
            {!loading && (
              <Pager
                page={pagedProfiles.page}
                totalPages={pagedProfiles.totalPages}
                pageSize={profilesPageSize}
                onPageSizeChange={setProfilesPageSize}
                onPrev={() => setProfilesPage((p) => Math.max(1, p - 1))}
                onNext={() => setProfilesPage((p) => Math.min(pagedProfiles.totalPages, p + 1))}
              />
            )}
          </div>

          <div className="glass rounded-2xl p-4">
            {!selected ? (
              <p className="text-sm" style={{ color: 'var(--lumen-text-muted)' }}>
                Select a speaker profile to view details.
              </p>
            ) : (
              <div className="space-y-4">
                <div className="flex flex-wrap items-center gap-2">
                  <input
                    value={draftName}
                    onChange={(e) => setDraftName(e.target.value)}
                    className="min-w-[200px] flex-1 rounded-lg border border-white/[0.12] bg-transparent px-3 py-2 text-sm outline-none"
                    style={{ color: 'var(--lumen-text-primary)' }}
                  />
                  <button
                    type="button"
                    onClick={() => void renameSelected()}
                    disabled={
                      renaming || draftName.trim() === '' || draftName.trim() === selected.name
                    }
                    className="rounded-lg px-3 py-2 text-xs hover:bg-white/[0.08] disabled:opacity-50"
                    style={{ color: 'var(--lumen-text-tertiary)' }}
                  >
                    {renaming ? 'Saving…' : 'Rename'}
                  </button>
                  <button
                    type="button"
                    onClick={() => setShowDeleteConfirm(true)}
                    disabled={deleting}
                    className="rounded-lg px-3 py-2 text-xs hover:bg-rose-500/20 disabled:opacity-50"
                    style={{ color: 'var(--lumen-text-tertiary)' }}
                  >
                    {deleting ? 'Deleting…' : 'Delete'}
                  </button>
                </div>

                <div className="grid grid-cols-2 gap-2 text-[11px] md:grid-cols-4">
                  <Stat label="Total sessions" value={String(selected.sessionsAttended)} />
                  <Stat label="Total segments" value={String(selected.totalSegments)} />
                  <Stat label="Speaking time" value={formatDuration(selected.totalSpeakingMs)} />
                  <Stat
                    label="Last seen"
                    value={selected.lastSeenAt ? formatSessionDate(selected.lastSeenAt) : '—'}
                  />
                </div>

                <div className="rounded-xl border border-white/[0.08] p-3">
                  <p
                    className="mb-2 text-xs font-medium"
                    style={{ color: 'var(--lumen-text-tertiary)' }}
                  >
                    Cleanup duplicates
                  </p>
                  <div className="space-y-2">
                    <input
                      value={mergeQuery}
                      onChange={(e) => setMergeQuery(e.target.value)}
                      placeholder="Search target speaker..."
                      className="w-full rounded-md border border-white/[0.12] bg-transparent px-2 py-2 text-xs outline-none"
                      style={{ color: 'var(--lumen-text-primary)' }}
                      disabled={merging || profiles.length < 2}
                    />
                    <div className="max-h-28 space-y-1 overflow-y-auto pr-1">
                      {mergeCandidates.map((p) => (
                        <button
                          key={p.id}
                          type="button"
                          onClick={() => setMergeTargetId(p.id)}
                          className="flex w-full items-center justify-between rounded px-2 py-1 text-left text-xs hover:bg-white/[0.06]"
                          style={{
                            color: 'var(--lumen-text-secondary)',
                            background:
                              mergeTargetId === p.id
                                ? 'var(--lumen-glass-fill-strong)'
                                : 'transparent',
                          }}
                        >
                          <span className="truncate">{p.name}</span>
                          {mergeTargetId === p.id && <span>Selected</span>}
                        </button>
                      ))}
                      {mergeCandidates.length === 0 && (
                        <p className="text-[11px]" style={{ color: 'var(--lumen-text-muted)' }}>
                          No matching target profiles.
                        </p>
                      )}
                    </div>
                  </div>
                  <div className="mt-2 flex items-center justify-end gap-2">
                    <button
                      type="button"
                      onClick={() => setShowMergeConfirm(true)}
                      disabled={merging || !mergeTargetId || profiles.length < 2}
                      className="rounded-md px-3 py-2 text-xs hover:bg-white/[0.08] disabled:opacity-50"
                      style={{ color: 'var(--lumen-text-tertiary)' }}
                    >
                      {merging ? 'Merging…' : 'Merge'}
                    </button>
                  </div>
                </div>

                <div className="grid grid-cols-1 gap-3 xl:grid-cols-2">
                  <div className="rounded-xl border border-white/[0.08] p-3">
                    <p
                      className="mb-2 text-xs font-medium"
                      style={{ color: 'var(--lumen-text-tertiary)' }}
                    >
                      Associated sessions
                    </p>
                    {loadingSessions ? (
                      <p className="text-xs" style={{ color: 'var(--lumen-text-muted)' }}>
                        Loading sessions…
                      </p>
                    ) : sessions.length === 0 ? (
                      <p className="text-xs" style={{ color: 'var(--lumen-text-muted)' }}>
                        No associated sessions.
                      </p>
                    ) : (
                      <div className="max-h-72 space-y-1 overflow-y-auto pr-1">
                        {pagedSessions.rows.map((s) => (
                          <button
                            key={s.meetingId}
                            type="button"
                            onClick={() => navigate(`/sessions/${s.meetingId}`)}
                            className="flex w-full items-center justify-between rounded px-2 py-1.5 text-left hover:bg-white/[0.06]"
                          >
                            <span
                              className="truncate text-xs"
                              style={{ color: 'var(--lumen-text-secondary)' }}
                            >
                              {s.title ?? fallbackMeetingTitle(s.meetingId)}
                            </span>
                            <span
                              className="text-[10px]"
                              style={{ color: 'var(--lumen-text-muted)' }}
                            >
                              {formatSessionDate(s.createdAt)}
                            </span>
                          </button>
                        ))}
                      </div>
                    )}
                    {sessions.length > 0 && (
                      <Pager
                        page={pagedSessions.page}
                        totalPages={pagedSessions.totalPages}
                        pageSize={sessionsPageSize}
                        onPageSizeChange={setSessionsPageSize}
                        onPrev={() => setSessionsPage((p) => Math.max(1, p - 1))}
                        onNext={() =>
                          setSessionsPage((p) => Math.min(pagedSessions.totalPages, p + 1))
                        }
                      />
                    )}
                  </div>

                  <div className="rounded-xl border border-white/[0.08] p-3">
                    <p
                      className="mb-2 text-xs font-medium"
                      style={{ color: 'var(--lumen-text-tertiary)' }}
                    >
                      Session speaker links
                    </p>
                    {loadingSpeakers ? (
                      <p className="text-xs" style={{ color: 'var(--lumen-text-muted)' }}>
                        Loading speaker links…
                      </p>
                    ) : speakers.length === 0 ? (
                      <p className="text-xs" style={{ color: 'var(--lumen-text-muted)' }}>
                        No speaker links for this profile.
                      </p>
                    ) : (
                      <div className="max-h-72 space-y-1 overflow-y-auto pr-1">
                        {pagedSpeakers.rows.map((sp) => (
                          <div
                            key={sp.speakerId}
                            className="flex items-center justify-between rounded px-2 py-1.5 hover:bg-white/[0.06]"
                          >
                            <button
                              type="button"
                              onClick={() => navigate(`/sessions/${sp.meetingId}`)}
                              className="min-w-0 flex-1 text-left"
                            >
                              <p
                                className="truncate text-xs"
                                style={{ color: 'var(--lumen-text-secondary)' }}
                              >
                                {sp.speakerName ?? sp.speakerLabel}
                              </p>
                              <p
                                className="truncate text-[10px]"
                                style={{ color: 'var(--lumen-text-muted)' }}
                              >
                                {sp.title ?? fallbackMeetingTitle(sp.meetingId)} ·{' '}
                                {formatDuration(sp.speakingMs)}
                              </p>
                            </button>
                            <button
                              type="button"
                              onClick={() => void unlinkSpeaker(sp)}
                              disabled={unlikingSpeakerId === sp.speakerId}
                              className="ml-2 rounded px-2 py-1 text-[10px] hover:bg-amber-500/20 disabled:opacity-50"
                              style={{ color: 'var(--lumen-text-tertiary)' }}
                            >
                              {unlikingSpeakerId === sp.speakerId ? 'Removing…' : 'Unlink'}
                            </button>
                          </div>
                        ))}
                      </div>
                    )}
                    {speakers.length > 0 && (
                      <Pager
                        page={pagedSpeakers.page}
                        totalPages={pagedSpeakers.totalPages}
                        pageSize={speakersPageSize}
                        onPageSizeChange={setSpeakersPageSize}
                        onPrev={() => setSpeakersPage((p) => Math.max(1, p - 1))}
                        onNext={() =>
                          setSpeakersPage((p) => Math.min(pagedSpeakers.totalPages, p + 1))
                        }
                      />
                    )}
                  </div>
                </div>
              </div>
            )}
          </div>
        </div>
      </div>
      {showDeleteConfirm && selected && (
        <dialog
          open
          className="fixed inset-0 z-[999] m-0 flex h-full w-full items-center justify-center bg-black/50 px-4"
          onClick={(e) => {
            if (e.target === e.currentTarget && !deleting) setShowDeleteConfirm(false);
          }}
          onKeyDown={(e) => {
            if (e.key === 'Escape' && !deleting) setShowDeleteConfirm(false);
          }}
          aria-label="Delete speaker profile confirmation"
        >
          <div className="glass w-full max-w-md rounded-2xl p-5 space-y-3">
            <h3 className="text-sm font-semibold" style={{ color: 'var(--lumen-text-primary)' }}>
              Delete this speaker profile?
            </h3>
            <p className="text-sm" style={{ color: 'var(--lumen-text-muted)' }}>
              This will remove voice memory for "{selected.name}" across sessions.
            </p>
            <div className="flex justify-end gap-2">
              <button
                type="button"
                onClick={() => setShowDeleteConfirm(false)}
                disabled={deleting}
                className="rounded-lg px-3 py-1.5 text-xs font-medium hover:bg-white/[0.08] disabled:opacity-50 disabled:cursor-not-allowed"
                style={{ color: 'var(--lumen-text-secondary)' }}
              >
                Cancel
              </button>
              <button
                type="button"
                onClick={() => void deleteSelected()}
                disabled={deleting}
                className="rounded-lg px-3 py-1.5 text-xs font-medium bg-rose-500/20 text-rose-300 hover:bg-rose-500/30 disabled:opacity-50 disabled:cursor-not-allowed"
              >
                {deleting ? 'Deleting...' : 'Delete'}
              </button>
            </div>
          </div>
        </dialog>
      )}
      {showMergeConfirm && selected && (
        <dialog
          open
          className="fixed inset-0 z-[999] m-0 flex h-full w-full items-center justify-center bg-black/50 px-4"
          onClick={(e) => {
            if (e.target === e.currentTarget && !merging) setShowMergeConfirm(false);
          }}
          onKeyDown={(e) => {
            if (e.key === 'Escape' && !merging) setShowMergeConfirm(false);
          }}
          aria-label="Merge speaker profile confirmation"
        >
          <div className="glass w-full max-w-md rounded-2xl p-5 space-y-3">
            <h3 className="text-sm font-semibold" style={{ color: 'var(--lumen-text-primary)' }}>
              Merge speaker profiles?
            </h3>
            <p className="text-sm" style={{ color: 'var(--lumen-text-muted)' }}>
              Merge "{selected.name}" into "
              {profiles.find((p) => p.id === mergeTargetId)?.name ?? 'selected target'}"?
            </p>
            <div className="flex justify-end gap-2">
              <button
                type="button"
                onClick={() => setShowMergeConfirm(false)}
                disabled={merging}
                className="rounded-lg px-3 py-1.5 text-xs font-medium hover:bg-white/[0.08] disabled:opacity-50 disabled:cursor-not-allowed"
                style={{ color: 'var(--lumen-text-secondary)' }}
              >
                Cancel
              </button>
              <button
                type="button"
                onClick={() => void mergeSelectedIntoTarget()}
                disabled={merging}
                className="rounded-lg px-3 py-1.5 text-xs font-medium bg-indigo-500/20 hover:bg-indigo-500/30 disabled:opacity-50 disabled:cursor-not-allowed"
                style={{ color: 'var(--lumen-text-primary)' }}
              >
                {merging ? 'Merging...' : 'Merge'}
              </button>
            </div>
          </div>
        </dialog>
      )}
    </div>
  );
}

function Stat({ label, value }: { label: string; value: string }) {
  return (
    <div
      className="rounded-md px-2 py-1.5"
      style={{ background: 'var(--lumen-glass-fill-strong)' }}
    >
      <p className="text-[10px]" style={{ color: 'var(--lumen-text-tertiary)' }}>
        {label}
      </p>
      <p className="text-[11px] font-medium" style={{ color: 'var(--lumen-text-primary)' }}>
        {value}
      </p>
    </div>
  );
}

function Pager({
  page,
  totalPages,
  pageSize,
  onPageSizeChange,
  onPrev,
  onNext,
}: {
  page: number;
  totalPages: number;
  pageSize: number;
  onPageSizeChange: (size: number) => void;
  onPrev: () => void;
  onNext: () => void;
}) {
  return (
    <div className="mt-2 flex items-center justify-end gap-2">
      <select
        value={pageSize}
        onChange={(e) => onPageSizeChange(Number(e.target.value))}
        className="rounded-md border border-white/[0.12] bg-transparent px-1.5 py-1 text-[10px] outline-none"
        style={{ color: 'var(--lumen-text-tertiary)' }}
      >
        <option value={5}>5</option>
        <option value={8}>8</option>
        <option value={10}>10</option>
        <option value={20}>20</option>
      </select>
      <button
        type="button"
        onClick={onPrev}
        disabled={page <= 1}
        className="rounded-md px-2 py-1 text-[11px] hover:bg-white/[0.08] disabled:opacity-50"
        style={{ color: 'var(--lumen-text-tertiary)' }}
      >
        Prev
      </button>
      <span className="text-[11px]" style={{ color: 'var(--lumen-text-muted)' }}>
        {page}/{totalPages}
      </span>
      <button
        type="button"
        onClick={onNext}
        disabled={page >= totalPages}
        className="rounded-md px-2 py-1 text-[11px] hover:bg-white/[0.08] disabled:opacity-50"
        style={{ color: 'var(--lumen-text-tertiary)' }}
      >
        Next
      </button>
    </div>
  );
}

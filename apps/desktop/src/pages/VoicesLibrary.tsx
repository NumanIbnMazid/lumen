import { listen } from '@tauri-apps/api/event';
import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { useNavigate } from 'react-router-dom';
import { AcousticEngineDiagnostics } from '../components/AcousticEngineDiagnostics.js';
import { SpeakerAvatar } from '../components/SpeakerAvatar.js';
import { SpeakerIdentityLegend } from '../components/SpeakerIdentityLegend.js';
import { SpeakerStudioEmptyState } from '../components/SpeakerStudioEmptyState.js';
import { PageHeader } from '../components/ui/index.js';
import { formatDuration, formatSessionDate } from '../hooks/useSessions.js';
import { invokeWithFeedback } from '../lib/invokeWithFeedback.js';
import { fallbackMeetingTitle } from '../lib/meetingTitle.js';
import { pluralize } from '../lib/pluralize.js';
import { hasDuplicateProfileName } from '../lib/voiceProfileNames.js';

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
  const [loadFailed, setLoadFailed] = useState(false);
  const [loadingSessions, setLoadingSessions] = useState(false);
  const [loadingSpeakers, setLoadingSpeakers] = useState(false);
  const [deleting, setDeleting] = useState(false);
  const [merging, setMerging] = useState(false);
  const [renaming, setRenaming] = useState(false);
  const [wiping, setWiping] = useState(false);
  const [showDeleteConfirm, setShowDeleteConfirm] = useState(false);
  const [showMergeConfirm, setShowMergeConfirm] = useState(false);
  const [showWipeConfirm, setShowWipeConfirm] = useState(false);
  const resetButtonRef = useRef<HTMLButtonElement>(null);
  const wipeCancelRef = useRef<HTMLButtonElement>(null);
  const wipeConfirmWasOpen = useRef(false);
  // The reset button is replaced by its confirmation, which dropped keyboard
  // focus onto the page. Focus goes to Cancel, the safe answer, and back to the
  // button when the confirmation closes (LUM-0302 review) — but only if focus
  // went down with it. A failed wipe opens the error dialog and focuses it
  // first, and pulling focus back behind that dialog would strand the reader.
  useEffect(() => {
    if (showWipeConfirm) {
      wipeCancelRef.current?.focus();
    } else if (wipeConfirmWasOpen.current) {
      const active = document.activeElement;
      if (active === null || active === document.body || active === document.documentElement) {
        resetButtonRef.current?.focus();
      }
    }
    wipeConfirmWasOpen.current = showWipeConfirm;
  }, [showWipeConfirm]);
  const [showMerge, setShowMerge] = useState(false);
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

  // Each profile opens with the merge question closed.
  // biome-ignore lint/correctness/useExhaustiveDependencies: collapse on every change of selection
  useEffect(() => {
    setShowMerge(false);
  }, [selectedId]);

  const selected = useMemo(
    () => profiles.find((p) => p.id === selectedId) ?? null,
    [profiles, selectedId]
  );

  const filteredProfiles = useMemo(() => {
    const q = query.trim().toLowerCase();
    if (!q) return profiles;
    return profiles.filter((p) => p.name.toLowerCase().includes(q));
  }, [profiles, query]);

  // Stable colour order for the profile avatars: index in the full library
  // list drives the palette slot, so each named voice keeps the SAME colour as
  // its transcript chips (speakerColor hashes ids not present in the order).
  const profileOrder = useMemo(() => profiles.map((p) => p.id), [profiles]);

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

  const loadProfileDetails = useCallback(async (profileId: string, isActive: () => boolean) => {
    const sessionsR = await invokeWithFeedback<VoiceProfileSession[]>(
      'get_voice_profile_sessions',
      {
        voice_profile_id: profileId,
        voiceProfileId: profileId,
      }
    );
    const speakersR = await invokeWithFeedback<VoiceProfileSpeaker[]>(
      'get_voice_profile_speakers',
      {
        voice_profile_id: profileId,
        voiceProfileId: profileId,
      }
    );
    // A slower load for a previously-selected profile must not overwrite the
    // panel after the user has switched to another profile (data would then
    // mismatch the header — and Unlink/navigate would act on the wrong voice).
    if (!isActive()) return;
    if (!sessionsR.ok || !speakersR.ok) {
      setSessions([]);
      setSpeakers([]);
      return;
    }
    setSessions(sessionsR.data ?? []);
    setSpeakers(speakersR.data ?? []);
  }, []);

  const reloadProfiles = useCallback(async () => {
    setLoading(true);
    const r = await invokeWithFeedback<VoiceLibraryProfile[]>('list_voice_library_profiles');
    if (r.ok) {
      const rows = r.data;
      setLoadFailed(false);
      setProfiles(rows);
      setSelectedId((prev) =>
        prev && rows.some((row) => row.id === prev) ? prev : (rows[0]?.id ?? null)
      );
    } else {
      // A load failure must NOT masquerade as an empty library (which would show
      // first-run onboarding and hide an existing library behind a transient
      // error). Keep the last profiles and flag the error instead.
      setLoadFailed(true);
    }
    setLoading(false);
  }, []);

  useEffect(() => {
    void reloadProfiles();
  }, [reloadProfiles]);

  useEffect(() => {
    let unlisten: (() => void) | null = null;
    void listen<string>('speaker-updated', () => {
      void reloadProfiles();
    }).then((fn) => {
      unlisten = fn;
    });
    return () => {
      unlisten?.();
    };
  }, [reloadProfiles]);

  useEffect(() => {
    if (!selectedId) {
      setSessions([]);
      setSpeakers([]);
      return;
    }
    let active = true;
    setLoadingSessions(true);
    setLoadingSpeakers(true);
    loadProfileDetails(selectedId, () => active)
      .catch(() => {
        if (!active) return;
        setSessions([]);
        setSpeakers([]);
      })
      .finally(() => {
        if (!active) return;
        setLoadingSessions(false);
        setLoadingSpeakers(false);
      });
    return () => {
      active = false;
    };
  }, [selectedId, loadProfileDetails]);

  // Reset the rename draft, merge query, and detail pagination on profile SWITCH
  // (keyed on selectedId, not selected.name): renaming the current profile must
  // not reset your sessions/speakers pagination, and switching between two
  // same-named profiles must still reset a half-typed rename draft.
  // biome-ignore lint/correctness/useExhaustiveDependencies: intentional — run only on profile switch
  useEffect(() => {
    setDraftName(selected?.name ?? '');
    setMergeQuery('');
    setSessionsPage(1);
    setSpeakersPage(1);
  }, [selectedId]);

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
    // Block a collision: two profiles with the same name are indistinguishable in
    // the list, the merge picker, and the transcript speaker picker.
    if (hasDuplicateProfileName(profiles, selected.id, nextName)) {
      setActionError(`Another profile is already named “${nextName}”.`);
      setActionMessage(null);
      return;
    }
    setRenaming(true);
    setActionError(null);
    setActionMessage(null);
    const ren = await invokeWithFeedback<void>('rename_voice_profile', {
      voiceProfileId: selected.id,
      name: nextName,
    });
    if (ren.ok) {
      setProfiles((prev) => prev.map((p) => (p.id === selected.id ? { ...p, name: nextName } : p)));
      void reloadProfiles();
      setActionMessage(`Renamed profile to "${nextName}".`);
    }
    setRenaming(false);
  };

  const deleteSelected = async () => {
    if (!selected || deleting) return;
    setDeleting(true);
    setActionError(null);
    setActionMessage(null);
    const deletedId = selected.id;
    const deletedName = selected.name;
    const del = await invokeWithFeedback<void>('delete_voice_profile', {
      voiceProfileId: deletedId,
    });
    if (del.ok) {
      const next = profiles.filter((p) => p.id !== deletedId);
      setProfiles(next);
      setSelectedId(next[0]?.id ?? null);
      void reloadProfiles();
      setSessions([]);
      setSpeakers([]);
      setActionMessage(`Deleted profile "${deletedName}".`);
    }
    setDeleting(false);
    setShowDeleteConfirm(false);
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
    const merged = await invokeWithFeedback<void>('merge_voice_profiles', {
      sourceProfileId: sourceId,
      targetProfileId: targetId,
    });
    if (merged.ok) {
      setProfiles((prev) => prev.filter((p) => p.id !== sourceId));
      setSelectedId(targetId);
      void reloadProfiles();
      setSessions([]);
      setSpeakers([]);
      setActionMessage(`Merged "${sourceName}" into "${targetName}".`);
    }
    setMerging(false);
    setShowMergeConfirm(false);
  };

  const wipeAllVoiceData = async () => {
    if (wiping) return;
    setWiping(true);
    setActionError(null);
    setActionMessage(null);
    const r = await invokeWithFeedback<{
      voiceProfiles: number;
      voiceEmbeddings: number;
      voiceProfileIdentifiers: number;
      affectedMeetings: string[];
    }>('wipe_all_voice_data');
    if (r.ok) {
      setProfiles([]);
      setSelectedId(null);
      setSessions([]);
      setSpeakers([]);
      void reloadProfiles();
      const parts: string[] = [];
      if (r.data.voiceProfiles > 0) parts.push(`${r.data.voiceProfiles} profile(s)`);
      if (r.data.voiceEmbeddings > 0) parts.push(`${r.data.voiceEmbeddings} embedding(s)`);
      if (r.data.voiceProfileIdentifiers > 0)
        parts.push(`${r.data.voiceProfileIdentifiers} voice identifier(s)`);
      setActionMessage(
        parts.length
          ? `Wiped ${parts.join(', ')}. Cloud sync will propagate the deletion.`
          : 'Already empty. Cloud sync was triggered to verify remote is clean.'
      );
    }
    setWiping(false);
    setShowWipeConfirm(false);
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
    const un = await invokeWithFeedback<void>('unlink_speaker_from_voice_profile', {
      speakerId: speaker.speakerId,
    });
    if (un.ok) {
      setSpeakers((prev) => prev.filter((sp) => sp.speakerId !== speaker.speakerId));
      void reloadProfiles();
      if (selectedId) {
        // Explicit refresh of the current selection after an unlink — always apply.
        await loadProfileDetails(selectedId, () => true);
      }
      setActionMessage(`Unlinked "${speaker.speakerName ?? speaker.speakerLabel}".`);
    }
    setUnlinkingSpeakerId(null);
  };

  const libraryEmpty = !loading && !loadFailed && profiles.length === 0;

  return (
    <div className="h-full overflow-y-auto px-6 py-5">
      <div className="mx-auto max-w-6xl space-y-4">
        <div className="glass rounded-2xl p-4">
          <PageHeader
            title="Speaker Studio"
            subtitle="Your voice library across every meeting. Name a speaker in any meeting and their voice is kept here, so Lumen can recognise them next time."
          />
          <div className="mt-3 grid grid-cols-2 gap-2 md:grid-cols-4">
            <Stat label="Profiles" value={String(overallStats.profiles)} />
            <Stat label="Sessions linked" value={String(overallStats.sessions)} />
            <Stat label="Segments linked" value={String(overallStats.segments)} />
            <Stat label="Total speaking" value={formatDuration(overallStats.speakingMs)} />
          </div>
          <AcousticEngineDiagnostics />
          {actionMessage && (
            <p className="mt-2 text-xs" style={{ color: 'var(--lumen-text-secondary)' }}>
              {actionMessage}
            </p>
          )}
          {actionError && (
            <p className="mt-2 text-xs" style={{ color: 'var(--lumen-error)' }}>
              {actionError}
            </p>
          )}
        </div>

        {/* Open while the library is empty, where it explains what will appear;
            a one-line question once there are voices to show. The key starts it
            afresh when that changes. */}
        <SpeakerIdentityLegend
          key={libraryEmpty ? 'empty' : 'library'}
          defaultOpen={libraryEmpty}
        />

        {loadFailed ? (
          <div className="glass rounded-2xl p-6 text-center">
            <p className="text-sm" style={{ color: 'var(--lumen-text-primary)' }}>
              Couldn’t load your voice library.
            </p>
            <p className="mt-1 text-xs" style={{ color: 'var(--lumen-text-secondary)' }}>
              This is usually temporary. Your saved voices are safe.
            </p>
            <button
              type="button"
              onClick={() => void reloadProfiles()}
              className="mt-3 rounded-lg px-3 py-2 text-sm lumen-interactive-hover"
              style={{
                background: 'var(--lumen-glass-fill-strong)',
                color: 'var(--lumen-text-primary)',
              }}
            >
              Retry
            </button>
          </div>
        ) : !loading && profiles.length === 0 ? (
          <SpeakerStudioEmptyState onGoToLive={() => navigate('/')} />
        ) : (
          <div className="grid grid-cols-1 gap-4 lg:grid-cols-[280px_minmax(0,1fr)]">
            <div className="glass rounded-2xl p-3">
              <input
                value={query}
                onChange={(e) => {
                  setQuery(e.target.value);
                  setProfilesPage(1);
                }}
                placeholder="Search speakers..."
                className="mb-2 w-full rounded-lg border border-[var(--lumen-glass-border-strong)] bg-transparent px-3 py-2 text-sm outline-none"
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
                      className="flex w-full items-center gap-2.5 rounded-lg px-3 py-2 text-left lumen-interactive-hover"
                      style={{
                        background:
                          selectedId === p.id ? 'var(--lumen-glass-fill-strong)' : 'transparent',
                      }}
                    >
                      <SpeakerAvatar
                        name={p.name}
                        speakerId={p.id}
                        order={profileOrder}
                        size={26}
                      />
                      <span className="min-w-0 flex-1">
                        <span
                          className="block truncate text-sm"
                          style={{ color: 'var(--lumen-text-primary)' }}
                        >
                          {p.name}
                        </span>
                        <span
                          className="block text-[11px]"
                          style={{ color: 'var(--lumen-text-muted)' }}
                        >
                          {pluralize(p.sessionsAttended, 'session')} ·{' '}
                          {formatDuration(p.totalSpeakingMs)}
                        </span>
                      </span>
                    </button>
                  ))}
                </div>
              )}
              {!loading && (
                <Pager
                  page={pagedProfiles.page}
                  totalPages={pagedProfiles.totalPages}
                  pageSize={profilesPageSize}
                  onPageSizeChange={(s) => {
                    setProfilesPageSize(s);
                    setProfilesPage(1);
                  }}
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
                    <SpeakerAvatar
                      name={selected.name}
                      speakerId={selected.id}
                      order={profileOrder}
                      size={34}
                    />
                    <input
                      value={draftName}
                      onChange={(e) => setDraftName(e.target.value)}
                      aria-label={`Rename ${selected.name}`}
                      className="min-w-[200px] flex-1 rounded-lg border border-[var(--lumen-glass-border-strong)] bg-transparent px-3 py-2 text-sm outline-none"
                      style={{ color: 'var(--lumen-text-primary)' }}
                    />
                    <button
                      type="button"
                      onClick={() => void renameSelected()}
                      disabled={
                        renaming || draftName.trim() === '' || draftName.trim() === selected.name
                      }
                      className="rounded-lg px-3 py-2 text-xs lumen-interactive-hover disabled:opacity-50"
                      style={{ color: 'var(--lumen-text-tertiary)' }}
                    >
                      {renaming ? 'Saving…' : 'Rename'}
                    </button>
                    <button
                      type="button"
                      onClick={() => setShowDeleteConfirm(true)}
                      disabled={deleting}
                      // The colour is a class, not a style, so the danger hover can
                      // deepen it: the neutral hover fill left it at 4.08:1 on
                      // Daybreak (LUM-0302 review).
                      className="rounded-lg px-3 py-2 text-xs text-[var(--lumen-error)] lumen-danger-hover disabled:opacity-50"
                    >
                      {deleting ? 'Deleting…' : 'Delete…'}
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

                  {/* Merging is rare and cannot be undone, so it waits behind its question
                      instead of filling every profile (LUM-0302). */}
                  <div className="rounded-xl border border-[var(--lumen-glass-border)] p-3">
                    <button
                      type="button"
                      aria-expanded={showMerge}
                      aria-controls="voice-profile-merge"
                      onClick={() => setShowMerge((open) => !open)}
                      disabled={profiles.length < 2}
                      className="flex w-full items-center justify-between rounded px-1 py-1 text-left text-xs font-medium lumen-interactive-hover disabled:opacity-50"
                      style={{ color: 'var(--lumen-text-secondary)' }}
                    >
                      <span>Same person as another profile? Merge them</span>
                      <span aria-hidden="true">{showMerge ? '−' : '+'}</span>
                    </button>
                    <div id="voice-profile-merge" hidden={!showMerge} className="mt-2">
                      <div className="space-y-2">
                        <input
                          value={mergeQuery}
                          onChange={(e) => setMergeQuery(e.target.value)}
                          placeholder="Search target speaker..."
                          className="w-full rounded-md border border-[var(--lumen-glass-border-strong)] bg-transparent px-2 py-2 text-xs outline-none"
                          style={{ color: 'var(--lumen-text-primary)' }}
                          disabled={merging || profiles.length < 2}
                        />
                        <div className="max-h-28 space-y-1 overflow-y-auto pr-1">
                          {mergeCandidates.map((p) => (
                            <button
                              key={p.id}
                              type="button"
                              onClick={() => setMergeTargetId(p.id)}
                              className="flex w-full items-center justify-between rounded px-2 py-1 text-left text-xs lumen-interactive-hover"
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
                          className="rounded-md px-3 py-2 text-xs lumen-interactive-hover disabled:opacity-50"
                          style={{ color: 'var(--lumen-text-tertiary)' }}
                        >
                          {merging ? 'Merging…' : 'Merge'}
                        </button>
                      </div>
                    </div>
                  </div>

                  <div className="grid grid-cols-1 gap-3 xl:grid-cols-2">
                    <div className="rounded-xl border border-[var(--lumen-glass-border)] p-3">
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
                              className="flex w-full items-center justify-between rounded px-2 py-1.5 text-left lumen-interactive-hover"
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
                          onPageSizeChange={(s) => {
                            setSessionsPageSize(s);
                            setSessionsPage(1);
                          }}
                          onPrev={() => setSessionsPage((p) => Math.max(1, p - 1))}
                          onNext={() =>
                            setSessionsPage((p) => Math.min(pagedSessions.totalPages, p + 1))
                          }
                        />
                      )}
                    </div>

                    <div className="rounded-xl border border-[var(--lumen-glass-border)] p-3">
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
                              className="flex items-center justify-between rounded px-2 py-1.5 lumen-interactive-hover"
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
                                className="lumen-interactive-hover ml-2 rounded px-2 py-1 text-[10px] disabled:opacity-50"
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
                          onPageSizeChange={(s) => {
                            setSpeakersPageSize(s);
                            setSpeakersPage(1);
                          }}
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
        )}

        {/* The one action that erases the whole library lives at the end of the page, named
            for what it does, not as the loudest control at the top (LUM-0302). */}
        <section className="glass rounded-2xl p-4" aria-labelledby="voice-data-reset-heading">
          <h2
            id="voice-data-reset-heading"
            className="text-sm font-medium"
            style={{ color: 'var(--lumen-text-primary)' }}
          >
            Reset all voice data
          </h2>
          <p className="mt-1 text-xs" style={{ color: 'var(--lumen-text-secondary)' }}>
            Deletes every voice profile here and disconnects every speaker from the library, on this
            device and in the cloud. Transcripts stay as they are.
          </p>
          {!showWipeConfirm && (
            <button
              ref={resetButtonRef}
              type="button"
              onClick={() => setShowWipeConfirm(true)}
              disabled={wiping}
              className="lumen-btn-danger mt-3 rounded-lg px-3 py-2 text-xs disabled:opacity-50"
            >
              {wiping ? 'Wiping…' : 'Reset all voice data…'}
            </button>
          )}
          {showWipeConfirm && (
            <div
              className="mt-3 rounded-xl border p-3 text-xs"
              style={{
                borderColor: 'color-mix(in srgb, var(--lumen-error) 40%, transparent)',
                color: 'var(--lumen-text-secondary)',
              }}
            >
              <p className="mb-2" style={{ color: 'var(--lumen-text-primary)' }}>
                Reset all voice data?
              </p>
              <p className="mb-3">
                This deletes every voice profile, embedding, and vendor identifier, and disconnects
                every speaker in every session from the global library — locally
                <em> and</em> in the cloud. Transcripts are not affected; you can re-enroll later.
                This cannot be undone.
              </p>
              <div className="flex flex-wrap gap-2">
                <button
                  type="button"
                  onClick={() => void wipeAllVoiceData()}
                  disabled={wiping}
                  className="lumen-btn-danger rounded-lg px-3 py-2 text-xs disabled:opacity-50"
                >
                  {wiping ? 'Wiping…' : 'Yes, wipe everything'}
                </button>
                <button
                  ref={wipeCancelRef}
                  type="button"
                  onClick={() => setShowWipeConfirm(false)}
                  disabled={wiping}
                  className="rounded-lg px-3 py-2 text-xs lumen-interactive-hover disabled:opacity-50"
                  style={{ color: 'var(--lumen-text-tertiary)' }}
                >
                  Cancel
                </button>
              </div>
            </div>
          )}
        </section>
      </div>
      {showDeleteConfirm && selected && (
        <dialog
          open
          className="fixed inset-0 z-[999] m-0 flex h-full w-full items-center justify-center px-4"
          style={{ background: 'var(--lumen-modal-scrim)' }}
          onClick={(e) => {
            if (e.target === e.currentTarget && !deleting) setShowDeleteConfirm(false);
          }}
          onKeyDown={(e) => {
            if (e.key === 'Escape' && !deleting) setShowDeleteConfirm(false);
          }}
          aria-label="Delete speaker profile confirmation"
        >
          <div className="lumen-modal-panel max-w-md space-y-3 rounded-2xl">
            <h3>Delete this speaker profile?</h3>
            <p>This will remove voice memory for "{selected.name}" across sessions.</p>
            <div className="flex justify-end gap-2">
              <button
                type="button"
                onClick={() => setShowDeleteConfirm(false)}
                disabled={deleting}
                className="lumen-interactive-hover rounded-lg px-3 py-1.5 text-xs font-medium disabled:opacity-50 disabled:cursor-not-allowed"
                style={{ color: 'var(--lumen-text-secondary)' }}
              >
                Cancel
              </button>
              <button
                type="button"
                onClick={() => void deleteSelected()}
                disabled={deleting}
                className="lumen-btn-danger rounded-lg px-3 py-1.5 text-xs font-medium disabled:opacity-50 disabled:cursor-not-allowed"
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
          className="fixed inset-0 z-[999] m-0 flex h-full w-full items-center justify-center px-4"
          style={{ background: 'var(--lumen-modal-scrim)' }}
          onClick={(e) => {
            if (e.target === e.currentTarget && !merging) setShowMergeConfirm(false);
          }}
          onKeyDown={(e) => {
            if (e.key === 'Escape' && !merging) setShowMergeConfirm(false);
          }}
          aria-label="Merge speaker profile confirmation"
        >
          <div className="lumen-modal-panel max-w-md space-y-3 rounded-2xl">
            <h3>Merge speaker profiles?</h3>
            <p>
              Merge "{selected.name}" into "
              {profiles.find((p) => p.id === mergeTargetId)?.name ?? 'selected target'}"?
            </p>
            <div className="flex justify-end gap-2">
              <button
                type="button"
                onClick={() => setShowMergeConfirm(false)}
                disabled={merging}
                className="lumen-interactive-hover rounded-lg px-3 py-1.5 text-xs font-medium disabled:opacity-50 disabled:cursor-not-allowed"
                style={{ color: 'var(--lumen-text-secondary)' }}
              >
                Cancel
              </button>
              <button
                type="button"
                onClick={() => void mergeSelectedIntoTarget()}
                disabled={merging}
                className="rounded-lg border px-3 py-1.5 text-xs font-medium transition-[background-color,border-color,opacity] hover:opacity-90 active:opacity-80 disabled:opacity-50 disabled:cursor-not-allowed"
                style={{
                  color: 'var(--lumen-accent-from)',
                  borderColor: 'color-mix(in srgb, var(--lumen-accent-from) 38%, transparent)',
                  background: 'color-mix(in srgb, var(--lumen-accent-from) 18%, transparent)',
                }}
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
        className="rounded-md border border-[var(--lumen-glass-border-strong)] bg-transparent px-1.5 py-1 text-[10px] outline-none"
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
        className="rounded-md px-2 py-1 text-[11px] lumen-interactive-hover disabled:opacity-50"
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
        className="rounded-md px-2 py-1 text-[11px] lumen-interactive-hover disabled:opacity-50"
        style={{ color: 'var(--lumen-text-tertiary)' }}
      >
        Next
      </button>
    </div>
  );
}

import { Fragment, useCallback, useEffect, useMemo, useRef, useState } from 'react';
import DatePicker from 'react-datepicker';
import { createPortal } from 'react-dom';
import { useNavigate } from 'react-router-dom';
import { ErrorNotice } from '../components/ErrorNotice.js';
import { LanguageChip } from '../components/LanguageChip.js';
import { LibraryAskPanel } from '../components/LibraryAskPanel.js';
import { ParticipantAvatars } from '../components/ParticipantAvatars.js';
import { PageHeader } from '../components/ui/index.js';
import { useOrganisation } from '../hooks/useOrganisation.js';
import {
  type SessionRow,
  type SessionsFilter,
  formatDuration,
  formatSessionDate,
  useSessions,
} from '../hooks/useSessions.js';
import { useSupabaseAuth } from '../hooks/useSupabaseAuth.js';
import { useUnresolvedSyncConflicts } from '../hooks/useUnresolvedSyncConflicts.js';
import { sessionAudioChip } from '../lib/deviceDisplay.js';
import { invokeWithFeedback } from '../lib/invokeWithFeedback.js';
import 'react-datepicker/dist/react-datepicker.css';
import { fallbackMeetingTitle } from '../lib/meetingTitle.js';
import { pluralize } from '../lib/pluralize.js';
import { boundedMeetingQueryInput, boundedMeetingTitleInput } from '../lib/sessionNameCollation.js';
import {
  SESSION_SORT_OPTIONS,
  type SessionSortMode,
  hasActiveSessionFilter,
  sessionDateBucket,
  sortIsChronological,
} from '../lib/sessionSort.js';
import { languageLabel } from '../lib/transcriptionLanguageOptions.js';

function buildPageItems(currentPage: number, totalPages: number): Array<number | 'ellipsis'> {
  // Keep a stable 7-token model for large page sets:
  // - start: 1 2 3 4 5 … N
  // - middle: 1 … c-1 c c+1 … N
  // - end: 1 … N-4 N-3 N-2 N-1 N
  if (totalPages <= 7) {
    return Array.from({ length: totalPages }, (_, i) => i + 1);
  }

  if (currentPage <= 4) {
    return [1, 2, 3, 4, 5, 'ellipsis', totalPages];
  }

  if (currentPage >= totalPages - 3) {
    return [
      1,
      'ellipsis',
      totalPages - 4,
      totalPages - 3,
      totalPages - 2,
      totalPages - 1,
      totalPages,
    ];
  }

  return [1, 'ellipsis', currentPage - 1, currentPage, currentPage + 1, 'ellipsis', totalPages];
}

export function SessionsList() {
  const [searchInput, setSearchInput] = useState('');
  const [askOpen, setAskOpen] = useState(false);
  const [query, setQuery] = useState('');
  const [fromDate, setFromDate] = useState('');
  const [toDate, setToDate] = useState('');
  const [pageSize, setPageSize] = useState(() => {
    const raw = localStorage.getItem('lumen:sessions-page-size');
    const n = raw ? Number(raw) : 7;
    return [7, 12, 20, 50].includes(n) ? n : 7;
  });
  const [sortMode, setSortMode] = useState<SessionSortMode>(() => {
    const raw = localStorage.getItem('lumen:sessions-sort');
    return SESSION_SORT_OPTIONS.some((o) => o.value === raw) ? (raw as SessionSortMode) : 'newest';
  });
  const [page, setPage] = useState(1);
  const [languageFilter, setLanguageFilter] = useState('');
  const [folderFilter, setFolderFilter] = useState('');
  const [tagFilter, setTagFilter] = useState('');
  const { folders, tags } = useOrganisation();
  const filters: SessionsFilter = {
    query,
    fromMs: fromDate ? startOfDayMs(fromDate) : null,
    toMs: toDate ? endOfDayMs(toDate) : null,
    language: languageFilter,
    folderId: folderFilter,
    tagId: tagFilter,
    sort: sortMode,
    page,
    pageSize,
  };
  const {
    sessions,
    totalCount,
    unfilteredTotalCount,
    availableLanguages: availableLanguageCodes,
    loading,
    loadError,
    activeMeetingId,
    reload,
  } = useSessions(filters);
  const auth = useSupabaseAuth();
  const { meetingIds: conflictMeetingIds } = useUnresolvedSyncConflicts(!!auth?.signedIn);
  const navigate = useNavigate();
  const [deleteTarget, setDeleteTarget] = useState<SessionRow | null>(null);
  const [bulkDeleteIds, setBulkDeleteIds] = useState<string[] | null>(null);
  const [selectedIds, setSelectedIds] = useState<string[]>([]);
  const [deleting, setDeleting] = useState(false);
  const selectionScope = `${query}\u001f${fromDate}\u001f${toDate}\u001f${languageFilter}\u001f${folderFilter}\u001f${tagFilter}`;
  const selectionScopeRef = useRef(selectionScope);
  const availableLanguages = useMemo(
    () =>
      [...availableLanguageCodes].sort((a, b) => languageLabel(a).localeCompare(languageLabel(b))),
    [availableLanguageCodes]
  );
  const clearAllFilters = useCallback(() => {
    setSearchInput('');
    setQuery('');
    setFromDate('');
    setToDate('');
    setLanguageFilter('');
    setFolderFilter('');
    setTagFilter('');
    setPage(1);
  }, []);
  const applyDatePreset = useCallback((days: 0 | 7 | 30) => {
    const now = new Date();
    const to = now.toISOString().slice(0, 10);
    if (days === 0) {
      setFromDate(to);
      setToDate(to);
      setPage(1);
      return;
    }
    const fromDateObj = new Date();
    fromDateObj.setDate(now.getDate() - days);
    const from = fromDateObj.toISOString().slice(0, 10);
    setFromDate(from);
    setToDate(to);
    setPage(1);
  }, []);

  const requestDelete = useCallback((session: SessionRow) => {
    setBulkDeleteIds(null);
    setDeleteTarget(session);
  }, []);

  const toggleSelect = useCallback((id: string) => {
    setSelectedIds((prev) => (prev.includes(id) ? prev.filter((x) => x !== id) : [...prev, id]));
  }, []);

  const openBulkDelete = useCallback(() => {
    if (selectedIds.length === 0) return;
    setDeleteTarget(null);
    setBulkDeleteIds(selectedIds);
  }, [selectedIds]);

  const closeDeleteModal = useCallback(() => {
    if (deleting) return;
    setDeleteTarget(null);
    setBulkDeleteIds(null);
  }, [deleting]);

  const confirmDelete = useCallback(async () => {
    if (deleting) return;
    setDeleting(true);

    if (bulkDeleteIds?.length) {
      let bulkOk = true;
      for (const delId of bulkDeleteIds) {
        const r = await invokeWithFeedback<void>('delete_meeting', { id: delId });
        if (!r.ok) {
          bulkOk = false;
          break;
        }
      }
      if (bulkOk) {
        setSelectedIds((prev) => prev.filter((delId) => !bulkDeleteIds.includes(delId)));
      }
    } else if (deleteTarget) {
      const r = await invokeWithFeedback<void>('delete_meeting', { id: deleteTarget.id });
      if (r.ok) {
        setSelectedIds((prev) => prev.filter((sid) => sid !== deleteTarget.id));
      }
    }

    setDeleting(false);
    setDeleteTarget(null);
    setBulkDeleteIds(null);
    reload();
  }, [bulkDeleteIds, deleteTarget, deleting, reload]);

  const totalPages = Math.max(1, Math.ceil(totalCount / pageSize));
  // Clamp the *requested* page, never the page the server last returned. The
  // resolved page trails a click by one round trip, so clamping to it snapped
  // every click back to where the reader already was (LUM-0246).
  const safePage = Math.min(page, totalPages);
  const paginatedSessions = sessions;
  const allCurrentPageSelected =
    paginatedSessions.length > 0 && paginatedSessions.every((s) => selectedIds.includes(s.id));

  const pageItems = buildPageItems(safePage, totalPages);

  // Pull the reader back only when their page no longer exists — after a delete
  // or a filter empties the tail. `loading` guards against acting on a count
  // from the previous query.
  useEffect(() => {
    if (!loading && !loadError && page > totalPages) setPage(totalPages);
  }, [loading, loadError, page, totalPages]);

  useEffect(() => {
    const t = setTimeout(() => setQuery(searchInput.trim()), 220);
    return () => clearTimeout(t);
  }, [searchInput]);

  useEffect(() => {
    localStorage.setItem('lumen:sessions-page-size', String(pageSize));
  }, [pageSize]);

  useEffect(() => {
    localStorage.setItem('lumen:sessions-sort', sortMode);
  }, [sortMode]);

  // A selection may span server pages, but never filter scopes: retaining a
  // hidden id after search/date/language changes could delete a row the user
  // can no longer see in the current result set.
  useEffect(() => {
    if (selectionScopeRef.current === selectionScope) return;
    selectionScopeRef.current = selectionScope;
    setSelectedIds([]);
  }, [selectionScope]);

  return (
    <div className="flex h-full flex-col px-8 py-8 overflow-y-auto">
      <div className="fade-up space-y-6">
        <PageHeader
          title="Meetings"
          subtitle={
            loadError ? (
              'Recording count unavailable'
            ) : loading ? (
              'Loading recordings…'
            ) : (
              <>
                <span className="lumen-tabular-nums">
                  {languageFilter ? `${totalCount} of ${unfilteredTotalCount}` : totalCount}
                </span>{' '}
                {totalCount === 1 && !languageFilter ? 'meeting' : 'meetings'}
              </>
            )
          }
        />

        {askOpen ? (
          <LibraryAskPanel onClose={() => setAskOpen(false)} />
        ) : (
          <button
            type="button"
            className="lumen-interactive-hover rounded-xl border px-3 py-2 text-sm"
            style={{
              borderColor: 'var(--lumen-glass-border)',
              color: 'var(--lumen-text-secondary)',
            }}
            onClick={() => setAskOpen(true)}
          >
            ✦ Ask your meetings…
          </button>
        )}

        <div className="glass space-y-3 rounded-2xl p-3">
          <div className="grid gap-2 md:grid-cols-4">
            <input
              type="text"
              value={searchInput}
              onChange={(e) => {
                setSearchInput(boundedMeetingQueryInput(e.target.value));
                setPage(1);
              }}
              placeholder="Search title, transcript, summary, attendees..."
              className="glass-input rounded-lg px-3 py-2 text-sm outline-none focus:glass-input-focus md:col-span-2"
              style={{ color: 'var(--lumen-text-primary)' }}
            />
            <DateField
              label="From"
              value={fromDate}
              onChange={(next) => {
                setFromDate(next);
                if (toDate && next && toDate < next) {
                  setToDate(next);
                }
                setPage(1);
              }}
              maxDate={toDate || undefined}
            />
            <DateField
              label="To"
              value={toDate}
              onChange={(next) => {
                if (fromDate && next && next < fromDate) {
                  setToDate(fromDate);
                } else {
                  setToDate(next);
                }
                setPage(1);
              }}
              minDate={fromDate || undefined}
            />
          </div>
          <p className="text-[11px] leading-relaxed" style={{ color: 'var(--lumen-text-muted)' }}>
            Intelligent search checks titles, transcript text, summaries, and speaker names.
          </p>

          <div
            className="flex flex-wrap items-center justify-between gap-x-4 gap-y-3 border-t pt-3"
            style={{ borderTopColor: 'var(--lumen-glass-border)' }}
          >
            {/* Quick date ranges — a segmented pill group. */}
            <div className="flex items-center gap-2">
              <span
                className="hidden text-[10px] font-semibold uppercase tracking-wider sm:inline"
                style={{ color: 'var(--lumen-text-muted)' }}
              >
                Range
              </span>
              <div
                className="inline-flex items-center gap-0.5 rounded-xl p-0.5"
                style={{ backgroundColor: 'var(--lumen-hover-surface)' }}
              >
                {(
                  [
                    { label: 'Today', days: 0 },
                    { label: '7 days', days: 7 },
                    { label: '30 days', days: 30 },
                  ] as const
                ).map((p) => (
                  <button
                    key={p.days}
                    type="button"
                    onClick={() => applyDatePreset(p.days)}
                    className="rounded-lg px-2.5 py-1 text-[11px] font-medium transition-colors lumen-interactive-hover focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[color-mix(in_srgb,var(--lumen-accent-from)_55%,transparent)]"
                    style={{ color: 'var(--lumen-text-secondary)' }}
                  >
                    {p.label}
                  </button>
                ))}
              </div>
              {searchInput.trim() !== '' ||
              fromDate !== '' ||
              toDate !== '' ||
              languageFilter !== '' ? (
                <button
                  type="button"
                  onClick={clearAllFilters}
                  className="rounded-lg px-2 py-1 text-[11px] font-medium lumen-interactive-hover focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[color-mix(in_srgb,var(--lumen-accent-from)_55%,transparent)]"
                  style={{ color: 'var(--lumen-text-tertiary)' }}
                >
                  Clear all
                </button>
              ) : null}
            </div>

            <div className="flex flex-wrap items-center gap-3">
              {availableLanguages.length > 0 && (
                <label
                  className="inline-flex items-center gap-2 text-xs"
                  style={{ color: 'var(--lumen-text-tertiary)' }}
                >
                  Language
                  <select
                    value={languageFilter}
                    onChange={(e) => {
                      setLanguageFilter(e.target.value);
                      setPage(1);
                    }}
                    className="glass-input rounded-lg px-2 py-1 text-xs outline-none focus:glass-input-focus"
                    style={{ color: 'var(--lumen-text-primary)' }}
                  >
                    <option value="">All languages</option>
                    {availableLanguages.map((code) => (
                      <option key={code} value={code}>
                        {languageLabel(code)}
                      </option>
                    ))}
                  </select>
                </label>
              )}
              {/* LUM-0258. Only offered once something exists to filter by —
                  an empty Folder select teaches the reader the feature is
                  broken rather than unused. */}
              {folders.length > 0 && (
                <label
                  className="inline-flex items-center gap-2 text-xs"
                  style={{ color: 'var(--lumen-text-tertiary)' }}
                >
                  Folder
                  <select
                    value={folderFilter}
                    onChange={(e) => {
                      setFolderFilter(e.target.value);
                      setPage(1);
                    }}
                    className="glass-input rounded-lg px-2 py-1 text-xs outline-none focus:glass-input-focus"
                    style={{ color: 'var(--lumen-text-primary)' }}
                  >
                    <option value="">All folders</option>
                    {folders.map((folder) => (
                      <option key={folder.id} value={folder.id}>
                        {folder.name}
                      </option>
                    ))}
                  </select>
                </label>
              )}
              {tags.length > 0 && (
                <label
                  className="inline-flex items-center gap-2 text-xs"
                  style={{ color: 'var(--lumen-text-tertiary)' }}
                >
                  Tag
                  <select
                    value={tagFilter}
                    onChange={(e) => {
                      setTagFilter(e.target.value);
                      setPage(1);
                    }}
                    className="glass-input rounded-lg px-2 py-1 text-xs outline-none focus:glass-input-focus"
                    style={{ color: 'var(--lumen-text-primary)' }}
                  >
                    <option value="">All tags</option>
                    {tags.map((tag) => (
                      <option key={tag.id} value={tag.id}>
                        {tag.name}
                      </option>
                    ))}
                  </select>
                </label>
              )}
              <label
                className="inline-flex items-center gap-2 text-xs"
                style={{ color: 'var(--lumen-text-tertiary)' }}
              >
                Sort
                <select
                  value={sortMode}
                  onChange={(e) => {
                    setSortMode(e.target.value as SessionSortMode);
                    setPage(1);
                  }}
                  className="glass-input rounded-lg px-2 py-1 text-xs outline-none focus:glass-input-focus"
                  style={{ color: 'var(--lumen-text-primary)' }}
                >
                  {SESSION_SORT_OPTIONS.map((o) => (
                    <option key={o.value} value={o.value}>
                      {o.label}
                    </option>
                  ))}
                </select>
              </label>
              <label
                className="inline-flex items-center gap-2 text-xs"
                style={{ color: 'var(--lumen-text-tertiary)' }}
              >
                Per page
                <select
                  value={pageSize}
                  onChange={(e) => {
                    setPageSize(Number(e.target.value));
                    setPage(1);
                  }}
                  className="glass-input rounded-lg px-2 py-1 text-xs outline-none focus:glass-input-focus"
                  style={{ color: 'var(--lumen-text-primary)' }}
                >
                  {[7, 12, 20, 50].map((n) => (
                    <option key={n} value={n}>
                      {n}
                    </option>
                  ))}
                </select>
              </label>
            </div>
          </div>
        </div>

        {loadError && (
          <ErrorNotice
            key={loadError.reference}
            error={loadError}
            title="Could not load recordings"
            onRetry={() => void reload()}
            retryLabel="Retry loading recordings"
            busy={loading}
          />
        )}
        {/* List */}
        {loading ? (
          <SessionsSkeleton />
        ) : sessions.length === 0 && loadError ? null : sessions.length === 0 ? (
          // A search/date filter that matches nothing is NOT first-run: show a
          // distinct "no results" state with a way out, so an existing library
          // never masquerades as an empty one (competitor teardown gap).
          hasActiveSessionFilter(query, fromDate, toDate) ||
          languageFilter ||
          folderFilter ||
          tagFilter ? (
            <NoResultsState onClear={clearAllFilters} />
          ) : (
            <EmptyState />
          )
        ) : (
          <div className="space-y-4">
            {selectedIds.length > 0 && (
              <div className="glass rounded-2xl px-4 py-3 flex items-center justify-between gap-3">
                <p className="text-sm" style={{ color: 'var(--lumen-text-secondary)' }}>
                  {selectedIds.length} selected
                </p>
                <div className="flex items-center gap-2">
                  <button
                    type="button"
                    onClick={() => setSelectedIds([])}
                    className="rounded-lg px-3 py-1.5 text-xs font-medium lumen-interactive-hover"
                    style={{ color: 'var(--lumen-text-secondary)' }}
                  >
                    Clear
                  </button>
                  <button
                    type="button"
                    onClick={openBulkDelete}
                    className="lumen-btn-danger rounded-lg px-3 py-1.5 text-xs font-medium"
                  >
                    Move selected to Trash
                  </button>
                </div>
              </div>
            )}
            {/* Live row pinned at top */}
            {activeMeetingId && (
              <LiveRow
                onClick={() => {
                  const mid = activeMeetingId;
                  if (!mid) return;
                  const row = sessions.find((x) => x.id === mid);
                  navigate(`/sessions/${mid}`, row ? { state: { session: row } } : undefined);
                }}
              />
            )}
            {sessions.length > 0 && (
              <div className="flex items-center justify-between px-1">
                <label
                  className="inline-flex items-center gap-2 text-xs"
                  style={{ color: 'var(--lumen-text-tertiary)' }}
                >
                  <input
                    type="checkbox"
                    checked={allCurrentPageSelected}
                    onChange={(e) => {
                      if (e.target.checked) {
                        setSelectedIds((prev) =>
                          Array.from(new Set([...prev, ...paginatedSessions.map((s) => s.id)]))
                        );
                      } else {
                        const current = new Set(paginatedSessions.map((s) => s.id));
                        setSelectedIds((prev) => prev.filter((id) => !current.has(id)));
                      }
                    }}
                  />
                  Select all on this page
                </label>
              </div>
            )}
            {(() => {
              // Date-group headers (Today / Yesterday / …) when sorted
              // chronologically — a competitor table-stakes the teardown flagged.
              const chrono = sortIsChronological(sortMode);
              const nowMs = Date.now();
              let prevBucket: string | null = null;
              return paginatedSessions.map((s) => {
                const bucket = chrono ? sessionDateBucket(s.createdAt, nowMs) : null;
                const showHeader = bucket !== null && bucket !== prevBucket;
                prevBucket = bucket;
                return (
                  <Fragment key={s.id}>
                    {showHeader ? (
                      <div className="lumen-eyebrow px-1 pt-2 first:pt-0">{bucket}</div>
                    ) : null}
                    <SessionCard
                      session={s}
                      isActive={s.id === activeMeetingId}
                      hasSyncConflict={conflictMeetingIds.has(s.id)}
                      selected={selectedIds.includes(s.id)}
                      onToggleSelect={toggleSelect}
                      onClick={() => navigate(`/sessions/${s.id}`, { state: { session: s } })}
                      onRename={reload}
                      onRequestDelete={requestDelete}
                    />
                  </Fragment>
                );
              });
            })()}
            {totalPages > 1 && (
              <div className="glass rounded-2xl px-4 py-3">
                <div
                  className="mb-2 text-center text-xs"
                  style={{ color: 'var(--lumen-text-tertiary)' }}
                >
                  Page <span className="lumen-tabular-nums">{safePage}</span> of{' '}
                  <span className="lumen-tabular-nums">{totalPages}</span>
                </div>
                <nav
                  className="mx-auto flex w-fit items-center gap-1"
                  aria-label="Sessions pagination"
                >
                  <button
                    type="button"
                    onClick={() => setPage((p) => Math.max(1, p - 1))}
                    disabled={safePage === 1}
                    aria-label="Previous page"
                    className="rounded-lg px-2 py-1 text-xs font-medium lumen-interactive-hover disabled:opacity-40 disabled:cursor-not-allowed"
                    style={{ color: 'var(--lumen-text-secondary)' }}
                  >
                    <span aria-hidden="true">‹</span>
                  </button>
                  {(() => {
                    let ellipsisSeq = 0;
                    return pageItems.map((item) => {
                      if (item === 'ellipsis') {
                        ellipsisSeq += 1;
                        return (
                          <span
                            key={`ellipsis-${safePage}-${ellipsisSeq}`}
                            className="px-1 text-xs"
                            style={{ color: 'var(--lumen-text-muted)' }}
                          >
                            …
                          </span>
                        );
                      }
                      return (
                        <button
                          key={`page-${item}`}
                          type="button"
                          onClick={() => setPage(item)}
                          className={[
                            'min-w-8 rounded-md px-2 py-1 text-xs font-medium transition-all',
                            item === safePage ? 'lumen-page-active' : 'lumen-interactive-hover',
                          ].join(' ')}
                          style={{
                            color:
                              item === safePage
                                ? 'var(--lumen-text-primary)'
                                : 'var(--lumen-text-secondary)',
                          }}
                        >
                          {item}
                        </button>
                      );
                    });
                  })()}
                  <button
                    type="button"
                    onClick={() => setPage((p) => Math.min(totalPages, p + 1))}
                    disabled={safePage === totalPages}
                    aria-label="Next page"
                    className="rounded-lg px-2 py-1 text-xs font-medium lumen-interactive-hover disabled:opacity-40 disabled:cursor-not-allowed"
                    style={{ color: 'var(--lumen-text-secondary)' }}
                  >
                    <span aria-hidden="true">›</span>
                  </button>
                </nav>
              </div>
            )}
          </div>
        )}
      </div>
      {(deleteTarget || bulkDeleteIds) && (
        <DeleteConfirmModal
          title={
            bulkDeleteIds
              ? `Move ${pluralize(bulkDeleteIds.length, 'recording')} to Trash?`
              : `Move “${deleteTarget?.title ?? fallbackMeetingTitle(deleteTarget?.id ?? '')}” to Trash?`
          }
          body={
            bulkDeleteIds
              ? 'Selected recordings move to Trash. You can restore them within 30 days.'
              : 'The recording moves to Trash. You can restore it within 30 days; after that it is removed automatically.'
          }
          deleting={deleting}
          onCancel={closeDeleteModal}
          onConfirm={() => void confirmDelete()}
        />
      )}
    </div>
  );
}

function LiveRow({ onClick }: { onClick: () => void }) {
  return (
    <button
      type="button"
      onClick={onClick}
      className="w-full text-left glass rounded-2xl px-5 py-4 transition-all active:scale-[0.995]"
      style={{
        boxShadow: 'inset 0 0 0 1px var(--lumen-status-live-border)',
      }}
    >
      <div className="flex items-center justify-between">
        <div className="flex items-center gap-3">
          <span className="relative flex h-2 w-2">
            <span
              className="absolute inset-0 animate-ping rounded-full opacity-75"
              style={{ backgroundColor: 'var(--lumen-status-live-text)' }}
            />
            <span
              className="relative h-2 w-2 rounded-full"
              style={{ backgroundColor: 'var(--lumen-status-live-text)' }}
            />
          </span>
          <span className="text-sm font-medium" style={{ color: 'var(--lumen-text-primary)' }}>
            Live recording in progress
          </span>
        </div>
        <span className="text-xs" style={{ color: 'var(--lumen-text-tertiary)' }}>
          Jump to session →
        </span>
      </div>
    </button>
  );
}

// Exported for LUM-0152's status-pill regression test; not used outside this module.
export function SessionCard({
  session,
  isActive,
  hasSyncConflict,
  selected,
  onToggleSelect,
  onClick,
  onRename,
  onRequestDelete,
}: {
  session: SessionRow;
  isActive: boolean;
  hasSyncConflict?: boolean;
  selected: boolean;
  onToggleSelect: (id: string) => void;
  onClick: () => void;
  onRename: () => void;
  onRequestDelete: (session: SessionRow) => void;
}) {
  const [renaming, setRenaming] = useState(false);
  const [renameValue, setRenameValue] = useState('');

  const displayTitle = session.title ?? fallbackMeetingTitle(session.id);

  const startRename = useCallback(
    (e: React.MouseEvent) => {
      e.stopPropagation();
      setRenameValue(displayTitle);
      setRenaming(true);
    },
    [displayTitle]
  );

  const submitRename = useCallback(async () => {
    if (!renameValue.trim()) {
      setRenaming(false);
      return;
    }
    const r = await invokeWithFeedback<void>('rename_meeting', {
      id: session.id,
      title: renameValue.trim(),
    });
    setRenaming(false);
    if (r.ok) onRename();
  }, [renameValue, session.id, onRename]);

  const openDeleteConfirm = useCallback(
    (e: React.MouseEvent) => {
      e.stopPropagation();
      onRequestDelete(session);
    },
    [onRequestDelete, session]
  );

  const statusPill = isActive ? (
    <span className="lumen-pill lumen-pill-live px-2 py-0.5 text-[10px]">Live</span>
  ) : session.status === 'interrupted' ? (
    <span className="lumen-pill lumen-pill-warn px-2 py-0.5 text-[10px]">Interrupted</span>
  ) : session.status === 'done' && session.segmentCount === 0 ? (
    // LUM-0152: `Done` on a session that captured nothing is the list lying by
    // omission — the user cannot tell which recordings failed without opening
    // every one. The audio is usually still recoverable, so this is "needs a
    // transcript", not "broken". `segmentCount` is `COUNT(transcript_segment.id)`,
    // so a successful recovery moves the row back to `Done` on its own.
    <span
      className="lumen-pill lumen-pill-warn px-2 py-0.5 text-[10px]"
      title="This session has no transcript. Open it to transcribe from the saved audio."
    >
      No transcript
    </span>
  ) : session.status === 'done' ? (
    <span className="lumen-pill lumen-pill-success px-2 py-0.5 text-[10px]">Done</span>
  ) : (
    <span className="lumen-pill lumen-pill-neutral px-2 py-0.5 text-[10px]">
      {session.status
        ? session.status.charAt(0).toUpperCase() + session.status.slice(1)
        : 'Unknown'}
    </span>
  );

  return (
    <div
      className="group glass rounded-2xl transition-all active:scale-[0.995] relative overflow-hidden lumen-interactive-hover"
      style={{
        transitionDuration: 'var(--lumen-motion-fast)',
        transitionTimingFunction: 'var(--lumen-ease-out)',
      }}
    >
      {!renaming && (
        <button
          type="button"
          onClick={onClick}
          className="absolute inset-0 z-10"
          aria-label={`Open recording ${displayTitle}`}
        />
      )}
      <div className="relative z-20 pointer-events-none px-5 py-4 flex items-start justify-between gap-4">
        <div className="flex-1 min-w-0">
          <label className="pointer-events-auto mb-2 inline-flex items-center gap-2 text-xs">
            <input
              type="checkbox"
              checked={selected}
              onChange={() => onToggleSelect(session.id)}
              onClick={(e) => e.stopPropagation()}
            />
            <span style={{ color: 'var(--lumen-text-tertiary)' }}>Select</span>
          </label>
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
                if (e.key === 'Escape') setRenaming(false);
                e.stopPropagation();
              }}
              onClick={(e) => e.stopPropagation()}
              className="pointer-events-auto glass-input w-full rounded-lg px-2 py-0.5 text-sm font-medium outline-none focus:glass-input-focus"
              style={{ color: 'var(--lumen-text-primary)' }}
            />
          ) : (
            <p
              className="truncate text-sm font-medium"
              style={{ color: 'var(--lumen-text-primary)' }}
            >
              {displayTitle}
            </p>
          )}
          <div
            className="mt-1 flex items-center gap-2.5 text-xs"
            style={{ color: 'var(--lumen-text-tertiary)' }}
          >
            <span>{formatSessionDate(session.createdAt)}</span>
            {session.durationMs != null && (
              <>
                <span>·</span>
                <span className="lumen-tabular-nums">{formatDuration(session.durationMs)}</span>
              </>
            )}
            {(session.speakerCount ?? 0) > 0 ? (
              <ParticipantAvatars meetingId={session.id} limit={4} size={20} />
            ) : null}
            {session.declaredLanguage ? (
              <LanguageChip
                selected={session.declaredLanguage}
                detected={session.detectedLanguage ?? null}
              />
            ) : null}
            {/* Segment count intentionally hidden per product decision.
                Keep this block commented for quick restore if needed. */}
            {/*
              {session.segmentCount > 0 && (
                <>
                  <span>·</span>
                  <span>{session.segmentCount} segments</span>
                </>
              )}
            */}
          </div>
        </div>

        <div className="pointer-events-auto flex shrink-0 items-center gap-1.5">
          {(() => {
            const chip = sessionAudioChip(session);
            return chip ? (
              <span
                className="lumen-pill lumen-pill-info max-w-[9rem] shrink-0 truncate px-2 py-0.5 text-[10px]"
                title={chip.title}
              >
                {chip.short}
              </span>
            ) : null;
          })()}
          {hasSyncConflict ? (
            <span className="lumen-pill lumen-pill-warn px-2 py-0.5 text-[10px] shrink-0">
              Sync conflict
            </span>
          ) : null}
          {statusPill}
          <button
            type="button"
            onClick={startRename}
            title="Rename"
            className="rounded-lg p-1 opacity-100 transition-opacity lumen-interactive-hover md:opacity-0 md:group-hover:opacity-100"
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
          </button>
          {!isActive && (
            <button
              type="button"
              onClick={openDeleteConfirm}
              title="Move to Trash"
              className="rounded-lg p-1 opacity-100 transition-all lumen-interactive-hover md:opacity-0 md:group-hover:opacity-100"
              style={{ color: 'var(--lumen-text-tertiary)' }}
            >
              <svg viewBox="0 0 16 16" fill="none" className="h-3.5 w-3.5" aria-hidden="true">
                <path
                  d="M6.5 1.75a.25.25 0 01.25-.25h2.5a.25.25 0 01.25.25V3h-3V1.75zm4.5 0V3h2.25a.75.75 0 010 1.5H2.75a.75.75 0 010-1.5H5V1.75C5 .784 5.784 0 6.75 0h2.5C10.216 0 11 .784 11 1.75zM4.496 6.675a.75.75 0 10-1.492.15l.66 6.6A1.75 1.75 0 005.41 15h5.178a1.75 1.75 0 001.746-1.577l.66-6.6a.75.75 0 00-1.492-.149l-.66 6.6a.25.25 0 01-.249.226H5.41a.25.25 0 01-.249-.226l-.66-6.6z"
                  fill="currentColor"
                />
              </svg>
            </button>
          )}
        </div>
      </div>
    </div>
  );
}

function DeleteConfirmModal({
  title,
  body,
  deleting,
  onCancel,
  onConfirm,
}: {
  title: string;
  body: string;
  deleting: boolean;
  onCancel: () => void;
  onConfirm: () => void;
}) {
  return (
    <dialog
      open
      className="fixed inset-0 z-[999] m-0 flex h-full w-full items-center justify-center px-4"
      style={{ background: 'var(--lumen-modal-scrim)' }}
      onClick={(e) => {
        if (e.target === e.currentTarget) onCancel();
      }}
      onKeyDown={(e) => {
        if (e.key === 'Escape') onCancel();
      }}
      onClose={onCancel}
      aria-label="Move to Trash confirmation"
    >
      <div className="lumen-modal-panel max-w-md space-y-3 rounded-2xl">
        <h3>{title}</h3>
        <p>{body}</p>
        <div className="flex items-center justify-end gap-2 pt-1">
          <button
            type="button"
            onClick={onCancel}
            disabled={deleting}
            className="lumen-interactive-hover rounded-lg px-3 py-1.5 text-xs font-medium disabled:opacity-50"
            style={{ color: 'var(--lumen-text-secondary)' }}
          >
            Cancel
          </button>
          <button
            type="button"
            onClick={onConfirm}
            disabled={deleting}
            className="lumen-btn-danger rounded-lg px-3 py-1.5 text-xs font-medium disabled:opacity-50"
          >
            {deleting ? 'Moving…' : 'Move to Trash'}
          </button>
        </div>
      </div>
    </dialog>
  );
}

function SessionsSkeleton() {
  return (
    <div className="space-y-2">
      {[1, 2, 3].map((i) => (
        <div key={i} className="glass rounded-2xl px-5 py-4 animate-pulse">
          <div
            className="h-4 w-48 rounded-md"
            style={{ backgroundColor: 'var(--lumen-hover-surface)' }}
          />
          <div
            className="mt-2 h-3 w-32 rounded-md"
            style={{ backgroundColor: 'var(--lumen-active-surface)' }}
          />
        </div>
      ))}
    </div>
  );
}

function EmptyState() {
  return (
    <div className="glass rounded-2xl px-8 py-16 text-center space-y-4">
      <div
        className="mx-auto flex h-12 w-12 items-center justify-center rounded-full"
        style={{ backgroundColor: 'var(--lumen-hover-surface)' }}
      >
        <svg
          viewBox="0 0 20 20"
          fill="currentColor"
          className="h-5 w-5"
          style={{ color: 'var(--lumen-text-tertiary)' }}
          aria-hidden="true"
        >
          <path
            fillRule="evenodd"
            d="M2 4.75A.75.75 0 012.75 4h14.5a.75.75 0 010 1.5H2.75A.75.75 0 012 4.75zm0 10.5a.75.75 0 01.75-.75h7.5a.75.75 0 010 1.5h-7.5a.75.75 0 01-.75-.75zM2 10a.75.75 0 01.75-.75h14.5a.75.75 0 010 1.5H2.75A.75.75 0 012 10z"
            clipRule="evenodd"
          />
        </svg>
      </div>
      <div>
        <p className="text-sm font-medium" style={{ color: 'var(--lumen-text-primary)' }}>
          No recordings yet
        </p>
        <p className="mt-1 text-sm" style={{ color: 'var(--lumen-text-muted)' }}>
          Start a new recording to get started.
        </p>
      </div>
    </div>
  );
}

/**
 * Shown when a search or date filter matches no sessions (distinct from the
 * first-run {@link EmptyState}). Offers a one-tap escape back to the full list
 * so a filtered-to-empty library never reads as "no recordings yet".
 */
function NoResultsState({ onClear }: { onClear: () => void }) {
  return (
    <div className="glass rounded-2xl px-8 py-16 text-center space-y-4">
      <div
        className="mx-auto flex h-12 w-12 items-center justify-center rounded-full"
        style={{ backgroundColor: 'var(--lumen-hover-surface)' }}
      >
        <svg
          viewBox="0 0 20 20"
          fill="currentColor"
          className="h-5 w-5"
          style={{ color: 'var(--lumen-text-tertiary)' }}
          aria-hidden="true"
        >
          <path
            fillRule="evenodd"
            d="M9 3.5a5.5 5.5 0 100 11 5.5 5.5 0 000-11zM2 9a7 7 0 1112.452 4.391l3.328 3.329a.75.75 0 11-1.06 1.06l-3.329-3.328A7 7 0 012 9z"
            clipRule="evenodd"
          />
        </svg>
      </div>
      <div>
        <p className="text-sm font-medium" style={{ color: 'var(--lumen-text-primary)' }}>
          No sessions match your search
        </p>
        <p className="mt-1 text-sm" style={{ color: 'var(--lumen-text-muted)' }}>
          Try a different term or widen the date range.
        </p>
      </div>
      <button
        type="button"
        onClick={onClear}
        className="lumen-interactive-hover rounded-lg px-3 py-1.5 text-xs font-medium"
        style={{
          color: 'var(--lumen-text-secondary)',
          border: '1px solid var(--lumen-glass-border)',
        }}
      >
        Clear search &amp; filters
      </button>
    </div>
  );
}

function startOfDayMs(isoDate: string): number {
  return new Date(`${isoDate}T00:00:00`).getTime();
}

function endOfDayMs(isoDate: string): number {
  return new Date(`${isoDate}T23:59:59.999`).getTime();
}

function DateField({
  label,
  value,
  onChange,
  minDate,
  maxDate,
}: {
  label: string;
  value: string;
  onChange: (next: string) => void;
  minDate?: string | undefined;
  maxDate?: string | undefined;
}) {
  const selected = value ? new Date(`${value}T00:00:00`) : null;
  const min = minDate ? new Date(`${minDate}T00:00:00`) : undefined;
  const max = maxDate ? new Date(`${maxDate}T00:00:00`) : undefined;

  return (
    <div
      className="glass-input flex items-center gap-2 rounded-lg px-3 py-2 text-sm outline-none focus-within:glass-input-focus"
      style={{ color: 'var(--lumen-text-primary)' }}
    >
      <svg
        viewBox="0 0 20 20"
        fill="currentColor"
        className="h-4 w-4"
        style={{ color: 'var(--lumen-text-muted)' }}
        aria-hidden="true"
      >
        <path
          fillRule="evenodd"
          d="M6 2a1 1 0 00-1 1v1H4a2 2 0 00-2 2v2h16V6a2 2 0 00-2-2h-1V3a1 1 0 10-2 0v1H7V3a1 1 0 00-1-1zm12 8H2v6a2 2 0 002 2h12a2 2 0 002-2v-6z"
          clipRule="evenodd"
        />
      </svg>
      <span className="text-xs" style={{ color: 'var(--lumen-text-tertiary)' }}>
        {label}
      </span>
      <DatePicker
        selected={selected}
        onChange={
          ((date: Date | null) => {
            if (!date) {
              onChange('');
              return;
            }
            const y = date.getFullYear();
            const m = String(date.getMonth() + 1).padStart(2, '0');
            const d = String(date.getDate()).padStart(2, '0');
            onChange(`${y}-${m}-${d}`);
          }) as (date: Date[] | null) => void
        }
        dateFormat="dd/MM/yyyy"
        placeholderText="dd/mm/yyyy"
        isClearable
        showMonthDropdown
        showYearDropdown
        dropdownMode="select"
        yearDropdownItemNumber={20}
        scrollableYearDropdown
        className="w-full bg-transparent outline-none"
        popperClassName="lumen-datepicker-popper"
        calendarClassName="lumen-datepicker"
        popperProps={{ strategy: 'fixed' }}
        popperContainer={({ children }) => createPortal(children, document.body)}
        {...(min ? { minDate: min } : {})}
        {...(max ? { maxDate: max } : {})}
      />
    </div>
  );
}

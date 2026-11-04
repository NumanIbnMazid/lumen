import { invoke } from '@tauri-apps/api/core';
import { actionErrorMessage } from '../lib/actionErrorMessage.js';
import { reportAppError } from '../lib/globalErrorHandlers.js';
import { errorEvidence } from '../lib/safeErrorMetadata.js';

import { listen } from '@tauri-apps/api/event';
import {
  Component,
  type ReactNode,
  startTransition,
  useCallback,
  useEffect,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
} from 'react';
import { useLocation, useNavigate } from 'react-router-dom';
import { useMeetingRecoveryStatus } from '../hooks/useMeetingRecoveryStatus.js';
import { useSettings } from '../hooks/useSettings.js';
import { RECAP_NEEDS_TRANSCRIPT, explainCaptureFailure } from '../lib/captureFailure.js';
import {
  clearPipelineState,
  readPipelineState,
  shouldClearPipelineForFetchedSummary,
  writePipelineState,
} from '../lib/meetingSummaryPipelineStorage.js';
import { createSingleFlight } from '../lib/singleFlight.js';
import { buildDocumentMarkdown, parseSummaryMarkdown } from '../lib/summaryMarkdown.js';
import {
  isTemplateValid,
  normalizeRecapTemplateId,
  resolvedRecapTemplate,
  sectionGroupsAlignedWithSummary,
} from '../lib/summaryTemplateCatalog.js';
import { stripTimestampCitations } from '../lib/summaryTimestampCitations.js';
import { describeQuotaBlockedError, userMessageForQuotaReason } from '../lib/userFacingError.js';
import { RecapTemplatePicker } from './RecapTemplatePicker.js';
import { SessionRecoveryAction } from './SessionRecoveryAction.js';
import {
  SummaryMarkdownEditor,
  type SummaryMarkdownEditorHandle,
  type SummaryPayload,
} from './SummaryMarkdownEditor.js';
import { SummaryTemplateManagerModal } from './SummaryTemplateManagerModal.js';
import { TowlineActionTransfer } from './TowlineActionTransfer.js';

/**
 * LocalStorage key for the recap timestamp-pill visibility preference.
 * Single boolean shared across all sessions because the toggle is a
 * viewing preference, not part of the saved recap.
 */
const SHOW_CITATIONS_STORAGE_KEY = 'lumen.recap.showCitations.v2';

type SummaryVersion = {
  id: string;
  template: string;
  outputLanguage?: string | undefined;
  detailLevel?: string | undefined;
  provider: string;
  model?: string | undefined;
  createdAt: number;
};

function readShowCitationsPref(): boolean {
  try {
    const stored = globalThis.localStorage?.getItem(SHOW_CITATIONS_STORAGE_KEY);
    return stored == null ? true : stored === 'true';
  } catch {
    return true;
  }
}

export function recapLoadErrorMessage(reason: unknown): string {
  const raw = errorEvidence(reason);
  const lower = raw.toLowerCase();
  if (
    lower.includes('network') ||
    lower.includes('offline') ||
    lower.includes('connection') ||
    lower.includes('fetch')
  ) {
    return 'The saved recap could not be loaded while Lumen was offline. Your recording is safe; reconnect and try again.';
  }
  return 'The saved recap could not be loaded. Your recording and existing recap are safe; try loading it again.';
}

function writeShowCitationsPref(enabled: boolean): void {
  try {
    globalThis.localStorage?.setItem(SHOW_CITATIONS_STORAGE_KEY, enabled ? 'true' : 'false');
  } catch {
    // localStorage may be unavailable (private mode, sandbox) — preference
    // simply doesn't persist; current-session behaviour is unaffected.
  }
}

const LANG_OPTIONS: { code: string; label: string }[] = [
  { code: 'en', label: 'English' },
  { code: 'es', label: 'Español' },
  { code: 'fr', label: 'Français' },
  { code: 'de', label: 'Deutsch' },
  { code: 'bn', label: 'বাংলা' },
  { code: 'hi', label: 'हिन्दी' },
  { code: 'ja', label: '日本語' },
  { code: 'zh', label: '中文' },
  { code: 'pt', label: 'Português' },
  { code: 'ar', label: 'العربية' },
  { code: 'ru', label: 'Русский' },
];

function normalizeSummaryPayload(row: SummaryPayload | null): SummaryPayload | null {
  if (!row) return null;
  const sections = Array.isArray(row.sections)
    ? row.sections.map((s, i) => ({
        id: s?.id ?? `sec-${i + 1}`,
        title: s?.title ?? `Section ${i + 1}`,
        content: s?.content ?? '',
        speakers: Array.isArray(s?.speakers) ? s.speakers.filter((x) => typeof x === 'string') : [],
        anchorTimeS:
          typeof s?.anchorTimeS === 'number' && Number.isFinite(s.anchorTimeS)
            ? s.anchorTimeS
            : null,
        endTimeS:
          typeof s?.endTimeS === 'number' && Number.isFinite(s.endTimeS) ? s.endTimeS : null,
        transcriptContext: typeof s?.transcriptContext === 'string' ? s.transcriptContext : null,
        originalContent: typeof s?.originalContent === 'string' ? s.originalContent : null,
        manuallyEditedAt:
          typeof s?.manuallyEditedAt === 'number' && Number.isFinite(s.manuallyEditedAt)
            ? s.manuallyEditedAt
            : null,
      }))
    : [];
  const keyTimestamps = Array.isArray(row.keyTimestamps)
    ? row.keyTimestamps
        .filter(
          (k) =>
            typeof k?.label === 'string' && typeof k?.timeS === 'number' && Number.isFinite(k.timeS)
        )
        .map((k) => ({ label: k.label, timeS: k.timeS }))
    : [];
  return {
    ...row,
    title: typeof row.title === 'string' && row.title.trim() ? row.title : 'Meeting recap',
    template: normalizeRecapTemplateId(
      typeof row.template === 'string' && row.template.trim() ? row.template : 'meeting'
    ),
    provider: typeof row.provider === 'string' && row.provider.trim() ? row.provider : 'unknown',
    sections,
    actionItems: Array.isArray(row.actionItems)
      ? row.actionItems.filter((x): x is string => typeof x === 'string')
      : [],
    keyTimestamps,
  };
}

type Phase = 'idle' | 'diarizing' | 'summarizing' | 'error';

class SessionRecapErrorBoundary extends Component<
  { children: ReactNode; resetKey: string },
  { hasError: boolean }
> {
  override state = { hasError: false };

  static getDerivedStateFromError(): { hasError: boolean } {
    return { hasError: true };
  }

  override componentDidCatch(error: unknown): void {
    reportAppError(error, { command: 'render_recap' });
  }

  override componentDidUpdate(
    prevProps: Readonly<{ children: ReactNode; resetKey: string }>
  ): void {
    if (prevProps.resetKey !== this.props.resetKey && this.state.hasError) {
      this.setState({ hasError: false });
    }
  }

  override render() {
    if (this.state.hasError) {
      return (
        <div
          className="glass rounded-2xl p-6 text-sm space-y-2"
          style={{ color: 'var(--lumen-text-muted)' }}
        >
          <p>
            Recap view hit an unexpected rendering issue. Try reopening this session, or switch away
            from the Recap tab and back.
          </p>
          <p className="text-xs" style={{ color: 'var(--lumen-text-tertiary)' }}>
            If this keeps happening, copy the safe report from Help → Diagnostics.
          </p>
        </div>
      );
    }
    return this.props.children;
  }
}

/** Isolates TipTap / ProseMirror failures so the rest of the recap toolbar still works. */
class RecapMarkdownEditorBoundary extends Component<
  { resetKey: string; fallbackMarkdown: string; children: ReactNode },
  { hasError: boolean }
> {
  override state = { hasError: false };

  static getDerivedStateFromError(): { hasError: boolean } {
    return { hasError: true };
  }

  override componentDidCatch(error: unknown): void {
    reportAppError(error, { command: 'render_recap' });
  }

  override componentDidUpdate(
    prevProps: Readonly<{ resetKey: string; fallbackMarkdown: string; children: ReactNode }>
  ): void {
    if (prevProps.resetKey !== this.props.resetKey && this.state.hasError) {
      this.setState({ hasError: false });
    }
  }

  override render() {
    if (this.state.hasError) {
      return (
        <div className="space-y-2">
          <p className="text-xs" style={{ color: 'var(--lumen-text-muted)' }}>
            Rich editor could not load this recap (unexpected Markdown or editor state). Raw
            Markdown below — &quot;Copy all&quot; still works.
          </p>
          <pre
            className="glass max-h-[70vh] overflow-auto rounded-2xl border p-4 text-xs leading-relaxed whitespace-pre-wrap font-mono"
            style={{ borderColor: 'var(--lumen-glass-border)', color: 'var(--lumen-text-primary)' }}
          >
            {this.props.fallbackMarkdown}
          </pre>
        </div>
      );
    }
    return this.props.children;
  }
}

export function SessionRecapTab({
  meetingId,
  isLive,
  onReloadSession,
}: {
  meetingId: string;
  isLive: boolean;
  onReloadSession: () => Promise<void>;
}) {
  return (
    <SessionRecapErrorBoundary resetKey={meetingId}>
      <SessionRecapTabInner
        meetingId={meetingId}
        isLive={isLive}
        onReloadSession={onReloadSession}
      />
    </SessionRecapErrorBoundary>
  );
}

function SessionRecapTabInner({
  meetingId,
  isLive,
  onReloadSession,
}: {
  meetingId: string;
  isLive: boolean;
  onReloadSession: () => Promise<void>;
}) {
  const { settings, save } = useSettings();
  const location = useLocation();
  const navigate = useNavigate();
  const [summary, setSummary] = useState<SummaryPayload | null>(null);
  const [loading, setLoading] = useState(true);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [phase, setPhase] = useState<Phase>('idle');
  const [error, setError] = useState<string | null>(null);
  const [regenBusy, setRegenBusy] = useState(false);
  const [sessionTemplate, setSessionTemplate] = useState('smart_recap');
  const [sessionLanguage, setSessionLanguage] = useState('en');
  const [sessionDetailLevel, setSessionDetailLevel] = useState('standard');
  const [sessionAudience, setSessionAudience] = useState('participants');
  const [sessionTone, setSessionTone] = useState('neutral');
  const [oneOffInstruction, setOneOffInstruction] = useState('');
  const [showTuneControls, setShowTuneControls] = useState(false);
  const [comparisonBaseline, setComparisonBaseline] = useState<SummaryPayload | null>(null);
  const [mergePreviousSections, setMergePreviousSections] = useState<Record<string, boolean>>({});
  const [mergePreviousActions, setMergePreviousActions] = useState(false);
  const [versions, setVersions] = useState<SummaryVersion[]>([]);
  const [showVersionHistory, setShowVersionHistory] = useState(false);
  const [restoringVersionId, setRestoringVersionId] = useState<string | null>(null);
  const [templateModalOpen, setTemplateModalOpen] = useState(false);
  const [templateModalCreate, setTemplateModalCreate] = useState(false);
  const editorMdRef = useRef<SummaryMarkdownEditorHandle>(null);
  const [copyAllConfirmed, setCopyAllConfirmed] = useState(false);
  const copyAllResetTimer = useRef<ReturnType<typeof setTimeout> | null>(null);
  const [editorReady, setEditorReady] = useState(false);
  // Pill visibility — off by default, persisted locally so the user's
  // preference survives reloads. Persistence is intentionally
  // localStorage-scoped (not workspace settings) because it's a viewing
  // preference, not part of the saved recap.
  const [showCitations, setShowCitations] = useState<boolean>(() => readShowCitationsPref());
  useEffect(() => {
    writeShowCitationsPref(showCitations);
  }, [showCitations]);
  const localConfigDirtyRef = useRef(false);
  // Synchronous re-entrancy latch for Regenerate. `regenBusy`/`disabled` are
  // async React state — a hard double-click fires the second handler before the
  // re-render disables the button, so both would call `generate_summary` (a
  // billed LLM call → double billing + racing `summary-complete`). The latch
  // rejects the second click within the same tick. Mirrors SpeakerQuickPicker.
  const regenLatchRef = useRef(createSingleFlight());
  const generationBaselineCreatedAtRef = useRef<number | null>(null);
  const hydratedMeetingIdRef = useRef<string | null>(null);
  const summaryId = summary?.id ?? null;
  const summaryVersionKey = summary ? `${summary.id}:${summary.createdAt}` : null;
  const summaryTemplateValue = summary?.template;
  const summaryOutputLanguageValue = summary?.outputLanguage;
  const summaryDetailLevelValue = summary?.detailLevel;

  const load = useCallback(
    async (opts?: { silent?: boolean }) => {
      const silent = opts?.silent === true;
      if (!silent) {
        setLoading(true);
        setLoadError(null);
      }
      try {
        const [row, versionRows] = await Promise.all([
          invoke<SummaryPayload | null>('get_summary', {
            meeting_id: meetingId,
            meetingId,
          }),
          invoke<SummaryVersion[]>('list_summary_versions', {
            meeting_id: meetingId,
            meetingId,
          }),
        ]);
        setSummary(normalizeSummaryPayload(row ?? null));
        setVersions(Array.isArray(versionRows) ? versionRows : []);
        if (!silent) {
          setError(null);
          setLoadError(null);
        }

        const stored = readPipelineState(meetingId);
        const baselineCreatedAt = generationBaselineCreatedAtRef.current;
        if (shouldClearPipelineForFetchedSummary(stored, row?.createdAt, baselineCreatedAt)) {
          clearPipelineState(meetingId);
          setPhase('idle');
          generationBaselineCreatedAtRef.current = null;
          void onReloadSession();
        }
      } catch (e) {
        if (!silent) {
          setLoadError(recapLoadErrorMessage(e));
          setSummary(null);
        }
      } finally {
        if (!silent) setLoading(false);
      }
    },
    [meetingId, onReloadSession]
  );

  useEffect(() => {
    void load();
  }, [load]);

  /** Restore pipeline banner from storage (e.g. after jumping to Recap when recording ends). */
  useLayoutEffect(() => {
    void location.pathname;
    const st = readPipelineState(meetingId);
    if (st?.phase === 'diarizing') setPhase('diarizing');
    else if (st?.phase === 'summarizing') setPhase('summarizing');
    else setPhase('idle');
  }, [meetingId, location.pathname]);

  /** If events were missed, poll summaries until reconciled via `load` + storage. */
  useEffect(() => {
    const st = readPipelineState(meetingId);
    const busyLocal = phase === 'diarizing' || phase === 'summarizing';
    if (!busyLocal || !st) return;
    const timer = window.setInterval(() => {
      void load({ silent: true });
    }, 2500);
    return () => clearInterval(timer);
  }, [phase, meetingId, load]);

  useEffect(() => {
    return () => {
      if (copyAllResetTimer.current) clearTimeout(copyAllResetTimer.current);
    };
  }, []);

  useEffect(() => {
    if (!summaryVersionKey) {
      startTransition(() => setEditorReady(false));
      return;
    }
    startTransition(() => setEditorReady(false));

    let cancelled = false;
    let idleHandle: number | null = null;

    const mountHeavyEditor = () => {
      if (cancelled) return;
      startTransition(() => setEditorReady(true));
    };

    // TipTap + Markdown parse is expensive on large recaps and blocks the main thread. Show plain
    // text immediately (below), then mount the editor once the browser has painted and is idle.
    const armTimer = globalThis.setTimeout(() => {
      if (typeof globalThis.requestIdleCallback === 'function') {
        idleHandle = globalThis.requestIdleCallback(mountHeavyEditor, { timeout: 1200 });
      } else {
        globalThis.requestAnimationFrame(() => {
          globalThis.requestAnimationFrame(mountHeavyEditor);
        });
      }
    }, 0);

    return () => {
      cancelled = true;
      globalThis.clearTimeout(armTimer);
      if (idleHandle !== null && typeof globalThis.cancelIdleCallback === 'function') {
        globalThis.cancelIdleCallback(idleHandle);
      }
    };
  }, [summaryVersionKey]);

  useEffect(() => {
    const unsubs: (() => void)[] = [];
    const payloadMeetingId = (payload: Record<string, unknown>): string | null => {
      const camel = payload.meetingId;
      if (typeof camel === 'string' && camel.trim()) return camel;
      const snake = payload.meeting_id;
      if (typeof snake === 'string' && snake.trim()) return snake;
      return null;
    };
    const handlers: [string, (p: Record<string, unknown>) => void][] = [
      [
        'post-processing-started',
        (payload) => {
          if (payloadMeetingId(payload) !== meetingId) return;
          const t = Date.now();
          writePipelineState(meetingId, 'diarizing', t);
          setPhase('diarizing');
        },
      ],
      [
        'summarization-started',
        (payload) => {
          if (payloadMeetingId(payload) !== meetingId) return;
          const t = Date.now();
          writePipelineState(meetingId, 'summarizing', t);
          setPhase('summarizing');
        },
      ],
      [
        'summary-complete',
        (payload) => {
          if (payloadMeetingId(payload) !== meetingId) return;
          clearPipelineState(meetingId);
          setPhase('idle');
          generationBaselineCreatedAtRef.current = null;
          localConfigDirtyRef.current = false;
          hydratedMeetingIdRef.current = null;
          void load({ silent: true });
          void onReloadSession();
        },
      ],
      [
        'summary-error',
        (payload) => {
          if (payloadMeetingId(payload) !== meetingId) return;
          clearPipelineState(meetingId);
          setPhase('error');
          generationBaselineCreatedAtRef.current = null;
          setRegenBusy(false);
          const rawMessage =
            typeof payload.message === 'string' && payload.message ? payload.message : '';
          const reason =
            typeof payload.reason === 'string' && payload.reason ? payload.reason : null;
          const quota = describeQuotaBlockedError(rawMessage);
          // LUM-0152: the backend now classifies the failure before emitting, so
          // a diagnosed condition (`plan_blocked`, `no_speech_detected`, …) is
          // stated in the same voice as the in-recording Pulse banner instead of
          // falling through to `describeUnknownError`'s "An unexpected problem
          // occurred." That fallback is kept for genuinely unclassified errors.
          const code =
            typeof payload.code === 'string' && payload.code.trim() ? payload.code.trim() : null;
          const classified = code ? explainCaptureFailure({ code, reason }) : null;
          const msg =
            classified && !classified.unknown
              ? classified.detail
              : reason
                ? userMessageForQuotaReason(reason)
                : quota
                  ? quota.userMessage
                  : actionErrorMessage(
                      rawMessage || 'Recap generation failed.',
                      'generate_summary'
                    );
          setError(msg);
        },
      ],
      [
        'post-processing-cancelled',
        (payload) => {
          if (payloadMeetingId(payload) !== meetingId) return;
          clearPipelineState(meetingId);
          setPhase('idle');
          generationBaselineCreatedAtRef.current = null;
          setRegenBusy(false);
        },
      ],
    ];
    for (const [ev, fn] of handlers) {
      listen(ev, ({ payload }) => {
        fn(payload as Record<string, unknown>);
      }).then((u) => unsubs.push(u));
    }
    return () => {
      for (const u of unsubs) u();
    };
  }, [meetingId, load, onReloadSession]);

  useEffect(() => {
    if (phase !== 'diarizing' && phase !== 'summarizing') return;
    const timer = window.setTimeout(() => {
      const st = readPipelineState(meetingId);
      if (!st) {
        setPhase('idle');
        return;
      }
      // Recovery path: if progress event was lost, unblock Regenerate.
      const elapsedMs = Date.now() - st.startedAt;
      if (elapsedMs >= 180_000) {
        clearPipelineState(meetingId);
        setPhase('idle');
        setRegenBusy(false);
      }
    }, 185_000);
    return () => window.clearTimeout(timer);
  }, [phase, meetingId]);

  const copyAll = async () => {
    const raw = editorMdRef.current?.getMarkdown().trim() || recapMarkdownDoc.trim() || '';
    if (!raw) return;
    // Always strip inline `[MM:SS-...]` citations from the clipboard
    // payload — the recap reads cleanly without them when pasted into
    // another tool. The badges' UI-only visibility toggle does not
    // affect this; raw bracket markers should never leak to the
    // clipboard regardless of how the pills are currently being
    // displayed in the editor.
    const md = stripTimestampCitations(raw)
      .replace(/[ \t]+\n/g, '\n')
      .trim();
    if (!md) return;
    try {
      await navigator.clipboard.writeText(md);
      if (copyAllResetTimer.current) clearTimeout(copyAllResetTimer.current);
      setCopyAllConfirmed(true);
      copyAllResetTimer.current = setTimeout(() => {
        setCopyAllConfirmed(false);
        copyAllResetTimer.current = null;
      }, 2200);
    } catch {
      setCopyAllConfirmed(false);
    }
  };

  const regenerate = async () => {
    if (!settings || regenBusy) return;
    if (sessionTemplate.startsWith('custom:')) {
      const tid = sessionTemplate.slice('custom:'.length);
      const selected = (settings.summaryCustomTemplates ?? []).find((t) => t.id === tid);
      if (!selected || !isTemplateValid(selected)) {
        setError(
          'Selected custom template is incomplete. Open "View all", fill title/context/sections, then try again.'
        );
        return;
      }
    }
    // Take the latch AFTER the synchronous precondition/validation returns
    // above (those exit without a job, so they must not hold it) and before any
    // state mutation or the invoke. A second click in the same tick fails here.
    if (!regenLatchRef.current.claim()) return;
    localConfigDirtyRef.current = true;
    setComparisonBaseline(summary);
    setMergePreviousSections({});
    setMergePreviousActions(false);
    generationBaselineCreatedAtRef.current = summary?.createdAt ?? null;
    setRegenBusy(true);
    setError(null);
    const t = Date.now();
    writePipelineState(meetingId, 'summarizing', t);
    setPhase('summarizing');
    try {
      await invoke<void>('generate_summary', {
        meeting_id: meetingId,
        meetingId,
        template: sessionTemplate,
        output_language: sessionLanguage,
        outputLanguage: sessionLanguage,
        detail_level: sessionDetailLevel,
        detailLevel: sessionDetailLevel,
        audience: sessionAudience,
        tone: sessionTone,
        one_off_instruction: oneOffInstruction,
        oneOffInstruction,
      });
    } catch (e) {
      clearPipelineState(meetingId);
      setPhase('error');
      generationBaselineCreatedAtRef.current = null;
      setError(actionErrorMessage(e, 'generate_summary'));
      setRegenBusy(false);
      regenLatchRef.current.release();
      return;
    }
    // Job started (completion arrives via `summary-complete`); free the latch so
    // a later deliberate Regenerate works — the button stays disabled meanwhile
    // via `phase === 'summarizing'`.
    setRegenBusy(false);
    regenLatchRef.current.release();
  };

  const restoreVersion = async (version: SummaryVersion) => {
    if (restoringVersionId || version.id === summary?.id) return;
    setRestoringVersionId(version.id);
    setError(null);
    try {
      const row = await invoke<SummaryPayload>('restore_summary_version', {
        meeting_id: meetingId,
        meetingId,
        summary_id: version.id,
        summaryId: version.id,
      });
      setSummary(normalizeSummaryPayload(row));
      setComparisonBaseline(null);
      setMergePreviousSections({});
      setMergePreviousActions(false);
      setShowVersionHistory(false);
      await load({ silent: true });
    } catch (e) {
      setError(actionErrorMessage(e, 'restore_summary_version'));
    } finally {
      setRestoringVersionId(null);
    }
  };

  const keepGeneratedVersion = () => {
    setComparisonBaseline(null);
    setMergePreviousSections({});
    setMergePreviousActions(false);
  };

  const saveMergedVersion = async () => {
    if (!summary || !comparisonBaseline || restoringVersionId) return;
    setRestoringVersionId(comparisonBaseline.id);
    setError(null);
    try {
      const restored = await invoke<SummaryPayload>('restore_summary_version', {
        meeting_id: meetingId,
        meetingId,
        summary_id: comparisonBaseline.id,
        summaryId: comparisonBaseline.id,
      });
      const previousByTitle = new Map(
        comparisonBaseline.sections.map((section) => [section.title, section])
      );
      const sections = summary.sections.map((section) => {
        const previous = previousByTitle.get(section.title);
        return {
          title: section.title,
          content:
            mergePreviousSections[section.title] && previous ? previous.content : section.content,
        };
      });
      const merged = await invoke<SummaryPayload>('sync_summary_document', {
        meeting_id: meetingId,
        meetingId,
        summary_id: restored.id,
        summaryId: restored.id,
        title: summary.title,
        sections,
        action_items: mergePreviousActions ? comparisonBaseline.actionItems : summary.actionItems,
        actionItems: mergePreviousActions ? comparisonBaseline.actionItems : summary.actionItems,
      });
      setSummary(normalizeSummaryPayload(merged));
      keepGeneratedVersion();
      await load({ silent: true });
    } catch (error) {
      setError(
        `Could not save the merged recap. Both source versions remain in History. ${actionErrorMessage(error, 'sync_summary_document')}`
      );
    } finally {
      setRestoringVersionId(null);
    }
  };

  const setSummaryLanguage = async (code: string) => {
    localConfigDirtyRef.current = true;
    setSessionLanguage(code);
  };

  const setSummaryTemplatePref = useCallback(async (template: string) => {
    localConfigDirtyRef.current = true;
    setSessionTemplate(template);
  }, []);

  useEffect(() => {
    if (!settings) return;
    const legacyPrefix = 'custom:sys-';
    if (sessionTemplate.startsWith(legacyPrefix)) {
      const normalized = sessionTemplate.slice(legacyPrefix.length).trim();
      if (normalized) {
        setSessionTemplate(normalized);
      }
    }
  }, [settings, sessionTemplate]);

  const setDetailLevel = async (lvl: string) => {
    localConfigDirtyRef.current = true;
    setSessionDetailLevel(lvl);
  };

  useEffect(() => {
    hydratedMeetingIdRef.current = null;
    localConfigDirtyRef.current = false;
    generationBaselineCreatedAtRef.current = null;
    setComparisonBaseline(null);
    setMergePreviousSections({});
    setMergePreviousActions(false);
  }, []);

  useEffect(() => {
    if (!settings) return;
    if (localConfigDirtyRef.current) return;
    if (hydratedMeetingIdRef.current === meetingId) return;
    if (summaryId) {
      hydratedMeetingIdRef.current = meetingId;
      setSessionTemplate(summaryTemplateValue || settings.summaryTemplate || 'smart_recap');
      setSessionLanguage(summaryOutputLanguageValue || settings.summaryOutputLanguage || 'en');
      setSessionDetailLevel(summaryDetailLevelValue || settings.summaryDetailLevel || 'standard');
      return;
    }
    setSessionTemplate(settings.summaryTemplate || 'smart_recap');
    setSessionLanguage(settings.summaryOutputLanguage || 'en');
    setSessionDetailLevel(settings.summaryDetailLevel || 'standard');
  }, [
    settings,
    meetingId,
    summaryId,
    summaryTemplateValue,
    summaryOutputLanguageValue,
    summaryDetailLevelValue,
  ]);

  const showProgress = phase === 'diarizing' || phase === 'summarizing';
  const hasSummary = Boolean(summary);

  /**
   * LUM-0152. A finished session with **zero transcript segments** cannot
   * produce a recap: `generate_summary` runs `run_post_meeting`, which returns
   * "Transcription produced no usable lines" before it ever reaches the LLM. The
   * Recap tab used to offer "Create recap" anyway — a primary call to action
   * that could only fail — and then explained the failure as "An unexpected
   * problem occurred". Both halves are fixed here: the CTA is replaced by an
   * honest empty state that names the recorded reason and offers the one action
   * that *can* work (transcribe from the saved audio).
   *
   * Deliberately gated on `loaded` so the empty state cannot flash before the
   * probe settles, and on `!isLive` because a live session legitimately has no
   * segments in its first seconds.
   */
  const { status: recoveryStatus, loaded: recoveryStatusLoaded } =
    useMeetingRecoveryStatus(meetingId);
  /** No transcript exists, so no recap can be generated from this session. */
  const recapImpossible = !isLive && recoveryStatusLoaded && recoveryStatus?.segmentCount === 0;
  const hasNoTranscript = recapImpossible && !hasSummary;
  const captureExplanation = useMemo(
    () => explainCaptureFailure(recoveryStatus?.captureFailure),
    [recoveryStatus?.captureFailure]
  );

  const actionLabel = hasSummary
    ? 'Generate new version'
    : isLive
      ? 'Generate draft'
      : 'Generate recap';
  const actionHint = hasSummary
    ? 'Generate a new recap version with the selected template and tuning. The current recap stays visible until the new version completes.'
    : isLive
      ? 'Generate an initial recap draft from the transcript captured so far.'
      : 'Generate the first recap for this recording.';

  /** True while diarization / summarization is running (events) or Regenerate is awaiting `generate_summary`. */
  const summaryPipelineBusy = showProgress || regenBusy;

  /**
   * Per-section edit metadata for the TipTap edit-marker extension.
   *
   * The extension keys decoration ranges by section heading text, so the
   * `title` here MUST match the heading the editor will see after
   * `buildDocumentMarkdown`. Built from `summary.sections` directly (in
   * the same order TipTap will render them).
   */
  const sectionsMeta = useMemo(() => {
    if (!summary) return [];
    return summary.sections.map((s) => ({
      title: s.title,
      originalContent: s.originalContent ?? null,
      manuallyEditedAt: s.manuallyEditedAt ?? null,
    }));
  }, [summary]);

  /**
   * Jump targets for the inline citation badges. Both callbacks dispatch
   * a route change so the existing `?t=<ms>` deep-link wiring in
   * `SessionDetail.tsx` does the actual playback / scroll work.
   */
  const handleJumpAudio = useCallback(
    (ms: number) => {
      const t = Math.max(0, Math.floor(ms));
      const prev =
        location.state != null && typeof location.state === 'object'
          ? { ...(location.state as Record<string, unknown>) }
          : {};
      navigate(`/sessions/${meetingId}/playback?t=${t}`, {
        state: { ...prev, recapJumpMs: t },
      });
    },
    [meetingId, navigate, location.state]
  );

  const handleJumpTranscript = useCallback(
    (ms: number) => {
      const t = Math.max(0, Math.floor(ms));
      const prev =
        location.state != null && typeof location.state === 'object'
          ? { ...(location.state as Record<string, unknown>) }
          : {};
      navigate(`/sessions/${meetingId}/echo?t=${t}`, {
        state: { ...prev, recapJumpMs: t },
      });
    },
    [meetingId, navigate, location.state]
  );

  // LUM-0132: a saved recap can be structurally valid yet carry nothing a reader
  // can use. Bare headings look like a broken product, so say what happened and
  // keep the regenerate path obvious.
  const recapHasNoContent = useMemo(() => {
    if (!summary) return false;
    return (
      summary.sections.every((section) => !section.content.trim()) &&
      summary.actionItems.every((item) => !item.trim()) &&
      summary.keyTimestamps.every((stamp) => !stamp.label.trim())
    );
  }, [summary]);

  const recapMarkdownDoc = useMemo(() => {
    if (!summary) return '';
    const customs = settings?.summaryCustomTemplates ?? [];
    const groups = sectionGroupsAlignedWithSummary(
      summary.template,
      customs,
      summary.sections.length
    );
    const sections = summary.sections.map((s, idx) => ({
      ...s,
      group: groups[idx] ?? '',
    }));
    return buildDocumentMarkdown({
      title: summary.title,
      sections,
      actionItems: summary.actionItems,
    });
  }, [summary, settings]);

  const activeTemplateRecord = useMemo(
    () =>
      summary
        ? resolvedRecapTemplate(summary.template, settings?.summaryCustomTemplates ?? [])
        : null,
    [summary, settings]
  );

  if (loading && !summary && !showProgress) {
    return (
      <div className="glass rounded-2xl p-10 text-center">
        <span className="lumen-spinner mx-auto h-8 w-8 border-2" />
        <p className="mt-4 text-sm" style={{ color: 'var(--lumen-text-muted)' }}>
          Loading recap…
        </p>
      </div>
    );
  }

  if (loadError && !summary && !showProgress) {
    return (
      <div
        className="glass rounded-2xl border p-6"
        role="alert"
        style={{
          borderColor: 'var(--lumen-status-warn-border)',
          background: 'var(--lumen-status-warn-bg)',
          color: 'var(--lumen-status-warn-text)',
        }}
      >
        <h3 className="text-base font-semibold">Recap temporarily unavailable</h3>
        <p className="mt-2 max-w-2xl text-sm leading-6">{loadError}</p>
        <button
          type="button"
          className="lumen-interactive-hover mt-4 min-h-11 rounded-xl px-4 text-sm font-medium"
          style={{ border: '1px solid var(--lumen-status-warn-border)' }}
          onClick={() => void load()}
        >
          Try loading recap again
        </button>
      </div>
    );
  }

  return (
    <div className="space-y-3">
      {error && (
        /* Announced, not silently swapped in: this banner appears asynchronously
           when a pipeline event arrives, and the user may be reading elsewhere.
           `<output>` over `role="status"` per Biome's `useSemanticElements`. */
        <output
          aria-live="polite"
          className="block rounded-2xl border px-4 py-3 text-sm"
          style={{
            borderColor: 'var(--lumen-status-warn-border)',
            color: 'var(--lumen-status-warn-text)',
            background: 'var(--lumen-status-warn-bg)',
          }}
        >
          {error}
        </output>
      )}

      <div
        className="flex flex-wrap items-center gap-2 rounded-2xl border px-3 py-2"
        style={{ borderColor: 'var(--lumen-glass-border)', background: 'var(--lumen-glass-fill)' }}
      >
        {showTuneControls ? (
          <label
            className="flex items-center gap-1.5 text-xs"
            style={{ color: 'var(--lumen-text-secondary)' }}
            title={`Recap language applies when you tap ${actionLabel}.`}
          >
            <span>Recap language</span>
            <select
              className="glass-input min-h-11 rounded-lg px-2 text-xs outline-none"
              style={{ color: 'var(--lumen-text-primary)' }}
              value={sessionLanguage}
              onChange={(e) => void setSummaryLanguage(e.target.value)}
              disabled={summaryPipelineBusy || !settings}
            >
              {LANG_OPTIONS.map((o) => (
                <option key={o.code} value={o.code}>
                  {o.label}
                </option>
              ))}
            </select>
          </label>
        ) : null}
        <div
          className="flex items-center gap-1.5 text-xs"
          style={{ color: 'var(--lumen-text-secondary)' }}
        >
          {settings ? (
            <RecapTemplatePicker
              variant="session"
              summaryCustomTemplates={settings.summaryCustomTemplates ?? []}
              value={sessionTemplate}
              onChange={(id) => void setSummaryTemplatePref(id)}
              disabled={summaryPipelineBusy}
              onManageTemplates={(mode) => {
                setTemplateModalCreate(mode === 'create');
                setTemplateModalOpen(true);
              }}
            />
          ) : null}
        </div>
        <button
          type="button"
          className="lumen-interactive-hover min-h-11 rounded-lg px-3 text-xs font-medium"
          style={{
            color: showTuneControls ? 'var(--lumen-accent-from)' : 'var(--lumen-text-secondary)',
            background: showTuneControls ? 'var(--lumen-status-info-bg)' : 'transparent',
            border: '1px solid var(--lumen-glass-border)',
          }}
          aria-expanded={showTuneControls}
          aria-label="Tune this recap"
          title="Tune this recap"
          onClick={() => setShowTuneControls((visible) => !visible)}
        >
          Tune
        </button>
        {showTuneControls ? (
          <label
            className="flex items-center gap-1.5 text-xs"
            style={{ color: 'var(--lumen-text-secondary)' }}
          >
            Recap length
            <select
              className="glass-input min-h-11 rounded-lg px-2 text-xs outline-none"
              style={{ color: 'var(--lumen-text-primary)' }}
              value={sessionDetailLevel}
              onChange={(e) => void setDetailLevel(e.target.value)}
              disabled={summaryPipelineBusy || !settings}
            >
              <option value="concise">Concise</option>
              <option value="standard">Standard</option>
              <option value="detailed">Detailed</option>
            </select>
          </label>
        ) : null}
        <button
          type="button"
          onClick={() => void regenerate()}
          disabled={summaryPipelineBusy || !settings || recapImpossible}
          // `disabled:pointer-events-none` suppresses the native tooltip, so the
          // reason has to be reachable by assistive tech another way. It points
          // at the visible sentence in the empty state below.
          {...(hasNoTranscript ? { 'aria-describedby': 'recap-needs-transcript' } : {})}
          title={
            recapImpossible
              ? RECAP_NEEDS_TRANSCRIPT
              : summaryPipelineBusy
                ? phase === 'diarizing'
                  ? 'Processing recording…'
                  : 'Generating recap…'
                : actionHint
          }
          className="min-h-11 rounded-lg px-3 text-xs font-semibold transition-colors disabled:opacity-50 disabled:pointer-events-none"
          style={{
            background: 'var(--lumen-status-info-bg)',
            color: 'var(--lumen-status-info-text)',
            border: '1px solid var(--lumen-status-info-border)',
          }}
        >
          {summaryPipelineBusy
            ? phase === 'diarizing'
              ? 'Separating speakers…'
              : 'Generating…'
            : actionLabel}
        </button>
        <button
          type="button"
          onClick={() => setShowCitations((v) => !v)}
          disabled={summaryPipelineBusy || !summary}
          aria-pressed={showCitations}
          title={showCitations ? 'Hide timestamps' : 'Show timestamps'}
          className="lumen-interactive-hover ml-auto inline-flex min-h-11 items-center justify-center gap-1.5 rounded-lg px-2.5 text-xs font-medium disabled:opacity-40"
          style={{
            color: showCitations
              ? 'var(--lumen-accent-from, var(--lumen-text-primary))'
              : 'var(--lumen-text-secondary)',
          }}
        >
          {showCitations ? (
            <svg
              viewBox="0 0 16 16"
              fill="none"
              className="h-3.5 w-3.5 shrink-0"
              aria-hidden
              stroke="currentColor"
              strokeWidth="1.6"
              strokeLinecap="round"
              strokeLinejoin="round"
            >
              <title>Timestamps visible</title>
              <path d="M1.5 8s2.5-4.5 6.5-4.5S14.5 8 14.5 8 12 12.5 8 12.5 1.5 8 1.5 8Z" />
              <circle cx="8" cy="8" r="2" />
            </svg>
          ) : (
            <svg
              viewBox="0 0 16 16"
              fill="none"
              className="h-3.5 w-3.5 shrink-0"
              aria-hidden
              stroke="currentColor"
              strokeWidth="1.6"
              strokeLinecap="round"
              strokeLinejoin="round"
            >
              <title>Timestamps hidden</title>
              <path d="M2 2 14 14" />
              <path d="M3.3 5.3C2.2 6.5 1.5 8 1.5 8s2.5 4.5 6.5 4.5c1.3 0 2.4-.3 3.4-.8" />
              <path d="M6.4 3.7C6.9 3.6 7.4 3.5 8 3.5 12 3.5 14.5 8 14.5 8s-.5.9-1.4 1.9" />
              <path d="M6.4 6.4a2 2 0 0 0 2.8 2.8" />
            </svg>
          )}
          Timestamps
        </button>
        {versions.length > 1 ? (
          <button
            type="button"
            className="lumen-interactive-hover inline-flex min-h-11 items-center justify-center rounded-lg px-3 text-xs font-medium"
            style={{
              color: showVersionHistory
                ? 'var(--lumen-status-info-text)'
                : 'var(--lumen-text-secondary)',
              background: showVersionHistory ? 'var(--lumen-status-info-bg)' : 'transparent',
              border: '1px solid var(--lumen-glass-border)',
            }}
            aria-expanded={showVersionHistory}
            onClick={() => setShowVersionHistory((visible) => !visible)}
          >
            History ({versions.length})
          </button>
        ) : null}
        <button
          type="button"
          onClick={() => void copyAll()}
          disabled={summaryPipelineBusy || !summary}
          aria-label={copyAllConfirmed ? 'Copied to clipboard' : 'Copy full recap as Markdown'}
          className="lumen-interactive-hover inline-flex min-h-11 items-center justify-center gap-1.5 rounded-lg px-3 text-xs font-medium disabled:opacity-40"
          style={{
            color: copyAllConfirmed
              ? 'var(--lumen-status-success-text)'
              : 'var(--lumen-text-secondary)',
          }}
        >
          {copyAllConfirmed ? (
            <>
              <svg
                viewBox="0 0 16 16"
                fill="none"
                className="h-3.5 w-3.5 shrink-0"
                aria-hidden
                stroke="currentColor"
                strokeWidth="2"
                strokeLinecap="round"
                strokeLinejoin="round"
              >
                <title>Copied</title>
                <path d="m3 8 3 3 7-8" />
              </svg>
              Copied
            </>
          ) : (
            'Copy all'
          )}
        </button>
      </div>

      {showTuneControls ? (
        <section
          className="grid gap-3 rounded-2xl border p-4 sm:grid-cols-2 lg:grid-cols-[minmax(0,0.8fr)_minmax(0,0.8fr)_minmax(18rem,2fr)]"
          style={{
            borderColor: 'var(--lumen-glass-border)',
            background: 'var(--lumen-glass-fill)',
          }}
          aria-label="Recap tuning controls"
        >
          <label className="text-xs" style={{ color: 'var(--lumen-text-secondary)' }}>
            Primary reader
            <select
              className="glass-input mt-1 min-h-11 w-full rounded-lg px-3 text-sm outline-none"
              value={sessionAudience}
              onChange={(event) => setSessionAudience(event.target.value)}
              disabled={summaryPipelineBusy}
            >
              <option value="participants">Participants & stakeholders</option>
              <option value="leadership">Leadership</option>
              <option value="client">External client</option>
            </select>
          </label>
          <label className="text-xs" style={{ color: 'var(--lumen-text-secondary)' }}>
            Voice
            <select
              className="glass-input mt-1 min-h-11 w-full rounded-lg px-3 text-sm outline-none"
              value={sessionTone}
              onChange={(event) => setSessionTone(event.target.value)}
              disabled={summaryPipelineBusy}
            >
              <option value="neutral">Neutral & factual</option>
              <option value="direct">Direct & action-oriented</option>
              <option value="formal">Formal & restrained</option>
            </select>
          </label>
          <label className="text-xs" style={{ color: 'var(--lumen-text-secondary)' }}>
            One-run emphasis <span style={{ color: 'var(--lumen-text-muted)' }}>(optional)</span>
            <input
              className="glass-input mt-1 min-h-11 w-full rounded-lg px-3 text-sm outline-none"
              value={oneOffInstruction}
              maxLength={800}
              placeholder="Example: lead with margin risk and preserve the launch condition"
              onChange={(event) => setOneOffInstruction(event.target.value)}
              disabled={summaryPipelineBusy}
            />
          </label>
          <p
            className="text-[11px] leading-5 sm:col-span-2 lg:col-span-3"
            style={{ color: 'var(--lumen-text-muted)' }}
          >
            Reader, voice, and emphasis apply only to the next generation. Evidence and template
            guardrails always take priority.
          </p>
        </section>
      ) : null}

      {comparisonBaseline && summary && comparisonBaseline.id !== summary.id ? (
        <section
          className="rounded-2xl border p-4"
          style={{
            borderColor: 'var(--lumen-status-info-border)',
            background: 'var(--lumen-status-info-bg)',
          }}
          aria-label="Compare recap versions"
        >
          <div className="flex flex-wrap items-start justify-between gap-3">
            <div>
              <p
                className="text-xs font-semibold uppercase tracking-[0.1em]"
                style={{ color: 'var(--lumen-status-info-text)' }}
              >
                New version ready · review before deciding
              </p>
              <h3
                className="mt-1 text-base font-semibold"
                style={{ color: 'var(--lumen-text-primary)' }}
              >
                Compare generated and previous content
              </h3>
              <p className="mt-1 text-xs" style={{ color: 'var(--lumen-text-muted)' }}>
                The previous version remains in History. Select previous sections to create a merged
                latest version, or keep/restore either version unchanged.
              </p>
            </div>
            <div className="flex flex-wrap gap-2">
              <button
                type="button"
                className="lumen-interactive-hover min-h-11 rounded-lg px-3 text-xs"
                style={{ color: 'var(--lumen-text-secondary)' }}
                onClick={() =>
                  void restoreVersion({
                    id: comparisonBaseline.id,
                    template: comparisonBaseline.template,
                    outputLanguage: comparisonBaseline.outputLanguage ?? undefined,
                    detailLevel: comparisonBaseline.detailLevel ?? undefined,
                    provider: comparisonBaseline.provider,
                    createdAt: comparisonBaseline.createdAt,
                  })
                }
              >
                Restore previous
              </button>
              <button
                type="button"
                className="lumen-interactive-hover min-h-11 rounded-lg px-3 text-xs font-medium"
                style={{
                  color: 'var(--lumen-status-info-text)',
                  border: '1px solid var(--lumen-status-info-border)',
                }}
                onClick={keepGeneratedVersion}
              >
                Keep new version
              </button>
              <button
                type="button"
                className="min-h-11 rounded-lg px-3 text-xs font-semibold disabled:opacity-45"
                style={{
                  color: 'var(--lumen-status-info-text)',
                  background: 'var(--lumen-glass-fill)',
                  border: '1px solid var(--lumen-status-info-border)',
                }}
                disabled={restoringVersionId != null}
                onClick={() => void saveMergedVersion()}
              >
                Save merged version
              </button>
            </div>
          </div>
          <div className="mt-4 space-y-3">
            {summary.sections.map((generatedSection) => {
              const previousSection = comparisonBaseline.sections.find(
                (section) => section.title === generatedSection.title
              );
              return (
                <div
                  key={generatedSection.id}
                  className="grid gap-3 rounded-xl border p-3 md:grid-cols-2"
                  style={{ borderColor: 'var(--lumen-glass-border)' }}
                >
                  <div>
                    <p
                      className="text-xs font-semibold"
                      style={{ color: 'var(--lumen-text-primary)' }}
                    >
                      New · {generatedSection.title}
                    </p>
                    <p
                      className="mt-1 line-clamp-4 whitespace-pre-wrap text-xs leading-5"
                      style={{ color: 'var(--lumen-text-secondary)' }}
                    >
                      {generatedSection.content || 'No supported content.'}
                    </p>
                  </div>
                  <div>
                    <div className="flex items-center justify-between gap-3">
                      <p
                        className="text-xs font-semibold"
                        style={{ color: 'var(--lumen-text-primary)' }}
                      >
                        Previous · {generatedSection.title}
                      </p>
                      <label
                        className="inline-flex min-h-11 items-center gap-2 text-xs"
                        style={{ color: 'var(--lumen-text-secondary)' }}
                      >
                        <input
                          type="checkbox"
                          checked={mergePreviousSections[generatedSection.title] === true}
                          disabled={!previousSection}
                          onChange={(event) =>
                            setMergePreviousSections((current) => ({
                              ...current,
                              [generatedSection.title]: event.target.checked,
                            }))
                          }
                        />
                        Use previous
                      </label>
                    </div>
                    <p
                      className="mt-1 line-clamp-4 whitespace-pre-wrap text-xs leading-5"
                      style={{ color: 'var(--lumen-text-secondary)' }}
                    >
                      {previousSection?.content || 'No matching section in the previous template.'}
                    </p>
                  </div>
                </div>
              );
            })}
            <label
              className="inline-flex min-h-11 items-center gap-2 text-xs"
              style={{ color: 'var(--lumen-text-secondary)' }}
            >
              <input
                type="checkbox"
                checked={mergePreviousActions}
                onChange={(event) => setMergePreviousActions(event.target.checked)}
              />
              Use the previous action list in the merged version
            </label>
          </div>
        </section>
      ) : null}

      {showVersionHistory && versions.length > 1 ? (
        <section
          className="rounded-2xl border p-4"
          style={{
            borderColor: 'var(--lumen-glass-border)',
            background: 'var(--lumen-glass-fill)',
          }}
          aria-label="Recap version history"
        >
          <div className="flex items-start justify-between gap-4">
            <div>
              <h3 className="text-sm font-semibold" style={{ color: 'var(--lumen-text-primary)' }}>
                Recap history
              </h3>
              <p className="mt-1 text-xs" style={{ color: 'var(--lumen-text-muted)' }}>
                Restoring creates a new latest version. Nothing in this history is overwritten.
              </p>
            </div>
            <button
              type="button"
              className="lumen-interactive-hover min-h-11 rounded-lg px-3 text-xs"
              style={{ color: 'var(--lumen-text-secondary)' }}
              onClick={() => setShowVersionHistory(false)}
            >
              Close
            </button>
          </div>
          <ol className="mt-3 divide-y" style={{ borderColor: 'var(--lumen-glass-border)' }}>
            {versions.map((version, index) => {
              const template = resolvedRecapTemplate(
                version.template,
                settings?.summaryCustomTemplates ?? []
              );
              const current = version.id === summary?.id;
              return (
                <li key={version.id} className="flex flex-wrap items-center gap-3 py-3">
                  <div className="min-w-0 flex-1">
                    <p className="text-sm" style={{ color: 'var(--lumen-text-primary)' }}>
                      {template?.name ?? 'Recap'}
                      {current ? ' · Current' : index === 0 ? ' · Latest' : ''}
                    </p>
                    <p className="mt-1 text-xs" style={{ color: 'var(--lumen-text-muted)' }}>
                      {new Date(version.createdAt).toLocaleString()}
                      {version.detailLevel ? ` · ${version.detailLevel}` : ''}
                      {version.outputLanguage ? ` · ${version.outputLanguage.toUpperCase()}` : ''}
                      {version.provider === 'restored' ? ' · Restored copy' : ''}
                    </p>
                  </div>
                  {!current ? (
                    <button
                      type="button"
                      className="lumen-interactive-hover min-h-11 rounded-lg px-3 text-xs font-medium disabled:opacity-50"
                      style={{
                        color: 'var(--lumen-status-info-text)',
                        border: '1px solid var(--lumen-status-info-border)',
                      }}
                      disabled={restoringVersionId != null}
                      onClick={() => void restoreVersion(version)}
                    >
                      {restoringVersionId === version.id ? 'Restoring…' : 'Restore as new'}
                    </button>
                  ) : null}
                </li>
              );
            })}
          </ol>
        </section>
      ) : null}

      {showProgress && (
        <output
          aria-live="polite"
          aria-busy="true"
          className="block overflow-hidden rounded-2xl border"
          style={{
            borderColor: 'var(--lumen-glass-border)',
            background: 'var(--lumen-glass-fill)',
            boxShadow: 'inset 0 1px 0 0 var(--lumen-glass-inset)',
          }}
        >
          <div className="recap-summary-progress-track w-full" aria-hidden />
          <div className="flex gap-4 px-4 py-3.5">
            <div className="recap-summary-progress-spinner shrink-0" aria-hidden />
            <div className="min-w-0 flex-1 space-y-2">
              <div>
                <p
                  className="text-sm font-semibold leading-snug"
                  style={{ color: 'var(--lumen-text-primary)' }}
                >
                  {phase === 'diarizing' ? 'Processing recording' : 'Writing recap'}
                </p>
                <p
                  className="mt-0.5 text-xs leading-relaxed"
                  style={{ color: 'var(--lumen-text-muted)' }}
                >
                  {phase === 'diarizing'
                    ? 'Transcribing audio and separating speakers. Most meetings finish within a few minutes.'
                    : 'Structured recap is being generated from the transcript. Timing depends on length.'}
                </p>
              </div>
              <ul
                className="list-none space-y-1.5 border-t pt-2 text-[11px] leading-snug"
                style={{
                  color: 'var(--lumen-text-tertiary)',
                  borderColor: 'var(--lumen-glass-border)',
                }}
              >
                {phase === 'diarizing' ? (
                  <>
                    <li className="flex gap-2">
                      <span className="font-mono tabular-nums">1</span>
                      <span>Secure upload and batch audio processing</span>
                    </li>
                    <li className="flex gap-2">
                      <span className="font-mono tabular-nums">2</span>
                      <span>Transcription and speaker separation</span>
                    </li>
                  </>
                ) : (
                  <>
                    <li className="flex gap-2">
                      <span className="font-mono tabular-nums">1</span>
                      <span>Applying your recap template and length settings</span>
                    </li>
                    <li className="flex gap-2">
                      <span className="font-mono tabular-nums">2</span>
                      <span>Summarizing the transcript into structured sections</span>
                    </li>
                    <li className="flex gap-2">
                      <span className="font-mono tabular-nums">3</span>
                      <span>This panel updates automatically when the recap is ready</span>
                    </li>
                  </>
                )}
              </ul>
            </div>
          </div>
        </output>
      )}

      {!summary && !showProgress && hasNoTranscript ? (
        /* LUM-0152 — the honest empty state. Replaces a "Create recap" CTA that
           could only fail, and states the recorded reason instead of the
           generic-unknown string. `aria-live="polite"` because this region is
           populated asynchronously after the recovery probe settles. */
        <output
          aria-live="polite"
          className="glass block rounded-2xl p-8 text-center"
          aria-label="Session has no transcript"
        >
          <p className="text-base font-semibold" style={{ color: 'var(--lumen-text-primary)' }}>
            {captureExplanation.headline}
          </p>
          <p
            className="mx-auto mt-2 max-w-xl text-sm leading-6"
            style={{ color: 'var(--lumen-text-secondary)' }}
          >
            {captureExplanation.detail}
          </p>
          <p
            id="recap-needs-transcript"
            className="mx-auto mt-2 max-w-xl text-sm leading-6"
            style={{ color: 'var(--lumen-text-secondary)' }}
          >
            {RECAP_NEEDS_TRANSCRIPT}
          </p>
          <div className="mt-4 flex justify-center">
            <SessionRecoveryAction
              meetingId={meetingId}
              hasTranscript={false}
              onRecovered={() => {
                void load({ silent: true });
                void onReloadSession();
              }}
            />
          </div>
        </output>
      ) : !summary && !showProgress ? (
        <div className="glass rounded-2xl p-8 text-center">
          <p className="text-base font-semibold" style={{ color: 'var(--lumen-text-primary)' }}>
            Turn this recording into a useful recap
          </p>
          <p
            className="mx-auto mt-2 max-w-xl text-sm leading-6"
            style={{ color: 'var(--lumen-text-secondary)' }}
          >
            Lumen will extract supported decisions, actions, risks, and key context from this
            transcript. Evidence timestamps are shown by default so you can verify important
            details.
          </p>
          <button
            type="button"
            className="mt-5 min-h-11 rounded-xl px-5 text-sm font-semibold disabled:opacity-50"
            style={{
              background: 'var(--lumen-status-info-bg)',
              color: 'var(--lumen-status-info-text)',
              border: '1px solid var(--lumen-status-info-border)',
            }}
            disabled={summaryPipelineBusy || !settings}
            onClick={() => void regenerate()}
          >
            {isLive ? 'Create recap from capture so far' : 'Create recap'}
          </button>
        </div>
      ) : summary ? (
        <div className="space-y-3">
          {summary.fallbackNotice ? (
            <div
              className="rounded-2xl border px-4 py-3 text-sm leading-relaxed"
              style={{
                borderColor: 'var(--lumen-status-warn-border)',
                background: 'var(--lumen-status-warn-bg)',
                color: 'var(--lumen-status-warn-text)',
              }}
            >
              <p>{summary.fallbackNotice}</p>
            </div>
          ) : null}
          {recapHasNoContent ? (
            <output
              className="block rounded-2xl border px-4 py-3 text-sm leading-relaxed"
              style={{
                borderColor: 'var(--lumen-status-warn-border)',
                background: 'var(--lumen-status-warn-bg)',
                color: 'var(--lumen-status-warn-text)',
              }}
            >
              No recap content was produced for this recording. Your transcript and audio are
              unchanged — generate a new version to try again.
            </output>
          ) : null}
          {/* A quiet line rather than a card of its own (LUM-0302): the recap is what this tab
              is for, so it starts right below the toolbar. */}
          <div
            className="flex flex-wrap items-center gap-x-2 gap-y-1 px-1 text-[11px]"
            style={{ color: 'var(--lumen-text-muted)' }}
          >
            <span style={{ color: 'var(--lumen-text-secondary)' }}>
              {activeTemplateRecord?.name ?? 'Recap'}
            </span>
            <span aria-hidden="true">·</span>
            <span>Generated {new Date(summary.createdAt).toLocaleString()}</span>
            <span aria-hidden="true">·</span>
            <span>
              {versions.length > 1 ? `${versions.length} saved versions` : 'Version saved'}
            </span>
          </div>
          <TowlineActionTransfer
            key={meetingId}
            meetingId={meetingId}
            readActions={() => {
              if (!editorMdRef.current) throw new Error('Recap editor is not ready.');
              return parseSummaryMarkdown(editorMdRef.current.getMarkdown()).actionItems;
            }}
          />
          <div className="min-w-0">
            {!editorReady && recapMarkdownDoc ? (
              <div
                className="glass rounded-2xl border p-4 space-y-2 max-h-[min(70vh,720px)] min-h-[120px] flex flex-col"
                style={{ borderColor: 'var(--lumen-glass-border)' }}
                aria-busy="true"
                aria-label="Recap text — rich editor loading"
              >
                <div className="flex shrink-0 items-start gap-2">
                  <span className="lumen-spinner mt-0.5 h-3.5 w-3.5 border-2" />
                  <p
                    className="text-xs leading-relaxed"
                    style={{ color: 'var(--lumen-text-muted)' }}
                  >
                    Rich editor initializing (local parse). Full recap below while it loads.
                  </p>
                </div>
                <article
                  className="min-h-0 flex-1 overflow-auto rounded-xl border px-4 py-3 text-sm leading-relaxed whitespace-pre-wrap"
                  style={{
                    borderColor: 'var(--lumen-glass-border)',
                    background: 'var(--lumen-input-fill)',
                    color: 'var(--lumen-text-primary)',
                  }}
                >
                  {recapMarkdownDoc}
                </article>
              </div>
            ) : null}
            {editorReady ? (
              <RecapMarkdownEditorBoundary
                resetKey={summaryVersionKey ?? summary.id}
                fallbackMarkdown={recapMarkdownDoc}
              >
                <SummaryMarkdownEditor
                  ref={editorMdRef}
                  key={summaryVersionKey ?? summary.id}
                  meetingId={meetingId}
                  summaryId={summary.id}
                  initialMarkdown={recapMarkdownDoc}
                  sectionsMeta={sectionsMeta}
                  onJumpAudio={handleJumpAudio}
                  onJumpTranscript={handleJumpTranscript}
                  showCitations={showCitations}
                  onSynced={(row) => setSummary(normalizeSummaryPayload(row))}
                />
              </RecapMarkdownEditorBoundary>
            ) : null}
          </div>
        </div>
      ) : null}
      {settings && templateModalOpen && (
        <SummaryTemplateManagerModal
          open={templateModalOpen}
          startCreate={templateModalCreate}
          onClose={() => {
            setTemplateModalOpen(false);
            setTemplateModalCreate(false);
          }}
          settings={settings}
          save={save}
          onApplyTemplate={(id) => {
            void setSummaryTemplatePref(id);
          }}
        />
      )}
    </div>
  );
}

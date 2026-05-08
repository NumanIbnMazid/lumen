import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { marked } from 'marked';
import {
  Component,
  type ErrorInfo,
  type ReactNode,
  startTransition,
  useCallback,
  useEffect,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
} from 'react';
import { useLocation } from 'react-router-dom';
import { type SummaryCustomTemplate, useSettings } from '../hooks/useSettings.js';
import {
  clearPipelineState,
  readPipelineState,
  shouldClearPipelineForSummary,
  writePipelineState,
} from '../lib/meetingSummaryPipelineStorage.js';
import { buildDocumentMarkdown } from '../lib/summaryMarkdown.js';
import {
  DEFAULT_SUMMARY_TEMPLATES,
  isStandalonePersonalStoredTemplate,
  isTemplateValid,
  templateIconEmoji,
} from '../lib/summaryTemplateCatalog.js';
import {
  SummaryMarkdownEditor,
  type SummaryMarkdownEditorHandle,
  type SummaryPayload,
} from './SummaryMarkdownEditor.js';
import { SummaryTemplateManagerModal } from './SummaryTemplateManagerModal.js';

marked.use({ gfm: true, breaks: true });

const LANG_OPTIONS: { code: string; label: string; flag: string }[] = [
  { code: 'en', label: 'English', flag: '🇬🇧' },
  { code: 'es', label: 'Español', flag: '🇪🇸' },
  { code: 'fr', label: 'Français', flag: '🇫🇷' },
  { code: 'de', label: 'Deutsch', flag: '🇩🇪' },
  { code: 'bn', label: 'বাংলা', flag: '🇧🇩' },
  { code: 'hi', label: 'हिन्दी', flag: '🇮🇳' },
  { code: 'ja', label: '日本語', flag: '🇯🇵' },
  { code: 'zh', label: '中文', flag: '🇨🇳' },
  { code: 'pt', label: 'Português', flag: '🇵🇹' },
  { code: 'ar', label: 'العربية', flag: '🇸🇦' },
  { code: 'ru', label: 'Русский', flag: '🇷🇺' },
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
        transcriptContext: typeof s?.transcriptContext === 'string' ? s.transcriptContext : null,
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
    template: typeof row.template === 'string' && row.template.trim() ? row.template : 'meeting',
    provider: typeof row.provider === 'string' && row.provider.trim() ? row.provider : 'unknown',
    sections,
    actionItems: Array.isArray(row.actionItems)
      ? row.actionItems.filter((x): x is string => typeof x === 'string')
      : [],
    keyTimestamps,
  };
}

function mergeRecapTemplateOptions(customs: SummaryCustomTemplate[]): {
  id: string;
  label: string;
  valid: boolean;
  category: 'default' | 'personal';
  icon: string;
}[] {
  const defaults = DEFAULT_SUMMARY_TEMPLATES.map((t) => ({
    id: t.id,
    label: t.name,
    category: 'default' as const,
    icon: t.icon,
  }));
  const seenCustomIds = new Set<string>();
  const customOpts = customs
    .filter((t) => {
      const rawId = typeof t.id === 'string' ? t.id.trim() : '';
      if (!isStandalonePersonalStoredTemplate(rawId)) return false;
      if (seenCustomIds.has(rawId)) return false;
      seenCustomIds.add(rawId);
      return true;
    })
    .map((t) => ({
      id: `custom:${t.id.trim()}`,
      label: t.name.trim() || 'Custom template',
      valid: isTemplateValid(t),
      category: 'personal' as const,
      icon: t.icon ?? 'document-text',
    }));
  return [
    ...defaults.map((d) => ({ ...d, valid: true })),
    ...customOpts.map((c) => ({ ...c, label: c.valid ? c.label : `${c.label} (incomplete)` })),
  ];
}

function escapeHtmlBasic(s: string): string {
  return s
    .replace(/&/g, '&amp;')
    .replace(/</g, '&lt;')
    .replace(/>/g, '&gt;')
    .replace(/"/g, '&quot;');
}

/** Safe HTML for the yellow fallback banner — `marked` can throw on pathological input. */
function recapFallbackNoticeHtml(src: unknown): string {
  if (typeof src !== 'string' || !src.trim()) return '';
  try {
    const out = marked.parse(src, { async: false, silent: true });
    return typeof out === 'string' ? out : `<p>${escapeHtmlBasic(src)}</p>`;
  } catch {
    return `<p>${escapeHtmlBasic(src)}</p>`;
  }
}

function highlightTemplateLabel(
  label: string,
  query: string
): { before: string; match: string; after: string } {
  const q = query.trim();
  if (!q) return { before: label, match: '', after: '' };
  const start = label.toLowerCase().indexOf(q.toLowerCase());
  if (start < 0) return { before: label, match: '', after: '' };
  return {
    before: label.slice(0, start),
    match: label.slice(start, start + q.length),
    after: label.slice(start + q.length),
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

  override componentDidCatch(error: unknown, info: ErrorInfo): void {
    console.error('[SessionRecapTab] render failure prevented', error, info);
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
            Summary view hit an unexpected rendering issue. Try reopening this session, or switch
            away from the Summary tab and back.
          </p>
          <p className="text-xs" style={{ color: 'var(--lumen-text-tertiary)' }}>
            If this keeps happening, check the developer console for the underlying error.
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

  override componentDidCatch(error: unknown, info: ErrorInfo): void {
    console.error(
      '[SessionRecapTab] recap editor failed; showing read-only Markdown fallback',
      error,
      info
    );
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
  onOpenTranscriptMs,
  onReloadSession,
}: {
  meetingId: string;
  isLive: boolean;
  onOpenTranscriptMs: (ms: number) => void;
  onReloadSession: () => Promise<void>;
}) {
  return (
    <SessionRecapErrorBoundary resetKey={meetingId}>
      <SessionRecapTabInner
        meetingId={meetingId}
        isLive={isLive}
        onOpenTranscriptMs={onOpenTranscriptMs}
        onReloadSession={onReloadSession}
      />
    </SessionRecapErrorBoundary>
  );
}

function SessionRecapTabInner({
  meetingId,
  isLive,
  onOpenTranscriptMs,
  onReloadSession,
}: {
  meetingId: string;
  isLive: boolean;
  onOpenTranscriptMs: (ms: number) => void;
  onReloadSession: () => Promise<void>;
}) {
  const { settings, save } = useSettings();
  const location = useLocation();
  void onOpenTranscriptMs;
  const [summary, setSummary] = useState<SummaryPayload | null>(null);
  const [loading, setLoading] = useState(true);
  const [phase, setPhase] = useState<Phase>('idle');
  const [error, setError] = useState<string | null>(null);
  const [regenBusy, setRegenBusy] = useState(false);
  const [sessionTemplate, setSessionTemplate] = useState('meeting');
  const [sessionLanguage, setSessionLanguage] = useState('en');
  const [sessionDetailLevel, setSessionDetailLevel] = useState('standard');
  const [templateSearch, setTemplateSearch] = useState('');
  const [templateSelectedLabel, setTemplateSelectedLabel] = useState('');
  const [templatePickerOpen, setTemplatePickerOpen] = useState(false);
  const [templatePickerIndex, setTemplatePickerIndex] = useState(0);
  const [templateModalOpen, setTemplateModalOpen] = useState(false);
  const [templateModalCreate, setTemplateModalCreate] = useState(false);
  const templatePickerRef = useRef<HTMLDivElement | null>(null);
  const templatePickerInputRef = useRef<HTMLInputElement | null>(null);
  const templatePickerHighlightedRef = useRef<HTMLButtonElement | null>(null);
  const editorMdRef = useRef<SummaryMarkdownEditorHandle>(null);
  const [copyAllConfirmed, setCopyAllConfirmed] = useState(false);
  const copyAllResetTimer = useRef<ReturnType<typeof setTimeout> | null>(null);
  const [editorReady, setEditorReady] = useState(false);
  const localConfigDirtyRef = useRef(false);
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
      if (!silent) setLoading(true);
      try {
        const row = await invoke<SummaryPayload | null>('get_summary', {
          meeting_id: meetingId,
          meetingId,
        });
        setSummary(normalizeSummaryPayload(row ?? null));
        if (!silent) setError(null);

        const stored = readPipelineState(meetingId);
        const baselineCreatedAt = generationBaselineCreatedAtRef.current;
        const hasNewSummarySinceStart =
          row && baselineCreatedAt != null ? row.createdAt > baselineCreatedAt : false;
        if (
          row &&
          stored &&
          hasNewSummarySinceStart &&
          shouldClearPipelineForSummary(stored, row.createdAt)
        ) {
          clearPipelineState(meetingId);
          setPhase('idle');
          generationBaselineCreatedAtRef.current = null;
          void onReloadSession();
        }
      } catch {
        if (!silent) {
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

  /** Restore pipeline banner from storage (e.g. after jumping to Summary when recording ends). */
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
          setError(String(payload.message ?? 'Summary failed'));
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
    const md = editorMdRef.current?.getMarkdown().trim() || recapMarkdownDoc.trim() || '';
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
    localConfigDirtyRef.current = true;
    generationBaselineCreatedAtRef.current = summary?.createdAt ?? null;
    setRegenBusy(true);
    setError(null);
    const t = Date.now();
    writePipelineState(meetingId, 'summarizing', t);
    setPhase('summarizing');
    try {
      await invoke('generate_summary', {
        meeting_id: meetingId,
        meetingId,
        template: sessionTemplate,
        output_language: sessionLanguage,
        outputLanguage: sessionLanguage,
        detail_level: sessionDetailLevel,
        detailLevel: sessionDetailLevel,
      });
    } catch (e) {
      clearPipelineState(meetingId);
      setPhase('error');
      generationBaselineCreatedAtRef.current = null;
      setError(String(e));
    } finally {
      setRegenBusy(false);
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

  const templateOptions = useMemo(
    () => mergeRecapTemplateOptions(settings?.summaryCustomTemplates ?? []),
    [settings?.summaryCustomTemplates]
  );
  const filteredTemplateOptions = useMemo(() => {
    const q = templateSearch.trim().toLowerCase();
    if (!q) return templateOptions;
    return templateOptions.filter((o) => o.label.toLowerCase().includes(q));
  }, [templateSearch, templateOptions]);

  useLayoutEffect(() => {
    if (!templatePickerOpen) return;
    const id = window.requestAnimationFrame(() => {
      templatePickerInputRef.current?.focus({ preventScroll: true });
    });
    return () => window.cancelAnimationFrame(id);
  }, [templatePickerOpen]);

  // biome-ignore lint/correctness/useExhaustiveDependencies: rerun when highlighted index/list changes so the row scrolls into view
  useLayoutEffect(() => {
    if (!templatePickerOpen) return;
    templatePickerHighlightedRef.current?.scrollIntoView({ block: 'nearest' });
  }, [templatePickerOpen, templatePickerIndex, filteredTemplateOptions]);

  const chooseTemplate = useCallback(
    (id: string) => {
      const nextLabel = templateOptions.find((o) => o.id === id)?.label ?? id;
      setTemplateSelectedLabel(nextLabel);
      setTemplateSearch('');
      setTemplatePickerOpen(false);
      setTemplatePickerIndex(0);
      void setSummaryTemplatePref(id);
    },
    [templateOptions, setSummaryTemplatePref]
  );

  useEffect(() => {
    if (!settings) return;
    const legacyPrefix = 'custom:sys-';
    if (sessionTemplate.startsWith(legacyPrefix)) {
      const normalized = sessionTemplate.slice(legacyPrefix.length).trim();
      if (normalized) {
        setSessionTemplate(normalized);
      }
      return;
    }
    const label = templateOptions.find((o) => o.id === sessionTemplate)?.label ?? sessionTemplate;
    setTemplateSelectedLabel(label);
    if (!templatePickerOpen) setTemplateSearch('');
  }, [settings, sessionTemplate, templateOptions, templatePickerOpen]);

  useEffect(() => {
    const onDocPointerDown = (event: MouseEvent) => {
      if (!templatePickerRef.current) return;
      if (templatePickerRef.current.contains(event.target as Node)) return;
      setTemplatePickerOpen(false);
    };
    document.addEventListener('mousedown', onDocPointerDown);
    return () => document.removeEventListener('mousedown', onDocPointerDown);
  }, []);

  const setDetailLevel = async (lvl: string) => {
    localConfigDirtyRef.current = true;
    setSessionDetailLevel(lvl);
  };

  useEffect(() => {
    hydratedMeetingIdRef.current = null;
    localConfigDirtyRef.current = false;
    generationBaselineCreatedAtRef.current = null;
  }, []);

  useEffect(() => {
    if (!settings) return;
    if (localConfigDirtyRef.current) return;
    if (hydratedMeetingIdRef.current === meetingId) return;
    if (summaryId) {
      hydratedMeetingIdRef.current = meetingId;
      setSessionTemplate(summaryTemplateValue || settings.summaryTemplate || 'meeting');
      setSessionLanguage(summaryOutputLanguageValue || settings.summaryOutputLanguage || 'en');
      setSessionDetailLevel(summaryDetailLevelValue || settings.summaryDetailLevel || 'standard');
      return;
    }
    setSessionTemplate(settings.summaryTemplate || 'meeting');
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
  const actionLabel = hasSummary ? 'Regenerate' : isLive ? 'Generate Draft' : 'Generate Summary';
  const actionHint = hasSummary
    ? 'Rewrite this recap using current language/template/detail settings.'
    : isLive
      ? 'Generate an initial draft from the transcript captured so far.'
      : 'Generate the first summary for this recording.';

  /** True while diarization / summarization is running (events) or Regenerate is awaiting `generate_summary`. */
  const summaryPipelineBusy = showProgress || regenBusy;

  const recapMarkdownDoc = useMemo(() => {
    if (!summary) return '';
    return buildDocumentMarkdown(summary);
  }, [summary]);

  if (loading && !summary && !showProgress) {
    return (
      <div className="glass rounded-2xl p-10 text-center">
        <span className="mx-auto inline-block h-8 w-8 animate-spin rounded-full border-2 border-white/10 border-t-indigo-400" />
        <p className="mt-4 text-sm" style={{ color: 'var(--lumen-text-muted)' }}>
          Loading summary…
        </p>
      </div>
    );
  }

  return (
    <div className="space-y-4">
      {error && (
        <div
          className="rounded-2xl border px-4 py-3 text-sm"
          style={{
            borderColor: 'rgb(244 63 94 / 0.35)',
            color: 'rgb(251 113 133)',
            background: 'rgb(244 63 94 / 0.08)',
          }}
        >
          {error}
        </div>
      )}

      <div
        className="flex flex-wrap items-center gap-2 rounded-2xl border px-3 py-2"
        style={{ borderColor: 'var(--lumen-glass-border)', background: 'var(--lumen-glass-fill)' }}
      >
        <label
          className="flex items-center gap-1.5 text-xs"
          style={{ color: 'var(--lumen-text-secondary)' }}
          title={`Saved for the next summary. Click ${actionLabel} to apply these language settings.`}
        >
          <span>Language</span>
          <select
            className="glass-input rounded-lg px-2 py-1.5 text-xs outline-none"
            style={{ color: 'var(--lumen-text-primary)' }}
            value={sessionLanguage}
            onChange={(e) => void setSummaryLanguage(e.target.value)}
            disabled={summaryPipelineBusy || !settings}
          >
            {LANG_OPTIONS.map((o) => (
              <option key={o.code} value={o.code}>
                {o.flag} {o.label}
              </option>
            ))}
          </select>
        </label>
        <div
          className="flex items-center gap-1.5 text-xs"
          style={{ color: 'var(--lumen-text-secondary)' }}
        >
          <span>Template</span>
          <div className="relative flex items-center gap-1.5" ref={templatePickerRef}>
            <button
              type="button"
              className="glass-input inline-flex w-[220px] items-center justify-between rounded-lg px-2 py-1.5 text-xs outline-none"
              style={{ color: 'var(--lumen-text-primary)' }}
              disabled={summaryPipelineBusy || !settings}
              onClick={() => {
                setTemplatePickerOpen(true);
                setTemplateSearch('');
                const idx = templateOptions.findIndex((o) => o.id === sessionTemplate);
                setTemplatePickerIndex(idx >= 0 ? idx : 0);
              }}
            >
              <span className="truncate text-left">
                {templateSelectedLabel || 'Select template'}
              </span>
              <span aria-hidden style={{ color: 'var(--lumen-text-muted)' }}>
                ▾
              </span>
            </button>
            {templatePickerOpen && !summaryPipelineBusy && settings && (
              <div
                className="glass-strong absolute left-0 top-[calc(100%+6px)] z-30 max-h-72 w-[320px] overflow-auto rounded-lg p-1 shadow-xl"
                style={{ color: 'var(--lumen-text-primary)' }}
              >
                <input
                  ref={templatePickerInputRef}
                  className="glass-input mb-1 w-full rounded px-2 py-1.5 text-xs outline-none"
                  style={{ color: 'var(--lumen-text-primary)' }}
                  value={templateSearch}
                  onChange={(e) => {
                    setTemplateSearch(e.target.value);
                    setTemplatePickerIndex(0);
                  }}
                  onFocus={() => setTemplatePickerOpen(true)}
                  onKeyDown={(e) => {
                    if (e.key === 'ArrowDown') {
                      e.preventDefault();
                      setTemplatePickerIndex((i) =>
                        Math.min(i + 1, Math.max(0, filteredTemplateOptions.length - 1))
                      );
                      return;
                    }
                    if (e.key === 'ArrowUp') {
                      e.preventDefault();
                      setTemplatePickerIndex((i) => Math.max(i - 1, 0));
                      return;
                    }
                    if (e.key === 'Enter') {
                      const item = filteredTemplateOptions[templatePickerIndex];
                      if (item) {
                        e.preventDefault();
                        chooseTemplate(item.id);
                      }
                      return;
                    }
                    if (e.key === 'Escape') {
                      setTemplatePickerOpen(false);
                    }
                  }}
                  placeholder="Search templates..."
                />
                {filteredTemplateOptions.length === 0 ? (
                  <div className="px-2 py-1.5 text-xs" style={{ color: 'var(--lumen-text-muted)' }}>
                    No templates match.
                  </div>
                ) : (
                  filteredTemplateOptions.map((o, idx) => {
                    const h = highlightTemplateLabel(o.label, templateSearch);
                    const isSelected = o.id === sessionTemplate;
                    const isHighlighted = idx === templatePickerIndex;
                    return (
                      <button
                        key={o.id}
                        type="button"
                        ref={(el) => {
                          if (idx === templatePickerIndex) {
                            templatePickerHighlightedRef.current = el;
                          } else if (templatePickerHighlightedRef.current === el) {
                            templatePickerHighlightedRef.current = null;
                          }
                        }}
                        aria-current={isSelected ? 'true' : undefined}
                        className="flex w-full items-center justify-between rounded px-2 py-1.5 text-left text-xs transition-[background,box-shadow] duration-100"
                        style={{
                          color: 'var(--lumen-text-primary)',
                          background: isHighlighted
                            ? 'var(--lumen-input-fill-focus)'
                            : isSelected
                              ? 'var(--lumen-input-fill)'
                              : 'transparent',
                          boxShadow: isSelected
                            ? 'inset 3px 0 0 var(--lumen-accent-from)'
                            : undefined,
                        }}
                        onMouseEnter={() => setTemplatePickerIndex(idx)}
                        onMouseDown={(e) => {
                          e.preventDefault();
                          chooseTemplate(o.id);
                        }}
                      >
                        <span className="flex min-w-0 flex-1 items-center gap-1.5">
                          <span>{templateIconEmoji(o.icon)}</span>
                          <span
                            className="shrink-0 rounded px-1 py-0.5 text-[10px]"
                            style={{
                              background: 'var(--lumen-input-fill)',
                              border: '1px solid var(--lumen-glass-border)',
                              color: 'var(--lumen-text-secondary)',
                            }}
                          >
                            {o.category === 'default' ? 'Default' : 'Personal'}
                          </span>
                          <span className="min-w-0 truncate">
                            {h.before}
                            {h.match ? (
                              <mark
                                className="bg-transparent font-semibold"
                                style={{ color: 'var(--lumen-accent-from)' }}
                              >
                                {h.match}
                              </mark>
                            ) : null}
                            {h.after}
                          </span>
                        </span>
                        <span className="ml-2 flex shrink-0 items-center gap-1">
                          {isSelected ? (
                            <span
                              aria-hidden
                              className="text-[10px]"
                              style={{ color: 'var(--lumen-accent-from)' }}
                            >
                              ✓
                            </span>
                          ) : null}
                          {o.category === 'personal' && !o.valid ? (
                            <span
                              className="rounded px-1.5 py-0.5 text-[10px]"
                              style={{
                                background:
                                  'color-mix(in srgb, var(--lumen-error) 14%, transparent)',
                                color: 'var(--lumen-error)',
                              }}
                            >
                              Incomplete
                            </span>
                          ) : null}
                        </span>
                      </button>
                    );
                  })
                )}
                <div
                  className="mt-1 border-t pt-1"
                  style={{ borderColor: 'var(--lumen-glass-border)' }}
                >
                  <button
                    type="button"
                    className="flex w-full items-center justify-between rounded px-2 py-1.5 text-left text-xs transition-colors"
                    style={{ color: 'var(--lumen-text-secondary)' }}
                    onMouseEnter={(e) => {
                      e.currentTarget.style.background = 'var(--lumen-input-fill)';
                    }}
                    onMouseLeave={(e) => {
                      e.currentTarget.style.background = 'transparent';
                    }}
                    onClick={() => {
                      setTemplatePickerOpen(false);
                      setTemplateModalCreate(false);
                      setTemplateModalOpen(true);
                    }}
                  >
                    <span>View all templates</span>
                    <span aria-hidden style={{ color: 'var(--lumen-text-muted)' }}>
                      ↗
                    </span>
                  </button>
                  <button
                    type="button"
                    className="flex w-full items-center justify-between rounded px-2 py-1.5 text-left text-xs transition-colors"
                    style={{ color: 'var(--lumen-text-secondary)' }}
                    onMouseEnter={(e) => {
                      e.currentTarget.style.background = 'var(--lumen-input-fill)';
                    }}
                    onMouseLeave={(e) => {
                      e.currentTarget.style.background = 'transparent';
                    }}
                    onClick={() => {
                      setTemplatePickerOpen(false);
                      setTemplateModalCreate(true);
                      setTemplateModalOpen(true);
                    }}
                  >
                    <span>Create new template</span>
                    <span aria-hidden style={{ color: 'var(--lumen-text-muted)' }}>
                      ＋
                    </span>
                  </button>
                </div>
              </div>
            )}
          </div>
        </div>
        <label
          className="flex items-center gap-1.5 text-xs"
          style={{ color: 'var(--lumen-text-secondary)' }}
        >
          Detail
          <select
            className="glass-input rounded-lg px-2 py-1.5 text-xs outline-none"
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
        <button
          type="button"
          onClick={() => void copyAll()}
          disabled={summaryPipelineBusy || !summary}
          aria-label={copyAllConfirmed ? 'Copied to clipboard' : 'Copy all summary as Markdown'}
          className="ml-auto inline-flex items-center justify-center gap-1.5 rounded-lg px-3 py-1.5 text-xs font-medium transition-colors hover:bg-white/[0.08] disabled:opacity-40"
          style={{
            color: copyAllConfirmed ? 'rgb(167 243 208)' : 'var(--lumen-text-secondary)',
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
        <button
          type="button"
          onClick={() => void regenerate()}
          disabled={summaryPipelineBusy || !settings}
          title={
            summaryPipelineBusy
              ? phase === 'diarizing'
                ? 'Speaker separation in progress'
                : 'Summary is being generated'
              : actionHint
          }
          className="rounded-lg px-3 py-1.5 text-xs font-semibold transition-colors disabled:opacity-50 disabled:pointer-events-none"
          style={{
            background: 'rgb(79 70 229 / 0.22)',
            color: 'var(--lumen-text-primary)',
            border: '1px solid rgb(79 70 229 / 0.34)',
          }}
        >
          {summaryPipelineBusy
            ? phase === 'diarizing'
              ? 'Separating speakers…'
              : 'Generating…'
            : actionLabel}
        </button>
      </div>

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
                  {phase === 'diarizing' ? 'Separating who spoke when' : 'Writing your summary'}
                </p>
                <p
                  className="mt-0.5 text-xs leading-relaxed"
                  style={{ color: 'var(--lumen-text-muted)' }}
                >
                  {phase === 'diarizing'
                    ? 'Running speaker diarization on your recording. Needs a Hugging Face token in Settings.'
                    : 'Sending the transcript to your LLM and structuring sections, actions, and timestamps. Often 30 seconds to a couple of minutes.'}
                </p>
              </div>
              <ul
                className="list-none space-y-1.5 border-t border-white/[0.06] pt-2 text-[11px] leading-snug"
                style={{ color: 'var(--lumen-text-tertiary)' }}
              >
                {phase === 'diarizing' ? (
                  <>
                    <li className="flex gap-2">
                      <span className="font-mono text-indigo-300/90 tabular-nums">1</span>
                      <span>Aligning audio segments with voice embeddings</span>
                    </li>
                    <li className="flex gap-2">
                      <span className="font-mono text-indigo-300/90 tabular-nums">2</span>
                      <span>Labeling speakers for the transcript view</span>
                    </li>
                  </>
                ) : (
                  <>
                    <li className="flex gap-2">
                      <span className="font-mono text-indigo-300/90 tabular-nums">1</span>
                      <span>Reading the timed transcript</span>
                    </li>
                    <li className="flex gap-2">
                      <span className="font-mono text-indigo-300/90 tabular-nums">2</span>
                      <span>Drafting recap sections and action items</span>
                    </li>
                    <li className="flex gap-2">
                      <span className="font-mono text-indigo-300/90 tabular-nums">3</span>
                      <span>Your recap will replace this banner when finished</span>
                    </li>
                  </>
                )}
              </ul>
            </div>
          </div>
        </output>
      )}

      {!summary && !showProgress ? (
        <div className="glass rounded-2xl p-8 text-center space-y-2">
          <p className="text-sm font-medium" style={{ color: 'var(--lumen-text-primary)' }}>
            No summary yet
          </p>
          <p className="text-sm" style={{ color: 'var(--lumen-text-muted)' }}>
            Summaries run after you stop recording (when an LLM is configured), or tap Regenerate.
          </p>
        </div>
      ) : summary ? (
        <div className="space-y-6">
          {summary.fallbackNotice ? (
            <div
              className="rounded-2xl border px-4 py-3 text-sm leading-relaxed [&_a]:text-indigo-300 [&_strong]:font-semibold [&_ul]:my-2 [&_li]:my-0.5"
              style={{
                borderColor: 'rgb(251 191 36 / 0.35)',
                background: 'rgb(251 191 36 / 0.08)',
                color: 'rgb(254 240 200)',
              }}
              // biome-ignore lint/security/noDangerouslySetInnerHtml: trust local LLM/sidecar copy only
              dangerouslySetInnerHTML={{
                __html: recapFallbackNoticeHtml(summary.fallbackNotice),
              }}
            />
          ) : null}
          <div className="min-w-0">
            {!editorReady && recapMarkdownDoc ? (
              <div
                className="glass rounded-2xl border p-4 space-y-2 max-h-[min(70vh,720px)] min-h-[120px] flex flex-col"
                style={{ borderColor: 'var(--lumen-glass-border)' }}
                aria-busy="true"
                aria-label="Summary text — rich editor loading"
              >
                <div className="flex shrink-0 items-start gap-2">
                  <span className="mt-0.5 inline-block h-3.5 w-3.5 animate-spin rounded-full border-2 border-white/10 border-t-indigo-400" />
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
            chooseTemplate(id);
          }}
        />
      )}
    </div>
  );
}

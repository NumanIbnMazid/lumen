import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { marked } from 'marked';
import { useCallback, useEffect, useLayoutEffect, useRef, useState } from 'react';
import { createPortal } from 'react-dom';
import { useLocation } from 'react-router-dom';
import { type SummaryCustomTemplate, useSettings } from '../hooks/useSettings.js';
import {
  clearPipelineState,
  readPipelineState,
  shouldClearPipelineForSummary,
  writePipelineState,
} from '../lib/meetingSummaryPipelineStorage.js';
import { SUMMARY_BUILTIN_TEMPLATE_OPTIONS } from '../lib/summaryBuiltinTemplates.js';
import { buildDocumentMarkdown } from '../lib/summaryMarkdown.js';
import {
  SummaryMarkdownEditor,
  type SummaryMarkdownEditorHandle,
  type SummaryPayload,
} from './SummaryMarkdownEditor.js';

marked.use({ gfm: true, breaks: true });

/** Stored provider id (`gemini`, `ollama`, …); matches Settings / sidecar `provider_used`. */
const PROVIDER_DISPLAY: Record<string, string> = {
  gemini: 'Gemini',
  openai: 'ChatGPT (OpenAI)',
  claude: 'Claude',
  mistral: 'Mistral',
  ollama: 'Ollama (local)',
};

function providerDisplayName(id: string): string {
  const k = id.trim().toLowerCase();
  return PROVIDER_DISPLAY[k] ?? id;
}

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

function mergeRecapTemplateOptions(
  customs: SummaryCustomTemplate[]
): { id: string; label: string }[] {
  const customOpts = customs.map((t) => ({
    id: `custom:${t.id}`,
    label: t.name.trim() || 'Custom template',
  }));
  return [...SUMMARY_BUILTIN_TEMPLATE_OPTIONS, ...customOpts];
}

function formatStoredSummaryTemplateLabel(
  stored: string,
  customs: SummaryCustomTemplate[]
): string {
  const prefix = 'custom:';
  if (stored.startsWith(prefix)) {
    const cid = stored.slice(prefix.length);
    const c = customs.find((x) => x.id === cid);
    if (c) return c.name.trim() || 'Custom template';
    return 'Custom template (missing)';
  }
  return SUMMARY_BUILTIN_TEMPLATE_OPTIONS.find((b) => b.id === stored)?.label ?? stored;
}

type Phase = 'idle' | 'diarizing' | 'summarizing' | 'error';

type EvidenceOpenState = {
  title: string;
  text: string;
};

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
  const { settings, save } = useSettings();
  const location = useLocation();
  const [summary, setSummary] = useState<SummaryPayload | null>(null);
  const [loading, setLoading] = useState(true);
  const [phase, setPhase] = useState<Phase>('idle');
  const [error, setError] = useState<string | null>(null);
  const [regenBusy, setRegenBusy] = useState(false);
  const [evidenceOpen, setEvidenceOpen] = useState<EvidenceOpenState | null>(null);
  const editorMdRef = useRef<SummaryMarkdownEditorHandle>(null);
  const [copyAllConfirmed, setCopyAllConfirmed] = useState(false);
  const copyAllResetTimer = useRef<ReturnType<typeof setTimeout> | null>(null);

  useEffect(() => {
    if (!evidenceOpen) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.key === 'Escape') setEvidenceOpen(null);
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, [evidenceOpen]);

  const load = useCallback(
    async (opts?: { silent?: boolean }) => {
      const silent = opts?.silent === true;
      if (!silent) setLoading(true);
      try {
        const row = await invoke<SummaryPayload | null>('get_summary', {
          meeting_id: meetingId,
          meetingId,
        });
        setSummary(row ?? null);
        if (!silent) setError(null);

        const stored = readPipelineState(meetingId);
        if (row && stored && shouldClearPipelineForSummary(stored, row.createdAt)) {
          clearPipelineState(meetingId);
          setPhase('idle');
          void onReloadSession();
        }
      } catch {
        setSummary(null);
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
    void summary?.id;
    setCopyAllConfirmed(false);
    if (copyAllResetTimer.current) {
      clearTimeout(copyAllResetTimer.current);
      copyAllResetTimer.current = null;
    }
  }, [summary?.id]);

  useEffect(() => {
    return () => {
      if (copyAllResetTimer.current) clearTimeout(copyAllResetTimer.current);
    };
  }, []);

  useEffect(() => {
    const unsubs: (() => void)[] = [];
    const handlers: [string, (p: Record<string, unknown>) => void][] = [
      [
        'post-processing-started',
        (payload) => {
          if ((payload.meetingId as string) !== meetingId) return;
          const t = Date.now();
          writePipelineState(meetingId, 'diarizing', t);
          setPhase('diarizing');
        },
      ],
      [
        'summarization-started',
        (payload) => {
          if ((payload.meetingId as string) !== meetingId) return;
          const t = Date.now();
          writePipelineState(meetingId, 'summarizing', t);
          setPhase('summarizing');
        },
      ],
      [
        'summary-complete',
        (payload) => {
          if ((payload.meetingId as string) !== meetingId) return;
          clearPipelineState(meetingId);
          setPhase('idle');
          void load({ silent: true });
          void onReloadSession();
        },
      ],
      [
        'summary-error',
        (payload) => {
          if ((payload.meetingId as string) !== meetingId) return;
          clearPipelineState(meetingId);
          setPhase('error');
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

  const copyAll = async () => {
    const md = editorMdRef.current?.getMarkdown().trim();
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
    setRegenBusy(true);
    setError(null);
    const t = Date.now();
    writePipelineState(meetingId, 'summarizing', t);
    setPhase('summarizing');
    try {
      await invoke('generate_summary', {
        meeting_id: meetingId,
        meetingId,
        template: settings.summaryTemplate,
      });
    } catch (e) {
      clearPipelineState(meetingId);
      setPhase('error');
      setError(String(e));
    } finally {
      setRegenBusy(false);
    }
  };

  const setSummaryLanguage = async (code: string) => {
    if (!settings) return;
    await save({ ...settings, summaryOutputLanguage: code });
  };

  const setSummaryTemplatePref = async (template: string) => {
    if (!settings) return;
    await save({ ...settings, summaryTemplate: template });
  };

  const setDetailLevel = async (lvl: string) => {
    if (!settings) return;
    await save({ ...settings, summaryDetailLevel: lvl });
  };

  const formatTs = (s: number) => {
    const m = Math.floor(s / 60);
    const sec = Math.floor(s % 60);
    return `${m.toString().padStart(2, '0')}:${sec.toString().padStart(2, '0')}`;
  };

  const showProgress = phase === 'diarizing' || phase === 'summarizing';
  const hasSummary = Boolean(summary);
  const actionLabel = hasSummary ? 'Regenerate' : isLive ? 'Generate Draft' : 'Generate Summary';
  const actionHint = hasSummary
    ? 'Rewrite this recap using current language/template/detail settings.'
    : isLive
      ? 'Generate an initial draft from the transcript captured so far.'
      : 'Generate the first summary for this recording.';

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

  /** True while diarization / summarization is running (events) or Regenerate is awaiting `generate_summary`. */
  const summaryPipelineBusy = showProgress || regenBusy;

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
            value={settings?.summaryOutputLanguage ?? 'en'}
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
        <label
          className="flex items-center gap-1.5 text-xs"
          style={{ color: 'var(--lumen-text-secondary)' }}
        >
          Template
          <select
            className="glass-input rounded-lg px-2 py-1.5 text-xs outline-none"
            style={{ color: 'var(--lumen-text-primary)' }}
            value={settings?.summaryTemplate ?? 'meeting'}
            onChange={(e) => void setSummaryTemplatePref(e.target.value)}
            disabled={summaryPipelineBusy || !settings}
          >
            {mergeRecapTemplateOptions(settings?.summaryCustomTemplates ?? []).map((o) => (
              <option key={o.id} value={o.id}>
                {o.label}
              </option>
            ))}
          </select>
        </label>
        <label
          className="flex items-center gap-1.5 text-xs"
          style={{ color: 'var(--lumen-text-secondary)' }}
        >
          Detail
          <select
            className="glass-input rounded-lg px-2 py-1.5 text-xs outline-none"
            style={{ color: 'var(--lumen-text-primary)' }}
            value={settings?.summaryDetailLevel ?? 'standard'}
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
          className="rounded-lg bg-indigo-500/25 px-3 py-1.5 text-xs font-medium text-indigo-200 hover:bg-indigo-500/35 disabled:opacity-50 disabled:pointer-events-none"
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
                __html: String(marked.parse(summary.fallbackNotice)),
              }}
            />
          ) : null}
          <div className="space-y-1">
            <p
              className="text-[11px] uppercase tracking-wider"
              style={{ color: 'var(--lumen-text-muted)' }}
            >
              {formatStoredSummaryTemplateLabel(
                summary.template,
                settings?.summaryCustomTemplates ?? []
              )}{' '}
              · Generated with {providerDisplayName(summary.provider)}
            </p>
          </div>

          {summary.keyTimestamps.length > 0 && (
            <div className="flex flex-wrap gap-2">
              {summary.keyTimestamps.map((ts) => (
                <button
                  key={`${ts.label}-${ts.timeS}`}
                  type="button"
                  onClick={() => onOpenTranscriptMs(Math.floor(ts.timeS * 1000))}
                  className="rounded-full border px-3 py-1 text-[11px] font-medium transition-colors hover:bg-white/[0.06]"
                  style={{
                    borderColor: 'var(--lumen-glass-border-strong)',
                    color: 'var(--lumen-text-secondary)',
                  }}
                >
                  {formatTs(ts.timeS)} — {ts.label}
                </button>
              ))}
            </div>
          )}

          <div className="grid gap-6 lg:grid-cols-[minmax(0,1fr)_minmax(200px,260px)] lg:items-start">
            <div className="min-w-0">
              <SummaryMarkdownEditor
                ref={editorMdRef}
                key={summary.id}
                meetingId={meetingId}
                summaryId={summary.id}
                initialMarkdown={buildDocumentMarkdown(summary)}
                onSynced={(row) => setSummary(row)}
              />
            </div>
            <aside
              className="space-y-3 lg:sticky lg:top-4 lg:max-h-[min(72vh,calc(100vh-120px))] overflow-y-auto rounded-2xl border p-4"
              style={{
                borderColor: 'var(--lumen-glass-border)',
                background: 'var(--lumen-glass-fill)',
              }}
              aria-label="Section evidence and timestamps"
            >
              <h3
                className="text-[11px] font-semibold uppercase tracking-wider"
                style={{ color: 'var(--lumen-text-tertiary)' }}
              >
                Section tools
              </h3>
              <p
                className="text-[10px] leading-relaxed"
                style={{ color: 'var(--lumen-text-muted)' }}
              >
                Click a section title to jump to that heading in the recap. Anchors jump to
                transcript; Trace shows context here without moving the recap. Editing headings can
                misalign rail → recap briefly until you pause typing.
              </p>
              {summary.sections.map((sec, idx) => (
                <div
                  key={`${sec.id}-${idx}`}
                  className="rounded-xl border px-3 py-2 space-y-1.5"
                  style={{ borderColor: 'var(--lumen-glass-border)' }}
                >
                  <button
                    type="button"
                    title="Jump to this section in the recap"
                    className="-mx-0.5 block w-[calc(100%+4px)] rounded-md px-0.5 py-0.5 text-left text-[13px] font-medium leading-snug outline-none hover:bg-white/[0.06] focus-visible:ring-2 focus-visible:ring-indigo-500/40"
                    style={{ color: 'var(--lumen-text-primary)' }}
                    onClick={() => editorMdRef.current?.scrollToSectionIndex(idx)}
                  >
                    {sec.title || `Section ${idx + 1}`}
                  </button>
                  <div className="flex flex-wrap items-center gap-1">
                    <span
                      className="text-[10px] font-mono opacity-70"
                      style={{ color: 'var(--lumen-text-muted)' }}
                    >
                      #{idx + 1}
                    </span>
                    {sec.anchorTimeS != null && (
                      <button
                        type="button"
                        onClick={() => {
                          const t = sec.anchorTimeS;
                          if (t == null) return;
                          onOpenTranscriptMs(Math.floor(t * 1000));
                        }}
                        className="rounded-md border px-1.5 py-0.5 text-[10px] font-mono tabular-nums hover:bg-white/[0.06]"
                        style={{
                          borderColor: 'var(--lumen-glass-border)',
                          color: 'var(--lumen-text-tertiary)',
                        }}
                      >
                        {formatTs(sec.anchorTimeS)}
                      </button>
                    )}
                    {sec.transcriptContext ? (
                      <button
                        type="button"
                        title="Show transcript excerpts this section is based on"
                        onClick={() => {
                          setEvidenceOpen({
                            title: sec.title || `Section ${idx + 1}`,
                            text: sec.transcriptContext ?? '',
                          });
                        }}
                        className="inline-flex items-center gap-1 rounded-md border px-1.5 py-0.5 text-[10px] hover:bg-white/[0.06]"
                        style={{
                          borderColor: 'var(--lumen-glass-border)',
                          color: 'var(--lumen-text-secondary)',
                        }}
                      >
                        Trace
                      </button>
                    ) : null}
                  </div>
                  {sec.speakers.length > 0 && (
                    <div className="flex flex-wrap gap-1 pt-0.5">
                      {sec.speakers.map((sp) => (
                        <span
                          key={sp}
                          className="rounded px-1.5 py-0.5 text-[9px] font-medium uppercase tracking-wide"
                          style={{
                            background: 'var(--lumen-glass-fill-strong)',
                            border: '1px solid var(--lumen-glass-border)',
                            color: 'var(--lumen-text-tertiary)',
                          }}
                        >
                          {sp}
                        </span>
                      ))}
                    </div>
                  )}
                </div>
              ))}
            </aside>
          </div>
        </div>
      ) : null}

      {evidenceOpen
        ? createPortal(
            <>
              <button
                type="button"
                aria-label="Close transcript context overlay"
                className="fixed inset-0 z-[800] bg-black/45 backdrop-blur-[1px]"
                style={{ cursor: 'default' }}
                onClick={() => setEvidenceOpen(null)}
              />
              {/* biome-ignore lint/a11y/useSemanticElements: portal modal uses fixed layout + backdrop; native dialog has poor styling fit */}
              <div
                role="dialog"
                aria-modal="true"
                aria-labelledby="session-recap-trace-heading"
                className="glass fixed left-1/2 top-1/2 z-[810] box-border max-h-[min(72vh,calc(100dvh-2rem))] w-[min(32rem,calc(100vw-2rem))] -translate-x-1/2 -translate-y-1/2 overflow-y-auto rounded-2xl border p-5 shadow-xl"
                style={{
                  borderColor: 'var(--lumen-glass-border)',
                }}
                tabIndex={-1}
                onMouseDown={(e) => e.stopPropagation()}
                onClick={(e) => e.stopPropagation()}
                onKeyDown={(e) => {
                  e.stopPropagation();
                }}
              >
                <h3
                  id="session-recap-trace-heading"
                  className="text-sm font-semibold"
                  style={{ color: 'var(--lumen-text-primary)' }}
                >
                  Transcript context — {evidenceOpen.title}
                </h3>
                <p
                  className="mt-3 whitespace-pre-wrap text-sm leading-relaxed"
                  style={{ color: 'var(--lumen-text-secondary)' }}
                >
                  {evidenceOpen.text}
                </p>
                <button
                  type="button"
                  onClick={() => setEvidenceOpen(null)}
                  className="mt-4 rounded-lg px-3 py-1.5 text-xs font-medium hover:bg-white/[0.08]"
                  style={{ color: 'var(--lumen-text-secondary)' }}
                >
                  Close
                </button>
              </div>
            </>,
            document.body
          )
        : null}
    </div>
  );
}

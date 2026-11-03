/**
 * ExportMenu — dropdown button for exporting the session transcript and summary.
 *
 * Opens the native OS save dialog (via @tauri-apps/plugin-dialog), then invokes
 * the Rust export command to write the file. The Rust layer handles all formatting.
 *
 * The dropdown is portaled to document.body so it is never clipped by
 * overflow:hidden ancestors in the session-detail layout.
 */
import { invoke } from '@tauri-apps/api/core';
import { save } from '@tauri-apps/plugin-dialog';
import { useCallback, useRef, useState } from 'react';
import { createPortal } from 'react-dom';
import { reportAppError } from '../lib/globalErrorHandlers.js';
import type { UserFacingError } from '../lib/userFacingError.js';
import { ErrorNotice } from './ErrorNotice.js';

interface Props {
  meetingId: string;
  sessionTitle: string;
}

interface ExportItem {
  label: string;
  group: 'transcript' | 'summary';
  format: string;
  extension: string;
  filterName: string;
}

const EXPORT_ITEMS: ExportItem[] = [
  {
    label: 'Assistant handoff — ChatGPT / Codex / Claude',
    group: 'transcript',
    format: 'assistant',
    extension: 'json',
    filterName: 'Assistant handoff (review before sharing)',
  },
  {
    label: 'Transcript — Plain text',
    group: 'transcript',
    format: 'txt',
    extension: 'txt',
    filterName: 'Text file',
  },
  {
    label: 'Transcript — SubRip (SRT)',
    group: 'transcript',
    format: 'srt',
    extension: 'srt',
    filterName: 'SubRip subtitle',
  },
  {
    label: 'Transcript — Markdown',
    group: 'transcript',
    format: 'md',
    extension: 'md',
    filterName: 'Markdown',
  },
  {
    label: 'Transcript — JSON',
    group: 'transcript',
    format: 'json',
    extension: 'json',
    filterName: 'JSON',
  },
  {
    label: 'Summary — Markdown',
    group: 'summary',
    format: 'md',
    extension: 'md',
    filterName: 'Markdown',
  },
  {
    label: 'Summary — Plain text',
    group: 'summary',
    format: 'txt',
    extension: 'txt',
    filterName: 'Text file',
  },
];

/**
 * Filesystem-safe filename stem from a meeting title. Keeps letters/marks/numbers
 * in ANY script (Unicode-aware) so multilingual titles — Bengali, Chinese, Arabic,
 * Hindi — survive instead of collapsing to the "session" fallback; `\p{M}` keeps
 * the combining vowel-signs that scripts like Bengali/Devanagari need. Everything
 * else (path separators `/ \ :`, `* ? " < > |`, emoji, punctuation) is stripped, so
 * the result is safe across macOS/Linux/Windows (all UTF-8 filename capable).
 */
export function safeTitleSlug(title: string): string {
  return (
    title
      // Drop the emoji variation selector (U+FE0F) first — it's `\p{M}`, so the main
      // strip would keep it orphaned after its base emoji is removed. Real script
      // combining marks (Bengali/Devanagari/Arabic) are unaffected.
      .replace(/\uFE0F/g, '')
      .replace(/[^\p{L}\p{M}\p{N}\s-]/gu, '')
      .trim()
      .replace(/\s+/g, '-')
      .slice(0, 40) || 'session'
  );
}

interface DropdownPos {
  top: number;
  right: number;
}

export function ExportMenu({ meetingId, sessionTitle }: Props) {
  const [open, setOpen] = useState(false);
  const [exporting, setExporting] = useState(false);
  const [lastError, setLastError] = useState<UserFacingError | null>(null);
  const [dropdownPos, setDropdownPos] = useState<DropdownPos | null>(null);
  const buttonRef = useRef<HTMLButtonElement>(null);

  const handleToggle = () => {
    if (!open && buttonRef.current) {
      const rect = buttonRef.current.getBoundingClientRect();
      setDropdownPos({ top: rect.bottom + 6, right: window.innerWidth - rect.right });
    }
    setOpen((v) => !v);
    setLastError(null);
  };

  const handleExport = useCallback(
    async (item: ExportItem) => {
      setOpen(false);
      setLastError(null);
      const slug = safeTitleSlug(sessionTitle);
      const defaultName = `${slug}-${item.format === 'assistant' ? 'assistant-handoff' : item.group}.${item.extension}`;

      let command = 'choose_export_location';
      setExporting(true);
      try {
        const outputPath = await save({
          defaultPath: defaultName,
          filters: [{ name: item.filterName, extensions: [item.extension] }],
        });
        if (!outputPath) return;
        command = item.group === 'transcript' ? 'export_transcript' : 'export_summary';
        await invoke(command, { meetingId, format: item.format, outputPath });
      } catch (err) {
        setLastError(reportAppError(err, { command }));
        setOpen(true);
      } finally {
        setExporting(false);
      }
    },
    [meetingId, sessionTitle]
  );

  return (
    <>
      <button
        ref={buttonRef}
        type="button"
        disabled={exporting}
        onClick={handleToggle}
        title="Export transcript or summary"
        className="lumen-interactive-hover inline-flex items-center gap-1.5 rounded-xl px-3 py-1.5 text-xs font-medium"
        style={{
          color: 'var(--lumen-text-secondary)',
          border: '1px solid var(--lumen-glass-border)',
        }}
      >
        {exporting ? (
          <span className="lumen-spinner" style={{ width: 12, height: 12, borderWidth: 1.5 }} />
        ) : (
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
            <path d="M6.5 1v8M3.5 6l3 3 3-3M1.5 9.5v1.5a.5.5 0 00.5.5h9a.5.5 0 00.5-.5V9.5" />
          </svg>
        )}
        Export
      </button>

      {open &&
        dropdownPos &&
        createPortal(
          <>
            {/* Click-away backdrop */}
            <div
              role="button"
              tabIndex={-1}
              className="fixed inset-0 z-[500]"
              onClick={() => setOpen(false)}
              onKeyDown={(e) => e.key === 'Escape' && setOpen(false)}
              aria-label="Close export menu"
            />
            <div
              className="fixed z-[501] w-60 rounded-2xl py-1.5 shadow-2xl lumen-mount-rise"
              style={{
                top: dropdownPos.top,
                right: dropdownPos.right,
                backgroundColor: 'var(--lumen-popover-fill)',
                border: '1px solid var(--lumen-popover-border)',
                boxShadow: 'var(--lumen-popover-shadow)',
              }}
            >
              {lastError && (
                <div className="mx-2 mb-1.5">
                  <ErrorNotice key={lastError.reference} error={lastError} />
                </div>
              )}

              {/* Transcript group */}
              <p
                className="px-3 pb-1 pt-1.5 text-[10px] font-semibold uppercase tracking-wider"
                style={{ color: 'var(--lumen-text-muted)' }}
              >
                Transcript
              </p>
              {EXPORT_ITEMS.filter((i) => i.group === 'transcript').map((item) => (
                <button
                  key={`${item.group}-${item.format}`}
                  type="button"
                  className="lumen-interactive-hover flex w-full items-center gap-2.5 px-3 py-2 text-left text-xs"
                  style={{ color: 'var(--lumen-text-primary)' }}
                  onClick={() => void handleExport(item)}
                >
                  <span
                    className="w-10 flex-shrink-0 font-mono text-[10px] font-medium uppercase"
                    style={{ color: 'var(--lumen-text-muted)' }}
                  >
                    .{item.extension}
                  </span>
                  <span>{item.label.replace('Transcript — ', '')}</span>
                </button>
              ))}

              {/* Divider */}
              <div
                className="mx-2 my-1"
                style={{ borderTop: '1px solid var(--lumen-glass-border)' }}
              />

              {/* Summary group */}
              <p
                className="px-3 pb-1 text-[10px] font-semibold uppercase tracking-wider"
                style={{ color: 'var(--lumen-text-muted)' }}
              >
                Summary
              </p>
              {EXPORT_ITEMS.filter((i) => i.group === 'summary').map((item) => (
                <button
                  key={`${item.group}-${item.format}`}
                  type="button"
                  className="lumen-interactive-hover flex w-full items-center gap-2.5 px-3 py-2 text-left text-xs"
                  style={{ color: 'var(--lumen-text-primary)' }}
                  onClick={() => void handleExport(item)}
                >
                  <span
                    className="w-10 flex-shrink-0 font-mono text-[10px] font-medium uppercase"
                    style={{ color: 'var(--lumen-text-muted)' }}
                  >
                    .{item.extension}
                  </span>
                  <span>{item.label.replace('Summary — ', '')}</span>
                </button>
              ))}
              <div className="pb-0.5" />
            </div>
          </>,
          document.body
        )}
    </>
  );
}

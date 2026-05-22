/**
 * ExportMenu — dropdown button for exporting the session transcript and summary.
 *
 * Opens the native OS save dialog (via @tauri-apps/plugin-dialog), then invokes
 * the Rust export command to write the file. The Rust layer handles all formatting.
 */
import { invoke } from '@tauri-apps/api/core';
import { save } from '@tauri-apps/plugin-dialog';
import { useCallback, useRef, useState } from 'react';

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

function safeTitleSlug(title: string): string {
  return (
    title
      .replace(/[^a-zA-Z0-9\s-]/g, '')
      .trim()
      .replace(/\s+/g, '-')
      .slice(0, 40) || 'session'
  );
}

export function ExportMenu({ meetingId, sessionTitle }: Props) {
  const [open, setOpen] = useState(false);
  const [exporting, setExporting] = useState(false);
  const [lastError, setLastError] = useState<string | null>(null);
  const buttonRef = useRef<HTMLButtonElement>(null);

  const handleExport = useCallback(
    async (item: ExportItem) => {
      setOpen(false);
      setLastError(null);
      const slug = safeTitleSlug(sessionTitle);
      const defaultName = `${slug}-${item.group}.${item.extension}`;

      const outputPath = await save({
        defaultPath: defaultName,
        filters: [{ name: item.filterName, extensions: [item.extension] }],
      });

      if (!outputPath) return; // user cancelled

      setExporting(true);
      try {
        const command = item.group === 'transcript' ? 'export_transcript' : 'export_summary';
        await invoke(command, {
          meetingId,
          format: item.format,
          outputPath,
        });
      } catch (err) {
        setLastError(String(err));
      } finally {
        setExporting(false);
      }
    },
    [meetingId, sessionTitle]
  );

  return (
    <div className="relative">
      <button
        ref={buttonRef}
        type="button"
        disabled={exporting}
        onClick={() => {
          setOpen((v) => !v);
          setLastError(null);
        }}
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

      {open && (
        <>
          {/* Click-away overlay */}
          <div
            role="button"
            tabIndex={-1}
            className="fixed inset-0 z-[100]"
            onClick={() => setOpen(false)}
            onKeyDown={(e) => e.key === 'Escape' && setOpen(false)}
            aria-label="Close export menu"
          />
          <div
            className="absolute right-0 top-full z-[101] mt-1.5 w-56 rounded-xl py-1.5 shadow-xl"
            style={{
              backgroundColor: 'var(--lumen-popover-fill)',
              border: '1px solid var(--lumen-popover-border)',
              boxShadow: 'var(--lumen-popover-shadow)',
            }}
          >
            {lastError && (
              <div
                className="mx-2 mb-1.5 rounded-lg px-3 py-2 text-xs"
                style={{
                  backgroundColor: 'var(--lumen-status-warn-bg)',
                  color: 'var(--lumen-status-warn-text)',
                }}
              >
                {lastError}
              </div>
            )}
            {EXPORT_ITEMS.map((item) => (
              <button
                key={`${item.group}-${item.format}`}
                type="button"
                className="lumen-interactive-hover flex w-full items-center gap-2 px-3 py-2 text-left text-xs"
                style={{ color: 'var(--lumen-text-primary)' }}
                onClick={() => void handleExport(item)}
              >
                <span
                  className="w-14 flex-shrink-0 font-medium uppercase tracking-wide text-[10px]"
                  style={{ color: 'var(--lumen-text-muted)' }}
                >
                  .{item.extension}
                </span>
                <span>{item.label}</span>
              </button>
            ))}
          </div>
        </>
      )}
    </div>
  );
}

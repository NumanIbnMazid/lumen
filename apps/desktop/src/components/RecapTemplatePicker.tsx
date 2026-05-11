import { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from 'react';
import { createPortal } from 'react-dom';
import type { SummaryCustomTemplate } from '../hooks/useSettings.js';
import {
  type RecapTemplateDropdownOption,
  buildRecapTemplateDropdownOptions,
  templateIconEmoji,
} from '../lib/summaryTemplateCatalog.js';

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

export type RecapTemplatePickerProps = {
  summaryCustomTemplates: SummaryCustomTemplate[];
  /** Stored value: built-in id or `custom:<uuid>` */
  value: string;
  onChange: (templateId: string) => void;
  disabled?: boolean;
  onManageTemplates: (mode: 'browse' | 'create') => void;
  /** Session toolbar vs Settings full-width */
  variant?: 'toolbar' | 'settings';
};

type PanelRect = { top: number; left: number; width: number };

export function RecapTemplatePicker({
  summaryCustomTemplates,
  value,
  onChange,
  disabled,
  onManageTemplates,
  variant = 'toolbar',
}: RecapTemplatePickerProps) {
  const [templateSearch, setTemplateSearch] = useState('');
  const [templateSelectedLabel, setTemplateSelectedLabel] = useState('');
  const [templatePickerOpen, setTemplatePickerOpen] = useState(false);
  const [templatePickerIndex, setTemplatePickerIndex] = useState(0);
  const templatePickerRef = useRef<HTMLDivElement | null>(null);
  const anchorRef = useRef<HTMLButtonElement | null>(null);
  const dropdownPanelRef = useRef<HTMLDivElement | null>(null);
  const templatePickerInputRef = useRef<HTMLInputElement | null>(null);
  const templatePickerHighlightedRef = useRef<HTMLButtonElement | null>(null);
  const [panelRect, setPanelRect] = useState<PanelRect | null>(null);

  const templateOptions: RecapTemplateDropdownOption[] = useMemo(
    () => buildRecapTemplateDropdownOptions(summaryCustomTemplates),
    [summaryCustomTemplates]
  );

  const filteredTemplateOptions = useMemo(() => {
    const q = templateSearch.trim().toLowerCase();
    if (!q) return templateOptions;
    return templateOptions.filter((o) => o.label.toLowerCase().includes(q));
  }, [templateSearch, templateOptions]);

  const updatePanelPosition = useCallback(() => {
    const btn = anchorRef.current;
    if (!btn) return;
    const r = btn.getBoundingClientRect();
    const width =
      variant === 'settings' ? Math.max(320, Math.min(r.width, window.innerWidth - 24)) : 320;
    let left = r.left;
    if (left + width > window.innerWidth - 8) {
      left = Math.max(8, window.innerWidth - 8 - width);
    }
    setPanelRect({
      top: r.bottom + 6,
      left,
      width,
    });
  }, [variant]);

  const chooseTemplate = useCallback(
    (id: string) => {
      const nextLabel = templateOptions.find((o) => o.id === id)?.label ?? id;
      setTemplateSelectedLabel(nextLabel);
      setTemplateSearch('');
      setTemplatePickerOpen(false);
      setTemplatePickerIndex(0);
      setPanelRect(null);
      onChange(id);
    },
    [onChange, templateOptions]
  );

  useEffect(() => {
    const label = templateOptions.find((o) => o.id === value)?.label ?? value;
    setTemplateSelectedLabel(label);
    if (!templatePickerOpen) setTemplateSearch('');
  }, [value, templateOptions, templatePickerOpen]);

  useLayoutEffect(() => {
    if (!templatePickerOpen) {
      setPanelRect(null);
      return;
    }
    updatePanelPosition();
    const id = window.requestAnimationFrame(() => {
      templatePickerInputRef.current?.focus({ preventScroll: true });
    });
    return () => window.cancelAnimationFrame(id);
  }, [templatePickerOpen, updatePanelPosition]);

  useLayoutEffect(() => {
    if (!templatePickerOpen) return;
    templatePickerHighlightedRef.current?.scrollIntoView({ block: 'nearest' });
  }, [templatePickerOpen]);

  useEffect(() => {
    if (!templatePickerOpen) return;
    const onScrollOrResize = () => updatePanelPosition();
    window.addEventListener('scroll', onScrollOrResize, true);
    window.addEventListener('resize', onScrollOrResize);
    return () => {
      window.removeEventListener('scroll', onScrollOrResize, true);
      window.removeEventListener('resize', onScrollOrResize);
    };
  }, [templatePickerOpen, updatePanelPosition]);

  useEffect(() => {
    const onDocPointerDown = (event: MouseEvent) => {
      const t = event.target as Node;
      if (templatePickerRef.current?.contains(t)) return;
      if (dropdownPanelRef.current?.contains(t)) return;
      setTemplatePickerOpen(false);
    };
    document.addEventListener('mousedown', onDocPointerDown);
    return () => document.removeEventListener('mousedown', onDocPointerDown);
  }, []);

  const btnWidth = variant === 'settings' ? 'w-full max-w-md' : 'w-[220px]';

  const dropdownPanel =
    templatePickerOpen && !disabled && panelRect ? (
      <div
        ref={dropdownPanelRef}
        className="max-h-[min(70vh,22rem)] overflow-auto rounded-xl border p-1 shadow-2xl"
        style={{
          position: 'fixed',
          top: panelRect.top,
          left: panelRect.left,
          width: panelRect.width,
          zIndex: 100000,
          color: 'var(--lumen-text-primary)',
          backgroundColor: 'rgb(18 18 24)',
          backgroundImage: 'linear-gradient(145deg, rgb(28 28 36) 0%, rgb(14 14 18) 100%)',
          borderColor: 'rgba(255,255,255,0.14)',
          boxShadow: '0 25px 50px -12px rgba(0,0,0,0.65)',
        }}
      >
        <input
          ref={templatePickerInputRef}
          className="mb-1 w-full rounded-lg border px-2.5 py-2 text-xs outline-none"
          style={{
            color: 'var(--lumen-text-primary)',
            background: 'rgba(255,255,255,0.06)',
            borderColor: 'rgba(255,255,255,0.12)',
          }}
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
          placeholder="Search templates…"
        />
        {filteredTemplateOptions.length === 0 ? (
          <div className="px-2 py-2 text-xs" style={{ color: 'var(--lumen-text-muted)' }}>
            No templates match.
          </div>
        ) : (
          filteredTemplateOptions.map((o, idx) => {
            const h = highlightTemplateLabel(o.label, templateSearch);
            const isSelected = o.id === value;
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
                className="flex w-full items-center justify-between rounded-lg px-2 py-2 text-left text-xs transition-[background] duration-100"
                style={{
                  color: 'var(--lumen-text-primary)',
                  background: isHighlighted
                    ? 'rgba(99,102,241,0.22)'
                    : isSelected
                      ? 'rgba(255,255,255,0.08)'
                      : 'transparent',
                  boxShadow: isSelected
                    ? 'inset 3px 0 0 var(--lumen-accent-from, #818cf8)'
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
                    style={
                      o.category === 'default'
                        ? {
                            background: 'rgba(99, 102, 241, 0.22)',
                            border: '1px solid rgba(129, 140, 248, 0.45)',
                            color: 'rgb(199 210 254)',
                          }
                        : {
                            background: 'rgba(52, 211, 153, 0.14)',
                            border: '1px solid rgba(45, 212, 191, 0.38)',
                            color: 'rgb(167 243 208)',
                          }
                    }
                  >
                    {o.category === 'default' ? 'Default' : 'Personal'}
                  </span>
                  <span className="min-w-0 truncate">
                    {h.before}
                    {h.match ? (
                      <mark
                        className="bg-transparent font-semibold"
                        style={{ color: 'var(--lumen-accent-from, #a5b4fc)' }}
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
                      style={{ color: 'var(--lumen-accent-from, #a5b4fc)' }}
                    >
                      ✓
                    </span>
                  ) : null}
                  {o.category === 'personal' && !o.valid ? (
                    <span
                      className="rounded px-1.5 py-0.5 text-[10px]"
                      style={{
                        background:
                          'color-mix(in srgb, var(--lumen-error, #f43f5e) 18%, transparent)',
                        color: 'var(--lumen-error, #fb7185)',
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
        <div className="mt-1 border-t pt-1" style={{ borderColor: 'rgba(255,255,255,0.1)' }}>
          <button
            type="button"
            className="flex w-full items-center justify-between rounded-lg px-2 py-2 text-left text-xs transition-colors lumen-interactive-hover"
            style={{ color: 'var(--lumen-text-secondary)' }}
            onClick={() => {
              setTemplatePickerOpen(false);
              onManageTemplates('browse');
            }}
          >
            <span>View all templates</span>
            <span aria-hidden style={{ color: 'var(--lumen-text-muted)' }}>
              ↗
            </span>
          </button>
          <button
            type="button"
            className="flex w-full items-center justify-between rounded-lg px-2 py-2 text-left text-xs transition-colors lumen-interactive-hover"
            style={{ color: 'var(--lumen-text-secondary)' }}
            onClick={() => {
              setTemplatePickerOpen(false);
              onManageTemplates('create');
            }}
          >
            <span>Create new template</span>
            <span aria-hidden style={{ color: 'var(--lumen-text-muted)' }}>
              ＋
            </span>
          </button>
        </div>
      </div>
    ) : null;

  return (
    <div className="relative flex items-center gap-1.5" ref={templatePickerRef}>
      <button
        ref={anchorRef}
        type="button"
        className={`glass-input inline-flex ${btnWidth} items-center justify-between rounded-lg px-2 py-1.5 text-xs outline-none`}
        style={{ color: 'var(--lumen-text-primary)' }}
        disabled={disabled}
        onClick={() => {
          if (disabled) return;
          setTemplatePickerOpen(true);
          setTemplateSearch('');
          const idx = templateOptions.findIndex((o) => o.id === value);
          setTemplatePickerIndex(idx >= 0 ? idx : 0);
        }}
      >
        <span className="truncate text-left">
          {templateSelectedLabel || 'Select recap template'}
        </span>
        <span aria-hidden style={{ color: 'var(--lumen-text-muted)' }}>
          ▾
        </span>
      </button>
      {typeof document !== 'undefined' && dropdownPanel
        ? createPortal(dropdownPanel, document.body)
        : null}
    </div>
  );
}

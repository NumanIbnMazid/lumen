import { useCallback, useEffect, useId, useLayoutEffect, useMemo, useRef, useState } from 'react';
import { createPortal } from 'react-dom';
import type { SummaryCustomTemplate } from '../hooks/useSettings.js';
import {
  type RecapTemplateDropdownOption,
  buildRecapTemplateDropdownOptions,
} from '../lib/summaryTemplateCatalog.js';

const CATEGORY_LABELS: Record<RecapTemplateDropdownOption['libraryCategory'], string> = {
  general: 'General',
  'team-delivery': 'Team & delivery',
  'product-research': 'Product & research',
  'revenue-clients': 'Revenue & clients',
  'people-learning': 'People & learning',
  'operations-leadership': 'Operations & leadership',
};

function TemplateGlyph() {
  return (
    <span
      className="flex h-8 w-8 shrink-0 items-center justify-center rounded-lg"
      style={{
        background: 'color-mix(in srgb, var(--lumen-accent-from) 13%, transparent)',
        color: 'var(--lumen-accent-from)',
      }}
      aria-hidden="true"
    >
      <svg
        aria-hidden="true"
        width="16"
        height="16"
        viewBox="0 0 16 16"
        fill="none"
        stroke="currentColor"
        strokeWidth="1.4"
        strokeLinecap="round"
        strokeLinejoin="round"
      >
        <path d="M4 2.5h5l3 3v8H4z" />
        <path d="M9 2.5v3h3M6 8h4M6 10.5h4" />
      </svg>
    </span>
  );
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

export type RecapTemplatePickerProps = {
  summaryCustomTemplates: SummaryCustomTemplate[];
  /** Stored value: built-in id or `custom:<uuid>` */
  value: string;
  onChange: (templateId: string) => void;
  disabled?: boolean;
  onManageTemplates: (mode: 'browse' | 'create') => void;
  /**
   * - `toolbar` — compact chip (sidebar).
   * - `settings` — modal-grade surface, full width cap (Settings).
   * - `session` — same surface as settings, wider/taller panel (Session recap / summary details).
   */
  variant?: 'toolbar' | 'settings' | 'session';
};

type PanelRect = { top: number; left: number; width: number; maxHeight: number };

export function RecapTemplatePicker({
  summaryCustomTemplates,
  value,
  onChange,
  disabled,
  onManageTemplates,
  variant = 'toolbar',
}: RecapTemplatePickerProps) {
  const elevatedChrome = variant === 'settings' || variant === 'session';
  const largeBody = variant === 'session';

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

  const reactListboxUid = useId().replace(/:/g, '');
  const listboxId = `lumen-recap-template-listbox-${reactListboxUid}`;
  const optionDomId = useCallback(
    (optionId: string) => `${listboxId}-opt-${optionId.replace(/[^a-zA-Z0-9_-]/g, '_')}`,
    [listboxId]
  );

  const templateOptions: RecapTemplateDropdownOption[] = useMemo(
    () => buildRecapTemplateDropdownOptions(summaryCustomTemplates),
    [summaryCustomTemplates]
  );

  const filteredTemplateOptions = useMemo(() => {
    const q = templateSearch.trim().toLowerCase();
    if (!q) return templateOptions;
    return templateOptions.filter((o) =>
      [o.label, o.description, CATEGORY_LABELS[o.libraryCategory], ...o.facets]
        .join(' ')
        .toLowerCase()
        .includes(q)
    );
  }, [templateSearch, templateOptions]);

  const activeFilteredTemplateId = filteredTemplateOptions[templatePickerIndex]?.id;
  const comboboxActiveDescendantId =
    activeFilteredTemplateId !== undefined ? optionDomId(activeFilteredTemplateId) : undefined;

  const updatePanelPosition = useCallback(() => {
    const btn = anchorRef.current;
    if (!btn) return;
    const r = btn.getBoundingClientRect();
    const width =
      variant === 'settings'
        ? Math.max(320, Math.min(r.width, window.innerWidth - 24))
        : variant === 'session'
          ? Math.max(360, Math.min(Math.max(r.width, 300), window.innerWidth - 16))
          : 320;
    let left = r.left;
    if (left + width > window.innerWidth - 8) {
      left = Math.max(8, window.innerWidth - 8 - width);
    }

    const gap = 6;
    const edge = 8;
    const vh = window.innerHeight;
    const rootFontPx = Number.parseFloat(getComputedStyle(document.documentElement).fontSize) || 16;
    const maxRem = variant === 'session' ? 27 : 22;
    const vhFrac = variant === 'session' ? 0.88 : 0.7;
    const preferredCap = Math.min(vh * vhFrac, maxRem * rootFontPx);

    const belowTop = r.bottom + gap;
    const spaceBelow = vh - belowTop - edge;
    let top = belowTop;
    let maxHeight = Math.min(preferredCap, Math.max(0, spaceBelow));

    const minComfortable = variant === 'session' ? 280 : 160;
    const spaceAbove = r.top - edge - gap;
    if (maxHeight < minComfortable && spaceAbove > spaceBelow + 32) {
      const upMax = Math.min(preferredCap, spaceAbove);
      if (upMax > maxHeight) {
        maxHeight = Math.max(variant === 'session' ? 180 : 120, upMax);
        top = r.top - gap - maxHeight;
        if (top < edge) {
          maxHeight = Math.max(variant === 'session' ? 180 : 120, maxHeight - (edge - top));
          top = edge;
        }
      }
    }

    maxHeight = Math.max(variant === 'session' ? 180 : 120, Math.min(maxHeight, preferredCap));
    if (top + maxHeight > vh - edge) {
      maxHeight = Math.max(variant === 'session' ? 180 : 120, vh - edge - top);
    }

    setPanelRect({
      top,
      left,
      width,
      maxHeight,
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
      window.requestAnimationFrame(() => anchorRef.current?.focus({ preventScroll: true }));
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

  // biome-ignore lint/correctness/useExhaustiveDependencies: highlighted ref target follows `templatePickerIndex`
  useLayoutEffect(() => {
    if (!templatePickerOpen) return;
    templatePickerHighlightedRef.current?.scrollIntoView({ block: 'nearest' });
  }, [templatePickerOpen, templatePickerIndex]);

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

  const btnWidth =
    variant === 'settings'
      ? 'w-full max-w-md'
      : variant === 'session'
        ? 'min-w-[220px] w-[min(100%,24rem)] max-w-[28rem]'
        : 'w-[220px]';
  const triggerSurface = elevatedChrome
    ? 'lumen-settings-control-surface min-h-11 rounded-xl px-3.5 text-sm'
    : 'glass-input rounded-lg px-2 py-1.5 text-xs';

  const dropdownPanel =
    templatePickerOpen && !disabled && panelRect ? (
      <div
        ref={dropdownPanelRef}
        className={[
          'flex flex-col overflow-hidden rounded-xl',
          elevatedChrome ? 'lumen-settings-control-surface' : 'border shadow-2xl',
        ].join(' ')}
        style={{
          position: 'fixed',
          top: panelRect.top,
          left: panelRect.left,
          width: panelRect.width,
          maxHeight: panelRect.maxHeight,
          zIndex: 10020,
          color: 'var(--lumen-text-primary)',
          ...(elevatedChrome
            ? {}
            : {
                backgroundColor: 'var(--lumen-glass-fill-strong)',
                borderColor: 'var(--lumen-glass-border-strong)',
                boxShadow: 'var(--lumen-glass-shadow-strong)',
              }),
        }}
      >
        <input
          ref={templatePickerInputRef}
          role="combobox"
          aria-expanded={templatePickerOpen}
          aria-controls={listboxId}
          aria-autocomplete="list"
          aria-activedescendant={comboboxActiveDescendantId}
          className={[
            'mx-1 mt-1 mb-1 w-[calc(100%-0.5rem)] shrink-0 rounded-lg border px-2.5 outline-none glass-input-focus',
            elevatedChrome ? 'py-2 text-sm' : 'py-2 text-xs',
          ].join(' ')}
          style={{
            color: 'var(--lumen-text-primary)',
            background: elevatedChrome
              ? 'var(--lumen-input-fill-focus)'
              : 'var(--lumen-input-fill)',
            borderColor: 'var(--lumen-input-border)',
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
              e.preventDefault();
              setTemplatePickerOpen(false);
              window.requestAnimationFrame(() => anchorRef.current?.focus({ preventScroll: true }));
            }
          }}
          placeholder="Search by purpose, team, or outcome…"
        />
        <div className="min-h-0 flex-1 overflow-y-auto px-1 pb-1">
          {filteredTemplateOptions.length === 0 ? (
            <div
              className={largeBody ? 'px-2.5 py-3 text-sm' : 'px-2 py-2 text-xs'}
              style={{ color: 'var(--lumen-text-muted)' }}
            >
              No templates match.
            </div>
          ) : (
            <div
              // biome-ignore lint/a11y/useSemanticElements: This WAI-ARIA combobox popup needs search, grouped descriptions, and active-descendant navigation that a native select cannot provide.
              role="listbox"
              tabIndex={-1}
              id={listboxId}
              aria-label="Recap templates"
              className="m-0 p-0"
            >
              {filteredTemplateOptions.map((o, idx) => {
                const h = highlightTemplateLabel(o.label, templateSearch);
                const isSelected = o.id === value;
                const isHighlighted = idx === templatePickerIndex;
                return (
                  <button
                    key={o.id}
                    type="button"
                    // biome-ignore lint/a11y/useSemanticElements: A native option cannot provide the required interactive custom-combobox behavior.
                    role="option"
                    id={optionDomId(o.id)}
                    aria-selected={isSelected}
                    ref={(el) => {
                      if (idx === templatePickerIndex) {
                        templatePickerHighlightedRef.current = el;
                      } else if (templatePickerHighlightedRef.current === el) {
                        templatePickerHighlightedRef.current = null;
                      }
                    }}
                    className="flex min-h-14 w-full cursor-pointer items-center justify-between rounded-xl px-2.5 py-2.5 text-left transition-[background] duration-100"
                    style={{
                      color: 'var(--lumen-text-primary)',
                      background: isHighlighted
                        ? 'color-mix(in srgb, var(--lumen-accent-from) 22%, transparent)'
                        : isSelected
                          ? 'var(--lumen-hover-surface)'
                          : 'transparent',
                      boxShadow: isSelected ? 'inset 3px 0 0 var(--lumen-accent-from)' : undefined,
                    }}
                    onMouseEnter={() => setTemplatePickerIndex(idx)}
                    onMouseDown={(e) => {
                      e.preventDefault();
                      chooseTemplate(o.id);
                    }}
                  >
                    <span className="flex min-w-0 flex-1 items-center gap-2.5">
                      <TemplateGlyph />
                      <span className="min-w-0 flex-1">
                        <span className="flex min-w-0 items-center gap-2">
                          <span className="min-w-0 truncate text-sm font-medium">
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
                          <span
                            className="shrink-0 text-[10px]"
                            style={{ color: 'var(--lumen-text-muted)' }}
                          >
                            {o.category === 'personal'
                              ? 'Personal'
                              : CATEGORY_LABELS[o.libraryCategory]}
                          </span>
                        </span>
                        <span
                          className="mt-0.5 block truncate text-xs"
                          style={{ color: 'var(--lumen-text-muted)' }}
                        >
                          {o.description}
                        </span>
                      </span>
                    </span>
                    <span className="ml-2 flex shrink-0 items-center gap-1">
                      {isSelected ? (
                        <svg
                          width="16"
                          height="16"
                          viewBox="0 0 16 16"
                          fill="none"
                          stroke="currentColor"
                          strokeWidth="1.8"
                          strokeLinecap="round"
                          strokeLinejoin="round"
                          style={{ color: 'var(--lumen-accent-from)' }}
                          aria-hidden="true"
                        >
                          <path d="M3 8.5l3 3 7-7" />
                        </svg>
                      ) : null}
                      {o.category === 'personal' && !o.valid ? (
                        <span
                          className={[
                            'rounded border font-medium',
                            largeBody ? 'px-2 py-0.5 text-[11px]' : 'px-1.5 py-0.5 text-[10px]',
                          ].join(' ')}
                          style={{
                            background: 'var(--lumen-status-warn-bg)',
                            color: 'var(--lumen-status-warn-text)',
                            border: '1px solid var(--lumen-status-warn-border)',
                          }}
                        >
                          Incomplete
                        </span>
                      ) : null}
                    </span>
                  </button>
                );
              })}
            </div>
          )}
        </div>
        <div
          className="shrink-0 border-t px-1 pb-1 pt-1"
          style={{ borderColor: 'var(--lumen-glass-border)' }}
        >
          <button
            type="button"
            className={[
              'flex w-full items-center justify-between rounded-lg px-2 text-left transition-colors lumen-interactive-hover',
              largeBody ? 'py-2.5 text-sm' : 'py-2 text-xs',
            ].join(' ')}
            style={{ color: 'var(--lumen-text-secondary)' }}
            onClick={() => {
              setTemplatePickerOpen(false);
              onManageTemplates('browse');
            }}
          >
            <span>View all templates</span>
            <svg
              width="14"
              height="14"
              viewBox="0 0 14 14"
              fill="none"
              stroke="currentColor"
              strokeWidth="1.5"
              strokeLinecap="round"
              strokeLinejoin="round"
              aria-hidden="true"
            >
              <path d="M3 7h8M8 4l3 3-3 3" />
            </svg>
          </button>
          <button
            type="button"
            className={[
              'flex w-full items-center justify-between rounded-lg px-2 text-left transition-colors lumen-interactive-hover',
              largeBody ? 'py-2.5 text-sm' : 'py-2 text-xs',
            ].join(' ')}
            style={{ color: 'var(--lumen-text-secondary)' }}
            onClick={() => {
              setTemplatePickerOpen(false);
              onManageTemplates('create');
            }}
          >
            <span>Create new template</span>
            <svg
              width="14"
              height="14"
              viewBox="0 0 14 14"
              fill="none"
              stroke="currentColor"
              strokeWidth="1.5"
              strokeLinecap="round"
              aria-hidden="true"
            >
              <path d="M7 2v10M2 7h10" />
            </svg>
          </button>
        </div>
      </div>
    ) : null;

  return (
    <div className="relative flex items-center gap-1.5" ref={templatePickerRef}>
      <button
        ref={anchorRef}
        type="button"
        className={[
          'inline-flex items-center justify-between outline-none transition-[box-shadow,background-color,border-color] duration-150',
          'focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[color-mix(in_srgb,var(--lumen-accent-from)_45%,transparent)]',
          btnWidth,
          triggerSurface,
        ].join(' ')}
        style={{ color: 'var(--lumen-text-primary)' }}
        disabled={disabled}
        aria-label="Recap template"
        aria-expanded={templatePickerOpen}
        aria-haspopup="listbox"
        aria-controls={templatePickerOpen ? listboxId : undefined}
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

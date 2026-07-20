import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { createPortal } from 'react-dom';
import type { Settings, SummaryCustomTemplate } from '../hooks/useSettings.js';
import { APP_NAME } from '../lib/brand.js';
import {
  DEFAULT_SUMMARY_TEMPLATES,
  type SummaryTemplateRecord,
  TEMPLATE_ICON_OPTIONS,
  type TemplateCategory,
  asTemplateRecord,
  customAuthorGuidance,
  isStandalonePersonalStoredTemplate,
  isUserEditedLegacyBuiltinTemplate,
  mergeBuiltinDefaultWithStoredOverride,
  toStoredTemplate,
  validateTemplate,
} from '../lib/summaryTemplateCatalog.js';

type Props = {
  open: boolean;
  onClose: () => void;
  settings: Settings;
  save: (s: Settings) => Promise<Settings | undefined>;
  onApplyTemplate: (id: string) => void;
  startCreate?: boolean;
};

type ImportPlan = {
  toAdd: SummaryCustomTemplate[];
  toUpdate: SummaryCustomTemplate[];
  skipped: { name: string; reason: string }[];
};

const DEFAULT_OVERRIDE_PREFIX = 'default-edit:';

function newTemplate(): SummaryTemplateRecord {
  const id = crypto.randomUUID();
  return asTemplateRecord(
    {
      id,
      name: 'Untitled template',
      icon: 'document-text',
      createdBy: 'you',
      sessionContext: '',
      sections: [
        {
          id: `${id}-s1`,
          title: 'Section 1',
          details: '',
          group: '',
        },
      ],
      instructions: '',
    },
    'personal'
  );
}

export function SummaryTemplateManagerModal({
  open,
  onClose,
  settings,
  save,
  onApplyTemplate,
  startCreate = false,
}: Props) {
  const createModeConsumedRef = useRef(false);
  const [category, setCategory] = useState<TemplateCategory>('default');
  const [templateSearch, setTemplateSearch] = useState('');
  const [selectedId, setSelectedId] = useState<string>('');
  const [draft, setDraft] = useState<SummaryTemplateRecord | null>(null);
  const [showIconPicker, setShowIconPicker] = useState(false);
  const [expandedSections, setExpandedSections] = useState<Record<string, boolean>>({});
  const [draggingSectionId, setDraggingSectionId] = useState<string | null>(null);
  const [dragOverSectionId, setDragOverSectionId] = useState<string | null>(null);
  const [dragPointer, setDragPointer] = useState<{ x: number; y: number } | null>(null);
  const [newSectionFocusId, setNewSectionFocusId] = useState<string | null>(null);
  const [deleteSectionCandidate, setDeleteSectionCandidate] = useState<{
    id: string;
    title: string;
  } | null>(null);
  const [deleteTemplateCandidate, setDeleteTemplateCandidate] = useState<{
    id: string;
    title: string;
  } | null>(null);
  const [validationMessage, setValidationMessage] = useState<string | null>(null);
  const [pendingImport, setPendingImport] = useState<ImportPlan | null>(null);
  const importInputRef = useRef<HTMLInputElement | null>(null);
  const dialogRef = useRef<HTMLDialogElement | null>(null);
  const previousFocusRef = useRef<HTMLElement | null>(null);
  const sectionsListRef = useRef<HTMLDivElement | null>(null);
  const sectionTitleInputRefs = useRef<Record<string, HTMLInputElement | null>>({});

  const defaultOverrideMap = useMemo(() => {
    const map = new Map<string, SummaryCustomTemplate>();
    for (const t of settings.summaryCustomTemplates) {
      const tid = t.id.trim();
      if (tid.startsWith(DEFAULT_OVERRIDE_PREFIX)) {
        const baseId = tid.slice(DEFAULT_OVERRIDE_PREFIX.length);
        if (!baseId || map.has(baseId)) continue;
        map.set(baseId, t);
        continue;
      }
      if (DEFAULT_SUMMARY_TEMPLATES.some((d) => d.id === tid)) {
        map.set(tid, t);
      }
    }
    return map;
  }, [settings.summaryCustomTemplates]);

  const defaultTemplates = useMemo(
    () =>
      DEFAULT_SUMMARY_TEMPLATES.map((t) => {
        const override = defaultOverrideMap.get(t.id);
        if (!override) return t;
        return mergeBuiltinDefaultWithStoredOverride(t, override);
      }),
    [defaultOverrideMap]
  );

  const personalTemplates = useMemo(() => {
    const seenIds = new Set<string>();
    return settings.summaryCustomTemplates
      .filter(
        (t) => isStandalonePersonalStoredTemplate(t.id) || isUserEditedLegacyBuiltinTemplate(t)
      )
      .filter((t) => {
        const id = t.id.trim();
        if (seenIds.has(id)) return false;
        seenIds.add(id);
        return true;
      })
      .map((t) => asTemplateRecord(t, 'personal'))
      .sort((a, b) => a.name.localeCompare(b.name));
  }, [settings.summaryCustomTemplates]);
  const allTemplates = useMemo(
    () => [...defaultTemplates, ...personalTemplates],
    [defaultTemplates, personalTemplates]
  );
  const visibleTemplates = useMemo(() => {
    const query = templateSearch.trim().toLocaleLowerCase();
    return allTemplates.filter((template) => {
      if (template.category !== category) return false;
      if (!query) return true;
      return [template.name, template.description, template.intendedFor, ...template.facets]
        .join(' ')
        .toLocaleLowerCase()
        .includes(query);
    });
  }, [allTemplates, category, templateSearch]);

  const reorderSections = useCallback((fromId: string, toId: string) => {
    if (fromId === toId) return;
    setDraft((prev) => {
      if (!prev) return prev;
      const rows = [...prev.sections];
      const from = rows.findIndex((r) => r.id === fromId);
      const to = rows.findIndex((r) => r.id === toId);
      if (from < 0 || to < 0) return prev;
      const [moved] = rows.splice(from, 1);
      if (!moved) return prev;
      rows.splice(to, 0, moved);
      return { ...prev, sections: rows };
    });
  }, []);

  const stopDraggingSection = useCallback(() => {
    setDraggingSectionId(null);
    setDragOverSectionId(null);
    setDragPointer(null);
  }, []);

  useEffect(() => {
    if (!open) {
      createModeConsumedRef.current = false;
      return;
    }
    if (startCreate && !createModeConsumedRef.current) {
      createModeConsumedRef.current = true;
      const tpl = newTemplate();
      setCategory('personal');
      setSelectedId(tpl.id);
      setDraft(tpl);
      setExpandedSections({});
      return;
    }
    if (!selectedId) {
      const first = visibleTemplates[0];
      setSelectedId(first?.id ?? '');
      setDraft(first ? { ...first } : null);
      setExpandedSections({});
    }
  }, [open, startCreate, selectedId, visibleTemplates]);

  useEffect(() => {
    if (!open) return;
    if (startCreate && createModeConsumedRef.current && !draft) return;
    if (draft?.id === selectedId) return;
    const tpl = visibleTemplates.find((x) => x.id === selectedId) ?? visibleTemplates[0];
    if (!tpl) return;
    setSelectedId(tpl.id);
    setDraft((prev) => {
      if (prev && prev.id === tpl.id && prev.category === tpl.category) {
        return prev;
      }
      return { ...tpl };
    });
  }, [visibleTemplates, selectedId, open, draft, startCreate]);

  useEffect(() => {
    if (open) return;
    setPendingImport(null);
    setDeleteSectionCandidate(null);
    setDeleteTemplateCandidate(null);
    setShowIconPicker(false);
    stopDraggingSection();
  }, [open, stopDraggingSection]);

  useEffect(() => {
    if (!open) return;
    previousFocusRef.current =
      document.activeElement instanceof HTMLElement ? document.activeElement : null;
    const dialog = dialogRef.current;
    const focusableSelector =
      'button:not([disabled]), input:not([disabled]), textarea:not([disabled]), select:not([disabled]), [tabindex]:not([tabindex="-1"])';
    const focusFirst = window.requestAnimationFrame(() => {
      dialog?.querySelector<HTMLElement>(focusableSelector)?.focus();
    });
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key === 'Escape') {
        event.preventDefault();
        onClose();
        return;
      }
      if (event.key !== 'Tab' || !dialog) return;
      const focusable = [...dialog.querySelectorAll<HTMLElement>(focusableSelector)].filter(
        (element) => element.offsetParent !== null
      );
      const first = focusable[0];
      const last = focusable.at(-1);
      if (!first || !last) return;
      if (event.shiftKey && document.activeElement === first) {
        event.preventDefault();
        last.focus();
      } else if (!event.shiftKey && document.activeElement === last) {
        event.preventDefault();
        first.focus();
      }
    };
    document.addEventListener('keydown', onKeyDown);
    return () => {
      window.cancelAnimationFrame(focusFirst);
      document.removeEventListener('keydown', onKeyDown);
      const previous = previousFocusRef.current;
      const previousIsUseful =
        previous?.isConnected &&
        previous !== document.body &&
        previous !== document.documentElement;
      if (previousIsUseful) previous.focus({ preventScroll: true });
      else
        document
          .querySelector<HTMLElement>('[aria-label="Recap template"]')
          ?.focus({ preventScroll: true });
    };
  }, [open, onClose]);

  useEffect(() => {
    if (!newSectionFocusId) return;
    const t = window.setTimeout(() => {
      const input = sectionTitleInputRefs.current[newSectionFocusId];
      if (!input) return;
      input.focus();
      const end = input.value.length;
      input.setSelectionRange(end, end);
      setNewSectionFocusId(null);
    }, 0);
    return () => window.clearTimeout(t);
  }, [newSectionFocusId]);

  useEffect(() => {
    if (!draggingSectionId) return;
    const onMouseMove = (e: MouseEvent) => {
      setDragPointer({ x: e.clientX, y: e.clientY });
      const root = sectionsListRef.current;
      if (!root) return;
      const el = document.elementFromPoint(e.clientX, e.clientY);
      if (!(el instanceof Element)) return;
      const row = el.closest('[data-template-section-id]');
      if (!(row instanceof HTMLElement)) return;
      const targetId = row.dataset.templateSectionId;
      if (!targetId || targetId === draggingSectionId) return;
      reorderSections(draggingSectionId, targetId);
      setDragOverSectionId(targetId);
    };
    const onMouseUp = () => stopDraggingSection();
    window.addEventListener('mousemove', onMouseMove);
    window.addEventListener('mouseup', onMouseUp);
    return () => {
      window.removeEventListener('mousemove', onMouseMove);
      window.removeEventListener('mouseup', onMouseUp);
    };
  }, [draggingSectionId, reorderSections, stopDraggingSection]);

  if (!open) return null;
  const portalTarget = document.body;

  const selected =
    draft?.id === selectedId ? draft : (visibleTemplates.find((x) => x.id === selectedId) ?? null);
  const isPersonal = selected?.category === 'personal';
  const editing = draft;
  const persistedEditing = editing
    ? (personalTemplates.find((template) => template.id === editing.id) ?? null)
    : null;
  const isDirty = Boolean(
    editing?.category === 'personal' &&
      (!persistedEditing ||
        JSON.stringify(toStoredTemplate(editing)) !==
          JSON.stringify(toStoredTemplate(persistedEditing)))
  );
  const draggedSection =
    draggingSectionId && editing
      ? (editing.sections.find((s) => s.id === draggingSectionId) ?? null)
      : null;

  const updateDraft = (patch: Partial<SummaryTemplateRecord>) => {
    if (!draft) return;
    setDraft({ ...draft, ...patch });
  };

  const updateSection = (id: string, patch: Partial<SummaryTemplateRecord['sections'][number]>) => {
    if (!draft) return;
    setDraft({
      ...draft,
      sections: draft.sections.map((s) => (s.id === id ? { ...s, ...patch } : s)),
    });
  };

  const addSection = () => {
    if (!draft) return;
    const nextIdx = draft.sections.length + 1;
    const nextId = `${draft.id}-s${nextIdx}`;
    setDraft({
      ...draft,
      sections: [
        ...draft.sections,
        { id: nextId, title: `Section ${nextIdx}`, details: '', group: '' },
      ],
    });
    setNewSectionFocusId(nextId);
  };

  const startDraggingSection = (sectionId: string) => {
    setDraggingSectionId(sectionId);
    setDragOverSectionId(sectionId);
  };

  const deleteSection = (sectionId: string) => {
    if (!draft) return;
    const nextSections = draft.sections.filter((s) => s.id !== sectionId);
    if (nextSections.length === 0) {
      setValidationMessage('At least one section is required.');
      setDeleteSectionCandidate(null);
      return;
    }
    setDraft({ ...draft, sections: nextSections });
    setDeleteSectionCandidate(null);
  };

  const moveSection = (sectionId: string, dir: 'up' | 'down') => {
    if (!draft) return;
    const idx = draft.sections.findIndex((s) => s.id === sectionId);
    if (idx < 0) return;
    const nextIdx = dir === 'up' ? idx - 1 : idx + 1;
    if (nextIdx < 0 || nextIdx >= draft.sections.length) return;
    reorderSections(sectionId, draft.sections[nextIdx]?.id ?? sectionId);
  };

  const createTemplate = () => {
    if (isDirty) {
      setValidationMessage('Save or discard your current draft before creating another template.');
      return;
    }
    const tpl = newTemplate();
    setCategory('personal');
    setSelectedId(tpl.id);
    setDraft(tpl);
    setExpandedSections({});
    setValidationMessage(null);
  };

  const chooseTemplate = (template: SummaryTemplateRecord) => {
    if (isDirty && template.id !== editing?.id) {
      setValidationMessage('Save or discard your current draft before switching templates.');
      return;
    }
    setSelectedId(template.id);
    setDraft({ ...template });
    setExpandedSections({});
    setValidationMessage(null);
  };

  const saveDraft = async (): Promise<boolean> => {
    if (!editing || editing.category !== 'personal') return true;
    const next = { ...toStoredTemplate(editing), id: editing.id, createdBy: 'you' as const };
    const errors = validateTemplate(next);
    if (errors.length > 0) {
      setValidationMessage(errors[0] ?? 'Template is incomplete.');
      return false;
    }
    const duplicateName = settings.summaryCustomTemplates.some(
      (template) =>
        template.id !== editing.id &&
        isStandalonePersonalStoredTemplate(template.id) &&
        template.name.trim().toLocaleLowerCase() === editing.name.trim().toLocaleLowerCase()
    );
    if (duplicateName) {
      setValidationMessage('Template title must be unique across Personal templates.');
      return false;
    }
    const others = settings.summaryCustomTemplates.filter((template) => template.id !== editing.id);
    await save({ ...settings, summaryCustomTemplates: [...others, next] });
    setValidationMessage('Draft saved. It is now available on this device and in sync.');
    return true;
  };

  const discardDraft = () => {
    if (!editing || editing.category !== 'personal') return;
    if (persistedEditing) {
      setDraft({ ...persistedEditing });
      setValidationMessage('Unsaved changes discarded.');
      return;
    }
    const first = personalTemplates[0] ?? null;
    setSelectedId(first?.id ?? '');
    setDraft(first ? { ...first } : null);
    setValidationMessage('Unsaved template discarded.');
  };

  const exportPersonalTemplates = () => {
    const payload = {
      version: 1,
      exportedAt: new Date().toISOString(),
      templates: settings.summaryCustomTemplates
        .filter((t) => isStandalonePersonalStoredTemplate(t.id))
        .map((t) => toStoredTemplate(asTemplateRecord(t, 'personal'))),
    };
    const blob = new Blob([JSON.stringify(payload, null, 2)], { type: 'application/json' });
    const url = URL.createObjectURL(blob);
    const a = document.createElement('a');
    a.href = url;
    a.download = 'lumen-summary-templates.json';
    a.click();
    URL.revokeObjectURL(url);
  };

  const importPersonalTemplates = async (file: File) => {
    const maxBytes = 512 * 1024;
    if (file.size > maxBytes) {
      setValidationMessage('Import file is too large (max 512 KiB).');
      return;
    }
    const raw = await file.text();
    let parsed: unknown;
    try {
      parsed = JSON.parse(raw);
    } catch {
      setValidationMessage('Invalid JSON file.');
      return;
    }
    const obj = parsed as { templates?: SummaryCustomTemplate[] };
    if (!Array.isArray(obj.templates)) {
      setValidationMessage('Import file is missing `templates` array.');
      return;
    }
    const imported: SummaryCustomTemplate[] = [];
    const skipped: { name: string; reason: string }[] = [];
    for (const tpl of obj.templates) {
      const normalized = toStoredTemplate(
        asTemplateRecord(
          {
            id: tpl.id || crypto.randomUUID(),
            name: tpl.name ?? '',
            icon: tpl.icon ?? 'document-text',
            createdBy: tpl.createdBy === 'lumen' ? 'lumen' : 'you',
            sessionContext: tpl.sessionContext ?? '',
            sections: Array.isArray(tpl.sections)
              ? tpl.sections.map((s, idx) => ({
                  id: s.id || `${tpl.id || 'imported'}-s${idx + 1}`,
                  title: s.title ?? '',
                  details: s.details ?? '',
                  group: typeof s.group === 'string' ? s.group : '',
                }))
              : [],
            instructions: tpl.instructions ?? '',
          },
          'personal'
        )
      );
      const errs = validateTemplate(normalized);
      if (errs.length > 0) {
        skipped.push({
          name: normalized.name || 'Untitled template',
          reason: errs[0] ?? 'Invalid template',
        });
        continue;
      }
      imported.push({ ...normalized, id: normalized.id || crypto.randomUUID(), createdBy: 'you' });
    }
    if (imported.length === 0) {
      setValidationMessage('No valid templates found in import file.');
      return;
    }
    const toAdd: SummaryCustomTemplate[] = [];
    const toUpdate: SummaryCustomTemplate[] = [];
    for (const tpl of imported) {
      const existing = settings.summaryCustomTemplates.find(
        (x) =>
          isStandalonePersonalStoredTemplate(x.id) &&
          x.name.trim().toLowerCase() === tpl.name.trim().toLowerCase()
      );
      if (existing) toUpdate.push({ ...tpl, id: existing.id });
      else toAdd.push({ ...tpl, id: crypto.randomUUID() });
    }
    setPendingImport({ toAdd, toUpdate, skipped });
  };

  const confirmImportPlan = async () => {
    if (!pendingImport) return;
    const merged = [...settings.summaryCustomTemplates];
    for (const tpl of pendingImport.toUpdate) {
      const idx = merged.findIndex((x) => x.id === tpl.id);
      if (idx >= 0) merged[idx] = tpl;
    }
    merged.push(...pendingImport.toAdd);
    await save({ ...settings, summaryCustomTemplates: merged });
    setValidationMessage(
      `Imported ${pendingImport.toAdd.length + pendingImport.toUpdate.length} template(s): ` +
        `${pendingImport.toAdd.length} added, ${pendingImport.toUpdate.length} updated.`
    );
    setPendingImport(null);
  };

  const removeTemplate = async () => {
    if (!editing || editing.category !== 'personal') return;
    const nextCustoms = settings.summaryCustomTemplates.filter((t) => t.id !== editing.id);
    let nextTemplate = settings.summaryTemplate;
    if (nextTemplate === `custom:${editing.id}`) nextTemplate = 'smart_recap';
    await save({ ...settings, summaryCustomTemplates: nextCustoms, summaryTemplate: nextTemplate });
    setSelectedId('');
    setDraft(null);
  };

  const duplicateTemplate = async () => {
    if (!editing) return;
    const baseName = editing.name.trim() || 'Untitled template';
    const existingNames = new Set(
      settings.summaryCustomTemplates.map((t) => t.name.trim().toLowerCase()).filter(Boolean)
    );
    let copyName = `${baseName} Copy`;
    let n = 2;
    while (existingNames.has(copyName.toLowerCase())) {
      copyName = `${baseName} Copy ${n}`;
      n += 1;
    }
    const newId = crypto.randomUUID();
    const copy: SummaryCustomTemplate = {
      ...toStoredTemplate(editing),
      id: newId,
      name: copyName,
      createdBy: 'you',
      sections: editing.sections.map((s, i) => ({
        id: `${newId}-s${i + 1}`,
        title: s.title,
        details: s.details,
        group: s.group ?? '',
      })),
    };
    const next = [...settings.summaryCustomTemplates, copy];
    await save({ ...settings, summaryCustomTemplates: next });
    setCategory('personal');
    setSelectedId(newId);
    setDraft(asTemplateRecord(copy, 'personal'));
    setValidationMessage(null);
  };

  const applySelected = async () => {
    if (!selected) return;
    if (selected.category === 'personal') {
      const source = editing?.id === selected.id ? editing : selected;
      const validated = toStoredTemplate(source);
      const errs = validateTemplate(validated);
      const duplicateName = settings.summaryCustomTemplates.some(
        (t) =>
          t.id !== selected.id &&
          isStandalonePersonalStoredTemplate(t.id) &&
          t.name.trim().toLowerCase() === source.name.trim().toLowerCase()
      );
      if (duplicateName) {
        setValidationMessage('Template title must be unique across Personal templates.');
        return;
      }
      if (errs.length > 0) {
        setValidationMessage(errs[0] ?? 'Template is incomplete.');
        return;
      }
      if (!(await saveDraft())) return;
      onApplyTemplate(`custom:${selected.id}`);
      onClose();
      return;
    }
    // Keep default template ids selected (e.g. "meeting") so UI label stays default.
    // Edited default content is persisted under the bare built-in id and synced per user.
    onApplyTemplate(selected.id);
    onClose();
  };

  return createPortal(
    <dialog
      ref={dialogRef}
      open
      aria-modal="true"
      className="fixed inset-0 z-[2147483000] flex items-center justify-center border-0 bg-transparent p-3 sm:p-5"
      style={{ background: 'var(--lumen-modal-scrim, rgb(0 0 0 / 0.5))' }}
      aria-label="Summary template manager"
      onMouseDown={(e) => {
        if (e.target === e.currentTarget) onClose();
      }}
    >
      <div
        className="glass-strong relative z-[2147483001] overflow-hidden rounded-2xl shadow-2xl"
        style={{
          width: '1100px',
          maxWidth: 'calc(100vw - 1.5rem)',
          height: '860px',
          maxHeight: 'calc(100vh - 1.5rem)',
          color: 'var(--lumen-text-primary)',
        }}
        onMouseDown={(e) => e.stopPropagation()}
      >
        <div className="flex h-full">
          <aside
            className="w-56 shrink-0 border-r p-4"
            style={{ borderColor: 'var(--lumen-glass-border)' }}
          >
            <p
              className="mb-3 text-xs uppercase tracking-wider"
              style={{ color: 'var(--lumen-text-tertiary)' }}
            >
              Templates
            </p>
            <div className="space-y-1">
              {(['default', 'personal'] as const).map((c) => (
                <button
                  key={c}
                  type="button"
                  onClick={() => {
                    if (isDirty && c !== category) {
                      setValidationMessage(
                        'Save or discard your current draft before switching libraries.'
                      );
                      return;
                    }
                    setCategory(c);
                    setSelectedId('');
                    setDraft(null);
                  }}
                  className={`min-h-11 w-full rounded-lg px-3 py-2 text-left text-sm ${
                    category === c ? '' : 'lumen-interactive-hover'
                  }`}
                  style={{
                    color: 'var(--lumen-text-secondary)',
                    backgroundColor: category === c ? 'var(--lumen-hover-surface)' : undefined,
                  }}
                >
                  {c === 'default' ? 'Lumen library' : 'Personal'}
                </button>
              ))}
            </div>
            <button
              type="button"
              onClick={createTemplate}
              className="mt-4 min-h-11 w-full rounded-lg border px-3 py-2 text-sm lumen-interactive-hover"
              style={{
                borderColor: 'var(--lumen-glass-border)',
                color: 'var(--lumen-text-secondary)',
              }}
            >
              Create template
            </button>
            <button
              type="button"
              onClick={exportPersonalTemplates}
              className="mt-2 min-h-11 w-full rounded-lg border px-3 py-2 text-sm lumen-interactive-hover"
              style={{
                borderColor: 'var(--lumen-glass-border)',
                color: 'var(--lumen-text-secondary)',
              }}
            >
              Export personal
            </button>
            <button
              type="button"
              onClick={() => importInputRef.current?.click()}
              className="mt-2 min-h-11 w-full rounded-lg border px-3 py-2 text-sm lumen-interactive-hover"
              style={{
                borderColor: 'var(--lumen-glass-border)',
                color: 'var(--lumen-text-secondary)',
              }}
            >
              Import personal
            </button>
            <input
              ref={importInputRef}
              type="file"
              accept="application/json"
              className="hidden"
              onChange={(e) => {
                const f = e.currentTarget.files?.[0];
                if (!f) return;
                void importPersonalTemplates(f);
                e.currentTarget.value = '';
              }}
            />
            {pendingImport && (
              <div className="mt-2 rounded-lg border px-2.5 py-2 text-xs">
                <p style={{ color: 'var(--lumen-text-secondary)' }}>
                  Import preview: {pendingImport.toAdd.length} add, {pendingImport.toUpdate.length}{' '}
                  update, {pendingImport.skipped.length} skipped
                </p>
                {pendingImport.skipped.slice(0, 3).map((s, i) => (
                  <p key={`${s.name}-${i}`} style={{ color: 'var(--lumen-text-muted)' }}>
                    - {s.name}: {s.reason}
                  </p>
                ))}
                <div className="mt-2 flex items-center gap-2">
                  <button
                    type="button"
                    onClick={() => void confirmImportPlan()}
                    className="min-h-11 rounded border px-3 lumen-interactive-hover"
                    style={{
                      borderColor: 'var(--lumen-glass-border)',
                      color: 'var(--lumen-text-secondary)',
                    }}
                  >
                    Confirm import
                  </button>
                  <button
                    type="button"
                    onClick={() => setPendingImport(null)}
                    className="min-h-11 rounded border px-3 lumen-interactive-hover"
                    style={{
                      borderColor: 'var(--lumen-glass-border)',
                      color: 'var(--lumen-text-muted)',
                    }}
                  >
                    Cancel
                  </button>
                </div>
              </div>
            )}
          </aside>

          <section className="flex min-w-0 flex-1">
            <div
              className="w-72 shrink-0 border-r p-4"
              style={{ borderColor: 'var(--lumen-glass-border)' }}
            >
              <p className="mb-2 text-xs" style={{ color: 'var(--lumen-text-muted)' }}>
                {category === 'default' ? 'Purpose-led templates' : 'Your templates'}
              </p>
              <input
                type="search"
                className="glass-input mb-3 min-h-11 w-full rounded-xl px-3 text-sm"
                placeholder="Search purpose or outcome…"
                value={templateSearch}
                onChange={(event) => setTemplateSearch(event.target.value)}
                aria-label="Search templates"
              />
              <div className="space-y-1 overflow-y-auto">
                {visibleTemplates.map((t) => (
                  <button
                    key={t.id}
                    type="button"
                    onClick={() => chooseTemplate(t)}
                    className={`flex min-h-14 w-full items-center gap-2.5 rounded-xl px-2.5 py-2 text-left ${
                      selectedId === t.id ? '' : 'lumen-interactive-hover'
                    }`}
                    style={
                      selectedId === t.id
                        ? { backgroundColor: 'var(--lumen-hover-surface)' }
                        : undefined
                    }
                  >
                    <span
                      className="flex h-8 w-8 shrink-0 items-center justify-center rounded-lg text-xs font-semibold"
                      style={{
                        background: 'color-mix(in srgb, var(--lumen-accent-from) 13%, transparent)',
                        color: 'var(--lumen-accent-from)',
                      }}
                      aria-hidden="true"
                    >
                      {t.name.slice(0, 1).toLocaleUpperCase()}
                    </span>
                    <span className="min-w-0 flex-1">
                      <span
                        className="block truncate text-sm font-medium"
                        style={{ color: 'var(--lumen-text-secondary)' }}
                      >
                        {t.name}
                      </span>
                      <span
                        className="mt-0.5 block truncate text-[11px]"
                        style={{ color: 'var(--lumen-text-muted)' }}
                      >
                        {t.description}
                      </span>
                    </span>
                  </button>
                ))}
              </div>
            </div>

            <div className="min-w-0 flex-1 overflow-y-auto p-5">
              {!selected ? (
                <p style={{ color: 'var(--lumen-text-muted)' }}>Select a template.</p>
              ) : (
                <div className="space-y-4">
                  <div className="flex items-center justify-between">
                    <h3
                      className="text-lg font-semibold"
                      style={{ color: 'var(--lumen-text-primary)' }}
                    >
                      {selected.name}
                    </h3>
                    <div className="flex items-center gap-2">
                      {editing && (
                        <>
                          <button
                            type="button"
                            onClick={() => void duplicateTemplate()}
                            className="min-h-11 rounded-lg px-3 text-xs lumen-interactive-hover"
                            style={{ color: 'var(--lumen-text-secondary)' }}
                          >
                            Duplicate
                          </button>
                          {isPersonal && (
                            <>
                              <button
                                type="button"
                                onClick={discardDraft}
                                disabled={!isDirty}
                                className="min-h-11 rounded-lg px-3 text-xs lumen-interactive-hover disabled:opacity-40"
                                style={{ color: 'var(--lumen-text-secondary)' }}
                              >
                                Discard draft
                              </button>
                              <button
                                type="button"
                                onClick={() => void saveDraft()}
                                disabled={!isDirty}
                                className="min-h-11 rounded-lg px-3 text-xs font-medium disabled:opacity-40"
                                style={{
                                  color: 'var(--lumen-status-info-text)',
                                  backgroundColor: 'var(--lumen-status-info-bg)',
                                  border: '1px solid var(--lumen-status-info-border)',
                                }}
                              >
                                Save draft
                              </button>
                              <button
                                type="button"
                                onClick={() =>
                                  setDeleteTemplateCandidate({
                                    id: editing.id,
                                    title: editing.name.trim() || 'Untitled template',
                                  })
                                }
                                disabled={!persistedEditing}
                                className="lumen-btn-danger min-h-11 rounded-lg px-3 text-xs font-medium disabled:opacity-40"
                              >
                                Delete
                              </button>
                            </>
                          )}
                        </>
                      )}
                      <button
                        type="button"
                        onClick={applySelected}
                        className="min-h-11 rounded-lg px-3 text-xs font-medium"
                        style={{
                          color: 'var(--lumen-status-info-text)',
                          backgroundColor: 'var(--lumen-status-info-bg)',
                          border: '1px solid var(--lumen-status-info-border)',
                        }}
                      >
                        Apply template
                      </button>
                      <button
                        type="button"
                        onClick={onClose}
                        className="lumen-interactive-hover min-h-11 rounded-lg px-3 text-xs"
                        style={{ color: 'var(--lumen-text-secondary)' }}
                      >
                        Close
                      </button>
                    </div>
                  </div>

                  {editing && isPersonal ? (
                    <>
                      <label
                        className="block text-xs"
                        style={{ color: 'var(--lumen-text-secondary)' }}
                      >
                        Template title
                        <input
                          className="glass-input mt-1 w-full rounded-lg px-3 py-2 text-sm"
                          value={editing.name}
                          onChange={(e) => {
                            setValidationMessage(null);
                            updateDraft({ name: e.target.value });
                          }}
                        />
                      </label>

                      <p className="text-xs" style={{ color: 'var(--lumen-text-muted)' }}>
                        Created by:{' '}
                        <span style={{ color: 'var(--lumen-text-secondary)' }}>
                          {editing.category === 'default' ? APP_NAME : 'You'}
                        </span>
                      </p>

                      <div
                        className="rounded-xl border p-3"
                        style={{
                          borderColor: isDirty
                            ? 'var(--lumen-status-warn-border)'
                            : 'var(--lumen-glass-border)',
                          background: isDirty
                            ? 'var(--lumen-status-warn-bg)'
                            : 'var(--lumen-glass-fill)',
                        }}
                      >
                        <div className="flex items-center justify-between gap-3">
                          <p
                            className="text-xs font-semibold"
                            style={{ color: 'var(--lumen-text-primary)' }}
                          >
                            Live output preview
                          </p>
                          <span
                            className="text-[10px] font-medium uppercase tracking-[0.08em]"
                            style={{
                              color: isDirty
                                ? 'var(--lumen-status-warn-text)'
                                : 'var(--lumen-text-muted)',
                            }}
                          >
                            {isDirty
                              ? persistedEditing
                                ? 'Unsaved changes'
                                : 'New draft'
                              : 'Matches saved version'}
                          </span>
                        </div>
                        <p
                          className="mt-2 text-sm font-semibold"
                          style={{ color: 'var(--lumen-text-primary)' }}
                        >
                          {editing.name.trim() || 'Untitled meeting recap'}
                        </p>
                        <div className="mt-2 space-y-2">
                          {editing.sections.map((section) => (
                            <div key={`preview-${section.id}`}>
                              <p
                                className="text-xs font-medium"
                                style={{ color: 'var(--lumen-text-secondary)' }}
                              >
                                {section.title.trim() || 'Untitled section'}
                              </p>
                              <p
                                className="text-[11px] leading-5"
                                style={{ color: 'var(--lumen-text-muted)' }}
                              >
                                {section.details.trim() ||
                                  'Evidence-grounded meeting content will appear here.'}
                              </p>
                            </div>
                          ))}
                        </div>
                      </div>

                      <div>
                        <p
                          className="mb-1 text-xs"
                          style={{ color: 'var(--lumen-text-secondary)' }}
                        >
                          Template icon
                        </p>
                        <button
                          type="button"
                          onClick={() => setShowIconPicker((x) => !x)}
                          className="min-h-11 rounded-lg border px-3 py-2 text-sm lumen-interactive-hover"
                          style={{
                            borderColor: 'var(--lumen-glass-border)',
                            color: 'var(--lumen-text-secondary)',
                          }}
                        >
                          Choose icon
                        </button>
                        {showIconPicker && (
                          <div className="mt-2 grid grid-cols-10 gap-1 rounded-lg border p-2">
                            {TEMPLATE_ICON_OPTIONS.map((ic) => (
                              <button
                                key={ic.id}
                                type="button"
                                title={ic.label}
                                onClick={() => {
                                  updateDraft({ icon: ic.id });
                                  setShowIconPicker(false);
                                }}
                                className="min-h-11 min-w-11 rounded p-1.5 lumen-interactive-hover"
                                aria-label={ic.label}
                              >
                                <span aria-hidden="true">{ic.label.slice(0, 1)}</span>
                              </button>
                            ))}
                          </div>
                        )}
                      </div>

                      <label
                        className="block text-xs"
                        style={{ color: 'var(--lumen-text-secondary)' }}
                      >
                        Session context
                        <textarea
                          className="glass-input mt-1 min-h-[72px] w-full rounded-lg px-3 py-2 text-sm"
                          value={editing.sessionContext}
                          onChange={(e) => {
                            setValidationMessage(null);
                            updateDraft({ sessionContext: e.target.value });
                          }}
                        />
                      </label>

                      <label
                        className="block text-xs"
                        style={{ color: 'var(--lumen-text-secondary)' }}
                      >
                        Additional generation guidance
                        <textarea
                          className="glass-input mt-1 min-h-[88px] w-full rounded-lg px-3 py-2 text-sm"
                          value={customAuthorGuidance(editing.instructions)}
                          placeholder="Describe the audience, tone, evidence rules, and what this recap must prioritize."
                          onChange={(e) => {
                            setValidationMessage(null);
                            updateDraft({ instructions: e.target.value });
                          }}
                        />
                      </label>

                      <div>
                        <div className="mb-2 flex items-center justify-between">
                          <div>
                            <p className="text-xs" style={{ color: 'var(--lumen-text-secondary)' }}>
                              Sections
                            </p>
                            <p className="text-[10px]" style={{ color: 'var(--lumen-text-muted)' }}>
                              Drag by ⋮⋮ to reorder, or use ↑/↓ controls.
                            </p>
                          </div>
                          <button
                            type="button"
                            onClick={addSection}
                            className="min-h-11 rounded-lg border px-3 text-xs lumen-interactive-hover"
                            style={{
                              borderColor: 'var(--lumen-glass-border)',
                              color: 'var(--lumen-text-secondary)',
                            }}
                          >
                            + Add section
                          </button>
                        </div>
                        <div
                          className={`space-y-2 ${draggingSectionId ? 'select-none' : ''}`}
                          ref={sectionsListRef}
                        >
                          {editing.sections.map((s) => {
                            const openSection = expandedSections[s.id] === true;
                            const idx = editing.sections.findIndex((x) => x.id === s.id);
                            const canMoveUp = idx > 0;
                            const canMoveDown = idx >= 0 && idx < editing.sections.length - 1;
                            return (
                              <div
                                key={s.id}
                                data-template-section-id={s.id}
                                className="rounded-lg border p-2 transition-colors"
                                style={{
                                  borderColor: 'var(--lumen-glass-border)',
                                  backgroundColor:
                                    dragOverSectionId === s.id
                                      ? 'var(--lumen-hover-surface)'
                                      : undefined,
                                }}
                              >
                                <div className="flex flex-col gap-1.5">
                                  <div className="flex items-center gap-2">
                                    <button
                                      type="button"
                                      onMouseDown={(e) => {
                                        startDraggingSection(s.id);
                                        e.preventDefault();
                                      }}
                                      className={`min-h-11 min-w-11 cursor-grab rounded border px-1.5 text-[11px] font-semibold ${
                                        draggingSectionId === s.id ? '' : 'lumen-interactive-hover'
                                      }`}
                                      style={{
                                        borderColor:
                                          draggingSectionId === s.id
                                            ? 'var(--lumen-status-info-border)'
                                            : 'var(--lumen-glass-border)',
                                        backgroundColor:
                                          draggingSectionId === s.id
                                            ? 'var(--lumen-status-info-bg)'
                                            : undefined,
                                        color:
                                          draggingSectionId === s.id
                                            ? 'var(--lumen-status-info-text)'
                                            : 'var(--lumen-text-secondary)',
                                      }}
                                      aria-label="Drag to reorder section"
                                      title="Drag to reorder section"
                                    >
                                      ⋮⋮
                                    </button>
                                    <button
                                      type="button"
                                      className="min-h-11 min-w-11 rounded p-1 text-xs leading-none lumen-interactive-hover disabled:opacity-35 disabled:hover:bg-transparent"
                                      style={{ color: 'var(--lumen-text-secondary)' }}
                                      onClick={() => moveSection(s.id, 'up')}
                                      aria-label="Move section up"
                                      title="Move up"
                                      disabled={!canMoveUp}
                                    >
                                      ↑
                                    </button>
                                    <button
                                      type="button"
                                      className="min-h-11 min-w-11 rounded p-1 text-xs leading-none lumen-interactive-hover disabled:opacity-35 disabled:hover:bg-transparent"
                                      style={{ color: 'var(--lumen-text-secondary)' }}
                                      onClick={() => moveSection(s.id, 'down')}
                                      aria-label="Move section down"
                                      title="Move down"
                                      disabled={!canMoveDown}
                                    >
                                      ↓
                                    </button>
                                    <input
                                      ref={(el) => {
                                        sectionTitleInputRefs.current[s.id] = el;
                                      }}
                                      className="glass-input min-w-0 flex-1 rounded px-2 py-1.5 text-sm"
                                      value={s.title}
                                      onChange={(e) => {
                                        setValidationMessage(null);
                                        updateSection(s.id, { title: e.target.value });
                                      }}
                                    />
                                    <button
                                      type="button"
                                      className="min-h-11 rounded px-3 text-xs lumen-interactive-hover"
                                      style={{ color: 'var(--lumen-text-secondary)' }}
                                      onClick={() =>
                                        setExpandedSections((prev) => ({
                                          ...prev,
                                          [s.id]: !openSection,
                                        }))
                                      }
                                    >
                                      {openSection ? 'Collapse' : 'Expand'}
                                    </button>
                                    <button
                                      type="button"
                                      className="lumen-interactive-hover min-h-11 rounded px-3 text-xs"
                                      style={{ color: 'var(--lumen-error)' }}
                                      aria-label="Delete section"
                                      title="Delete section"
                                      onClick={() =>
                                        setDeleteSectionCandidate({
                                          id: s.id,
                                          title: s.title.trim() || 'Untitled section',
                                        })
                                      }
                                    >
                                      Delete
                                    </button>
                                  </div>
                                </div>
                                {openSection && (
                                  <textarea
                                    className="glass-input mt-2 min-h-[64px] w-full rounded px-2 py-1.5 text-sm"
                                    value={s.details}
                                    onChange={(e) => {
                                      setValidationMessage(null);
                                      updateSection(s.id, { details: e.target.value });
                                    }}
                                    placeholder="Section details (optional)"
                                  />
                                )}
                              </div>
                            );
                          })}
                        </div>
                      </div>
                    </>
                  ) : (
                    <div className="space-y-3">
                      <p className="text-sm" style={{ color: 'var(--lumen-text-muted)' }}>
                        Curated by{' '}
                        <span style={{ color: 'var(--lumen-text-secondary)' }}>{APP_NAME}</span> ·
                        version {selected.version}
                      </p>
                      <div
                        className="rounded-2xl p-4"
                        style={{
                          background: 'var(--lumen-status-info-bg)',
                          border: '1px solid var(--lumen-status-info-border)',
                        }}
                      >
                        <p
                          className="text-sm font-medium"
                          style={{ color: 'var(--lumen-text-primary)' }}
                        >
                          {selected.description}
                        </p>
                        <p
                          className="mt-2 text-xs leading-5"
                          style={{ color: 'var(--lumen-text-secondary)' }}
                        >
                          {selected.intendedFor}
                        </p>
                      </div>
                      <div className="grid gap-3 sm:grid-cols-2">
                        <div
                          className="rounded-xl border p-3"
                          style={{ borderColor: 'var(--lumen-glass-border)' }}
                        >
                          <p
                            className="text-xs font-semibold"
                            style={{ color: 'var(--lumen-text-primary)' }}
                          >
                            Guardrails
                          </p>
                          <ul
                            className="mt-2 space-y-1 text-xs leading-5"
                            style={{ color: 'var(--lumen-text-secondary)' }}
                          >
                            {selected.guardrails.map((guardrail) => (
                              <li key={guardrail}>• {guardrail}</li>
                            ))}
                          </ul>
                        </div>
                        <div
                          className="rounded-xl border p-3"
                          style={{ borderColor: 'var(--lumen-glass-border)' }}
                        >
                          <p
                            className="text-xs font-semibold"
                            style={{ color: 'var(--lumen-text-primary)' }}
                          >
                            Not designed for
                          </p>
                          <ul
                            className="mt-2 space-y-1 text-xs leading-5"
                            style={{ color: 'var(--lumen-text-secondary)' }}
                          >
                            {selected.unsuitableFor.map((use) => (
                              <li key={use}>• {use}</li>
                            ))}
                          </ul>
                        </div>
                      </div>
                      <div className="grid gap-3 sm:grid-cols-2">
                        <div
                          className="rounded-xl border p-3"
                          style={{ borderColor: 'var(--lumen-glass-border)' }}
                        >
                          <p
                            className="text-xs font-semibold"
                            style={{ color: 'var(--lumen-text-primary)' }}
                          >
                            Reader & voice
                          </p>
                          <p
                            className="mt-2 text-xs leading-5"
                            style={{ color: 'var(--lumen-text-secondary)' }}
                          >
                            {selected.audience}. {selected.voice}.
                          </p>
                        </div>
                        <div
                          className="rounded-xl border p-3"
                          style={{ borderColor: 'var(--lumen-glass-border)' }}
                        >
                          <p
                            className="text-xs font-semibold"
                            style={{ color: 'var(--lumen-text-primary)' }}
                          >
                            Language policy
                          </p>
                          <p
                            className="mt-2 text-xs leading-5"
                            style={{ color: 'var(--lumen-text-secondary)' }}
                          >
                            {selected.languagePolicy}
                          </p>
                        </div>
                      </div>
                      <p
                        className="text-xs font-semibold uppercase tracking-[0.08em]"
                        style={{ color: 'var(--lumen-text-muted)' }}
                      >
                        Output structure
                      </p>
                      <div className="space-y-1">
                        {selected.sections.map((s, idx) => (
                          <div key={s.id} className="rounded border px-3 py-2 text-sm">
                            <p style={{ color: 'var(--lumen-text-primary)' }}>
                              {idx + 1}. {s.title}
                            </p>
                            {s.details ? (
                              <p
                                className="mt-1 text-xs"
                                style={{ color: 'var(--lumen-text-muted)' }}
                              >
                                {s.details}
                              </p>
                            ) : null}
                            <p
                              className="mt-1 text-[10px]"
                              style={{ color: 'var(--lumen-text-muted)' }}
                            >
                              Required block · up to{' '}
                              {selected.sectionContracts[idx]?.maxWords ?? 220} words · factual
                              claims need evidence · empty when unsupported
                            </p>
                          </div>
                        ))}
                      </div>
                      <details
                        className="rounded-xl border p-3"
                        style={{ borderColor: 'var(--lumen-glass-border)' }}
                      >
                        <summary
                          className="min-h-11 cursor-pointer py-3 text-xs font-semibold"
                          style={{ color: 'var(--lumen-text-primary)' }}
                        >
                          Example output preview
                        </summary>
                        <pre
                          className="mt-2 overflow-x-auto whitespace-pre-wrap rounded-lg p-3 text-xs leading-5"
                          style={{
                            background: 'var(--lumen-input-fill)',
                            color: 'var(--lumen-text-secondary)',
                          }}
                        >
                          {selected.examplePreview}
                        </pre>
                      </details>
                    </div>
                  )}

                  {validationMessage && (
                    <p className="text-xs" style={{ color: 'var(--lumen-status-live-text)' }}>
                      {validationMessage}
                    </p>
                  )}
                </div>
              )}
            </div>
          </section>
        </div>
        {deleteSectionCandidate && (
          <div
            className="absolute inset-0 z-20 flex items-center justify-center p-4"
            style={{ background: 'var(--lumen-modal-scrim)' }}
          >
            <div className="lumen-modal-panel max-w-sm space-y-3 rounded-xl">
              <h3>Delete section?</h3>
              <p className="text-xs leading-snug">
                This will remove “{deleteSectionCandidate.title}” from the template.
              </p>
              <div className="flex justify-end gap-2 pt-1">
                <button
                  type="button"
                  className="lumen-interactive-hover min-h-11 rounded-lg border px-3 text-xs"
                  style={{
                    borderColor: 'var(--lumen-glass-border)',
                    color: 'var(--lumen-text-secondary)',
                  }}
                  onClick={() => setDeleteSectionCandidate(null)}
                >
                  Cancel
                </button>
                <button
                  type="button"
                  className="lumen-btn-danger min-h-11 rounded-lg px-3 text-xs font-medium"
                  onClick={() => deleteSection(deleteSectionCandidate.id)}
                >
                  Delete
                </button>
              </div>
            </div>
          </div>
        )}
        {deleteTemplateCandidate && (
          <div
            className="absolute inset-0 z-20 flex items-center justify-center p-4"
            style={{ background: 'var(--lumen-modal-scrim)' }}
          >
            <div className="lumen-modal-panel max-w-sm space-y-3 rounded-xl">
              <h3>Delete template?</h3>
              <p className="text-xs leading-snug">
                This will delete “{deleteTemplateCandidate.title}” from Personal templates.
              </p>
              <div className="flex justify-end gap-2 pt-1">
                <button
                  type="button"
                  className="lumen-interactive-hover min-h-11 rounded-lg border px-3 text-xs"
                  style={{
                    borderColor: 'var(--lumen-glass-border)',
                    color: 'var(--lumen-text-secondary)',
                  }}
                  onClick={() => setDeleteTemplateCandidate(null)}
                >
                  Cancel
                </button>
                <button
                  type="button"
                  className="lumen-btn-danger min-h-11 rounded-lg px-3 text-xs font-medium"
                  onClick={async () => {
                    await removeTemplate();
                    setDeleteTemplateCandidate(null);
                  }}
                >
                  Delete
                </button>
              </div>
            </div>
          </div>
        )}
      </div>
      {draggedSection && dragPointer && (
        <div
          className="glass-strong pointer-events-none fixed z-[2147483002] w-[340px] rounded-lg px-3 py-2 shadow-2xl"
          style={{
            left: dragPointer.x + 14,
            top: dragPointer.y + 14,
            color: 'var(--lumen-text-primary)',
          }}
        >
          <p className="text-[10px] uppercase tracking-[0.08em] opacity-70">Moving section</p>
          <p className="mt-1 text-sm font-medium">{draggedSection.title || 'Untitled section'}</p>
          {draggedSection.details ? (
            <p className="mt-1 line-clamp-2 text-xs opacity-80">{draggedSection.details}</p>
          ) : null}
        </div>
      )}
    </dialog>,
    portalTarget
  );
}

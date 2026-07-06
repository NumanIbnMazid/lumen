/**
 * Automations surface (LUM-0034 phase C scaffold). The "set it and it happens"
 * home for summary templates, capture/auto-record rules, and integration
 * destinations (design: desktop-ia-design.md §4). Phase C ships the surface +
 * a designed empty state; the tabs (Templates / Rules / Integrations) fill in
 * phases D–F and their own tickets (LUM-0035, LUM-0045).
 */
export function AutomationsPage() {
  return (
    <div className="mx-auto flex min-h-full w-full max-w-3xl flex-col px-6 py-8">
      <header className="mb-6">
        <h1 className="text-xl font-semibold" style={{ color: 'var(--lumen-text-primary)' }}>
          Automations
        </h1>
        <p className="mt-1 text-sm" style={{ color: 'var(--lumen-text-secondary)' }}>
          Templates, capture rules, and integrations — set them once and let Lumen do the rest.
        </p>
      </header>

      <div
        className="flex flex-1 flex-col items-center justify-center rounded-2xl border border-dashed px-6 py-16 text-center"
        style={{ borderColor: 'var(--lumen-glass-border)', color: 'var(--lumen-text-muted)' }}
      >
        <p className="text-sm font-medium" style={{ color: 'var(--lumen-text-secondary)' }}>
          Nothing automated yet
        </p>
        <p className="mt-1 max-w-sm text-xs leading-relaxed">
          Summary templates, auto-capture rules, and integration destinations will live here. Coming
          as the redesign rolls out.
        </p>
      </div>
    </div>
  );
}

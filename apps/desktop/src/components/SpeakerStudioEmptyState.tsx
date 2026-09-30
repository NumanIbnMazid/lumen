/**
 * Speaker Studio first-run empty state (LUM-0034 phase E; design principle
 * "empty states are features", desktop-ia-design.md §Cross-cutting).
 *
 * Shown only when the voice library is genuinely empty — no profiles have
 * been enrolled yet — not when a search simply matched nothing. Explains how
 * the acoustic engine builds the library (LUM-0055: voices are learned from
 * recordings and confirmed by naming) so a new user understands the surface
 * is waiting on data, not broken.
 *
 * Pure presentational — no hooks, no Tauri — so it renders in tests.
 */

function Step({ index, title, body }: { index: number; title: string; body: string }) {
  return (
    <li className="flex items-start gap-3">
      <span
        aria-hidden="true"
        className="mt-0.5 flex h-6 w-6 shrink-0 items-center justify-center rounded-full text-xs font-semibold"
        style={{
          color: 'var(--lumen-text-primary)',
          backgroundColor: 'var(--lumen-input-fill)',
          border: '1px solid var(--lumen-glass-border)',
        }}
      >
        {index}
      </span>
      <div className="min-w-0">
        <p className="text-sm font-medium" style={{ color: 'var(--lumen-text-primary)' }}>
          {title}
        </p>
        <p className="mt-0.5 text-xs" style={{ color: 'var(--lumen-text-secondary)' }}>
          {body}
        </p>
      </div>
    </li>
  );
}

export function SpeakerStudioEmptyState({ onGoToLive }: { onGoToLive?: () => void }) {
  return (
    <div className="glass rounded-2xl p-6" aria-label="Speaker Studio is empty">
      <h2 className="text-base font-semibold" style={{ color: 'var(--lumen-text-primary)' }}>
        No voices yet
      </h2>
      <p className="mt-1 max-w-prose text-sm" style={{ color: 'var(--lumen-text-secondary)' }}>
        Speaker Studio remembers who speaks across your meetings. It fills up as you record — no
        setup required.
      </p>

      <ol className="mt-5 space-y-4">
        <Step
          index={1}
          title="Record a meeting"
          body="Lumen listens for distinct voices and gives each one an on-device acoustic fingerprint."
        />
        <Step
          index={2}
          title="Name a speaker"
          body="In a meeting’s transcript, click an unnamed “Speaker N” and give them a name. That confirms the voice and saves it here."
        />
        <Step
          index={3}
          title="Lumen recognises them next time"
          body="Once named, the same voice is matched automatically in future meetings — and every correction you make trains it further."
        />
      </ol>

      {onGoToLive && (
        <button
          type="button"
          onClick={onGoToLive}
          className="mt-6 rounded-lg border px-3 py-2 text-xs font-medium transition-[opacity] hover:opacity-90 active:opacity-80"
          style={{
            color: 'var(--lumen-accent-from)',
            borderColor: 'color-mix(in srgb, var(--lumen-accent-from) 38%, transparent)',
            background: 'color-mix(in srgb, var(--lumen-accent-from) 18%, transparent)',
          }}
        >
          Go to Live meeting
        </button>
      )}
    </div>
  );
}

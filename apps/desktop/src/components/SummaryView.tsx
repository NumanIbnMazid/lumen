import type { SummaryRow } from '../hooks/useMeetingFlow.js';

function formatTime(secs: number): string {
  const m = Math.floor(secs / 60);
  const s = Math.floor(secs % 60);
  return `${m}:${s.toString().padStart(2, '0')}`;
}

interface Props {
  summary: SummaryRow;
  onReset: () => void;
}

export function SummaryView({ summary, onReset }: Props) {
  return (
    <div className="flex w-full max-w-2xl flex-col gap-6 rounded-xl bg-neutral-800 p-6 shadow-xl">
      <div className="flex items-start justify-between gap-4">
        <div>
          <h2 className="text-xl font-bold text-white">{summary.title}</h2>
          <p className="text-xs text-white/40">
            {summary.template} · via {summary.provider}
          </p>
        </div>
        <button
          type="button"
          onClick={onReset}
          className="shrink-0 rounded bg-neutral-700 px-3 py-1 text-xs text-white/60 hover:text-white"
        >
          New Meeting
        </button>
      </div>

      {summary.sections.map((sec) => (
        <section key={sec.title}>
          <h3 className="mb-1 text-sm font-semibold uppercase tracking-widest text-indigo-400">
            {sec.title}
          </h3>
          <p className="text-sm leading-relaxed text-white/80">{sec.content}</p>
        </section>
      ))}

      {summary.actionItems.length > 0 && (
        <section>
          <h3 className="mb-2 text-sm font-semibold uppercase tracking-widest text-indigo-400">
            Action Items
          </h3>
          <ul className="flex flex-col gap-1">
            {summary.actionItems.map((item) => (
              <li key={item} className="flex items-start gap-2 text-sm text-white/80">
                <span className="mt-1 h-1.5 w-1.5 shrink-0 rounded-full bg-indigo-500" />
                {item}
              </li>
            ))}
          </ul>
        </section>
      )}

      {summary.keyTimestamps.length > 0 && (
        <section>
          <h3 className="mb-2 text-sm font-semibold uppercase tracking-widest text-indigo-400">
            Key Moments
          </h3>
          <ul className="flex flex-col gap-1">
            {summary.keyTimestamps.map((ts) => (
              <li key={ts.label} className="flex items-center gap-3 text-sm text-white/70">
                <span className="font-mono text-xs text-white/40">{formatTime(ts.timeS)}</span>
                {ts.label}
              </li>
            ))}
          </ul>
        </section>
      )}
    </div>
  );
}

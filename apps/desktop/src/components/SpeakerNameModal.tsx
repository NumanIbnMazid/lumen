import { useCallback, useState } from 'react';
import type { SpeakerRow } from '../hooks/useMeetingFlow.js';

const SUMMARY_TEMPLATES = [
  'meeting',
  'interview',
  'lecture',
  'standup',
  'brainstorm',
  '1on1',
] as const;
type SummaryTemplate = (typeof SUMMARY_TEMPLATES)[number];

interface Props {
  speakers: SpeakerRow[];
  onAssignName: (speakerId: string, name: string) => void;
  onGenerateSummary: (template: SummaryTemplate) => void;
  generating: boolean;
}

export function SpeakerNameModal({ speakers, onAssignName, onGenerateSummary, generating }: Props) {
  const [names, setNames] = useState<Record<string, string>>(() =>
    Object.fromEntries(speakers.map((s) => [s.id, s.name ?? '']))
  );
  const [template, setTemplate] = useState<SummaryTemplate>('meeting');

  const handleNameChange = useCallback((id: string, value: string) => {
    setNames((n) => ({ ...n, [id]: value }));
  }, []);

  const handleNameBlur = useCallback(
    (speaker: SpeakerRow) => {
      const name = names[speaker.id]?.trim();
      if (name && name !== speaker.name) {
        onAssignName(speaker.id, name);
      }
    },
    [names, onAssignName]
  );

  const handleGenerate = useCallback(() => {
    onGenerateSummary(template);
  }, [template, onGenerateSummary]);

  return (
    <div className="glass-strong fade-up w-full rounded-3xl p-8">
      <div className="mb-6">
        <div className="mb-1 text-xs font-medium uppercase tracking-[0.18em] text-indigo-300/80">
          Step 2 of 2
        </div>
        <h2 className="text-2xl font-semibold tracking-tight text-white">Identify speakers</h2>
        <p className="mt-1 text-sm text-white/50">
          Optionally name each speaker, then generate the summary.
        </p>
      </div>

      <div className="mb-6 flex flex-col gap-2">
        {speakers.map((s) => (
          <label
            key={s.id}
            className="flex items-center gap-3 rounded-2xl bg-white/[0.03] px-3 py-2.5 transition-colors hover:bg-white/[0.05]"
          >
            <span className="flex h-9 w-9 shrink-0 items-center justify-center rounded-full bg-gradient-to-br from-indigo-400/30 to-fuchsia-400/30 font-mono text-xs font-semibold text-indigo-200">
              {s.label.replace(/[^0-9]/g, '') || '?'}
            </span>
            <span className="w-20 shrink-0 text-xs font-medium text-white/50">{s.label}</span>
            <input
              type="text"
              className="glass-input flex-1 rounded-xl px-3 py-1.5 text-sm text-white placeholder-white/30 outline-none focus:glass-input-focus"
              placeholder="Name (optional)"
              value={names[s.id] ?? ''}
              onChange={(e) => handleNameChange(s.id, e.target.value)}
              onBlur={() => handleNameBlur(s)}
            />
          </label>
        ))}
      </div>

      <label className="mb-6 flex flex-col gap-1.5">
        <span className="text-xs font-medium uppercase tracking-wider text-white/60">
          Summary template
        </span>
        <select
          className="glass-input rounded-xl px-3.5 py-2.5 text-sm text-white outline-none focus:glass-input-focus"
          value={template}
          onChange={(e) => setTemplate(e.target.value as SummaryTemplate)}
        >
          {SUMMARY_TEMPLATES.map((t) => (
            <option key={t} value={t}>
              {t.charAt(0).toUpperCase() + t.slice(1)}
            </option>
          ))}
        </select>
      </label>

      <div className="flex justify-end">
        <button
          type="button"
          onClick={handleGenerate}
          disabled={generating}
          className="rounded-full bg-gradient-to-r from-indigo-500 to-fuchsia-500 px-6 py-3 text-sm font-semibold text-white shadow-lg shadow-indigo-500/30 transition-all hover:shadow-xl hover:shadow-indigo-500/40 active:scale-[0.98] disabled:opacity-50"
        >
          {generating ? 'Generating…' : 'Generate summary'}
        </button>
      </div>
    </div>
  );
}

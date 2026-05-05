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
    <div className="fixed inset-0 z-50 flex items-center justify-center bg-black/60">
      <div className="w-full max-w-md rounded-xl bg-neutral-800 p-6 shadow-2xl">
        <h2 className="mb-1 text-lg font-semibold text-white">Identify Speakers</h2>
        <p className="mb-4 text-sm text-white/50">
          Optionally name the speakers, then generate a summary.
        </p>

        <div className="mb-4 flex flex-col gap-2">
          {speakers.map((s) => (
            <label key={s.id} className="flex items-center gap-3 text-sm text-white/70">
              <span className="w-28 shrink-0 font-mono text-indigo-400">{s.label}</span>
              <input
                type="text"
                className="flex-1 rounded bg-neutral-700 px-3 py-1.5 text-white placeholder-white/30"
                placeholder="Name (optional)"
                value={names[s.id] ?? ''}
                onChange={(e) => handleNameChange(s.id, e.target.value)}
                onBlur={() => handleNameBlur(s)}
              />
            </label>
          ))}
        </div>

        <label className="mb-4 flex flex-col gap-1 text-sm text-white/70">
          Summary Template
          <select
            className="rounded bg-neutral-700 px-3 py-2 text-white"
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
            className="rounded bg-indigo-600 px-5 py-2 text-sm font-medium text-white hover:bg-indigo-500 disabled:opacity-50"
          >
            {generating ? 'Generating…' : 'Generate Summary'}
          </button>
        </div>
      </div>
    </div>
  );
}

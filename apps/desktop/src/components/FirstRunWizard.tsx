import { useEffect, useMemo, useState } from 'react';
import { type ModelName, WHISPER_MODELS, useModels } from '../hooks/useModels.js';
import type { Settings } from '../hooks/useSettings.js';
import { APP_NAME } from '../lib/brand.js';
import { WhisperModelPicker } from './WhisperModelPicker.js';

interface Props {
  initialSettings: Settings;
  onComplete: (settings: Settings) => void;
}

type Step = 'welcome' | 'model' | 'keys' | 'done';

export function FirstRunWizard({ initialSettings, onComplete }: Props) {
  const [step, setStep] = useState<Step>('welcome');
  const [draft, setDraft] = useState<Settings>(initialSettings);
  const { isInstalled, downloading, download, installed } = useModels();

  const usingCloudBackend =
    draft.transcriptionBackend === 'voxtral' || draft.transcriptionBackend === 'speechmatics';

  // Short-circuit: if a model is already on disk, skip straight to done.
  // biome-ignore lint/correctness/useExhaustiveDependencies: fire once when installed list arrives
  useEffect(() => {
    if (installed.length > 0 && !draft.firstRunComplete) {
      const next = installed.includes(draft.whisperModel as ModelName)
        ? draft.whisperModel
        : installed[0];
      onComplete({ ...draft, whisperModel: next as string, firstRunComplete: true });
    }
  }, [installed.length]);

  const selected = draft.whisperModel as ModelName;
  const modelReady = isInstalled(selected);

  return (
    <div className="app-bg flex min-h-screen items-center justify-center px-4 py-10">
      <div className="glass-strong w-full max-w-xl rounded-3xl p-8 shadow-2xl">
        <Header step={step} />

        {step === 'welcome' && <Welcome onNext={() => setStep('model')} />}

        {step === 'model' && (
          <ModelStep
            selected={selected}
            onChange={(name) => setDraft((d) => ({ ...d, whisperModel: name }))}
            ready={modelReady}
            downloading={downloading}
            onDownload={() => void download(selected)}
            onNext={() => setStep('keys')}
            canSkip={usingCloudBackend}
          />
        )}

        {step === 'keys' && (
          <KeysStep
            draft={draft}
            onChange={(patch) => setDraft((d) => ({ ...d, ...patch }))}
            onBack={() => setStep('model')}
            onFinish={() => onComplete({ ...draft, firstRunComplete: true })}
          />
        )}
      </div>
    </div>
  );
}

function Header({ step }: { step: Step }) {
  const stepNum = step === 'welcome' ? 1 : step === 'model' ? 2 : 3;
  return (
    <div className="mb-6 flex items-baseline justify-between">
      <h1 className="text-2xl font-semibold tracking-tight text-white">Set up {APP_NAME}</h1>
      <span className="text-[11px] font-medium uppercase tracking-[0.2em] text-white/40">
        Step {stepNum} of 3
      </span>
    </div>
  );
}

function Welcome({ onNext }: { onNext: () => void }) {
  return (
    <div className="flex flex-col gap-5">
      <p className="text-sm leading-relaxed text-white/70">
        {APP_NAME} records and transcribes meetings entirely on your machine. Before we start,
        you'll pick a transcription model and download it (typically a few hundred MB).
      </p>
      <p className="text-sm leading-relaxed text-white/70">
        You can also enter optional API keys for diarization and AI summaries — or skip and add them
        later in Settings.
      </p>
      <button
        type="button"
        onClick={onNext}
        className="self-end rounded-full bg-gradient-to-r from-indigo-500 to-fuchsia-500 px-6 py-2.5 text-sm font-semibold text-white shadow-lg shadow-indigo-500/30 transition-all hover:shadow-xl active:scale-[0.98]"
      >
        Continue
      </button>
    </div>
  );
}

function ModelStep({
  selected,
  onChange,
  ready,
  downloading,
  onDownload,
  onNext,
  canSkip,
}: {
  selected: ModelName;
  onChange: (name: ModelName) => void;
  ready: boolean;
  downloading: ReturnType<typeof useModels>['downloading'];
  onDownload: () => void;
  onNext: () => void;
  canSkip: boolean;
}) {
  const info = useMemo(() => WHISPER_MODELS.find((m) => m.name === selected), [selected]);
  const downloadInFlight = downloading !== null;

  return (
    <div className="flex flex-col gap-5">
      <div>
        <h2 className="text-base font-medium text-white">Pick a transcription model</h2>
        <p className="mt-1 text-xs text-white/45">
          {info?.diskSize} on disk · {info?.accuracy} accuracy · {info?.speed}
        </p>
      </div>

      <WhisperModelPicker value={selected} onChange={onChange} allowDownload={false} />

      {!ready && !downloadInFlight && (
        <button
          type="button"
          onClick={onDownload}
          className="self-stretch rounded-2xl bg-gradient-to-r from-indigo-500 to-fuchsia-500 px-6 py-3 text-sm font-semibold text-white shadow-lg shadow-indigo-500/30 transition-all hover:shadow-xl active:scale-[0.99]"
        >
          Download {selected} ({info?.diskSize})
        </button>
      )}

      {downloadInFlight && (
        <div className="rounded-2xl bg-white/[0.04] px-4 py-3 text-xs text-white/60">
          Downloading… recording will unlock when this finishes. You can keep this window open or
          close it; the download continues either way.
        </div>
      )}

      <div className="flex justify-end gap-2 pt-2">
        {canSkip && !ready && (
          <button
            type="button"
            onClick={onNext}
            className="rounded-full px-5 py-2.5 text-sm font-medium text-white/60 transition-colors hover:text-white"
          >
            Skip (using Voxtral)
          </button>
        )}
        <button
          type="button"
          onClick={onNext}
          disabled={!ready && !canSkip}
          className="rounded-full bg-gradient-to-r from-indigo-500 to-fuchsia-500 px-6 py-2.5 text-sm font-semibold text-white shadow-lg shadow-indigo-500/30 transition-all hover:shadow-xl active:scale-[0.98] disabled:cursor-not-allowed disabled:opacity-40"
        >
          {ready ? 'Continue' : canSkip ? 'Continue anyway' : 'Download to continue'}
        </button>
      </div>
    </div>
  );
}

function KeysStep({
  draft,
  onChange,
  onBack,
  onFinish,
}: {
  draft: Settings;
  onChange: (patch: Partial<Settings>) => void;
  onBack: () => void;
  onFinish: () => void;
}) {
  return (
    <div className="flex flex-col gap-5">
      <div>
        <h2 className="text-base font-medium text-white">Optional API keys</h2>
        <p className="mt-1 text-xs text-white/45">
          Both can be added or changed later in Settings.
        </p>
      </div>

      <label className="flex flex-col gap-1.5">
        <span className="text-xs font-medium uppercase tracking-wider text-white/60">
          Anthropic API key <span className="text-white/30">(for AI summaries)</span>
        </span>
        <input
          type="password"
          className="glass-input w-full rounded-xl px-3.5 py-2.5 font-mono text-sm text-white placeholder-white/30 outline-none focus:glass-input-focus"
          placeholder="sk-ant-…"
          value={draft.anthropicApiKey ?? ''}
          onChange={(e) => onChange({ anthropicApiKey: e.target.value || null })}
        />
      </label>

      <label className="flex flex-col gap-1.5">
        <span className="text-xs font-medium uppercase tracking-wider text-white/60">
          HuggingFace token{' '}
          <span className="text-white/30">(optional · pyannote diarization in the cloud)</span>
        </span>
        <input
          type="password"
          className="glass-input w-full rounded-xl px-3.5 py-2.5 font-mono text-sm text-white placeholder-white/30 outline-none focus:glass-input-focus"
          placeholder="hf_…"
          value={draft.hfToken ?? ''}
          onChange={(e) => onChange({ hfToken: e.target.value || null })}
        />
      </label>

      <div className="flex justify-between gap-2 pt-2">
        <button
          type="button"
          onClick={onBack}
          className="rounded-full px-5 py-2.5 text-sm font-medium text-white/60 transition-colors hover:text-white"
        >
          Back
        </button>
        <button
          type="button"
          onClick={onFinish}
          className="rounded-full bg-gradient-to-r from-indigo-500 to-fuchsia-500 px-6 py-2.5 text-sm font-semibold text-white shadow-lg shadow-indigo-500/30 transition-all hover:shadow-xl active:scale-[0.98]"
        >
          Finish setup
        </button>
      </div>
    </div>
  );
}

import { invoke } from '@tauri-apps/api/core';
import { useEffect, useState } from 'react';
import { useRecording } from '../hooks/useRecording.js';
import { type Settings, useSettings } from '../hooks/useSettings.js';
import {
  TRANSCRIPTION_LANGUAGE_AUTO_HINT,
  TRANSCRIPTION_LANGUAGE_OPTIONS,
} from '../lib/transcriptionLanguageOptions.js';

interface AudioDeviceRow {
  name: string;
  isDefault: boolean;
}

/**
 * Mic, language, and system audio capture — persisted settings (sidebar only).
 * Mic and language are locked while recording; system audio can still be toggled mid-session.
 */
export function RecordingInputControls({ className = '' }: { className?: string }) {
  const { settings, save, saving } = useSettings();
  const { status } = useRecording();
  const [devices, setDevices] = useState<AudioDeviceRow[]>([]);

  const liveSession = status === 'recording' || status === 'paused';
  const lockInputs = liveSession;

  useEffect(() => {
    invoke<AudioDeviceRow[]>('list_audio_input_devices')
      .then(setDevices)
      .catch(() => {});
  }, []);

  const patch = async (partial: Partial<Settings>) => {
    if (!settings) return;
    const prevCapture = settings.captureSystemAudio;
    const next = { ...settings, ...partial };
    await save(next);

    if (
      partial.captureSystemAudio !== undefined &&
      partial.captureSystemAudio !== prevCapture &&
      liveSession
    ) {
      await invoke('set_capture_system_audio_live', {
        enabled: next.captureSystemAudio,
      }).catch((e) => {
        console.error('[lumen] set_capture_system_audio_live', e);
      });
    }
  };

  const labelCls = 'text-[9px] font-semibold uppercase tracking-[0.14em]';
  const selectCls =
    'glass-input w-full appearance-none rounded-lg px-2.5 py-1.5 pr-7 text-[11px] font-medium disabled:cursor-not-allowed disabled:opacity-40';

  return (
    <div className={`space-y-2 ${className}`.trim()}>
      <div className="space-y-1">
        <div className={labelCls} style={{ color: 'var(--lumen-text-tertiary)' }}>
          Microphone
        </div>
        <div className="relative">
          <select
            value={settings?.micDevice ?? ''}
            onChange={(e) => void patch({ micDevice: e.target.value || null })}
            disabled={!settings || saving || lockInputs}
            className={selectCls}
            style={{ color: 'var(--lumen-text-secondary)' }}
            aria-label="Microphone input device"
          >
            <option value="">System default</option>
            {devices.map((d) => (
              <option key={d.name} value={d.name}>
                {d.name}
                {d.isDefault ? ' (default)' : ''}
              </option>
            ))}
          </select>
          <div
            className="pointer-events-none absolute right-2 top-1/2 -translate-y-1/2"
            style={{ color: 'var(--lumen-text-muted)' }}
          >
            <svg className="h-3 w-3" viewBox="0 0 20 20" fill="currentColor" aria-hidden="true">
              <path
                fillRule="evenodd"
                d="M5.22 8.22a.75.75 0 0 1 1.06 0L10 11.94l3.72-3.72a.75.75 0 1 1 1.06 1.06l-4.25 4.25a.75.75 0 0 1-1.06 0L5.22 9.28a.75.75 0 0 1 0-1.06Z"
                clipRule="evenodd"
              />
            </svg>
          </div>
        </div>
      </div>

      <div className="space-y-1">
        <div className={labelCls} style={{ color: 'var(--lumen-text-tertiary)' }}>
          Spoken language
        </div>
        <div className="relative">
          <select
            value={settings?.transcriptionLanguage ?? 'auto'}
            onChange={(e) => void patch({ transcriptionLanguage: e.target.value })}
            disabled={!settings || saving || lockInputs}
            className={selectCls}
            style={{ color: 'var(--lumen-text-secondary)' }}
            aria-label="Spoken language for transcription"
          >
            {TRANSCRIPTION_LANGUAGE_OPTIONS.map((o) => (
              <option key={o.value} value={o.value}>
                {o.label}
              </option>
            ))}
          </select>
          <div
            className="pointer-events-none absolute right-2 top-1/2 -translate-y-1/2"
            style={{ color: 'var(--lumen-text-muted)' }}
          >
            <svg className="h-3 w-3" viewBox="0 0 20 20" fill="currentColor" aria-hidden="true">
              <path
                fillRule="evenodd"
                d="M5.22 8.22a.75.75 0 0 1 1.06 0L10 11.94l3.72-3.72a.75.75 0 1 1 1.06 1.06l-4.25 4.25a.75.75 0 0 1-1.06 0L5.22 9.28a.75.75 0 0 1 0-1.06Z"
                clipRule="evenodd"
              />
            </svg>
          </div>
        </div>
        {(settings?.transcriptionLanguage ?? 'auto').toLowerCase() === 'auto' ? (
          <p
            className="text-[9px] leading-snug px-0.5"
            style={{ color: 'var(--lumen-text-muted)' }}
          >
            {TRANSCRIPTION_LANGUAGE_AUTO_HINT}
          </p>
        ) : null}
      </div>

      <label
        className="flex cursor-pointer items-center gap-2 rounded-lg px-2 py-1.5"
        style={{ background: 'var(--lumen-glass-fill)' }}
      >
        <input
          type="checkbox"
          checked={settings?.captureSystemAudio ?? false}
          onChange={(e) => void patch({ captureSystemAudio: e.target.checked })}
          disabled={!settings || saving}
          className="h-4 w-4 shrink-0 cursor-pointer accent-indigo-400 disabled:cursor-not-allowed disabled:opacity-40"
        />
        <span className="text-[11px]" style={{ color: 'var(--lumen-text-primary)' }}>
          Capture system audio
        </span>
      </label>

      {lockInputs && (
        <p className="text-[9px] leading-snug px-0.5" style={{ color: 'var(--lumen-text-muted)' }}>
          Microphone and spoken language apply when you start a new recording.
        </p>
      )}
    </div>
  );
}

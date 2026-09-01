// @vitest-environment happy-dom
import { act } from 'react';
import { type Root, createRoot } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { Settings } from '../hooks/useSettings.js';

(globalThis as unknown as { IS_REACT_ACT_ENVIRONMENT: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

const recordingState = { status: 'idle' as 'idle' | 'recording' | 'paused' | 'stopping' };
const settingsState = {
  settings: { captureSystemAudio: false, meetingMutePrivacyEnabled: false } as Settings,
  saving: false,
};
const save = vi.fn(async (next: Settings) => {
  settingsState.settings = next;
});
const invokeWithFeedback = vi.fn(async (_cmd: string, _args?: unknown) => ({
  ok: true,
  data: undefined as unknown,
}));

vi.mock('../hooks/useRecording.js', () => ({
  useRecordingStable: () => recordingState,
}));
vi.mock('../hooks/useSettings.js', () => ({
  useSettings: () => ({ settings: settingsState.settings, save, saving: settingsState.saving }),
}));
vi.mock('../lib/invokeWithFeedback.js', () => ({
  invokeWithFeedback: (...args: unknown[]) =>
    (invokeWithFeedback as unknown as (...a: unknown[]) => unknown)(...args),
}));
vi.mock('./RecapTemplatePicker.js', () => ({ RecapTemplatePicker: () => null }));
vi.mock('./SummaryTemplateManagerModal.js', () => ({ SummaryTemplateManagerModal: () => null }));
vi.mock('./VendorIndicator.js', () => ({
  VendorIndicator: () => null,
  vendorLabel: () => 'vendor',
}));

const { RecordingInputControls } = await import('./RecordingInputControls.js');

let container: HTMLDivElement | null = null;
let root: Root | null = null;

/** The one control this file is about. */
function systemAudioBox(): HTMLInputElement {
  const box = container?.querySelector<HTMLInputElement>(
    'input[type="checkbox"][aria-label="Capture system audio"]'
  );
  if (box) return box;
  for (const label of Array.from(container?.querySelectorAll('label') ?? [])) {
    if (label.textContent?.includes('Capture system audio')) {
      const input = label.querySelector<HTMLInputElement>('input[type="checkbox"]');
      if (input) return input;
    }
  }
  throw new Error('capture system audio checkbox not rendered');
}

function render() {
  act(() => root?.render(<RecordingInputControls />));
}

/** Clicks the box — React maps a checkbox click to `onChange`. */
async function setSystemAudio(on: boolean) {
  const box = systemAudioBox();
  if (box.checked === on) throw new Error(`checkbox is already ${on}`);
  await act(async () => {
    box.click();
  });
  render();
}

beforeEach(() => {
  recordingState.status = 'idle';
  settingsState.settings = {
    captureSystemAudio: false,
    meetingMutePrivacyEnabled: false,
  } as Settings;
  settingsState.saving = false;
  save.mockClear();
  invokeWithFeedback.mockClear();
  invokeWithFeedback.mockImplementation(async () => ({ ok: true, data: undefined }));
  container = document.createElement('div');
  document.body.appendChild(container);
  root = createRoot(container);
  render();
});

afterEach(() => {
  act(() => root?.unmount());
  container?.remove();
  container = null;
  root = null;
});

/**
 * LUM-0270. `check_screen_recording_permission` shipped with a doc comment
 * saying it exists "for the Settings UI to proactively guide the user", and
 * the Settings UI had never called it. Switching this box on and finding out
 * 39 minutes into a meeting is the defect.
 */
describe('RecordingInputControls — system audio (LUM-0270)', () => {
  it('warns when macOS will refuse, before any meeting exists', async () => {
    invokeWithFeedback.mockImplementation(async (cmd: string) =>
      cmd === 'check_screen_recording_permission'
        ? { ok: true, data: false }
        : { ok: true, data: undefined }
    );

    await setSystemAudio(true);

    expect(invokeWithFeedback).toHaveBeenCalledWith('check_screen_recording_permission');
    expect(container?.querySelector('[data-testid="system-audio-notice"]')).not.toBeNull();
  });

  it('stays quiet when the permission is already granted', async () => {
    invokeWithFeedback.mockImplementation(async (cmd: string) =>
      cmd === 'check_screen_recording_permission'
        ? { ok: true, data: true }
        : { ok: true, data: undefined }
    );

    await setSystemAudio(true);

    expect(container?.querySelector('[data-testid="system-audio-notice"]')).toBeNull();
  });

  it('does not preflight when the box is switched off', async () => {
    settingsState.settings = {
      captureSystemAudio: true,
      meetingMutePrivacyEnabled: false,
    } as Settings;
    render();

    await setSystemAudio(false);

    expect(invokeWithFeedback).not.toHaveBeenCalledWith('check_screen_recording_permission');
  });

  it('asks the recorder, not macOS, while a meeting is running', async () => {
    recordingState.status = 'recording';
    render();

    await setSystemAudio(true);

    expect(invokeWithFeedback).toHaveBeenCalledWith('set_capture_system_audio_live', {
      enabled: true,
    });
    expect(invokeWithFeedback).not.toHaveBeenCalledWith('check_screen_recording_permission');
  });

  /**
   * The preference means "capture system audio whenever the OS allows it".
   * Quietly switching it off on refusal would leave the *next* meeting
   * mic-only even after the permission was granted — the same silent failure
   * a second time.
   */
  it('keeps the preference on when the OS refuses', async () => {
    invokeWithFeedback.mockImplementation(async (cmd: string) =>
      cmd === 'check_screen_recording_permission'
        ? { ok: true, data: false }
        : { ok: true, data: undefined }
    );

    await setSystemAudio(true);

    expect(settingsState.settings.captureSystemAudio).toBe(true);
  });
});

// @vitest-environment happy-dom
import { act } from 'react';
import { type Root, createRoot } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

(globalThis as unknown as { IS_REACT_ACT_ENVIRONMENT: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
const mocks = vi.hoisted(() => ({ invoke: vi.fn(), open: vi.fn() }));
vi.mock('@tauri-apps/api/core', () => ({ invoke: mocks.invoke }));
vi.mock('@tauri-apps/plugin-dialog', () => ({ open: mocks.open }));
vi.mock('@tauri-apps/plugin-log', () => ({ error: vi.fn(async () => {}) }));
import { PersonalBackupSettings, type PersonalBackupStatus } from './PersonalBackupSettings.js';
let host: HTMLDivElement;
let root: Root;
let status: PersonalBackupStatus;
const onRestored = vi.fn();
const preview = {
  title: 'Synthetic restored recording',
  createdAt: 0,
  durationMs: 2000,
  segmentCount: 2,
  noteCount: 1,
  hasSummary: true,
  audioStatus: 'not_requested',
  token: 'verified-manifest-token',
};

function button(text: string) {
  return [...host.querySelectorAll('button')].find((b) =>
    b.textContent?.includes(text)
  ) as HTMLButtonElement;
}
function checkbox(text: string) {
  return [...host.querySelectorAll('label')]
    .find((l) => l.textContent?.includes(text))
    ?.querySelector('input') as HTMLInputElement;
}
async function click(el: HTMLElement) {
  expect(el).toBeTruthy();
  await act(async () => {
    el.click();
  });
}
async function render() {
  await act(async () => {
    root.render(<PersonalBackupSettings onRestored={onRestored} />);
  });
}

beforeEach(() => {
  host = document.createElement('div');
  document.body.append(host);
  root = createRoot(host);
  onRestored.mockReset();
  mocks.invoke.mockReset();
  mocks.open.mockReset();
  status = {
    config: {
      destination: '',
      automatic: false,
      includeAudio: false,
      readableContentAcknowledged: false,
    },
    running: false,
    savedCount: 0,
    failedCount: 0,
    lastSavedAt: null,
    lastSavedPath: null,
    lastError: null,
  };
  mocks.invoke.mockImplementation(async (command: string, args?: Record<string, unknown>) => {
    if (command === 'set_personal_backup_config') {
      status = { ...status, config: args?.config as PersonalBackupStatus['config'] };
      return status;
    }
    if (command === 'preview_personal_backup') return preview;
    if (command === 'restore_personal_backup') return 'new-local-id';
    return status;
  });
});
afterEach(() => {
  act(() => root.unmount());
  host.remove();
});

describe('Personal backup settings', () => {
  it('requires destination and explicit readable-content consent before automatic or manual export', async () => {
    await render();
    expect(button('Back up now').disabled).toBe(true);
    expect(checkbox('Automatically back up').disabled).toBe(true);
    expect(host.textContent).toContain('readable, not encrypted');
    expect(host.textContent).toContain('cannot verify cloud delivery');
    mocks.open.mockResolvedValue('/synthetic/drive');
    await click(button('Choose folder'));
    expect(checkbox('Automatically back up').disabled).toBe(true);
    await click(checkbox('I understand'));
    await click(checkbox('Automatically back up'));
    expect(button('Back up now').disabled).toBe(true);
    await click(button('Save backup settings'));
    expect(mocks.invoke).toHaveBeenCalledWith('set_personal_backup_config', {
      config: {
        destination: '/synthetic/drive',
        automatic: true,
        includeAudio: false,
        readableContentAcknowledged: true,
      },
    });
    expect(button('Back up now').disabled).toBe(false);
    await click(button('Back up now'));
    expect(mocks.invoke).toHaveBeenCalledWith('run_personal_backup');
  });
  it('resets consent when the destination changes', async () => {
    status.config = {
      destination: '/synthetic/old',
      automatic: true,
      includeAudio: true,
      readableContentAcknowledged: true,
    };
    await render();
    mocks.open.mockResolvedValue('/synthetic/new');
    await click(button('Choose folder'));
    expect(checkbox('I understand').checked).toBe(false);
    expect(checkbox('Automatically back up').checked).toBe(false);
    expect(button('Back up now').disabled).toBe(true);
  });
  it('allows disabling automatic backup while the background worker is running', async () => {
    status.config = {
      destination: '/synthetic/drive',
      automatic: true,
      includeAudio: false,
      readableContentAcknowledged: true,
    };
    status.running = true;
    await render();
    expect(button('Back up now').disabled).toBe(true);
    expect(checkbox('Automatically back up').disabled).toBe(false);
    await click(checkbox('Automatically back up'));
    await click(button('Save backup settings'));
    expect(status.config.automatic).toBe(false);
  });
  it('previews contents and requires explicit confirmation before restoring a new copy', async () => {
    await render();
    mocks.open.mockResolvedValue('/synthetic/revision');
    await click(button('Choose backup to restore'));
    expect(mocks.invoke).toHaveBeenCalledWith('preview_personal_backup', {
      path: '/synthetic/revision',
    });
    expect(host.textContent).toContain('Synthetic restored recording');
    expect(host.textContent).toContain('Playback will be unavailable');
    expect(button('Restore as a new recording').disabled).toBe(true);
    await click(checkbox('Restore this backup'));
    await click(button('Restore as a new recording'));
    expect(mocks.invoke).toHaveBeenCalledWith('restore_personal_backup', {
      path: '/synthetic/revision',
      token: 'verified-manifest-token',
      confirmed: true,
    });
    expect(onRestored).toHaveBeenCalledWith('new-local-id');
    expect(host.textContent).toContain('Recording restored as a new local copy');
  });
  it('shows capture and summary limitations before restore confirmation', async () => {
    await render();
    mocks.open.mockResolvedValue('/synthetic/revision');
    mocks.invoke.mockImplementation(async (cmd: string) =>
      cmd === 'preview_personal_backup'
        ? {
            ...preview,
            completionState: 'incomplete',
            summaryNotice: 'Synthetic degraded recap warning',
          }
        : status
    );
    await click(button('Choose backup to restore'));
    expect(host.textContent).toContain('Capture incomplete');
    expect(host.textContent).toContain('Synthetic degraded recap warning');
    expect(button('Restore as a new recording').disabled).toBe(true);
  });
  it('shows backup failures with a retry and preserves the local-versus-cloud distinction', async () => {
    status.config = {
      destination: '/synthetic/drive',
      automatic: false,
      includeAudio: false,
      readableContentAcknowledged: true,
    };
    status.failedCount = 1;
    status.lastError = 'Reconnect the selected drive.';
    status.savedCount = 2;
    await render();
    expect(host.querySelector('[role="alert"]')?.textContent).toContain('Back up library');
    expect(host.textContent).not.toContain('Reconnect the selected drive.');
    expect(host.textContent).toContain('2 recordings saved to this backup folder');
    expect(host.textContent).toContain('cannot verify cloud delivery');
    await click(button('Retry backup now'));
    expect(mocks.invoke).toHaveBeenCalledWith('run_personal_backup');
  });
  it('keeps a failed restore visible without announcing success', async () => {
    await render();
    mocks.open.mockResolvedValue('/synthetic/revision');
    await click(button('Choose backup to restore'));
    await click(checkbox('Restore this backup'));
    mocks.invoke.mockImplementation(async (cmd: string) => {
      if (cmd === 'restore_personal_backup') throw new Error('Backup changed after preview.');
      return status;
    });
    await click(button('Restore as a new recording'));
    expect(host.querySelector('[role="alert"]')?.textContent).toContain('Restore backup');
    expect(host.textContent).not.toContain('Backup changed after preview.');
    expect(onRestored).not.toHaveBeenCalled();
    expect(host.textContent).not.toContain('Recording restored as');
  });
  it('provides a retry when settings cannot be loaded', async () => {
    mocks.invoke.mockRejectedValueOnce(new Error('Settings unavailable'));
    await render();
    expect(host.textContent).toContain('Could not load backup settings');
    expect(host.textContent).not.toContain('Settings unavailable');
    await click(button('Retry loading'));
    expect(host.textContent).toContain('Backup folder');
  });
});

it('never echoes a private background backup failure into its visible or copied report', async () => {
  status.lastError = 'SYNTHETIC_PRIVATE_BACKUP_CONTENT';
  status.failedCount = 1;
  await render();
  const alert = host.querySelector('[role="alert"]');
  expect(alert?.textContent).toContain('Back up library');
  expect(alert?.querySelector('pre')?.textContent).toContain('Reference:');
  expect(host.textContent).not.toContain(status.lastError);
});

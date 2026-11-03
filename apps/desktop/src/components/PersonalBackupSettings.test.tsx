// @vitest-environment happy-dom
import { act } from 'react';
import { type Root, createRoot } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

(globalThis as unknown as { IS_REACT_ACT_ENVIRONMENT: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
const mocks = vi.hoisted(() => ({ invoke: vi.fn(), open: vi.fn() }));
vi.mock('@tauri-apps/api/core', () => ({ invoke: mocks.invoke }));
vi.mock('@tauri-apps/plugin-dialog', () => ({ open: mocks.open }));
vi.mock('@tauri-apps/plugin-log', () => ({ error: vi.fn(async () => {}) }));
import {
  type BackupDestination,
  type BackupStorage,
  PersonalBackupSettings,
  type PersonalBackupStatus,
} from './PersonalBackupSettings.js';
let host: HTMLDivElement;
let root: Root;
let status: PersonalBackupStatus;
let storage: BackupStorage;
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
function destination(): BackupDestination {
  return {
    destination: '',
    enabled: false,
    automatic: false,
    includeAudio: false,
    includeTranscript: true,
    includeSummary: true,
    includeNotes: true,
    readableContentAcknowledged: false,
    maxBytes: 5 * 1024 ** 3,
  };
}
function area(name: string) {
  return host.querySelector(`[aria-label="${name}"]`) as HTMLElement;
}
function button(text: string, scope: HTMLElement = host) {
  return [...scope.querySelectorAll('button')].find((b) =>
    b.textContent?.includes(text)
  ) as HTMLButtonElement;
}
function checkbox(text: string, scope: HTMLElement = host) {
  return [...scope.querySelectorAll('label')]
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
function enabledLocal() {
  status.config.local = {
    ...destination(),
    destination: '/synthetic/local',
    enabled: true,
    readableContentAcknowledged: true,
  };
}

function availableCleanup() {
  const previous = mocks.invoke.getMockImplementation();
  mocks.invoke.mockImplementation(async (command: string, args?: Record<string, unknown>) => {
    if (command === 'preview_personal_backup_cleanup')
      return {
        destinationId: args?.destinationId,
        complete: true,
        deletionAvailable: true,
        token: 'synthetic-preview-token',
        notice: '',
        revisions: [
          {
            title: 'Synthetic old copy A',
            path: '/synthetic/old-a',
            bytes: 2048,
            token: 'revision-a',
          },
          {
            title: 'Synthetic old copy B',
            path: '/synthetic/old-b',
            bytes: 4096,
            token: 'revision-b',
          },
        ],
      };
    if (command === 'cleanup_personal_backups')
      return { removedCount: 1, freedBytes: 2048, remainingCount: 0, notice: '' };
    return previous?.(command, args);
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
    config: { local: destination(), cloud: destination() },
    running: false,
    destinations: ['local', 'cloud'].map((id) => ({
      id: id as 'local' | 'cloud',
      savedCount: 0,
      failedCount: 0,
      partialCount: 0,
      lastSavedAt: null,
      lastSavedPath: null,
      lastError: null,
      paused: false,
      pauseReason: null,
      notice: null,
    })),
    savedCount: 0,
    failedCount: 0,
    lastSavedAt: null,
    lastSavedPath: null,
    lastError: null,
  };
  storage = {
    appData: { bytes: 1024, complete: true, error: null },
    recordings: { bytes: 2048, complete: true, error: null },
    destinations: ['local', 'cloud'].map((id) => ({
      id: id as 'local' | 'cloud',
      usage: { bytes: 0, complete: true, error: null },
      freeBytes: 1024 ** 3,
      maxBytes: null,
    })),
  };
  mocks.invoke.mockImplementation(async (command: string, args?: Record<string, unknown>) => {
    if (command === 'get_personal_backup_storage') return storage;
    if (command === 'set_personal_backup_config') {
      status = { ...status, config: args?.config as PersonalBackupStatus['config'] };
      return status;
    }
    if (command === 'preview_personal_backup') return preview;
    if (command === 'restore_personal_backup') return 'new-local-id';
    if (command === 'preview_personal_backup_cleanup')
      return {
        destinationId: args?.destinationId,
        revisions: [
          {
            title: 'Synthetic older copy',
            path: '/synthetic/older',
            bytes: 2048,
            token: 'synthetic-preview',
          },
        ],
        complete: true,
        notice: 'Review only',
        deletionAvailable: false,
      };
    return status;
  });
});
afterEach(() => {
  act(() => root.unmount());
  host.remove();
  vi.useRealTimers();
});

describe('Personal backup controls', () => {
  it('requires a folder, consent and explicit enablement independently for each destination', async () => {
    await render();
    const local = area('Local backup');
    const cloud = area('Cloud-client folder');
    expect(button('Back up now', local).disabled).toBe(true);
    expect(checkbox('Enable local', local).disabled).toBe(true);
    expect(checkbox('Include audio', local).checked).toBe(false);
    expect(checkbox('Include audio', cloud).checked).toBe(false);
    mocks.open.mockResolvedValue('/synthetic/local');
    await click(button('Choose folder', local));
    await click(checkbox('I allow', local));
    expect(checkbox('Enable local', local).checked).toBe(false);
    await click(checkbox('Enable local', local));
    await click(checkbox('Automatically', local));
    expect(button('Back up now', local).disabled).toBe(true);
    await click(button('Save backup settings'));
    expect(status.config.local).toEqual({
      ...destination(),
      destination: '/synthetic/local',
      enabled: true,
      automatic: true,
      readableContentAcknowledged: true,
    });
    expect(status.config.cloud).toEqual(destination());
    expect(button('Back up now', cloud).disabled).toBe(true);
    await click(button('Back up now', local));
    expect(mocks.invoke).toHaveBeenCalledWith('run_personal_backup', { destinationId: 'local' });
  });
  it('saves per-content consent without implicitly enabling audio or the other destination', async () => {
    enabledLocal();
    await render();
    const local = area('Local backup');
    await click(checkbox('Transcript', local));
    await click(checkbox('Notes', local));
    await click(button('Save backup settings'));
    expect(status.config.local.includeTranscript).toBe(false);
    expect(status.config.local.includeNotes).toBe(false);
    expect(status.config.local.includeSummary).toBe(true);
    expect(status.config.local.includeAudio).toBe(false);
    expect(status.config.cloud.enabled).toBe(false);
    expect(area('Cloud-client folder').textContent).toContain('cannot verify cloud delivery');
    expect(host.textContent).toContain('large readable WAV');
  });
  it('prevents enabling an empty content selection and prevents saving it for an enabled destination', async () => {
    enabledLocal();
    await render();
    const local = area('Local backup');
    for (const label of ['Transcript', 'Recap', 'Notes']) await click(checkbox(label, local));
    expect(local.textContent).toContain('Select at least one');
    expect(button('Save backup settings').disabled).toBe(true);
  });
  it('resets only the changed destination consent and enablement', async () => {
    enabledLocal();
    status.config.local.automatic = true;
    status.config.cloud = {
      ...destination(),
      destination: '/synthetic/cloud',
      enabled: true,
      readableContentAcknowledged: true,
    };
    await render();
    mocks.open.mockResolvedValue('/synthetic/new');
    await click(button('Choose folder', area('Local backup')));
    expect(checkbox('I allow', area('Local backup')).checked).toBe(false);
    expect(checkbox('Enable local', area('Local backup')).checked).toBe(false);
    expect(checkbox('Automatically', area('Local backup')).checked).toBe(false);
    expect(checkbox('I allow', area('Cloud-client folder')).checked).toBe(true);
    expect(button('Back up now', area('Local backup')).disabled).toBe(true);
  });
  it('converts a positive GiB cap to bytes and rejects zero without changing the other limit', async () => {
    enabledLocal();
    await render();
    const input = host.querySelector('#backup-limit-local') as HTMLInputElement;
    const setValue = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value')?.set;
    if (!setValue) throw new Error('Input value setter unavailable in test environment');
    await act(async () => {
      setValue.call(input, '0');
      input.dispatchEvent(new Event('input', { bubbles: true }));
    });
    expect(host.textContent).toContain('Enter a positive size limit');
    expect(button('Save backup settings').disabled).toBe(true);
    await act(async () => {
      setValue.call(input, '1.5');
      input.dispatchEvent(new Event('input', { bubbles: true }));
    });
    await click(button('Save backup settings'));
    expect(status.config.local.maxBytes).toBe(1.5 * 1024 ** 3);
    expect(status.config.cloud.maxBytes).toBe(5 * 1024 ** 3);
  });
  it('revoking consent turns off both manual and automatic export after save', async () => {
    enabledLocal();
    status.config.local.automatic = true;
    await render();
    await click(checkbox('I allow', area('Local backup')));
    await click(button('Save backup settings'));
    expect(status.config.local.enabled).toBe(false);
    expect(status.config.local.automatic).toBe(false);
    expect(button('Back up now', area('Local backup')).disabled).toBe(true);
  });
  it('locks edits while backup is running instead of offering a save the backend will reject', async () => {
    enabledLocal();
    status.running = true;
    await render();
    expect(checkbox('I allow', area('Local backup')).disabled).toBe(true);
    expect(button('Save backup settings').disabled).toBe(true);
    expect(host.textContent).toContain('Wait for it to finish');
  });
  it('shows partial text success, size-limit pause and a targeted retry without raw errors', async () => {
    enabledLocal();
    status.destinations = status.destinations.map((entry) =>
      entry.id === 'local'
        ? {
            ...entry,
            savedCount: 2,
            partialCount: 1,
            paused: true,
            pauseReason: 'limit',
            lastError: 'SYNTHETIC_PRIVATE_BACKUP_CONTENT',
          }
        : entry
    );
    await render();
    const local = area('Local backup');
    expect(local.textContent).toContain('2 recordings have a saved local copy');
    expect(local.textContent).toContain('saved text but missing audio');
    expect(local.textContent).toContain('Backup paused at your size limit');
    expect(host.textContent).not.toContain('SYNTHETIC_PRIVATE_BACKUP_CONTENT');
    await click(button('Retry backup now', local));
    expect(mocks.invoke).toHaveBeenCalledWith('run_personal_backup', { destinationId: 'local' });
  });
  it('reports incomplete measurements and local free capacity without claiming a cloud quota', async () => {
    storage.recordings = { bytes: 1024, complete: false, error: 'PRIVATE_SCAN_ERROR' };
    storage.destinations = storage.destinations.map((entry) =>
      entry.id === 'cloud' ? { ...entry, freeBytes: null } : entry
    );
    await render();
    expect(host.textContent).toContain('Not fully measured (1.0 KiB counted)');
    expect(area('Cloud-client folder').textContent).toContain(
      'Not measured (local capacity, not cloud quota)'
    );
    expect(host.textContent).not.toContain('PRIVATE_SCAN_ERROR');
  });
  it('reviews superseded copies without exposing a delete or confirmation action', async () => {
    enabledLocal();
    await render();
    await click(button('Review older copies', area('Local backup')));
    expect(mocks.invoke).toHaveBeenCalledWith('preview_personal_backup_cleanup', {
      destinationId: 'local',
    });
    expect(area('Older backup copies').textContent).toContain('Nothing has been deleted');
    expect(area('Older backup copies').textContent).toContain('Synthetic older copy');
    expect(
      [...area('Older backup copies').querySelectorAll('button')].map((el) => el.textContent)
    ).toEqual(['Cancel review']);
  });
  it('previews contents and requires confirmation before restore, preserving capture warnings', async () => {
    const previous = mocks.invoke.getMockImplementation();
    mocks.invoke.mockImplementation(async (command: string, args?: Record<string, unknown>) =>
      command === 'preview_personal_backup'
        ? {
            ...preview,
            completionState: 'incomplete',
            summaryNotice: 'Synthetic degraded recap warning',
          }
        : previous?.(command, args)
    );
    await render();
    mocks.open.mockResolvedValue('/synthetic/revision');
    await click(button('Choose backup to restore'));
    expect(host.textContent).toContain('Capture incomplete');
    expect(host.textContent).toContain('Synthetic degraded recap warning');
    expect(button('Restore as a new recording').disabled).toBe(true);
    await click(checkbox('Restore this backup'));
    await click(button('Restore as a new recording'));
    expect(mocks.invoke).toHaveBeenCalledWith('restore_personal_backup', {
      path: '/synthetic/revision',
      token: 'verified-manifest-token',
      confirmed: true,
    });
    expect(onRestored).toHaveBeenCalledWith('new-local-id');
  });
  it('keeps failed restore visible and never announces success or raw errors', async () => {
    await render();
    mocks.open.mockResolvedValue('/synthetic/revision');
    await click(button('Choose backup to restore'));
    await click(checkbox('Restore this backup'));
    mocks.invoke.mockRejectedValueOnce(new Error('PRIVATE_RESTORE_FAILURE'));
    await click(button('Restore as a new recording'));
    expect(host.querySelector('[role="alert"]')?.textContent).toContain('Restore backup');
    expect(host.textContent).not.toContain('PRIVATE_RESTORE_FAILURE');
    expect(onRestored).not.toHaveBeenCalled();
    expect(host.textContent).not.toContain('Recording restored as');
  });
  it('can retry an initial settings failure without enabling any destination', async () => {
    const previous = mocks.invoke.getMockImplementation();
    let failed = false;
    mocks.invoke.mockImplementation(async (command: string, args?: Record<string, unknown>) => {
      if (command === 'get_personal_backup_status' && !failed) {
        failed = true;
        throw new Error('PRIVATE_STATUS_FAILURE');
      }
      return previous?.(command, args);
    });
    await render();
    expect(host.textContent).toContain('Could not load backup settings');
    await click(button('Retry loading'));
    expect(area('Local backup')).toBeTruthy();
    expect(checkbox('Enable local').checked).toBe(false);
  });
  it('recovers controls when a background poll succeeds after the initial status request failed', async () => {
    vi.useFakeTimers();
    const previous = mocks.invoke.getMockImplementation();
    let failed = false;
    mocks.invoke.mockImplementation(async (command: string, args?: Record<string, unknown>) => {
      if (command === 'get_personal_backup_status' && !failed) {
        failed = true;
        throw new Error('SYNTHETIC_INITIAL_FAILURE');
      }
      return previous?.(command, args);
    });
    await render();
    expect(area('Local backup')).toBeNull();
    await act(async () => {
      await vi.advanceTimersByTimeAsync(10_000);
    });
    expect(area('Local backup')).toBeTruthy();
    expect(area('Cloud-client folder')).toBeTruthy();
    expect(host.textContent).not.toContain('Could not load backup settings');
    expect(checkbox('Enable local').checked).toBe(false);
  });
  it('preserves unsaved content selection when a background status refresh succeeds', async () => {
    vi.useFakeTimers();
    enabledLocal();
    await render();
    await click(checkbox('Notes', area('Local backup')));
    await act(async () => {
      await vi.advanceTimersByTimeAsync(10_000);
    });
    expect(checkbox('Notes', area('Local backup')).checked).toBe(false);
    expect(button('Save backup settings').disabled).toBe(false);
  });
  it('uses a specific safe action label for storage measurement errors', async () => {
    const previous = mocks.invoke.getMockImplementation();
    mocks.invoke.mockImplementation(async (command: string, args?: Record<string, unknown>) => {
      if (command === 'get_personal_backup_storage')
        throw new Error('SYNTHETIC_PRIVATE_STORAGE_FAILURE');
      return previous?.(command, args);
    });
    await render();
    expect(area('Storage usage').textContent).toContain('Measure storage usage');
    expect(host.textContent).not.toContain('SYNTHETIC_PRIVATE_STORAGE_FAILURE');
  });
  it('uses a specific safe action label for older-copy review errors', async () => {
    enabledLocal();
    await render();
    mocks.invoke.mockRejectedValueOnce(new Error('SYNTHETIC_PRIVATE_CLEANUP_FAILURE'));
    await click(button('Review older copies', area('Local backup')));
    expect(host.querySelector('[role="alert"]')?.textContent).toContain(
      'Review older backup copies'
    );
    expect(host.textContent).not.toContain('SYNTHETIC_PRIVATE_CLEANUP_FAILURE');
  });
  it('requires explicit candidate selection and confirmation before native cleanup', async () => {
    enabledLocal();
    availableCleanup();
    await render();
    await click(button('Review older copies', area('Local backup')));
    const review = area('Older backup copies');
    expect(button('Remove selected', review).disabled).toBe(true);
    expect(checkbox('Permanently remove', review).disabled).toBe(true);
    await click(checkbox('Synthetic old copy A', review));
    expect(button('Remove selected', review).disabled).toBe(true);
    await click(checkbox('Permanently remove', review));
    await click(button('Remove selected', review));
    expect(mocks.invoke).toHaveBeenCalledWith('cleanup_personal_backups', {
      destinationId: 'local',
      token: 'synthetic-preview-token',
      revisionTokens: ['revision-a'],
      confirmed: true,
      cloudDeletionAcknowledged: false,
    });
    expect(area('Older backup copies')).toBeNull();
    expect(host.textContent).toContain(
      'Removed 1 older backup copy; 2.0 KiB logical file bytes removed'
    );
    expect(host.textContent).toContain(
      'Actual free disk space and cloud storage may update separately'
    );
  });
  it('requires separate acknowledgment that cloud clients may propagate deletion', async () => {
    status.config.cloud = {
      ...destination(),
      destination: '/synthetic/cloud',
      enabled: true,
      readableContentAcknowledged: true,
    };
    availableCleanup();
    await render();
    await click(button('Review older copies', area('Cloud-client folder')));
    const review = area('Older backup copies');
    await click(checkbox('Synthetic old copy A', review));
    await click(checkbox('Permanently remove', review));
    expect(button('Remove selected', review).disabled).toBe(true);
    await click(checkbox('I understand my cloud', review));
    expect(button('Remove selected', review).disabled).toBe(false);
    await click(checkbox('Synthetic old copy B', review));
    expect(checkbox('Permanently remove', review).checked).toBe(false);
    expect(checkbox('I understand my cloud', review).checked).toBe(false);
    await click(checkbox('Permanently remove', review));
    await click(checkbox('I understand my cloud', review));
    await click(button('Remove selected', review));
    expect(mocks.invoke).toHaveBeenCalledWith('cleanup_personal_backups', {
      destinationId: 'cloud',
      token: 'synthetic-preview-token',
      revisionTokens: ['revision-a', 'revision-b'],
      confirmed: true,
      cloudDeletionAcknowledged: true,
    });
  });
  it('cancels a cleanup review without any deletion call and resets later selection', async () => {
    enabledLocal();
    availableCleanup();
    await render();
    await click(button('Review older copies', area('Local backup')));
    await click(checkbox('Synthetic old copy A', area('Older backup copies')));
    await click(checkbox('Permanently remove', area('Older backup copies')));
    await click(button('Cancel review'));
    expect(
      mocks.invoke.mock.calls.some(([command]) => command === 'cleanup_personal_backups')
    ).toBe(false);
    await click(button('Review older copies', area('Local backup')));
    expect(checkbox('Synthetic old copy A', area('Older backup copies')).checked).toBe(false);
    expect(checkbox('Permanently remove', area('Older backup copies')).checked).toBe(false);
  });
  it('discards an expired or changed cleanup preview after native rejection', async () => {
    enabledLocal();
    availableCleanup();
    await render();
    await click(button('Review older copies', area('Local backup')));
    await click(checkbox('Synthetic old copy A', area('Older backup copies')));
    await click(checkbox('Permanently remove', area('Older backup copies')));
    mocks.invoke.mockRejectedValueOnce(new Error('SYNTHETIC_PRIVATE_EXPIRED_TOKEN'));
    await click(button('Remove selected'));
    expect(area('Older backup copies')).toBeNull();
    expect(host.querySelector('[role="alert"]')?.textContent).toContain(
      'Remove older backup copies'
    );
    expect(host.textContent).not.toContain('SYNTHETIC_PRIVATE_EXPIRED_TOKEN');
    expect(host.textContent).not.toContain('Removed 1');
  });
  it('reports partial cleanup without treating remaining selected copies as removed', async () => {
    enabledLocal();
    availableCleanup();
    await render();
    await click(button('Review older copies', area('Local backup')));
    await click(checkbox('Synthetic old copy A', area('Older backup copies')));
    await click(checkbox('Permanently remove', area('Older backup copies')));
    mocks.invoke.mockResolvedValueOnce({
      removedCount: 0,
      freedBytes: 1024,
      remainingCount: 1,
      notice: 'PRIVATE_BACKEND_DETAIL',
    });
    await click(button('Remove selected'));
    expect(host.textContent).toContain(
      'Removed 0 older backup copies; 1.0 KiB logical file bytes removed'
    );
    expect(host.textContent).toContain('1 selected copy could not be fully removed');
    expect(host.textContent).not.toContain('PRIVATE_BACKEND_DETAIL');
    expect(host.textContent).toContain('Open folder and inspect any Cleanup pending folders');
    expect(host.textContent).not.toContain('Review again before retrying');
  });
});

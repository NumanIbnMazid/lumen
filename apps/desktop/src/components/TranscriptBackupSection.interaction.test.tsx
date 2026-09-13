// @vitest-environment happy-dom
/**
 * LUM-0269 — the transcript backup section's contract.
 *
 * The bug that produced this feature was silent: a reinstalled machine looked
 * fine and restored nothing. So the properties worth testing are mostly about
 * what the section *says* — a locked device must say it is locked, and a device
 * backing up without a recovery passphrase must say a new machine could not
 * restore it. A section that renders "on" in either state would reproduce the
 * original failure exactly.
 */
import { act } from 'react';
import { type Root, createRoot } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

(globalThis as unknown as { IS_REACT_ACT_ENVIRONMENT: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

const invokeCalls: Array<{ cmd: string; args: unknown }> = [];
let mockState: Record<string, unknown>;
let failSetup = false;
let setupResponse: Promise<unknown> | null = null;

function baseState(over: Record<string, unknown> = {}) {
  return {
    syncConfigured: true,
    keyPresent: false,
    escrowSet: false,
    escrowSetAtMs: null,
    recordingsStayOnDevice: true,
    minPassphraseChars: 10,
    ...over,
  };
}

vi.mock('@tauri-apps/api/core', () => ({
  invoke: vi.fn((cmd: string, args?: unknown) => {
    invokeCalls.push({ cmd, args });
    return Promise.resolve(mockState);
  }),
}));

vi.mock('../lib/invokeWithFeedback.js', () => ({
  invokeWithFeedback: vi.fn((cmd: string, args?: unknown) => {
    invokeCalls.push({ cmd, args });
    if (setupResponse && cmd === 'set_transcript_recovery_passphrase') return setupResponse;
    if (failSetup && cmd === 'set_transcript_recovery_passphrase') {
      return Promise.resolve({ ok: false, error: 'Unlock the existing backup first.' });
    }
    mockState = baseState({
      keyPresent: true,
      escrowSet: true,
      escrowSetAtMs: 1_790_000_000_000,
    });
    return Promise.resolve({ ok: true, data: mockState });
  }),
}));

import { TranscriptBackupSection } from './TranscriptBackupSection.js';

let host: HTMLDivElement;
let root: Root | null = null;

async function render() {
  root = createRoot(host);
  await act(async () => {
    root?.render(<TranscriptBackupSection />);
  });
}

function buttonBy(text: string) {
  return (
    [...document.querySelectorAll('button')].find((b) => b.textContent?.includes(text)) ?? null
  );
}

function click(el: Element | null) {
  expect(el).not.toBeNull();
  act(() => {
    (el as HTMLElement).click();
  });
}

/** For buttons whose handler awaits an IPC round trip. */
async function clickAsync(el: Element | null) {
  expect(el).not.toBeNull();
  await act(async () => {
    (el as HTMLElement).click();
  });
}

function type(id: string, value: string) {
  const input = document.querySelector<HTMLInputElement>(`#${id}`);
  expect(input).not.toBeNull();
  const el = input as HTMLInputElement;
  act(() => {
    const setter = Object.getOwnPropertyDescriptor(window.HTMLInputElement.prototype, 'value')?.set;
    setter?.call(el, value);
    el.dispatchEvent(new Event('input', { bubbles: true }));
  });
}

beforeEach(() => {
  invokeCalls.length = 0;
  failSetup = false;
  setupResponse = null;
  mockState = baseState();
  host = document.createElement('div');
  document.body.appendChild(host);
});

afterEach(() => {
  act(() => root?.unmount());
  root = null;
  host.remove();
});

describe('TranscriptBackupSection', () => {
  it('tells a freshly reinstalled device that it is locked, not that it is fine', async () => {
    await render();
    const text = document.body.textContent ?? '';
    expect(text).toContain('Locked');
    expect(text).not.toContain('a new device can restore them');
    expect(buttonBy('Unlock')).not.toBeNull();
  });

  it('offers first-time setup without requiring destructive reset or claiming escrow absence', async () => {
    await render();
    expect(buttonBy('Unlock')).not.toBeNull();
    click(buttonBy('Set up backup'));
    expect(document.querySelector('input[type="checkbox"]')).toBeNull();
    expect(document.body.textContent).toContain(
      'If you already set a passphrase on another device'
    );
    type('transcript-passphrase', 'synthetic first backup');
    type('transcript-passphrase-confirm', 'synthetic first backup');
    await clickAsync(buttonBy('Save recovery passphrase'));
    expect(invokeCalls.filter((c) => c.cmd !== 'get_transcript_backup_state')).toEqual([
      { cmd: 'set_transcript_recovery_passphrase', args: { passphrase: 'synthetic first backup' } },
    ]);
    expect(document.body.textContent).toContain('a new device can restore them');
  });

  it('keeps a rejected setup locked, clears its secrets and retains the unlock route', async () => {
    failSetup = true;
    await render();
    click(buttonBy('Set up backup'));
    type('transcript-passphrase', 'synthetic rejected setup');
    type('transcript-passphrase-confirm', 'synthetic rejected setup');
    await clickAsync(buttonBy('Save recovery passphrase'));
    expect(document.body.textContent).toContain('Locked');
    expect(document.body.textContent).not.toContain('a new device can restore them');
    expect(document.querySelector<HTMLInputElement>('#transcript-passphrase')?.value).toBe('');
    expect(document.querySelector<HTMLInputElement>('#transcript-passphrase-confirm')?.value).toBe(
      ''
    );
    expect(invokeCalls.some((c) => c.cmd === 'reset_transcript_key')).toBe(false);
    click(buttonBy('Back'));
    click(buttonBy('Unlock'));
    expect(document.querySelector('#transcript-unlock')).not.toBeNull();
  });

  it('keeps setup pending until the backend succeeds and blocks duplicate submissions', async () => {
    let resolveSetup: ((value: unknown) => void) | undefined;
    setupResponse = new Promise((resolve) => {
      resolveSetup = resolve;
    });
    await render();
    click(buttonBy('Set up backup'));
    type('transcript-passphrase', 'synthetic pending setup');
    type('transcript-passphrase-confirm', 'synthetic pending setup');
    click(buttonBy('Save recovery passphrase'));
    expect(buttonBy('Saving…')?.disabled).toBe(true);
    expect(buttonBy('Back')?.disabled).toBe(true);
    expect(document.body.textContent).toContain('Locked');
    click(buttonBy('Saving…'));
    expect(invokeCalls.filter((c) => c.cmd === 'set_transcript_recovery_passphrase')).toHaveLength(
      1
    );
    await act(async () => {
      resolveSetup?.({ ok: true, data: baseState({ keyPresent: true, escrowSet: true }) });
    });
    expect(document.body.textContent).toContain('a new device can restore them');
    expect(document.querySelector('#transcript-passphrase')).toBeNull();
  });

  it('does not offer backup setup before cloud sync is configured', async () => {
    mockState = baseState({ syncConfigured: false });
    await render();
    expect(buttonBy('Set up backup')).toBeNull();
    expect(buttonBy('Unlock')).toBeNull();
  });

  it('says plainly that recordings are not backed up', async () => {
    await render();
    expect(document.body.textContent ?? '').toContain('Audio recordings are not backed up');
  });

  it('warns when transcripts back up but no passphrase could restore them', async () => {
    mockState = baseState({ keyPresent: true });
    await render();
    const text = document.body.textContent ?? '';
    expect(text).toContain('no recovery passphrase');
    expect(text).toContain('only ever be read by this machine');
  });

  it('reports the healthy state only when a key and an escrow both exist', async () => {
    mockState = baseState({ keyPresent: true, escrowSet: true, escrowSetAtMs: 1_790_000_000_000 });
    await render();
    expect(document.body.textContent ?? '').toContain('a new device can restore them');
  });

  it('unlocks with the passphrase the previous device set', async () => {
    await render();
    click(buttonBy('Unlock'));
    type('transcript-unlock', 'correct horse battery');
    await clickAsync(buttonBy('Unlock transcripts'));
    expect(invokeCalls.find((c) => c.cmd === 'restore_transcript_key')?.args).toEqual({
      passphrase: 'correct horse battery',
    });
  });

  it('gates the new passphrase on length and confirmation', async () => {
    mockState = baseState({ keyPresent: true });
    await render();
    click(buttonBy('Set passphrase'));

    type('transcript-passphrase', 'short');
    expect(buttonBy('Save recovery passphrase')?.disabled).toBe(true);

    type('transcript-passphrase', 'a long enough passphrase');
    expect(buttonBy('Save recovery passphrase')?.disabled).toBe(true); // no confirmation yet

    type('transcript-passphrase-confirm', 'a different passphrase');
    expect(document.body.textContent ?? '').toContain('do not match yet');
    expect(buttonBy('Save recovery passphrase')?.disabled).toBe(true);

    type('transcript-passphrase-confirm', 'a long enough passphrase');
    expect(buttonBy('Save recovery passphrase')?.disabled).toBe(false);
    await clickAsync(buttonBy('Save recovery passphrase'));
    expect(invokeCalls.find((c) => c.cmd === 'set_transcript_recovery_passphrase')?.args).toEqual({
      passphrase: 'a long enough passphrase',
    });
  });

  it('will not start over until the permanent loss is acknowledged', async () => {
    await render();
    click(buttonBy('Unlock'));
    click(buttonBy('I have lost my passphrase'));
    expect(document.body.textContent ?? '').toContain('It does not recover the old ones');

    type('transcript-reset', 'a long enough passphrase');
    type('transcript-reset-confirm', 'a long enough passphrase');
    // Everything else is satisfied; only the acknowledgement is missing.
    expect(buttonBy('Start over with a new key')?.disabled).toBe(true);

    const ack = document.querySelector<HTMLInputElement>('input[type="checkbox"]');
    expect(ack?.checked).toBe(false);
    click(ack);
    expect(buttonBy('Start over with a new key')?.disabled).toBe(false);

    await clickAsync(buttonBy('Start over with a new key'));
    expect(invokeCalls.find((c) => c.cmd === 'reset_transcript_key')?.args).toEqual({
      passphrase: 'a long enough passphrase',
      orphanExistingBackups: true,
    });
  });

  it('hides itself rather than rendering a broken control when the backend lacks the command', async () => {
    const core = await import('@tauri-apps/api/core');
    vi.mocked(core.invoke).mockRejectedValueOnce(new Error('unknown command'));
    await render();
    expect(document.querySelector('section')).toBeNull();
  });
});

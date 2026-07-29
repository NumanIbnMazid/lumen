// @vitest-environment happy-dom
/**
 * LUM-0079 — the explicit-consent contract of the voiceprint opt-in:
 * verbatim copy rendered, checkbox never pre-ticked, Enable gated on
 * checkbox + profile, exact IPC payloads, one-click withdrawal.
 */
import { act } from 'react';
import { type Root, createRoot } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

(globalThis as unknown as { IS_REACT_ACT_ENVIRONMENT: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

const invokeCalls: Array<{ cmd: string; args: unknown }> = [];
let mockState: Record<string, unknown>;

function baseState(over: Record<string, unknown> = {}) {
  return {
    consentText:
      '**Sync your voice across your devices**\n\nA voiceprint is **biometric data** here.\n\n- This covers **your own voice only**. Voices of other people are **never** synced to the cloud.\n- You can **turn this off and delete the cloud copy at any time** in Settings.\n\n☐ I explicitly consent to Lumen creating and syncing an encrypted voiceprint of my\nvoice as described above.',
    consentVersion: 'voiceprint-sync-v1',
    consented: false,
    grantedAtMs: null,
    consentedAppVersion: null,
    selfProfileId: null,
    profiles: [
      { id: 'vp-me', name: 'Numan', isSelf: false },
      { id: 'vp-colleague', name: 'Rahim', isSelf: false },
    ],
    egressArmed: false,
    pendingWipes: 0,
    ...over,
  };
}

vi.mock('@tauri-apps/api/core', () => ({
  invoke: vi.fn((cmd: string, args?: unknown) => {
    invokeCalls.push({ cmd, args });
    if (cmd === 'enable_voiceprint_sync') {
      mockState = baseState({
        consented: true,
        grantedAtMs: 1_790_000_000_000,
        selfProfileId: (args as { selfProfileId: string }).selfProfileId,
      });
    }
    if (cmd === 'disable_voiceprint_sync') {
      mockState = baseState({ pendingWipes: 1 });
    }
    return Promise.resolve(mockState);
  }),
}));

import { VoiceprintSyncSection } from './VoiceprintSyncSection.js';

let host: HTMLDivElement;
let root: Root | null = null;

async function render() {
  root = createRoot(host);
  await act(async () => {
    root?.render(<VoiceprintSyncSection />);
  });
}

function click(el: Element | null) {
  expect(el).not.toBeNull();
  act(() => {
    (el as HTMLElement).click();
  });
}

beforeEach(() => {
  invokeCalls.length = 0;
  mockState = baseState();
  host = document.createElement('div');
  document.body.appendChild(host);
});

afterEach(() => {
  act(() => root?.unmount());
  root = null;
  host.remove();
});

describe('VoiceprintSyncSection', () => {
  it('renders the consent promises verbatim and never pre-ticks the checkbox', async () => {
    await render();
    click(document.querySelector('button')); // "Set up voice sync"
    const text = document.body.textContent ?? '';
    for (const promise of [
      'your own voice only',
      'never synced to the cloud',
      'turn this off and delete the cloud copy at any time',
      'I explicitly consent',
    ]) {
      expect(text).toContain(promise);
    }
    const checkbox = document.querySelector<HTMLInputElement>('input[type="checkbox"]');
    expect(checkbox?.checked).toBe(false);
  });

  it('walks copy → passphrase → enable, gating each step, then sends both payloads', async () => {
    await render();
    click(
      [...document.querySelectorAll('button')].find((b) =>
        b.textContent?.includes('Set up voice sync')
      ) ?? null
    );
    const byText = (t: string) =>
      [...document.querySelectorAll('button')].find((b) =>
        b.textContent?.includes(t)
      ) as HTMLButtonElement;

    // Step 1: Continue gated on checkbox AND profile.
    expect(byText('Continue').disabled).toBe(true);
    act(() => {
      document.querySelector<HTMLInputElement>('input[type="checkbox"]')?.click();
    });
    expect(byText('Continue').disabled).toBe(true);
    const select = document.querySelector<HTMLSelectElement>('select');
    act(() => {
      const setter = Object.getOwnPropertyDescriptor(HTMLSelectElement.prototype, 'value')?.set;
      setter?.call(select, 'vp-me');
      select?.dispatchEvent(new Event('change', { bubbles: true }));
    });
    expect(byText('Continue').disabled).toBe(false);
    click(byText('Continue'));

    // Step 2: passphrase gated on length + match.
    const setField = (id: string, value: string) => {
      const input = document.getElementById(id) as HTMLInputElement;
      act(() => {
        const setter = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value')?.set;
        setter?.call(input, value);
        input.dispatchEvent(new Event('input', { bubbles: true }));
      });
    };
    expect(byText('Enable voice sync').disabled).toBe(true);
    setField('voiceprint-passphrase', 'short');
    setField('voiceprint-passphrase-confirm', 'short');
    expect(byText('Enable voice sync').disabled).toBe(true); // too short
    setField('voiceprint-passphrase', 'long-enough-secret');
    setField('voiceprint-passphrase-confirm', 'different-secret');
    expect(byText('Enable voice sync').disabled).toBe(true); // mismatch
    setField('voiceprint-passphrase-confirm', 'long-enough-secret');
    expect(byText('Enable voice sync').disabled).toBe(false);

    await act(async () => {
      byText('Enable voice sync').click();
    });
    expect(invokeCalls.find((c) => c.cmd === 'enable_voiceprint_sync')?.args).toEqual({
      selfProfileId: 'vp-me',
    });
    expect(invokeCalls.find((c) => c.cmd === 'set_voiceprint_recovery_passphrase')?.args).toEqual({
      passphrase: 'long-enough-secret',
    });
    expect(document.body.textContent).toContain('On — your encrypted voiceprint');
  });

  it('withdrawal is one click and surfaces the pending cloud deletion', async () => {
    mockState = baseState({
      consented: true,
      grantedAtMs: 1_790_000_000_000,
      selfProfileId: 'vp-me',
      profiles: [{ id: 'vp-me', name: 'Numan', isSelf: true }],
    });
    await render();
    const off = [...document.querySelectorAll('button')].find((b) =>
      b.textContent?.includes('Turn off & delete cloud copy')
    );
    await act(async () => {
      (off as HTMLElement).click();
    });
    expect(invokeCalls.map((c) => c.cmd)).toContain('disable_voiceprint_sync');
    expect(document.body.textContent).toContain('Off — your voiceprint never leaves this device.');
    expect(document.body.textContent).toContain('queued and retried');
  });

  /**
   * LUM-0155. A queued wipe means the cloud copy is STILL THERE. The panel used
   * to describe that in muted grey as "deletion is queued", which reads as a
   * routine progress note. The user has just been told the cloud copy is
   * deleted; until the server confirms, that is not yet true and the surface
   * must say so in the same words the log does.
   */
  it('says plainly that a queued wipe means the cloud copy is not erased yet', async () => {
    mockState = baseState({ consented: true, selfProfileId: 'vp-me', pendingWipes: 1 });
    await render();
    const text = document.body.textContent ?? '';
    expect(text).toContain('Deletion not confirmed yet');
    expect(text).toContain('has not been erased');
    const notice = [...document.querySelectorAll('output')].find((o) =>
      o.textContent?.includes('Deletion not confirmed yet')
    );
    expect(notice).toBeDefined();
    // Warn styling, not the muted informational grey it used to carry.
    expect((notice as HTMLElement).style.color).toContain('lumen-status-warn-text');
  });

  it('states plainly when cloud upload is not armed', async () => {
    mockState = baseState({
      consented: true,
      selfProfileId: 'vp-me',
      profiles: [{ id: 'vp-me', name: 'Numan', isSelf: true }],
      egressArmed: false,
    });
    await render();
    expect(document.body.textContent).toContain('not armed yet');
  });

  /**
   * LUM-0149 rule 3. `withdraw_voiceprint_sync` does not clear
   * `app_meta.self_voice_profile_id`, so a withdrawn user still reports a
   * `selfProfileId`. A re-grant must still be a full deliberate act: empty
   * picker, Enable gated until the user picks again.
   */
  it('never pre-selects a profile when consent is not active', async () => {
    mockState = baseState({ consented: false, selfProfileId: 'vp-me' });
    await render();
    click(
      [...document.querySelectorAll('button')].find((b) =>
        b.textContent?.includes('Set up voice sync')
      ) ?? null
    );
    expect(document.querySelector<HTMLSelectElement>('select')?.value).toBe('');

    const byText = (t: string) =>
      [...document.querySelectorAll('button')].find((b) =>
        b.textContent?.includes(t)
      ) as HTMLButtonElement;
    act(() => {
      document.querySelector<HTMLInputElement>('input[type="checkbox"]')?.click();
    });
    // Checkbox alone must not be enough — the profile answer was not inherited.
    expect(byText('Continue').disabled).toBe(true);
  });

  /**
   * The not-armed fact must be disclosed BEFORE the affirmative act, not only
   * on the post-consent panel: consenting today records consent and uploads
   * nothing, and an Art. 9(2)(a) disclosure that omits that is incomplete.
   */
  it('warns before consent that nothing will upload yet', async () => {
    mockState = baseState({ egressArmed: false });
    await render();
    click(
      [...document.querySelectorAll('button')].find((b) =>
        b.textContent?.includes('Set up voice sync')
      ) ?? null
    );
    const text = document.body.textContent ?? '';
    expect(text).toContain('Nothing will upload yet.');
    expect(text).toContain('not armed in this build');
  });

  it('omits the not-armed warning once egress is armed', async () => {
    mockState = baseState({ egressArmed: true });
    await render();
    click(
      [...document.querySelectorAll('button')].find((b) =>
        b.textContent?.includes('Set up voice sync')
      ) ?? null
    );
    expect(document.body.textContent).not.toContain('Nothing will upload yet.');
  });
});

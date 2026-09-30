/**
 * LUM-0302 — Speaker Studio keeps rare and destructive actions out of the way:
 * resetting the whole library is a named section at the end of the page, a
 * profile's merge waits behind its question, and Delete is a quiet control
 * that opens a confirmation.
 */
import { act } from 'react';
import { type Root, createRoot } from 'react-dom/client';
import { MemoryRouter } from 'react-router-dom';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

(globalThis as unknown as { IS_REACT_ACT_ENVIRONMENT: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

const PROFILES = [
  {
    id: 'vp1',
    name: 'Mina',
    sessionsAttended: 3,
    totalSegments: 40,
    totalSpeakingMs: 120_000,
    firstSeenAt: 1,
    lastSeenAt: 2,
  },
  {
    id: 'vp2',
    name: 'Rahim',
    sessionsAttended: 1,
    totalSegments: 12,
    totalSpeakingMs: 30_000,
    firstSeenAt: 1,
    lastSeenAt: 2,
  },
];

let profilesShown = PROFILES;

vi.mock('../lib/invokeWithFeedback.js', () => ({
  invokeWithFeedback: vi.fn(async (cmd: string) => {
    if (cmd === 'list_voice_library_profiles') return { ok: true, data: profilesShown };
    if (cmd === 'get_voice_profile_sessions' || cmd === 'get_voice_profile_speakers') {
      return { ok: true, data: [] };
    }
    return { ok: true, data: undefined };
  }),
}));
vi.mock('@tauri-apps/api/event', () => ({
  listen: vi.fn(async () => () => {}),
}));
vi.mock('../components/AcousticEngineDiagnostics.js', () => ({
  AcousticEngineDiagnostics: () => null,
}));

import { VoicesLibraryPage } from './VoicesLibrary.js';

let host: HTMLDivElement;
let root: Root;

beforeEach(() => {
  host = document.createElement('div');
  document.body.appendChild(host);
  root = createRoot(host);
});

afterEach(() => {
  act(() => root.unmount());
  host.remove();
  profilesShown = PROFILES;
});

async function renderPage() {
  await act(async () => {
    root.render(
      <MemoryRouter>
        <VoicesLibraryPage />
      </MemoryRouter>
    );
  });
  // Profiles, then the selected profile's sessions and speakers.
  for (let i = 0; i < 4; i++) {
    await act(async () => {
      await Promise.resolve();
    });
  }
}

function buttonNamed(name: string | RegExp): HTMLButtonElement | undefined {
  return Array.from(host.querySelectorAll('button')).find((button) =>
    typeof name === 'string'
      ? button.textContent?.trim() === name
      : name.test(button.textContent ?? '')
  );
}

describe('Speaker Studio layout (LUM-0302)', () => {
  it('keeps the library reset in its own section at the end of the page', async () => {
    await renderPage();
    const heading = host.querySelector('h1');
    expect(heading?.textContent).toContain('Speaker Studio');
    // Nothing destructive sits beside the page title.
    const header = heading?.closest('header') ?? heading?.parentElement?.parentElement;
    expect(header?.textContent).not.toContain('Reset all voice data');

    const section = host.querySelector('section[aria-labelledby="voice-data-reset-heading"]');
    expect(section?.querySelector('h2')?.textContent).toBe('Reset all voice data');
    const sections = Array.from(host.querySelectorAll('.glass'));
    expect(sections.at(-1)).toBe(section);

    await act(async () => buttonNamed('Reset all voice data…')?.click());
    expect(buttonNamed('Yes, wipe everything')).toBeDefined();
  });

  it('asks before showing the merge controls for a profile', async () => {
    await renderPage();
    const toggle = buttonNamed(/Same person as another profile\?/);
    expect(toggle?.getAttribute('aria-expanded')).toBe('false');
    const panel = host.querySelector<HTMLElement>('#voice-profile-merge');
    expect(panel?.hidden).toBe(true);

    await act(async () => toggle?.click());
    expect(toggle?.getAttribute('aria-expanded')).toBe('true');
    expect(panel?.hidden).toBe(false);
  });

  it('keeps the voice explanation to one line once the library has voices', async () => {
    await renderPage();
    const toggle = buttonNamed(/How Lumen identifies voices/);
    expect(toggle?.getAttribute('aria-expanded')).toBe('false');
    await act(async () => toggle?.click());
    expect(toggle?.getAttribute('aria-expanded')).toBe('true');
  });

  it('opens the voice explanation while the library is empty', async () => {
    profilesShown = [];
    await renderPage();
    expect(buttonNamed(/How Lumen identifies voices/)?.getAttribute('aria-expanded')).toBe('true');
  });

  it('offers Delete as a quiet control that opens a confirmation', async () => {
    await renderPage();
    const remove = buttonNamed('Delete…');
    expect(remove).toBeDefined();
    expect(remove?.classList.contains('lumen-btn-danger')).toBe(false);
    await act(async () => remove?.click());
    expect(host.ownerDocument.querySelector('dialog[open]')).not.toBeNull();
  });
});

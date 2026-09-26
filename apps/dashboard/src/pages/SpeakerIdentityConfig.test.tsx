// @vitest-environment happy-dom
import { act } from 'react';
import { createRoot } from 'react-dom/client';
import { MemoryRouter } from 'react-router-dom';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { UserConfigOverrideModal } from '../components/users/UserConfigOverrideModal.js';
import {
  fetchUserConfigOverride,
  setUserConfigOverride,
  updateGlobalConfig,
} from '../lib/admin-api.js';
import { ConfigPage } from './ConfigPage.js';

vi.mock('../lib/admin-api.js', () => ({
  fetchUserConfigOverride: vi.fn(async () => ({
    override: { speakerIdentitySource: 'vendor', maxSpeakers: 7 },
  })),
  setUserConfigOverride: vi.fn(async () => ({})),
  updateGlobalConfig: vi.fn(async () => ({})),
}));
vi.mock('../hooks/useAdminData.js', () => ({
  useAdminData: () => ({
    data: { config: { speakerIdentitySource: 'vendor', maxSpeakers: 7 }, rateCards: [] },
    loading: false,
    reload: vi.fn(async () => {}),
  }),
}));
vi.mock('../components/RetentionStatusCard.js', () => ({ RetentionStatusCard: () => null }));
vi.mock('../components/ui/AdminGuide.js', () => ({
  AdminGuidePanel: () => null,
  AdminHelpButton: () => null,
  AdminGuideCallout: () => null,
}));

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
const host = document.createElement('div');
document.body.appendChild(host);
let root = createRoot(host);
afterEach(() => {
  act(() => root.unmount());
  root = createRoot(host);
  vi.clearAllMocks();
});

async function chooseInheritedAndSave(label: string) {
  const select = host.querySelector<HTMLSelectElement>('select[aria-label="Speaker diarization"]');
  if (!select) throw new Error('mode control missing');
  expect(select.value).toBe('vendor');
  await act(async () => {
    select.value = '';
    select.dispatchEvent(new Event('change', { bubbles: true }));
  });
  const save = Array.from(host.querySelectorAll('button')).find(
    (button) => button.textContent === label
  );
  if (!save) throw new Error('save missing');
  await act(async () => save.click());
}

describe('speaker mode inheritance controls', () => {
  it('serializes clearing a loaded global mode without clearing other settings', async () => {
    await act(async () =>
      root.render(
        <MemoryRouter>
          <ConfigPage />
        </MemoryRouter>
      )
    );
    await chooseInheritedAndSave('Save changes');
    expect(updateGlobalConfig).toHaveBeenCalledOnce();
    expect(updateGlobalConfig).toHaveBeenCalledWith(
      expect.objectContaining({ speakerIdentitySource: null, maxSpeakers: 7 })
    );
  });

  it('serializes clearing a loaded user mode without clearing other overrides', async () => {
    await act(async () =>
      root.render(
        <UserConfigOverrideModal
          open
          userId="synthetic"
          rateCards={[]}
          onClose={vi.fn()}
          onSaved={vi.fn()}
        />
      )
    );
    expect(fetchUserConfigOverride).toHaveBeenCalledWith('synthetic');
    await chooseInheritedAndSave('Save override');
    expect(setUserConfigOverride).toHaveBeenCalledOnce();
    expect(setUserConfigOverride).toHaveBeenCalledWith('synthetic', {
      speakerIdentitySource: null,
      maxSpeakers: 7,
    });
  });
});

// @vitest-environment happy-dom
import { act } from 'react';
import { createRoot } from 'react-dom/client';
import { MemoryRouter, useLocation } from 'react-router-dom';
import { expect, it } from 'vitest';
import { settingsTabFromLocation } from '../lib/settingsNavigation.js';
import { HelpGuide } from './HelpGuide.js';

(globalThis as unknown as { IS_REACT_ACT_ENVIRONMENT: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

it('offers offline guidance and working links to the existing settings tabs', () => {
  const container = document.createElement('div');
  const root = createRoot(container);
  function Location() {
    const location = useLocation();
    return <output>{settingsTabFromLocation(location.search, location.hash, null)}</output>;
  }
  try {
    act(() =>
      root.render(
        <MemoryRouter>
          <HelpGuide />
          <Location />
        </MemoryRouter>
      )
    );
    expect(container.textContent).toContain('recording only');
    expect(container.textContent).toContain('subscription is not an API key');
    expect(container.textContent).toContain('storage client confirms remote upload');
    for (const link of container.querySelectorAll('a')) {
      act(() => link.dispatchEvent(new MouseEvent('click', { bubbles: true, button: 0 })));
      const expected = new URL(link.href).searchParams.get('tab');
      expect(container.querySelector('output')?.textContent).toBe(expected);
    }
  } finally {
    act(() => root.unmount());
  }
});

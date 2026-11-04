import { invoke } from '@tauri-apps/api/core';
import { expect, it, vi } from 'vitest';
import { type TowlineTransfer, httpsOrigin, reviewedActions, towline } from './towline.js';
vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }));
it.each([
  'http://tasks.example',
  'https://user:pass@tasks.example',
  'https://tasks.example/tug/one',
  'https://tasks.example?token=x',
  'https://tasks.example#fragment',
  'javascript:alert(1)',
])('rejects unsafe task app origin %s before navigation', async (appOrigin) => {
  vi.mocked(invoke).mockClear();
  expect(() => towline.openTask({ appOrigin, taskId: 'task' } as TowlineTransfer)).toThrow();
  expect(invoke).not.toHaveBeenCalled();
});
it('keeps duplicate full action occurrence stable when other actions move and follows Rust Unicode whitespace', () => {
  const actions = reviewedActions(['Repeat\u0085this', 'Other', 'Repeat this', 'Repeat\ufeffthis']);
  expect(actions.map((a) => a.occurrence)).toEqual([0, 0, 1, 0]);
  expect(reviewedActions(['Other', 'Repeat this', 'Repeat this']).map((a) => a.occurrence)).toEqual(
    [0, 0, 1]
  );
  expect(httpsOrigin(' https://tasks.example/ ')).toBe('https://tasks.example');
});

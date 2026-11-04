import { describe, expect, it } from 'vitest';
import { lumenSourceRoute } from './lumenSourceLink.js';
const id = '00000000-0000-4000-8000-000000000001';
describe('Lumen source links', () => {
  it('routes only the exact meeting and optional transcript timestamp', () => {
    expect(lumenSourceRoute(`lumen://meeting/${id}`)).toBe(`/sessions/${id}`);
    expect(lumenSourceRoute(`lumen://meeting/${id}?t=45000`)).toBe(`/sessions/${id}/echo?t=45000`);
    expect(lumenSourceRoute(`lumen://meeting/${id}?t=604800000`)).toBe(
      `/sessions/${id}/echo?t=604800000`
    );
  });
  it.each([
    `https://meeting/${id}`,
    `lumen://other/${id}`,
    `lumen://user@meeting/${id}`,
    `lumen://meeting:80/${id}`,
    `lumen://meeting/${id}/extra`,
    `lumen://meeting/${id}#fragment`,
    `lumen://meeting/${id}?t=-1`,
    `lumen://meeting/${id}?t=1.5`,
    `lumen://meeting/${id}?t=01`,
    `lumen://meeting/${id}?t=604800001`,
    `lumen://meeting/${id}?t=1&token=private`,
    `lumen://meeting/${id}?t=1&t=2`,
    `lumen://meeting/%30${id.slice(1)}`,
    `lumen://meeting/${id}\n`,
    'lumen://meeting/not-an-id',
    null,
  ])('refuses an invalid or expanded navigation request', (value) => {
    expect(lumenSourceRoute(value)).toBeNull();
  });
});

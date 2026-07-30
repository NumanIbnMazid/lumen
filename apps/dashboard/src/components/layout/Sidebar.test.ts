import { describe, expect, it } from 'vitest';
import { storeBackendLabel } from './Sidebar.js';

describe('storeBackendLabel', () => {
  it('describes durable, temporary, and unavailable storage without guessing', () => {
    expect(storeBackendLabel('postgres')).toBe('PostgreSQL store');
    expect(storeBackendLabel('memory')).toBe('Temporary in-memory store');
    expect(storeBackendLabel('unknown')).toBe('Storage status unavailable');
  });
});

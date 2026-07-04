import { describe, expect, it } from 'vitest';
import { loadEnv } from '../env.js';
import { createControlPlaneStore } from './factory.js';
import { InMemoryStore } from './memory.js';

describe('createControlPlaneStore', () => {
  it('falls back to in-memory when postgres is unreachable in non-production', async () => {
    const prev = process.env.NODE_ENV;
    process.env.NODE_ENV = 'development';
    try {
      const { store, backend } = await createControlPlaneStore(
        loadEnv({
          DATABASE_URL:
            'postgresql://postgres:secret@db.invalid-host-for-test.example:5432/postgres',
        })
      );
      expect(backend).toBe('memory');
      expect(store).toBeInstanceOf(InMemoryStore);
    } finally {
      process.env.NODE_ENV = prev;
    }
  });
});

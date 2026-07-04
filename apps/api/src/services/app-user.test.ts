import { describe, expect, it } from 'vitest';
import { InMemoryStore } from '../db/memory.js';
import { ensureAppUser } from './app-user.js';

describe('ensureAppUser', () => {
  it('creates app_user on first auth for a Supabase uuid', async () => {
    const store = new InMemoryStore();
    const userId = '550e8400-e29b-41d4-a716-446655440000';
    await ensureAppUser(store, {
      userId,
      isAdmin: false,
      email: 'dev@example.com',
    });
    const row = await store.getAppUser(userId);
    expect(row?.email).toBe('dev@example.com');
    expect(row?.status).toBe('active');
  });

  it('is idempotent', async () => {
    const store = new InMemoryStore();
    const userId = '550e8400-e29b-41d4-a716-446655440001';
    await ensureAppUser(store, { userId, isAdmin: false, email: 'a@b.com' });
    await ensureAppUser(store, { userId, isAdmin: false, email: 'other@c.com' });
    const row = await store.getAppUser(userId);
    expect(row?.email).toBe('a@b.com');
  });

  it('skips non-uuid dev tokens', async () => {
    const store = new InMemoryStore();
    await ensureAppUser(store, { userId: 'pro_user', isAdmin: false });
    expect(await store.getAppUser('pro_user')).toBeNull();
  });
});

import { describe, expect, it } from 'vitest';
import { InMemoryStore } from '../db/memory.js';
import { recordAudit } from './audit.js';

describe('recordAudit', () => {
  it('drops non-uuid dev admin actor ids for postgres compatibility', async () => {
    const store = new InMemoryStore();
    await recordAudit(store, {
      actorUserId: 'admin_user',
      action: 'vendor.sync_speechmatics',
      target: 'vbs_test',
    });
    const log = await store.listAuditLog(1);
    expect(log[0]?.actorUserId).toBeNull();
  });

  it('keeps supabase uuid actors', async () => {
    const store = new InMemoryStore();
    const uuid = '26e3d5a9-a9ef-4705-9f32-4b50033fd71d';
    await recordAudit(store, {
      actorUserId: uuid,
      action: 'test',
    });
    const log = await store.listAuditLog(1);
    expect(log[0]?.actorUserId).toBe(uuid);
  });
});

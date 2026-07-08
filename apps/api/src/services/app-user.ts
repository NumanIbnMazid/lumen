import type { AuthedUser } from '../auth/verifier.js';
import type { ControlPlaneStore } from '../db/port.js';
import { isPersistableUserId } from '../db/user-id.js';

function resolveEmail(user: AuthedUser): string {
  const raw = user.email?.trim();
  if (raw && /^[^\s@]+@[^\s@]+\.[^\s@]+$/.test(raw)) return raw;
  const slug = user.userId.replace(/-/g, '').slice(0, 20);
  return `user+${slug}@users.lumen.cloud`;
}

/**
 * First authenticated cloud request for a Supabase user may arrive before
 * dashboard billing flows create `app_user`. Provision a row so usage rollups
 * and FK-backed tables can be written safely.
 */
export async function ensureAppUser(store: ControlPlaneStore, user: AuthedUser): Promise<void> {
  if (!isPersistableUserId(user.userId)) return;
  const existing = await store.getAppUser(user.userId);
  if (existing) return;
  await store.upsertAppUser({
    id: user.userId,
    email: resolveEmail(user),
    status: 'active',
    createdAt: Date.now(),
    byokEnabled: false,
  });
}

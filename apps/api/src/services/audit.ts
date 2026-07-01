import type { ControlPlaneStore } from '../db/port.js';
import { isPersistableUserId } from '../db/user-id.js';

export async function recordAudit(
  store: ControlPlaneStore,
  args: {
    actorUserId: string | null;
    action: string;
    target?: string | null;
    detail?: Record<string, unknown> | null;
  }
): Promise<void> {
  const actorUserId =
    args.actorUserId && isPersistableUserId(args.actorUserId) ? args.actorUserId : null;
  await store.appendAudit({
    actorUserId,
    action: args.action,
    target: args.target ?? null,
    detail: args.detail ?? null,
  });
}

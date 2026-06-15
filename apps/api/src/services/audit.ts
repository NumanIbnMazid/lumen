import type { ControlPlaneStore } from '../db/port.js';

export async function recordAudit(
  store: ControlPlaneStore,
  args: {
    actorUserId: string | null;
    action: string;
    target?: string | null;
    detail?: Record<string, unknown> | null;
  }
): Promise<void> {
  await store.appendAudit({
    actorUserId: args.actorUserId,
    action: args.action,
    target: args.target ?? null,
    detail: args.detail ?? null,
  });
}

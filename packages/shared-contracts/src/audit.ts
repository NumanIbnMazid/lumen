import { z } from 'zod';
import { EpochMs } from './primitives.js';

export const AuditLogEntry = z.object({
  id: z.number().int().positive(),
  actorUserId: z.string().nullable(),
  action: z.string().min(1),
  target: z.string().nullable(),
  detail: z.record(z.string(), z.unknown()).nullable(),
  createdAt: EpochMs,
});
export type AuditLogEntry = z.infer<typeof AuditLogEntry>;

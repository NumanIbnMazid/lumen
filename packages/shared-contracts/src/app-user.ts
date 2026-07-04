import { z } from 'zod';
import { EpochMs } from './primitives.js';

export const APP_USER_STATUSES = ['active', 'suspended', 'deleted'] as const;
export const AppUserStatus = z.enum(APP_USER_STATUSES);
export type AppUserStatus = z.infer<typeof AppUserStatus>;

export const AppUser = z.object({
  id: z.string().min(1),
  email: z.string().email(),
  status: AppUserStatus,
  createdAt: EpochMs,
});
export type AppUser = z.infer<typeof AppUser>;

import { invoke } from '@tauri-apps/api/core';

import { presentAppError } from './globalErrorHandlers.js';

export type InvokeOk<T> = { ok: true; data: T };
export type InvokeFail = { ok: false };
export type InvokeResult<T> = InvokeOk<T> | InvokeFail;

/**
 * Invokes a Tauri command; on failure shows the standard error dialog and returns `{ ok: false }`.
 * Use everywhere an `invoke` failure should be visible to the user.
 */
export async function invokeWithFeedback<T>(
  cmd: string,
  args?: Record<string, unknown>
): Promise<InvokeResult<T>> {
  try {
    const data = await invoke<T>(cmd, args as never);
    return { ok: true, data };
  } catch (e) {
    presentAppError(e, { command: cmd });
    return { ok: false };
  }
}

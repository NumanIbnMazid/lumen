/** True when running inside a Tauri webview (not Vitest / plain browser). */
export function isTauriRuntime(): boolean {
  return typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window;
}

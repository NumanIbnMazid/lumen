/** Mirrors Rust `ipc::diagnostics::DiagnosticInfo` (camelCase). */
export interface DiagnosticInfo {
  appVersion: string;
  platform: string;
  arch: string;
  bundleIdentifier: string;
  logDirectory: string | null;
  primaryLogFileHint: string | null;
}

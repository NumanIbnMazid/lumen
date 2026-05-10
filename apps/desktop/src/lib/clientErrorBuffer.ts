const MAX = 40;
const entries: string[] = [];

export function recordClientError(line: string): void {
  const ts = new Date().toISOString();
  entries.push(`[${ts}] ${line}`);
  while (entries.length > MAX) entries.shift();
}

export function getRecentClientErrors(): string {
  return entries.length ? entries.join('\n') : '(no recent UI errors captured)';
}

export function clearClientErrorBuffer(): void {
  entries.length = 0;
}

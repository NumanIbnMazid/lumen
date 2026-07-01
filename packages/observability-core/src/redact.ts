const SENSITIVE_KEY = /token|secret|password|authorization|api[_-]?key|jwt|bearer/i;

export function redactMetadata(
  input: Record<string, unknown> | undefined | null
): Record<string, string | number | boolean | null> {
  if (!input) return {};
  const out: Record<string, string | number | boolean | null> = {};
  for (const [key, value] of Object.entries(input)) {
    if (SENSITIVE_KEY.test(key)) {
      out[key] = '[redacted]';
      continue;
    }
    if (value == null) {
      out[key] = null;
    } else if (
      typeof value === 'string' ||
      typeof value === 'number' ||
      typeof value === 'boolean'
    ) {
      out[key] = value;
    } else {
      out[key] = JSON.stringify(value).slice(0, 500);
    }
  }
  return out;
}

export const DEFAULT_OBSERVABILITY_CONFIG = {
  apiCallLogEnabled: true,
  metricsEnabled: true,
  defaultListLimit: 100,
  maxListLimit: 500,
} as const;

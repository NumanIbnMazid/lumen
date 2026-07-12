// Default-deny redaction for anything that leaves the device or lands in a log
// (LUM-0060). The hard requirement: never leak transcripts, names, audio, tokens,
// or PII — while keeping safe context (provider, region, status, timings) so we
// can still investigate. Redaction is both KEY-based (a sensitive field name) and
// VALUE-based (a value that LOOKS sensitive regardless of its key), and it walks
// nested structures so a transcript hidden under an innocent key or one level
// down cannot slip through a shallow JSON.stringify.

const REDACTED = '[redacted]';

// Field names whose VALUE is always sensitive: secrets AND content/PII fields.
// A transcript stored under `text` or a speaker under `name` must be caught by
// name even when its value looks innocuous.
const SENSITIVE_KEY =
  /token|secret|password|passwd|authorization|api[_-]?key|apikey|jwt|bearer|cookie|session|credential|dsn|private[_-]?key|transcript|caption|subtitle|utterance|speaker|voiceprint|embedding|\bname\b|email|phone|address|content|\btext\b|prompt|message|\bbody\b|payload|audio|\bssn\b|social[_-]?security|passport|\biban\b|credit[_-]?card|card[_-]?number|\bpan\b|\bcvv\b|\bcvc\b|\bpin\b|\bdob\b|date[_-]?of[_-]?birth/i;

// Value shapes that are sensitive no matter the key.
const EMAIL = /[a-z0-9._%+-]+@[a-z0-9.-]+\.[a-z]{2,}/i;
// JWT: three base64url segments.
const JWT = /\beyJ[a-z0-9_-]+\.[a-z0-9_-]+\.[a-z0-9_-]+/i;
const BEARER = /\bbearer\s+[a-z0-9._-]+/i;
// Absolute filesystem paths often embed a username → PII.
const FILE_PATH = /(^|\s)(\/(?:Users|home|var|private|tmp|opt)\/|[a-z]:\\)/i;
// Long opaque token: no whitespace, ≥ 32 chars of key/base64/hex alphabet.
const OPAQUE_TOKEN = /^[a-z0-9_\-+/=.]{32,}$/i;
// A dotted-quad IPv4 is PII under GDPR — redact even under an innocent key
// (`address` already catches `ipAddress`; this catches a raw IP under e.g. `client`).
const IPV4 = /\b(?:\d{1,3}\.){3}\d{1,3}\b/;
// A separator-FORMATTED phone number (3-3-4 with an optional country code) — the
// separators make it distinctive, so a bare numeric id / timestamp is NOT matched.
const PHONE = /(?:\+\d{1,3}[\s.-]?)?\(?\d{3}\)?[\s.-]\d{3}[\s.-]\d{4}\b/;
// Free text long enough to plausibly carry a transcript / PII sentence.
const FREE_TEXT_MAX = 200;

function valueLooksSensitive(value: string): boolean {
  if (EMAIL.test(value)) return true;
  if (JWT.test(value)) return true;
  if (BEARER.test(value)) return true;
  if (FILE_PATH.test(value)) return true;
  if (OPAQUE_TOKEN.test(value.trim())) return true;
  if (IPV4.test(value)) return true;
  if (PHONE.test(value)) return true;
  if (value.length > FREE_TEXT_MAX) return true;
  return false;
}

type Json = string | number | boolean | null | Json[] | { [k: string]: Json };

/**
 * Recursively sanitize an arbitrary value. `keySensitive` is true when the value
 * arrived under a sensitive key (whole value redacted regardless of shape).
 */
function sanitize(value: unknown, keySensitive: boolean): Json {
  if (keySensitive) return REDACTED;
  if (value == null) return null;
  if (typeof value === 'number') return Number.isFinite(value) ? value : REDACTED;
  if (typeof value === 'boolean') return value;
  if (typeof value === 'string') return valueLooksSensitive(value) ? REDACTED : value;
  if (Array.isArray(value)) return value.map((v) => sanitize(v, false));
  if (typeof value === 'object') {
    const out: { [k: string]: Json } = {};
    for (const [k, v] of Object.entries(value as Record<string, unknown>)) {
      out[k] = sanitize(v, SENSITIVE_KEY.test(k));
    }
    return out;
  }
  // functions, symbols, bigint, etc. — never emit them.
  return REDACTED;
}

/**
 * Redact a flat metadata bag for storage/telemetry. The output keeps the existing
 * shallow shape: primitives pass through (unless sensitive), and nested
 * objects/arrays are deep-sanitized THEN serialized (capped) so no sensitive
 * nested value survives the stringify.
 */
export function redactMetadata(
  input: Record<string, unknown> | undefined | null
): Record<string, string | number | boolean | null> {
  if (!input) return {};
  const out: Record<string, string | number | boolean | null> = {};
  for (const [key, value] of Object.entries(input)) {
    const sanitized = sanitize(value, SENSITIVE_KEY.test(key));
    if (
      sanitized === null ||
      typeof sanitized === 'string' ||
      typeof sanitized === 'number' ||
      typeof sanitized === 'boolean'
    ) {
      out[key] = sanitized;
    } else {
      out[key] = JSON.stringify(sanitized).slice(0, 500);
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

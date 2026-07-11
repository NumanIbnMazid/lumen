// Effective-language resolution for the `auto` contract (LUM-0051, multilingual-first).
// Pure: the detection result is injected, so this is vendor-independent and the
// only place the manual/auto/detect/fallback precedence is decided. The result
// feeds `RoutingContext.language`, so per-language routing selectors then send the
// declared/detected language to its best vendor.

/** Where the effective session language came from. */
export type LanguageSource = 'manual' | 'detected' | 'fallback';

export interface EffectiveLanguage {
  /** Normalized language tag to route + attribute the session by. */
  language: string;
  source: LanguageSource;
}

export interface ResolveLanguageInput {
  /** User selection: a concrete language tag, or 'auto'/''/undefined for auto-detect. */
  declared?: string | null;
  /**
   * Result from a `language.detect` adapter (or vendor-native detection);
   * null/undefined when detection was not run or is unavailable.
   */
  detected?: { language: string; confidence: number } | null;
  /** Language to use when auto + no confident detection. Defaults to `en`. */
  fallback?: string;
  /** Minimum detection confidence to trust `detected`. Defaults to 0.5. */
  minConfidence?: number;
}

const AUTO = 'auto';
const DEFAULT_FALLBACK = 'en';
const DEFAULT_MIN_CONFIDENCE = 0.5;

function norm(tag: string | null | undefined): string {
  return (tag ?? '').trim().toLowerCase();
}

/** True when the user did not pin a concrete language (auto-detect requested). */
export function isAutoLanguage(declared: string | null | undefined): boolean {
  const d = norm(declared);
  return d === '' || d === AUTO;
}

/**
 * Resolve the effective session language for the `auto` contract:
 * a manually-picked language always wins (detection is bypassed); otherwise a
 * confident detection is used; otherwise the fallback. A `detected` value of
 * `auto`/empty, or confidence below `minConfidence`, is treated as no detection.
 */
export function resolveEffectiveLanguage(input: ResolveLanguageInput): EffectiveLanguage {
  const fallback = norm(input.fallback) || DEFAULT_FALLBACK;
  const minConfidence = input.minConfidence ?? DEFAULT_MIN_CONFIDENCE;

  // Manual selection bypasses detection entirely.
  if (!isAutoLanguage(input.declared)) {
    return { language: norm(input.declared), source: 'manual' };
  }

  const det = input.detected;
  const detLang = norm(det?.language);
  if (det && detLang && detLang !== AUTO && det.confidence >= minConfidence) {
    return { language: detLang, source: 'detected' };
  }

  return { language: fallback, source: 'fallback' };
}

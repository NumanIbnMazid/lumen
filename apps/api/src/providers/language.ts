import type {
  LanguageDetectionRequest,
  LanguageDetectionResult,
  LanguageDetector,
} from '@lumen/ai-providers';

/**
 * Deterministic language detector for tests + local dev (LUM-0051). A real
 * Speechmatics batch language-identification adapter replaces this on the live
 * path; the capability seam is the same so `auto` resolution is testable now.
 */
export class FakeLanguageDetector implements LanguageDetector {
  constructor(private readonly primary = 'en') {}

  async detectLanguage(_req: LanguageDetectionRequest): Promise<LanguageDetectionResult> {
    return {
      primaryLanguage: this.primary,
      languages: [{ language: this.primary, confidence: 0.99 }],
    };
  }
}
